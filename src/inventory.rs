#[derive(Clone, Copy, Debug)]
pub struct ItemStack {
    pub block_id: u32,
    pub count: u32,
    /// Eşya verisi (v0.2.2):
    /// - Alet/zırh: kalan dayanıklılık (0 = hiç aşınmamış, tam kabul edilir)
    /// - İşlenmiş metal (59/60): fırın kalitesi 0-100
    /// - Diğer eşyalarda 0
    pub data: u32,
}

impl ItemStack {
    /// Bu eşya türünün yığın sınırı: aşınan eşyalar (alet/zırh) yığılmaz.
    pub fn stack_limit(block_id: u32) -> u32 {
        if crate::blocks::max_durability(block_id) > 0 { 1 } else { 128 }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Inventory {
    pub slots: [Option<ItemStack>; 10], // Hotbar
    pub main: [Option<ItemStack>; 30], // Main Inventory
    pub crafting_mat: [Option<ItemStack>; 5], // Crafting slots
    /// Giyili zırh (v0.2.2): 0 kask, 1 zırh (göğüs), 2 tozluk, 3 kolluk
    pub armor: [Option<ItemStack>; 4],
    pub selected_slot: usize,
    pub dragged_item: Option<ItemStack>,
    pub is_open: bool,
}

impl Inventory {
    pub fn new() -> Self {
        Self {
            slots: [None; 10],
            main: [None; 30],
            crafting_mat: [None; 5],
            armor: [None; 4],
            selected_slot: 0,
            dragged_item: None,
            is_open: false,
        }
    }

    pub fn get_selected_block_id(&self) -> u32 {
        if let Some(item) = self.slots[self.selected_slot] {
            item.block_id
        } else {
            0
        }
    }

    // Üretim matındaki ve elde tutulan eşyaları envantere geri koyar (mat depolama olarak kullanılamasın).
    pub fn return_crafting_to_inventory(&mut self) {
        for i in 0..self.crafting_mat.len() {
            if let Some(item) = self.crafting_mat[i].take() {
                self.add_item_data(item.block_id, item.count, item.data);
            }
        }
        if let Some(item) = self.dragged_item.take() {
            self.add_item_data(item.block_id, item.count, item.data);
        }
    }

    pub fn add_item(&mut self, block_id: u32, count: u32) {
        self.add_item_data(block_id, count, 0);
    }

    /// data taşıyan ekleme: yalnızca aynı id VE aynı data yığılır
    /// (farklı dayanıklılık/kalite yığılmaz, aşınanlar hiç yığılmaz).
    pub fn add_item_data(&mut self, block_id: u32, count: u32, data: u32) {
        if block_id == 0 { return; }

        let limit = ItemStack::stack_limit(block_id);
        let mut remaining = count;

        // 1-2. Var olan aynı (id, data) yığınlarına ekle (önce hotbar, sonra ana)
        if limit > 1 {
            for slot in self.slots.iter_mut().chain(self.main.iter_mut()) {
                if let Some(item) = slot {
                    if item.block_id == block_id && item.data == data && item.count < limit {
                        let space = limit - item.count;
                        if remaining <= space {
                            item.count += remaining;
                            return;
                        } else {
                            item.count = limit;
                            remaining -= space;
                        }
                    }
                }
            }
        }

        // 3-4. Boş slotlara yerleştir (önce hotbar, sonra ana)
        for slot in self.slots.iter_mut().chain(self.main.iter_mut()) {
            if slot.is_none() {
                if remaining <= limit {
                    *slot = Some(ItemStack { block_id, count: remaining, data });
                    return;
                } else {
                    *slot = Some(ItemStack { block_id, count: limit, data });
                    remaining -= limit;
                }
            }
        }
    }

    /// Seçili aleti 1 puan aşındırır (aşınmayan eşyalarda etkisiz).
    /// data 0 = hiç aşınmamış (tam dolu) kabul edilir. Kırılırsa true döner.
    pub fn wear_selected(&mut self) -> bool {
        let sel = self.selected_slot;
        if let Some(item) = self.slots[sel].as_mut() {
            let max = crate::blocks::max_durability(item.block_id);
            if max == 0 { return false; }
            let left = if item.data == 0 { max } else { item.data };
            if left <= 1 {
                self.slots[sel] = None; // alet kırıldı
                return true;
            }
            item.data = left - 1;
        }
        false
    }

    /// Envanterden (hotbar + ana) belirtilen eşyadan düşer; yeterliyse true.
    /// Örs onarımı gibi "malzeme harca" akışları için.
    pub fn consume_item(&mut self, block_id: u32, count: u32) -> bool {
        let total: u32 = self.slots.iter().chain(self.main.iter())
            .filter_map(|s| s.as_ref())
            .filter(|i| i.block_id == block_id)
            .map(|i| i.count)
            .sum();
        if total < count { return false; }
        let mut left = count;
        for slot in self.slots.iter_mut().chain(self.main.iter_mut()) {
            if left == 0 { break; }
            if let Some(item) = slot {
                if item.block_id == block_id {
                    let take = item.count.min(left);
                    item.count -= take;
                    left -= take;
                    if item.count == 0 { *slot = None; }
                }
            }
        }
        true
    }

    pub fn consume_selected(&mut self) -> bool {
        if let Some(mut item) = self.slots[self.selected_slot] {
            item.count -= 1;
            if item.count == 0 {
                self.slots[self.selected_slot] = None;
            } else {
                self.slots[self.selected_slot] = Some(item);
            }
            true
        } else {
            false
        }
    }
    
    pub fn handle_left_click(&mut self, mx: f32, my: f32, ui_scale: f32, cx: f32, cy: f32, mut active_chest: Option<&mut Vec<Option<ItemStack>>>, active_furnace: Option<&mut crate::app::furnace::FurnaceState>) {
        let slot_size = 28.0 * ui_scale;

        // Helper to check if click is inside a rect
        let is_inside = |x, y, w, h| mx >= x && mx <= x + w && my >= y && my <= y + h;

        let swap_or_merge = |slot: &mut Option<ItemStack>, dragged: &mut Option<ItemStack>| {
            if let (Some(s), Some(d)) = (slot.as_mut(), dragged.as_mut()) {
                let limit = ItemStack::stack_limit(s.block_id);
                if s.block_id == d.block_id && s.data == d.data && limit > 1 {
                    let total = s.count + d.count;
                    if total <= limit {
                        s.count = total;
                        *dragged = None;
                    } else {
                        s.count = limit;
                        d.count = total - limit;
                    }
                    return;
                }
            }
            std::mem::swap(dragged, slot);
        };

        // 0.1 Zırh slotları (sol sütun: kask/zırh/tozluk/kolluk) — yalnızca
        // doğru tür parça takılabilir; boş elle parça geri alınabilir.
        let armor_x = cx - 10.0 * slot_size;
        let armor_y0 = cy - 2.0 * slot_size;
        for row in 0..4usize {
            let sy = armor_y0 + row as f32 * slot_size;
            if is_inside(armor_x, sy, slot_size, slot_size) {
                match self.dragged_item {
                    None => {
                        if let Some(it) = self.armor[row].take() {
                            self.dragged_item = Some(it);
                        }
                    }
                    Some(d) => {
                        if crate::blocks::armor_slot(d.block_id) == Some(row) {
                            std::mem::swap(&mut self.dragged_item, &mut self.armor[row]);
                        }
                    }
                }
                return;
            }
        }

        // 0.2 Fırın paneli: girdi / yakıt / çıktı slotları
        if let Some(f) = active_furnace {
            let fx = cx - 2.5 * slot_size;
            let fin_y = cy - 4.75 * slot_size;
            let fuel_y = cy - 2.75 * slot_size;
            let out_x = cx + 1.0 * slot_size;
            let out_y = cy - 3.75 * slot_size;
            if is_inside(fx, fin_y, slot_size, slot_size) {
                swap_or_merge(&mut f.input, &mut self.dragged_item);
                return;
            }
            if is_inside(fx, fuel_y, slot_size, slot_size) {
                // Yakıt slotuna yalnızca yakıt konabilir (boşaltmak serbest)
                let ok = self.dragged_item.map_or(true, |d| crate::app::furnace::fuel_stats(d.block_id).is_some());
                if ok {
                    swap_or_merge(&mut f.fuel, &mut self.dragged_item);
                }
                return;
            }
            if is_inside(out_x, out_y, slot_size, slot_size) {
                // Çıktı slotundan yalnızca ALINIR (içine eşya konamaz)
                if self.dragged_item.is_none() {
                    self.dragged_item = f.output.take();
                } else if let (Some(d), Some(o)) = (self.dragged_item.as_mut(), f.output.as_mut()) {
                    if d.block_id == o.block_id && d.data == o.data {
                        let limit = ItemStack::stack_limit(d.block_id);
                        let take = (limit.saturating_sub(d.count)).min(o.count);
                        d.count += take;
                        o.count -= take;
                        if o.count == 0 {
                            f.output = None;
                        }
                    }
                }
                return;
            }
        }

        // 0. Check Chest UI
        if let Some(chest) = active_chest.as_mut() {
            let chest_start_x = cx - 4.0 * slot_size;
            let chest_start_y = cy - 4.5 * slot_size;
            for row in 0..3 {
                for col in 0..8 {
                    let sx = chest_start_x + col as f32 * slot_size;
                    let sy = chest_start_y + row as f32 * slot_size;
                    if is_inside(sx, sy, slot_size, slot_size) {
                        let idx = row * 8 + col;
                        if idx < chest.len() {
                            swap_or_merge(&mut chest[idx], &mut self.dragged_item);
                            return;
                        }
                    }
                }
            }
        }

        // 1. Check Hotbar (10 slots)
        let hotbar_y = cy * 2.0 - slot_size - 10.0 * ui_scale;
        let hotbar_start_x = cx - 5.0 * slot_size;
        for i in 0..10 {
            let sx = hotbar_start_x + i as f32 * slot_size;
            if is_inside(sx, hotbar_y, slot_size, slot_size) {
                swap_or_merge(&mut self.slots[i], &mut self.dragged_item);
                return;
            }
        }
        
        // 2. Check Left Main (15 slots: 3 rows, 5 cols)
        let left_start_x = cx - 8.0 * slot_size;
        let main_start_y = cy - 1.5 * slot_size;
        for row in 0..3 {
            for col in 0..5 {
                let sx = left_start_x + col as f32 * slot_size;
                let sy = main_start_y + row as f32 * slot_size;
                if is_inside(sx, sy, slot_size, slot_size) {
                    swap_or_merge(&mut self.main[row * 5 + col], &mut self.dragged_item);
                    return;
                }
            }
        }
        
        // 3. Check Right Main (15 slots: 3 rows, 5 cols)
        let right_start_x = cx + 3.0 * slot_size;
        for row in 0..3 {
            for col in 0..5 {
                let sx = right_start_x + col as f32 * slot_size;
                let sy = main_start_y + row as f32 * slot_size;
                if is_inside(sx, sy, slot_size, slot_size) {
                    swap_or_merge(&mut self.main[15 + row * 5 + col], &mut self.dragged_item);
                    return;
                }
            }
        }
        
        // 4. Check Crafting Mat (5 slots)
        let mat_start_x = cx - 2.5 * slot_size;
        let mat_y = cy - slot_size / 2.0;
        for i in 0..5 {
            let sx = mat_start_x + i as f32 * slot_size;
            if is_inside(sx, mat_y, slot_size, slot_size) {
                swap_or_merge(&mut self.crafting_mat[i], &mut self.dragged_item);
                return;
            }
        }
        
        // 5. Check Dynamic Craft Slots (Up to 5 options)
        let options = self.get_craftable_options();
        let btn_y = cy + slot_size;
        for i in 0..options.len().min(5) {
            let btn_x = cx - 2.5 * slot_size + i as f32 * slot_size;
            if is_inside(btn_x, btn_y, slot_size, slot_size) {
                self.craft_recipe(options[i].0, options[i].1, &options[i].2);
                return;
            }
        }
    }
    
    pub fn handle_right_click(&mut self, mx: f32, my: f32, ui_scale: f32, cx: f32, cy: f32, mut active_chest: Option<&mut Vec<Option<ItemStack>>>, active_furnace: Option<&mut crate::app::furnace::FurnaceState>) {
        let slot_size = 28.0 * ui_scale;

        let is_inside = |x, y, w, h| mx >= x && mx <= x + w && my >= y && my <= y + h;

        // Zırh slotları: sağ tık da tak/çıkar gibi davranır (tek parça)
        let armor_x = cx - 10.0 * slot_size;
        let armor_y0 = cy - 2.0 * slot_size;
        for row in 0..4usize {
            let sy = armor_y0 + row as f32 * slot_size;
            if is_inside(armor_x, sy, slot_size, slot_size) {
                match self.dragged_item {
                    None => {
                        if let Some(it) = self.armor[row].take() {
                            self.dragged_item = Some(it);
                        }
                    }
                    Some(d) => {
                        if crate::blocks::armor_slot(d.block_id) == Some(row) {
                            std::mem::swap(&mut self.dragged_item, &mut self.armor[row]);
                        }
                    }
                }
                return;
            }
        }
        
        let move_one = |slot: &mut Option<ItemStack>, dragged: &mut Option<ItemStack>| {
            if let Some(mut item) = slot.take() {
                if let Some(d) = dragged {
                    let limit = ItemStack::stack_limit(d.block_id);
                    if d.block_id == item.block_id && d.data == item.data && d.count < limit {
                        d.count += 1;
                        item.count -= 1;
                    } else if d.block_id != item.block_id || d.data != item.data {
                        // Swap entire stack if different items
                        std::mem::swap(dragged, &mut Some(item.clone()));
                        return;
                    }
                } else {
                    *dragged = Some(ItemStack { block_id: item.block_id, count: 1, data: item.data });
                    item.count -= 1;
                }
                if item.count > 0 {
                    *slot = Some(item);
                }
            } else if let Some(d) = dragged.as_mut() {
                // Eger slot bossa, imlecten 1 tane koy
                *slot = Some(ItemStack { block_id: d.block_id, count: 1, data: d.data });
                d.count -= 1;
                if d.count == 0 {
                    *dragged = None;
                }
            }
        };

        // Fırın paneli: sağ tık girdi/yakıta tek tek bırakır, çıktıdan alır
        if let Some(f) = active_furnace {
            let fx = cx - 2.5 * slot_size;
            let fin_y = cy - 4.75 * slot_size;
            let fuel_y = cy - 2.75 * slot_size;
            let out_x = cx + 1.0 * slot_size;
            let out_y = cy - 3.75 * slot_size;
            if is_inside(fx, fin_y, slot_size, slot_size) {
                move_one(&mut f.input, &mut self.dragged_item);
                return;
            }
            if is_inside(fx, fuel_y, slot_size, slot_size) {
                let ok = self.dragged_item.map_or(true, |d| crate::app::furnace::fuel_stats(d.block_id).is_some());
                if ok {
                    move_one(&mut f.fuel, &mut self.dragged_item);
                }
                return;
            }
            if is_inside(out_x, out_y, slot_size, slot_size) {
                if self.dragged_item.is_none() {
                    self.dragged_item = f.output.take();
                }
                return;
            }
        }

        // 0. Check Chest UI
        if let Some(chest) = active_chest.as_mut() {
            let chest_start_x = cx - 4.0 * slot_size;
            let chest_start_y = cy - 4.5 * slot_size;
            for row in 0..3 {
                for col in 0..8 {
                    let sx = chest_start_x + col as f32 * slot_size;
                    let sy = chest_start_y + row as f32 * slot_size;
                    if is_inside(sx, sy, slot_size, slot_size) {
                        let idx = row * 8 + col;
                        if idx < chest.len() {
                            move_one(&mut chest[idx], &mut self.dragged_item);
                            return;
                        }
                    }
                }
            }
        }

        // 1. Check Hotbar
        let hotbar_y = cy * 2.0 - slot_size - 10.0 * ui_scale;
        let hotbar_start_x = cx - 5.0 * slot_size;
        for i in 0..10 {
            let sx = hotbar_start_x + i as f32 * slot_size;
            if is_inside(sx, hotbar_y, slot_size, slot_size) {
                move_one(&mut self.slots[i], &mut self.dragged_item);
                return;
            }
        }
        
        // 2. Check Left Main
        let left_start_x = cx - 8.0 * slot_size;
        let main_start_y = cy - 1.5 * slot_size;
        for row in 0..3 {
            for col in 0..5 {
                let sx = left_start_x + col as f32 * slot_size;
                let sy = main_start_y + row as f32 * slot_size;
                if is_inside(sx, sy, slot_size, slot_size) {
                    move_one(&mut self.main[row * 5 + col], &mut self.dragged_item);
                    return;
                }
            }
        }
        
        let right_start_x = cx + 3.0 * slot_size;
        for row in 0..3 {
            for col in 0..5 {
                let sx = right_start_x + col as f32 * slot_size;
                let sy = main_start_y + row as f32 * slot_size;
                if is_inside(sx, sy, slot_size, slot_size) {
                    move_one(&mut self.main[15 + row * 5 + col], &mut self.dragged_item);
                    return;
                }
            }
        }
        
        let mat_start_x = cx - 2.5 * slot_size;
        let mat_y = cy - slot_size / 2.0;
        for i in 0..5 {
            let sx = mat_start_x + i as f32 * slot_size;
            if is_inside(sx, mat_y, slot_size, slot_size) {
                move_one(&mut self.crafting_mat[i], &mut self.dragged_item);
                return;
            }
        }
    }
    
    pub fn get_craftable_options(&self) -> Vec<(u32, u32, std::collections::HashMap<u32, u32>)> {
        let mut mat_counts = std::collections::HashMap::new();
        for item in self.crafting_mat.iter().filter_map(|x| *x) {
            *mat_counts.entry(item.block_id).or_insert(0) += item.count;
        }

        let mut options = Vec::new();
        if mat_counts.is_empty() { return options; }

        let mut add_if_exact_types = |result_id: u32, yield_count: u32, reqs: &[(u32, u32)]| {
            let mut req_map = std::collections::HashMap::new();
            for &(id, count) in reqs {
                req_map.insert(id, count);
            }
            
            // Matta tarifte olmayan fazladan bir eşya türü varsa kabul etme
            let mut exact_types = true;
            for key in mat_counts.keys() {
                if !req_map.contains_key(key) {
                    exact_types = false;
                    break;
                }
            }
            if !exact_types { return; }
            
            // Gerekli miktarlar sağlanıyor mu kontrol et (fazlası olabilir, stacklenmişse sorun yok)
            let mut has_enough = true;
            for (req_id, req_count) in &req_map {
                if *mat_counts.get(req_id).unwrap_or(&0) < *req_count {
                    has_enough = false;
                    break;
                }
            }
            
            if has_enough {
                options.push((result_id, yield_count, req_map));
            }
        };

        // Keskin Çakmak Taşı
        add_if_exact_types(49, 1, &[(43, 1), (44, 1)]);
        
        // Çakmak Taşı Kılıcı (Kısayol)
        add_if_exact_types(47, 1, &[(49, 2), (45, 1), (46, 1)]);

        // Çakmak Taşı Balta ve Kazma
        add_if_exact_types(113, 1, &[(49, 3), (45, 1), (46, 1)]); // Balta
        add_if_exact_types(114, 1, &[(49, 3), (45, 1), (46, 1)]); // Kazma
        
        // Kütük -> Kalas (1 Kütük -> 2 Kalas)
        add_if_exact_types(110, 2, &[(4, 1)]); // Meşe Kalas
        add_if_exact_types(111, 2, &[(33, 1)]); // Çam Kalas
        add_if_exact_types(112, 2, &[(34, 1)]); // Huş Kalas

        // Kalas -> Yarım Basamak (1 Kalas -> 2 Yarım Basamak)
        add_if_exact_types(115, 2, &[(110, 1)]); // Meşe Yarım Basamak
        add_if_exact_types(116, 2, &[(111, 1)]); // Çam Yarım Basamak
        add_if_exact_types(117, 2, &[(112, 1)]); // Huş Yarım Basamak

        // Kalas -> Dikey Kalas (1 Kalas -> 2 Dikey Kalas)
        add_if_exact_types(118, 2, &[(110, 1)]); // Meşe Dikey Kalas
        add_if_exact_types(119, 2, &[(111, 1)]); // Çam Dikey Kalas
        add_if_exact_types(120, 2, &[(112, 1)]); // Huş Dikey Kalas

        // Kil Fırın (12 Kil -> 1 Fırın)
        add_if_exact_types(37, 1, &[(11, 12)]);

        // Işık Taşı (9): Çubuk + Halat + Kömür (artık kömür ITEM'i, cevher bloğu değil)
        add_if_exact_types(9, 1, &[(45, 1), (46, 1), (55, 1)]);

        // ==================== v0.2.2 TARİFLERİ ====================

        // Kapılar: 6 kalas → 1 kapı
        add_if_exact_types(66, 1, &[(110, 6)]); // Meşe Kapı
        add_if_exact_types(68, 1, &[(111, 6)]); // Çam Kapı
        add_if_exact_types(70, 1, &[(112, 6)]); // Huş Kapı

        // Keskinleştirilmiş Obsidyen: parça çakmak taşıyla yontulur
        add_if_exact_types(61, 1, &[(58, 1), (43, 1)]);

        // Aletler: 2 metal (kılıç) / 3 metal (balta-kazma) + çubuk + halat.
        // İşlenmiş metalin fırın KALİTESİ aletin dayanıklılığına aktarılır.
        add_if_exact_types(72, 1, &[(59, 2), (45, 1), (46, 1)]); // Bakır Kılıç
        add_if_exact_types(73, 1, &[(59, 3), (45, 1), (46, 1)]); // Bakır Balta
        add_if_exact_types(74, 1, &[(59, 3), (45, 1), (46, 1)]); // Bakır Kazma
        add_if_exact_types(75, 1, &[(60, 2), (45, 1), (46, 1)]); // Demir Kılıç
        add_if_exact_types(76, 1, &[(60, 3), (45, 1), (46, 1)]); // Demir Balta
        add_if_exact_types(77, 1, &[(60, 3), (45, 1), (46, 1)]); // Demir Kazma
        add_if_exact_types(78, 1, &[(61, 2), (45, 1), (46, 1)]); // Obsidyen Kılıç
        add_if_exact_types(79, 1, &[(61, 3), (45, 1), (46, 1)]); // Obsidyen Balta
        add_if_exact_types(80, 1, &[(61, 3), (45, 1), (46, 1)]); // Obsidyen Kazma

        // Zırh: kask 5 / göğüs 8 / tozluk 7 / kolluk 4 metal
        add_if_exact_types(81, 1, &[(59, 5)]);
        add_if_exact_types(82, 1, &[(59, 8)]);
        add_if_exact_types(83, 1, &[(59, 7)]);
        add_if_exact_types(84, 1, &[(59, 4)]);
        add_if_exact_types(85, 1, &[(60, 5)]);
        add_if_exact_types(86, 1, &[(60, 8)]);
        add_if_exact_types(87, 1, &[(60, 7)]);
        add_if_exact_types(88, 1, &[(60, 4)]);

        // Kullanım eşyaları
        add_if_exact_types(62, 1, &[(43, 1), (60, 1)]); // Çakmak: çakmak taşı + işlenmiş demir
        add_if_exact_types(63, 1, &[(59, 5)]);          // Bakır Kova (kaskla aynı malzeme — seçenek olarak sunulur)
        add_if_exact_types(64, 1, &[(60, 5)]);          // Demir Kova
        add_if_exact_types(65, 1, &[(60, 2)]);          // Makas
        add_if_exact_types(89, 1, &[(60, 6), (2, 2)]);  // Örs: 6 işlenmiş demir + 2 taş

        // ==================== v0.2.3 TARİFLERİ ====================
        // Kürekler: 1 malzeme + çubuk + halat
        add_if_exact_types(121, 1, &[(49, 1), (45, 1), (46, 1)]); // Çakmak Taşı Kürek
        add_if_exact_types(122, 1, &[(59, 1), (45, 1), (46, 1)]); // Bakır Kürek
        add_if_exact_types(123, 1, &[(60, 1), (45, 1), (46, 1)]); // Demir Kürek
        add_if_exact_types(124, 1, &[(61, 1), (45, 1), (46, 1)]); // Obsidyen Kürek
        // Çapalar: 2 malzeme + çubuk + halat (kılıçla aynı malzeme — seçenek sunulur)
        add_if_exact_types(125, 1, &[(49, 2), (45, 1), (46, 1)]); // Çakmak Taşı Çapa
        add_if_exact_types(126, 1, &[(59, 2), (45, 1), (46, 1)]); // Bakır Çapa
        add_if_exact_types(127, 1, &[(60, 2), (45, 1), (46, 1)]); // Demir Çapa
        add_if_exact_types(128, 1, &[(61, 2), (45, 1), (46, 1)]); // Obsidyen Çapa
        // Ekmek: 3 buğday
        add_if_exact_types(99, 1, &[(95, 3)]);

        // ==================== v0.2.4 TARİFLERİ ====================
        add_if_exact_types(141, 2, &[(139, 1)]);            // Kızıl Kütük → 2 Kızıl Kalas
        add_if_exact_types(145, 1, &[(8, 2), (59, 1)]);     // Dürbün: 2 Cam + İşlenmiş Bakır
        add_if_exact_types(146, 1, &[(110, 4), (107, 1)]);  // Harita: 4 Kalas + Deri

        // Sandık (39) - Herhangi bir kombinasyonda 10 Kalas + 2 Çubuk
        let mut plank_count = 0;
        let mut planks_in_mat = std::collections::HashMap::new();
        let stick_count = *mat_counts.get(&45).unwrap_or(&0);
        
        let mut valid_for_chest = true;
        for (id, count) in &mat_counts {
            // İzin verilen kalas ID'leri (eski ve yeni)
            if *id == 110 || *id == 111 || *id == 112 || *id == 23 || *id == 24 || *id == 25 {
                plank_count += count;
                planks_in_mat.insert(*id, *count);
            } else if *id != 45 {
                valid_for_chest = false;
                break;
            }
        }
        
        if valid_for_chest && plank_count >= 10 && stick_count >= 2 {
            let mut req_map = std::collections::HashMap::new();
            req_map.insert(45, 2); // 2 çubuk
            let mut remaining_to_take = 10;
            // Sırayla kalasları topla
            for (id, count) in planks_in_mat {
                let take = std::cmp::min(remaining_to_take, count);
                if take > 0 {
                    req_map.insert(id, take);
                    remaining_to_take -= take;
                }
            }
            options.push((39, 1, req_map));
        }

        options
    }

    pub fn craft_recipe(&mut self, result_id: u32, yield_count: u32, consumed: &std::collections::HashMap<u32, u32>) {
        let result_max_dur = crate::blocks::max_durability(result_id);
        if let Some(d) = self.dragged_item {
            let limit = ItemStack::stack_limit(result_id);
            if d.block_id != result_id || d.count + yield_count > limit || result_max_dur > 0 {
                return; // Cursor dolu, yığın sınırında ya da aşınan eşya (yığılmaz)
            }
        }

        // Tüket — işlenmiş metal/obsidyenin fırın kalitesini topla (data alanı)
        let mut to_consume = consumed.clone();
        let mut quality_sum: u64 = 0;
        let mut quality_n: u64 = 0;
        for slot in self.crafting_mat.iter_mut() {
            if let Some(mut item) = slot.take() {
                if let Some(req) = to_consume.get_mut(&item.block_id) {
                    if *req > 0 {
                        let take = std::cmp::min(item.count, *req);
                        if matches!(item.block_id, 59 | 60 | 61) {
                            // data 0 = kalitesiz (standart %70 sayılır)
                            let q = if item.data == 0 { 70 } else { item.data.min(100) };
                            quality_sum += (q as u64) * (take as u64);
                            quality_n += take as u64;
                        }
                        item.count -= take;
                        *req -= take;
                    }
                }
                if item.count > 0 {
                    *slot = Some(item); // Kalanı geri koy
                }
            }
        }

        // Aşınan eşyaların başlangıç dayanıklılığı malzeme kalitesine bağlı:
        // kalite 0 → %60, kalite 100 → %100 (kalitesiz girdi = tam dolu)
        let result_data = if result_max_dur > 0 {
            if quality_n > 0 {
                let q = (quality_sum / quality_n) as f32;
                (result_max_dur as f32 * (0.6 + 0.4 * q / 100.0)) as u32
            } else {
                result_max_dur
            }
        } else {
            0
        };

        // Sonucu ver
        if let Some(mut d) = self.dragged_item {
            d.count += yield_count;
            self.dragged_item = Some(d);
        } else {
            self.dragged_item = Some(ItemStack { block_id: result_id, count: yield_count, data: result_data });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// İşlenmiş metalin fırın kalitesi, craft edilen aletin başlangıç
    /// dayanıklılığına aktarılmalı (kalite 100 → tam, düşük kalite → ~%60).
    #[test]
    fn craft_quality_sets_tool_durability() {
        let mut inv = Inventory::new();
        inv.crafting_mat[0] = Some(ItemStack { block_id: 59, count: 2, data: 100 });
        inv.crafting_mat[1] = Some(ItemStack { block_id: 45, count: 1, data: 0 });
        inv.crafting_mat[2] = Some(ItemStack { block_id: 46, count: 1, data: 0 });
        let opts = inv.get_craftable_options();
        let opt = opts.iter().find(|o| o.0 == 72).expect("bakır kılıç tarifi bulunmalı").clone();
        inv.craft_recipe(opt.0, opt.1, &opt.2);
        let d = inv.dragged_item.expect("kılıç imleçte olmalı");
        assert_eq!(d.block_id, 72);
        assert_eq!(d.data, crate::blocks::max_durability(72), "kalite 100 → tam dayanıklılık");

        // Yanmış (kalite 5) metalden yapılan kılıç zayıf başlar
        let mut inv2 = Inventory::new();
        inv2.crafting_mat[0] = Some(ItemStack { block_id: 59, count: 2, data: 5 });
        inv2.crafting_mat[1] = Some(ItemStack { block_id: 45, count: 1, data: 0 });
        inv2.crafting_mat[2] = Some(ItemStack { block_id: 46, count: 1, data: 0 });
        let opts2 = inv2.get_craftable_options();
        let opt2 = opts2.iter().find(|o| o.0 == 72).unwrap().clone();
        inv2.craft_recipe(opt2.0, opt2.1, &opt2.2);
        let d2 = inv2.dragged_item.unwrap();
        let expected = (crate::blocks::max_durability(72) as f32 * (0.6 + 0.4 * 0.05)) as u32;
        assert_eq!(d2.data, expected, "düşük kalite → ~%62 dayanıklılık");
    }

    /// Aşınan eşyalar yığılmaz; farklı kalitedeki metaller ayrı yığın tutar.
    #[test]
    fn wear_items_do_not_stack() {
        let mut inv = Inventory::new();
        inv.add_item_data(72, 1, 180);
        inv.add_item_data(72, 1, 180);
        let sword_slots = inv.slots.iter().chain(inv.main.iter())
            .filter(|s| s.map_or(false, |i| i.block_id == 72)).count();
        assert_eq!(sword_slots, 2, "kılıçlar ayrı slotlarda olmalı");

        inv.add_item_data(59, 10, 80);
        inv.add_item_data(59, 10, 40);
        let metal_slots = inv.slots.iter().chain(inv.main.iter())
            .filter(|s| s.map_or(false, |i| i.block_id == 59)).count();
        assert_eq!(metal_slots, 2, "farklı kalite ayrı yığın olmalı");
        inv.add_item_data(59, 5, 80);
        let s80: u32 = inv.slots.iter().chain(inv.main.iter())
            .filter_map(|s| *s).filter(|i| i.block_id == 59 && i.data == 80).map(|i| i.count).sum();
        assert_eq!(s80, 15, "aynı kalite üst üste yığılmalı");
    }

    /// Alet aşınması: data azalır, sıfırlanınca eşya kırılır.
    #[test]
    fn tool_wear_breaks_at_zero() {
        let mut inv = Inventory::new();
        inv.slots[0] = Some(ItemStack { block_id: 72, count: 1, data: 2 });
        inv.selected_slot = 0;
        assert!(!inv.wear_selected(), "2 → 1: henüz kırılmadı");
        assert_eq!(inv.slots[0].unwrap().data, 1);
        assert!(inv.wear_selected(), "1 → 0: kırılmalı");
        assert!(inv.slots[0].is_none(), "kırılan eşya yok olmalı");
    }
}
