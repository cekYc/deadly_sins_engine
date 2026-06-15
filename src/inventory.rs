#[derive(Clone, Copy, Debug)]
pub struct ItemStack {
    pub block_id: u32,
    pub count: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct Inventory {
    pub slots: [Option<ItemStack>; 10], // Hotbar
    pub main: [Option<ItemStack>; 30], // Main Inventory
    pub crafting_mat: [Option<ItemStack>; 5], // Crafting slots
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
                self.add_item(item.block_id, item.count);
            }
        }
        if let Some(item) = self.dragged_item.take() {
            self.add_item(item.block_id, item.count);
        }
    }

    pub fn add_item(&mut self, block_id: u32, count: u32) {
        if block_id == 0 { return; }
        
        let mut remaining = count;
        
        // 1. Önce var olan aynı block_id'li ve dolmamış slotlara ekle (Hotbar)
        for slot in self.slots.iter_mut() {
            if let Some(item) = slot {
                if item.block_id == block_id && item.count < 128 {
                    let space = 128 - item.count;
                    if remaining <= space {
                        item.count += remaining;
                        return;
                    } else {
                        item.count = 128;
                        remaining -= space;
                    }
                }
            }
        }
        
        // 2. Ana envanterde var olan aynı block_id'li ve dolmamış slotlara ekle
        for slot in self.main.iter_mut() {
            if let Some(item) = slot {
                if item.block_id == block_id && item.count < 128 {
                    let space = 128 - item.count;
                    if remaining <= space {
                        item.count += remaining;
                        return;
                    } else {
                        item.count = 128;
                        remaining -= space;
                    }
                }
            }
        }
        
        // 3. Eğer hala kalan varsa, Hotbar'daki boş slotlara ekle
        for slot in self.slots.iter_mut() {
            if slot.is_none() {
                if remaining <= 128 {
                    *slot = Some(ItemStack { block_id, count: remaining });
                    return;
                } else {
                    *slot = Some(ItemStack { block_id, count: 128 });
                    remaining -= 128;
                }
            }
        }
        
        // 4. Eğer hala kalan varsa, Ana envanterdeki boş slotlara ekle
        for slot in self.main.iter_mut() {
            if slot.is_none() {
                if remaining <= 128 {
                    *slot = Some(ItemStack { block_id, count: remaining });
                    return;
                } else {
                    *slot = Some(ItemStack { block_id, count: 128 });
                    remaining -= 128;
                }
            }
        }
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
    
    pub fn handle_left_click(&mut self, mx: f32, my: f32, ui_scale: f32, cx: f32, cy: f32, mut active_chest: Option<&mut Vec<Option<ItemStack>>>) {
        let slot_size = 28.0 * ui_scale;
        
        // Helper to check if click is inside a rect
        let is_inside = |x, y, w, h| mx >= x && mx <= x + w && my >= y && my <= y + h;
        
        let mut swap_or_merge = |slot: &mut Option<ItemStack>, dragged: &mut Option<ItemStack>| {
            if let (Some(s), Some(d)) = (slot.as_mut(), dragged.as_mut()) {
                if s.block_id == d.block_id {
                    let total = s.count + d.count;
                    if total <= 128 {
                        s.count = total;
                        *dragged = None;
                    } else {
                        s.count = 128;
                        d.count = total - 128;
                    }
                    return;
                }
            }
            std::mem::swap(dragged, slot);
        };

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
    
    pub fn handle_right_click(&mut self, mx: f32, my: f32, ui_scale: f32, cx: f32, cy: f32, mut active_chest: Option<&mut Vec<Option<ItemStack>>>) {
        let slot_size = 28.0 * ui_scale;
        
        let is_inside = |x, y, w, h| mx >= x && mx <= x + w && my >= y && my <= y + h;
        
        let move_one = |slot: &mut Option<ItemStack>, dragged: &mut Option<ItemStack>| {
            if let Some(mut item) = slot.take() {
                if let Some(d) = dragged {
                    if d.block_id == item.block_id && d.count < 128 {
                        d.count += 1;
                        item.count -= 1;
                    } else if d.block_id != item.block_id {
                        // Swap entire stack if different items
                        std::mem::swap(dragged, &mut Some(item.clone()));
                        return;
                    }
                } else {
                    *dragged = Some(ItemStack { block_id: item.block_id, count: 1 });
                    item.count -= 1;
                }
                if item.count > 0 {
                    *slot = Some(item);
                }
            } else if let Some(d) = dragged.as_mut() {
                // Eger slot bossa, imlecten 1 tane koy
                *slot = Some(ItemStack { block_id: d.block_id, count: 1 });
                d.count -= 1;
                if d.count == 0 {
                    *dragged = None;
                }
            }
        };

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

        // Işık Taşı (9): Çubuk + Halat + Kömür
        add_if_exact_types(9, 1, &[(45, 1), (46, 1), (16, 1)]);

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
        if let Some(d) = self.dragged_item {
            if d.block_id != result_id || d.count + yield_count > 128 {
                return; // Cursor dolu veya yığın sınırında
            }
        }

        // Tüket
        let mut to_consume = consumed.clone();
        for slot in self.crafting_mat.iter_mut() {
            if let Some(mut item) = slot.take() {
                if let Some(req) = to_consume.get_mut(&item.block_id) {
                    if *req > 0 {
                        let take = std::cmp::min(item.count, *req);
                        item.count -= take;
                        *req -= take;
                    }
                }
                if item.count > 0 {
                    *slot = Some(item); // Kalanı geri koy
                }
            }
        }

        // Sonucu ver
        if let Some(mut d) = self.dragged_item {
            d.count += yield_count;
            self.dragged_item = Some(d);
        } else {
            self.dragged_item = Some(ItemStack { block_id: result_id, count: yield_count });
        }
    }
}
