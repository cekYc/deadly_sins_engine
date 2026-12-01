#[derive(Clone, Copy, Debug, Eq, PartialEq)]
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

/// Envanter arayüzündeki bir yuva (çizim ve tıklama aynı tanımı kullanır).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SlotRef {
    Hotbar(usize),
    Main(usize),
    Armor(usize),
    Craft(usize),
    CraftResult(usize),
    Chest(usize),
    FurnaceInput,
    FurnaceFuel,
    FurnaceOutput,
    MachineInput,
    MachineOutput,
    /// Yaratıcı katalog (o anki filtrelenmiş listede sıra)
    Catalog(usize),
    /// Yaratıcı çöp kutusu
    Trash,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClickKind {
    Left,
    Right,
    ShiftLeft,
}

/// Açık kap (sandık / fırın / makine) referansları.
#[derive(Default)]
pub struct ContainerRefs<'a> {
    pub chest: Option<&'a mut Vec<Option<ItemStack>>>,
    pub furnace: Option<&'a mut crate::app::furnace::FurnaceState>,
    pub machine: Option<&'a mut crate::automation::machines::MachineState>,
}

/// Aynı eşyaysa birleştirir (yığın sınırına kadar), değilse takas eder.
pub fn swap_or_merge(slot: &mut Option<ItemStack>, dragged: &mut Option<ItemStack>) {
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
}

/// Sağ tık: elde eşya yoksa yuvadan bir tane al; varsa yuvaya bir tane bırak.
/// Farklı eşyalarda iki yığın yer değiştirir (eldeki eşya kaybolmaz).
pub fn move_one(slot: &mut Option<ItemStack>, dragged: &mut Option<ItemStack>) {
    match (slot.as_mut(), dragged.as_mut()) {
        (Some(s), Some(d)) => {
            if s.block_id == d.block_id && s.data == d.data {
                // Aynı eşya: yuvaya bir tane daha bırak
                let limit = ItemStack::stack_limit(s.block_id);
                if s.count < limit {
                    s.count += 1;
                    d.count -= 1;
                    if d.count == 0 {
                        *dragged = None;
                    }
                }
            } else {
                std::mem::swap(slot, dragged);
            }
        }
        (Some(s), None) => {
            // Bir tane eline al
            *dragged = Some(ItemStack { block_id: s.block_id, count: 1, data: s.data });
            s.count -= 1;
            if s.count == 0 {
                *slot = None;
            }
        }
        (None, Some(d)) => {
            *slot = Some(ItemStack { block_id: d.block_id, count: 1, data: d.data });
            d.count -= 1;
            if d.count == 0 {
                *dragged = None;
            }
        }
        (None, None) => {}
    }
}

/// Çıktı yuvası: içine eşya konamaz; sol tık hepsini alır (elde aynısı varsa
/// yığın sınırına kadar birleştirir), sağ tık yalnızca boş elle alır.
fn take_output(output: &mut Option<ItemStack>, dragged: &mut Option<ItemStack>, right: bool) {
    if dragged.is_none() {
        *dragged = output.take();
    } else if !right {
        if let (Some(d), Some(o)) = (dragged.as_mut(), output.as_mut()) {
            if d.block_id == o.block_id && d.data == o.data {
                let take = ItemStack::stack_limit(d.block_id).saturating_sub(d.count).min(o.count);
                d.count += take;
                o.count -= take;
                if o.count == 0 {
                    *output = None;
                }
            }
        }
    }
}

/// Yığını yuva dizisine yerleştirir: önce aynı (id, data) yığınlarına, sonra
/// boş yuvalara. Sığmayan kısım döner.
pub fn insert_stack(cells: &mut [Option<ItemStack>], mut stack: ItemStack) -> Option<ItemStack> {
    let limit = ItemStack::stack_limit(stack.block_id);
    if limit > 1 {
        for cell in cells.iter_mut() {
            if let Some(it) = cell {
                if it.block_id == stack.block_id && it.data == stack.data && it.count < limit {
                    let take = (limit - it.count).min(stack.count);
                    it.count += take;
                    stack.count -= take;
                    if stack.count == 0 {
                        return None;
                    }
                }
            }
        }
    }
    for cell in cells.iter_mut() {
        if cell.is_none() {
            let take = stack.count.min(limit);
            *cell = Some(ItemStack { block_id: stack.block_id, count: take, data: stack.data });
            stack.count -= take;
            if stack.count == 0 {
                return None;
            }
        }
    }
    Some(stack)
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

    /// Üretim matındaki ve elde tutulan eşyaları envantere geri koyar (mat depolama
    /// olarak kullanılamasın). Envanterde yer kalmazsa sığmayanlar döner — çağıran
    /// onları yere düşürür (eskiden sessizce kayboluyorlardı).
    #[must_use = "sığmayan eşyalar yere düşürülmeli"]
    pub fn return_crafting_to_inventory(&mut self) -> Vec<ItemStack> {
        let mut leftovers = Vec::new();
        let returning: Vec<ItemStack> =
            self.crafting_mat.iter_mut().filter_map(|c| c.take()).chain(self.dragged_item.take()).collect();
        for item in returning {
            let left = self.add_item_data(item.block_id, item.count, item.data);
            if left > 0 {
                leftovers.push(ItemStack { count: left, ..item });
            }
        }
        leftovers
    }

    /// Envantere ekler; yer kalmadığı için eklenemeyen adet döner.
    pub fn add_item(&mut self, block_id: u32, count: u32) -> u32 {
        self.add_item_data(block_id, count, 0)
    }

    /// data taşıyan ekleme: yalnızca aynı id VE aynı data yığılır
    /// (farklı dayanıklılık/kalite yığılmaz, aşınanlar hiç yığılmaz).
    /// Yer kalmadığı için eklenemeyen adet döner (0 = hepsi eklendi).
    pub fn add_item_data(&mut self, block_id: u32, count: u32, data: u32) -> u32 {
        if block_id == 0 { return 0; }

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
                            return 0;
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
                    return 0;
                } else {
                    *slot = Some(ItemStack { block_id, count: limit, data });
                    remaining -= limit;
                }
            }
        }
        remaining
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
    
    // ========================================================================
    //  TIKLAMA MANTIĞI — yuva (SlotRef) tabanlı; ekran yerleşimi
    //  src/app/inventory_ui.rs içinde hesaplanır (çizim ile aynı yerleşim).
    // ========================================================================

    /// Bir envanter yuvasına tıklama. Sol tık: al / bırak / birleştir / takas;
    /// sağ tık: tek tek al-bırak; Shift + sol tık: yığını karşı bölüme hızlı taşı.
    pub fn click_slot(&mut self, slot: SlotRef, click: ClickKind, containers: &mut ContainerRefs) {
        if click == ClickKind::ShiftLeft {
            self.quick_move(slot, containers);
            return;
        }
        let right = click == ClickKind::Right;
        match slot {
            SlotRef::Armor(row) => self.click_armor(row),
            SlotRef::FurnaceInput => {
                if let Some(f) = containers.furnace.as_deref_mut() {
                    if right {
                        move_one(&mut f.input, &mut self.dragged_item);
                    } else {
                        swap_or_merge(&mut f.input, &mut self.dragged_item);
                    }
                }
            }
            SlotRef::FurnaceFuel => {
                if let Some(f) = containers.furnace.as_deref_mut() {
                    // Yakıt yuvasına yalnızca yakıt konabilir (boşaltmak serbest)
                    let ok = self
                        .dragged_item
                        .map_or(true, |d| crate::app::furnace::fuel_stats(d.block_id).is_some());
                    if ok {
                        if right {
                            move_one(&mut f.fuel, &mut self.dragged_item);
                        } else {
                            swap_or_merge(&mut f.fuel, &mut self.dragged_item);
                        }
                    }
                }
            }
            SlotRef::FurnaceOutput => {
                if let Some(f) = containers.furnace.as_deref_mut() {
                    take_output(&mut f.output, &mut self.dragged_item, right);
                }
            }
            SlotRef::MachineInput => {
                if let Some(m) = containers.machine.as_deref_mut() {
                    let accepted = self.dragged_item.map_or(true, |item| {
                        crate::automation::machines::machine_recipe(m.kind, item.block_id).is_some()
                    });
                    if accepted {
                        if right {
                            move_one(&mut m.input, &mut self.dragged_item);
                        } else {
                            swap_or_merge(&mut m.input, &mut self.dragged_item);
                        }
                    }
                }
            }
            SlotRef::MachineOutput => {
                if let Some(m) = containers.machine.as_deref_mut() {
                    take_output(&mut m.output, &mut self.dragged_item, right);
                }
            }
            SlotRef::Chest(i) => {
                if let Some(chest) = containers.chest.as_deref_mut() {
                    if let Some(cell) = chest.get_mut(i) {
                        if right {
                            move_one(cell, &mut self.dragged_item);
                        } else {
                            swap_or_merge(cell, &mut self.dragged_item);
                        }
                    }
                }
            }
            SlotRef::Hotbar(_) | SlotRef::Main(_) | SlotRef::Craft(_) => {
                let mut dragged = self.dragged_item.take();
                if let Some(cell) = self.player_slot_mut(slot) {
                    if right {
                        move_one(cell, &mut dragged);
                    } else {
                        swap_or_merge(cell, &mut dragged);
                    }
                }
                self.dragged_item = dragged;
            }
            SlotRef::CraftResult(i) => {
                let options = self.get_craftable_options();
                if let Some(opt) = options.get(i) {
                    self.craft_recipe(opt.0, opt.1, &opt.2);
                }
            }
            // Katalog / çöp yaratıcı arayüzde ele alınır
            SlotRef::Catalog(_) | SlotRef::Trash => {}
        }
    }

    fn click_armor(&mut self, row: usize) {
        if row >= self.armor.len() {
            return;
        }
        match self.dragged_item {
            None => {
                if let Some(it) = self.armor[row].take() {
                    self.dragged_item = Some(it);
                }
            }
            Some(d) => {
                // Yalnızca doğru türdeki parça takılabilir
                if crate::blocks::armor_slot(d.block_id) == Some(row) {
                    std::mem::swap(&mut self.dragged_item, &mut self.armor[row]);
                }
            }
        }
    }

    /// Oyuncuya ait yuvaya (hotbar / çanta / üretim matı) değiştirilebilir erişim.
    pub fn player_slot_mut(&mut self, slot: SlotRef) -> Option<&mut Option<ItemStack>> {
        match slot {
            SlotRef::Hotbar(i) => self.slots.get_mut(i),
            SlotRef::Main(i) => self.main.get_mut(i),
            SlotRef::Craft(i) => self.crafting_mat.get_mut(i),
            SlotRef::Armor(i) => self.armor.get_mut(i),
            _ => None,
        }
    }

    pub fn player_slot(&self, slot: SlotRef) -> Option<ItemStack> {
        match slot {
            SlotRef::Hotbar(i) => self.slots.get(i).copied().flatten(),
            SlotRef::Main(i) => self.main.get(i).copied().flatten(),
            SlotRef::Craft(i) => self.crafting_mat.get(i).copied().flatten(),
            SlotRef::Armor(i) => self.armor.get(i).copied().flatten(),
            _ => None,
        }
    }

    /// Yığını hotbar + çantaya yerleştirir (önce aynı yığınlara, sonra boşlara).
    /// Sığmayan kısım geri döner (eşya kaybolmaz).
    pub fn insert_into_player(&mut self, stack: ItemStack, hotbar_first: bool) -> Option<ItemStack> {
        if hotbar_first {
            let rest = insert_stack(&mut self.slots, stack)?;
            insert_stack(&mut self.main, rest)
        } else {
            let rest = insert_stack(&mut self.main, stack)?;
            insert_stack(&mut self.slots, rest)
        }
    }

    /// Shift + sol tık: yığını karşı bölüme taşır.
    /// * Hotbar ↔ çanta (açık sandık varsa sandığa)
    /// * Sandık / fırın / makine / üretim matı → oyuncu envanteri
    /// * Zırh ↔ envanter (boş zırh yuvasına doğrudan takar)
    /// * Üretim sonucu → malzeme bitene ya da yer kalmayana kadar üretip envantere koyar
    pub fn quick_move(&mut self, slot: SlotRef, containers: &mut ContainerRefs) {
        match slot {
            SlotRef::Hotbar(_) | SlotRef::Main(_) => {
                let Some(stack) = self.player_slot_mut(slot).and_then(|c| c.take()) else { return };
                // Zırhsa ve yuvası boşsa doğrudan giy
                if let Some(row) = crate::blocks::armor_slot(stack.block_id) {
                    if self.armor[row].is_none() {
                        self.armor[row] = Some(stack);
                        return;
                    }
                }
                // Açık fırın/makine varsa uygun yuvaya gönder (yakıt → yakıt, işlenebilir → girdi)
                let fuel = crate::app::furnace::fuel_stats(stack.block_id).is_some();
                let smeltable = crate::app::furnace::smelt_recipe(stack.block_id).is_some();
                let machine_ok = containers.machine.as_deref().is_some_and(|m| {
                    crate::automation::machines::machine_recipe(m.kind, stack.block_id).is_some()
                });
                let rest = if let Some(chest) = containers.chest.as_deref_mut() {
                    insert_stack(chest, stack)
                } else if let (Some(f), true) = (containers.furnace.as_deref_mut(), fuel || smeltable) {
                    let target = if fuel && !smeltable { &mut f.fuel } else if smeltable { &mut f.input } else { &mut f.fuel };
                    insert_stack(std::slice::from_mut(target), stack)
                } else if let (Some(m), true) = (containers.machine.as_deref_mut(), machine_ok) {
                    insert_stack(std::slice::from_mut(&mut m.input), stack)
                } else if matches!(slot, SlotRef::Hotbar(_)) {
                    insert_stack(&mut self.main, stack)
                } else {
                    insert_stack(&mut self.slots, stack)
                };
                if let Some(rest) = rest {
                    // Yer yoksa yerine geri koy
                    if let Some(cell) = self.player_slot_mut(slot) {
                        *cell = Some(rest);
                    }
                }
            }
            SlotRef::Craft(i) => {
                if let Some(stack) = self.crafting_mat.get_mut(i).and_then(|c| c.take()) {
                    if let Some(rest) = self.insert_into_player(stack, false) {
                        self.crafting_mat[i] = Some(rest);
                    }
                }
            }
            SlotRef::Armor(row) => {
                if let Some(stack) = self.armor.get_mut(row).and_then(|c| c.take()) {
                    if let Some(rest) = self.insert_into_player(stack, false) {
                        self.armor[row] = Some(rest);
                    }
                }
            }
            SlotRef::Chest(i) => {
                if let Some(chest) = containers.chest.as_deref_mut() {
                    if let Some(stack) = chest.get_mut(i).and_then(|c| c.take()) {
                        if let Some(rest) = self.insert_into_player(stack, false) {
                            chest[i] = Some(rest);
                        }
                    }
                }
            }
            SlotRef::FurnaceInput | SlotRef::FurnaceFuel | SlotRef::FurnaceOutput => {
                if let Some(f) = containers.furnace.as_deref_mut() {
                    let cell = match slot {
                        SlotRef::FurnaceInput => &mut f.input,
                        SlotRef::FurnaceFuel => &mut f.fuel,
                        _ => &mut f.output,
                    };
                    if let Some(stack) = cell.take() {
                        *cell = self.insert_into_player(stack, false);
                    }
                }
            }
            SlotRef::MachineInput | SlotRef::MachineOutput => {
                if let Some(m) = containers.machine.as_deref_mut() {
                    let cell = if slot == SlotRef::MachineInput { &mut m.input } else { &mut m.output };
                    if let Some(stack) = cell.take() {
                        *cell = self.insert_into_player(stack, false);
                    }
                }
            }
            SlotRef::CraftResult(i) => self.craft_all_into_inventory(i),
            SlotRef::Catalog(_) | SlotRef::Trash => {}
        }
    }

    /// Seçilen tarifi, malzeme bitene ya da envanterde yer kalmayana kadar üretir
    /// ve ürünleri doğrudan envantere koyar. Elde eşya varken tek üretim yapar
    /// (normal tık gibi; ürün imlece eklenir).
    fn craft_all_into_inventory(&mut self, option_index: usize) {
        let options = self.get_craftable_options();
        let Some(chosen) = options.get(option_index) else { return };
        if self.dragged_item.is_some() {
            self.craft_recipe(chosen.0, chosen.1, &chosen.2);
            return;
        }
        let result_id = chosen.0;
        for _ in 0..128 {
            let options = self.get_craftable_options();
            let Some(opt) = options.iter().find(|o| o.0 == result_id) else { break };
            // Ürün tamamen sığmıyorsa dur (matta malzeme kalır, hiçbir şey kaybolmaz)
            let mut probe = *self;
            if probe.insert_into_player(ItemStack { block_id: opt.0, count: opt.1, data: 0 }, false).is_some() {
                break;
            }
            self.craft_recipe(opt.0, opt.1, &opt.2);
            let Some(made) = self.dragged_item.take() else { break };
            if let Some(rest) = self.insert_into_player(made, false) {
                self.dragged_item = Some(rest); // olmaz ama eşya kaybolmasın
                break;
            }
        }
    }

    /// Yaratıcı katalog: sol tık (boş el) tam yığın alır, elde eşya varsa onu
    /// kataloğa geri bırakır (siler); sağ tık tek ekler; Shift ile doğrudan envantere.
    pub fn creative_pick(&mut self, block_id: u32, click: ClickKind) {
        if block_id == 0 {
            return;
        }
        let limit = ItemStack::stack_limit(block_id);
        match click {
            ClickKind::ShiftLeft => {
                let _ = self.insert_into_player(ItemStack { block_id, count: limit, data: 0 }, true);
            }
            ClickKind::Left => {
                if self.dragged_item.is_some() {
                    self.dragged_item = None;
                } else {
                    self.dragged_item = Some(ItemStack { block_id, count: limit, data: 0 });
                }
            }
            ClickKind::Right => match self.dragged_item.as_mut() {
                Some(d) if d.block_id == block_id && d.data == 0 => {
                    d.count = (d.count + 1).min(limit);
                }
                Some(_) => {}
                None => self.dragged_item = Some(ItemStack { block_id, count: 1, data: 0 }),
            },
        }
    }

    /// Yaratıcı çöp kutusu: eldeki eşyayı siler.
    pub fn trash_dragged(&mut self) {
        self.dragged_item = None;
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

        // Elektrik & Mekanik Çağı. Ahşap tarifler her kalas türüyle ayrı ve
        // exact-type olarak tanımlanır; böylece mevcut tariflerle belirsiz bir
        // eşleşme oluşmaz. Karışık kalaslar sandık tarifine özgü kalır.
        const PLANK_IDS: [u32; 7] = [23, 24, 25, 110, 111, 112, 141];
        for plank_id in PLANK_IDS {
            add_if_exact_types(
                crate::blocks::WOODEN_SHAFT_ID,
                2,
                &[(plank_id, 2), (45, 1)],
            );
            add_if_exact_types(
                crate::blocks::SMALL_WOODEN_GEAR_ID,
                1,
                &[(plank_id, 4), (46, 2)],
            );
            add_if_exact_types(
                crate::blocks::LARGE_WOODEN_GEAR_ID,
                1,
                &[(plank_id, 8), (45, 4), (46, 2)],
            );
            add_if_exact_types(
                crate::blocks::WATER_WHEEL_ID,
                1,
                &[
                    (plank_id, 8),
                    (crate::blocks::WOODEN_SHAFT_ID, 1),
                    (46, 2),
                ],
            );
            add_if_exact_types(
                crate::blocks::WINDMILL_HUB_ID,
                1,
                &[
                    (plank_id, 6),
                    (crate::blocks::IRON_SHAFT_ID, 1),
                    (crate::blocks::SMALL_WOODEN_GEAR_ID, 1),
                ],
            );
            add_if_exact_types(
                crate::blocks::WINDMILL_BLADE_ID,
                2,
                &[(plank_id, 3), (45, 2), (46, 1)],
            );
        }
        // Tür kombinasyonları mekanik parçaların birbirini çoğaltmasını önler.
        // Sistem fazla miktarı kabul ettiği için demir şaft malzemeleri mevcut
        // aletleri de seçenek olarak gösterebilir; ek çubuk, standart alet
        // malzemelerinin yanlışlıkla şaft seçeneği açmasını engeller.
        add_if_exact_types(
            crate::blocks::IRON_SHAFT_ID,
            2,
            &[(60, 2), (45, 2), (46, 1)],
        );
        add_if_exact_types(
            crate::blocks::IRON_GEAR_ID,
            1,
            &[(60, 4), (59, 1), (45, 1)],
        );
        add_if_exact_types(
            crate::blocks::MECHANICAL_CRUSHER_ID,
            1,
            &[(2, 8), (60, 4), (crate::blocks::IRON_GEAR_ID, 1)],
        );
        add_if_exact_types(
            crate::blocks::MECHANICAL_SAW_ID,
            1,
            &[(110, 6), (60, 3), (crate::blocks::IRON_GEAR_ID, 1)],
        );
        add_if_exact_types(99, 1, &[(crate::blocks::FLOUR_ID, 2)]);
        add_if_exact_types(
            crate::blocks::CONVEYOR_BELT_ID,
            4,
            &[(110, 6), (60, 2), (46, 1)],
        );
        add_if_exact_types(
            crate::blocks::MECHANICAL_PUMP_ID,
            1,
            &[(60, 6), (59, 2), (crate::blocks::IRON_GEAR_ID, 1)],
        );
        add_if_exact_types(crate::blocks::PIPE_ID, 4, &[(59, 3)]);
        add_if_exact_types(
            crate::blocks::MECHANICAL_GENERATOR_ID,
            1,
            &[
                (59, 6),
                (60, 4),
                (crate::blocks::IRON_GEAR_ID, 1),
                (crate::blocks::IRON_SHAFT_ID, 1),
            ],
        );
        add_if_exact_types(
            crate::blocks::COPPER_CABLE_ID,
            6,
            &[(59, 3), (46, 1)],
        );
        add_if_exact_types(
            crate::blocks::ELECTRIC_LAMP_ID,
            1,
            &[(crate::blocks::COPPER_CABLE_ID, 2), (8, 4), (60, 1)],
        );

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

    fn stack(id: u32, count: u32) -> Option<ItemStack> {
        Some(ItemStack { block_id: id, count, data: 0 })
    }

    /// Eski sürümde farklı eşyaya sağ tıklamak eldeki yığını siliyordu.
    #[test]
    fn right_click_on_different_item_swaps_instead_of_deleting() {
        let mut slot = stack(2, 5);
        let mut held = stack(3, 7);
        move_one(&mut slot, &mut held);
        assert_eq!(slot, stack(3, 7));
        assert_eq!(held, stack(2, 5));
    }

    #[test]
    fn right_click_takes_and_places_single_items() {
        let mut slot = stack(2, 5);
        let mut held = None;
        move_one(&mut slot, &mut held);
        assert_eq!((slot, held), (stack(2, 4), stack(2, 1)));
        move_one(&mut slot, &mut held);
        assert_eq!((slot, held), (stack(2, 5), None));
        let mut empty = None;
        let mut held = stack(2, 2);
        move_one(&mut empty, &mut held);
        assert_eq!((empty, held), (stack(2, 1), stack(2, 1)));
    }

    #[test]
    fn left_click_merges_up_to_stack_limit() {
        let mut slot = stack(2, 100);
        let mut held = stack(2, 50);
        swap_or_merge(&mut slot, &mut held);
        assert_eq!((slot, held), (stack(2, 128), stack(2, 22)));
        // Aşınan eşyalar birleşmez, yer değiştirir
        let mut a = Some(ItemStack { block_id: 72, count: 1, data: 10 });
        let mut b = Some(ItemStack { block_id: 72, count: 1, data: 20 });
        swap_or_merge(&mut a, &mut b);
        assert_eq!(a.unwrap().data, 20);
        assert_eq!(b.unwrap().data, 10);
    }

    #[test]
    fn shift_click_moves_between_hotbar_and_bag() {
        let mut inv = Inventory::new();
        inv.slots[0] = stack(2, 64);
        inv.main[3] = stack(2, 100);
        inv.click_slot(SlotRef::Hotbar(0), ClickKind::ShiftLeft, &mut ContainerRefs::default());
        assert!(inv.slots[0].is_none());
        assert_eq!(inv.main[3], stack(2, 128), "önce mevcut yığın dolar");
        assert_eq!(inv.main[0], stack(2, 36), "kalan ilk boş yuvaya");
        inv.click_slot(SlotRef::Main(0), ClickKind::ShiftLeft, &mut ContainerRefs::default());
        assert_eq!(inv.slots[0], stack(2, 36), "çantadan hotbar'a");
        assert!(inv.main[0].is_none());
    }

    #[test]
    fn shift_click_keeps_stack_when_target_is_full() {
        let mut inv = Inventory::new();
        for cell in inv.main.iter_mut() {
            *cell = stack(3, 128);
        }
        inv.slots[4] = stack(2, 10);
        inv.click_slot(SlotRef::Hotbar(4), ClickKind::ShiftLeft, &mut ContainerRefs::default());
        assert_eq!(inv.slots[4], stack(2, 10), "yer yoksa eşya yerinde kalmalı");
    }

    #[test]
    fn shift_click_uses_open_chest_and_back() {
        let mut inv = Inventory::new();
        let mut chest = vec![None; 24];
        chest[0] = stack(5, 120);
        inv.slots[1] = stack(5, 20);
        {
            let mut refs = ContainerRefs { chest: Some(&mut chest), ..Default::default() };
            inv.click_slot(SlotRef::Hotbar(1), ClickKind::ShiftLeft, &mut refs);
        }
        assert!(inv.slots[1].is_none());
        assert_eq!(chest[0], stack(5, 128));
        assert_eq!(chest[1], stack(5, 12));
        {
            let mut refs = ContainerRefs { chest: Some(&mut chest), ..Default::default() };
            inv.click_slot(SlotRef::Chest(0), ClickKind::ShiftLeft, &mut refs);
        }
        assert!(chest[0].is_none());
        assert_eq!(inv.main[0], stack(5, 128), "sandıktan çantaya");
    }

    #[test]
    fn armor_slots_accept_only_matching_pieces() {
        let mut inv = Inventory::new();
        inv.dragged_item = stack(86, 1); // demir göğüs zırhı
        inv.click_slot(SlotRef::Armor(0), ClickKind::Left, &mut ContainerRefs::default());
        assert!(inv.armor[0].is_none(), "göğüs zırhı kask yuvasına girmemeli");
        inv.click_slot(SlotRef::Armor(1), ClickKind::Left, &mut ContainerRefs::default());
        assert_eq!(inv.armor[1].map(|a| a.block_id), Some(86));
        assert!(inv.dragged_item.is_none());
        // Shift: hotbar'dan doğrudan giyilir, zırh yuvasından çantaya döner
        inv.slots[2] = stack(85, 1);
        inv.click_slot(SlotRef::Hotbar(2), ClickKind::ShiftLeft, &mut ContainerRefs::default());
        assert_eq!(inv.armor[0].map(|a| a.block_id), Some(85));
        inv.click_slot(SlotRef::Armor(0), ClickKind::ShiftLeft, &mut ContainerRefs::default());
        assert!(inv.armor[0].is_none());
        assert_eq!(inv.main[0].map(|a| a.block_id), Some(85));
    }

    #[test]
    fn furnace_slots_validate_fuel_and_quick_move_targets() {
        let mut inv = Inventory::new();
        let mut furnace = crate::app::furnace::FurnaceState::default();
        inv.dragged_item = stack(2, 3); // taş yakıt değil
        {
            let mut refs = ContainerRefs { furnace: Some(&mut furnace), ..Default::default() };
            inv.click_slot(SlotRef::FurnaceFuel, ClickKind::Left, &mut refs);
        }
        assert!(furnace.fuel.is_none());
        assert_eq!(inv.dragged_item, stack(2, 3));
        inv.dragged_item = None;
        inv.slots[0] = stack(55, 4); // kömür → yakıt
        inv.slots[1] = stack(56, 6); // ham bakır → girdi
        {
            let mut refs = ContainerRefs { furnace: Some(&mut furnace), ..Default::default() };
            inv.click_slot(SlotRef::Hotbar(0), ClickKind::ShiftLeft, &mut refs);
            inv.click_slot(SlotRef::Hotbar(1), ClickKind::ShiftLeft, &mut refs);
        }
        assert_eq!(furnace.fuel, stack(55, 4));
        assert_eq!(furnace.input, stack(56, 6));
        // Çıktı: elde aynı eşya varsa birleşir
        furnace.output = stack(59, 3);
        inv.dragged_item = stack(59, 2);
        {
            let mut refs = ContainerRefs { furnace: Some(&mut furnace), ..Default::default() };
            inv.click_slot(SlotRef::FurnaceOutput, ClickKind::Left, &mut refs);
        }
        assert!(furnace.output.is_none());
        assert_eq!(inv.dragged_item, stack(59, 5));
    }

    #[test]
    fn machine_input_accepts_only_recipe_items() {
        use crate::automation::machines::{MachineKind, MachineState};
        let mut inv = Inventory::new();
        let mut saw = MachineState::new(MachineKind::Saw);
        inv.dragged_item = stack(2, 1); // taş testerede işlenmez
        {
            let mut refs = ContainerRefs { machine: Some(&mut saw), ..Default::default() };
            inv.click_slot(SlotRef::MachineInput, ClickKind::Left, &mut refs);
        }
        assert!(saw.input.is_none());
        assert_eq!(inv.dragged_item, stack(2, 1));
        inv.dragged_item = stack(4, 8); // meşe kütüğü
        {
            let mut refs = ContainerRefs { machine: Some(&mut saw), ..Default::default() };
            inv.click_slot(SlotRef::MachineInput, ClickKind::Right, &mut refs);
        }
        assert_eq!(saw.input, stack(4, 1));
        assert_eq!(inv.dragged_item, stack(4, 7));
    }

    #[test]
    fn shift_click_on_result_crafts_everything_into_inventory() {
        let mut inv = Inventory::new();
        inv.crafting_mat[0] = stack(4, 5); // 5 meşe kütüğü → 10 kalas
        let idx = inv.get_craftable_options().iter().position(|o| o.0 == 110).expect("kalas tarifi");
        inv.click_slot(SlotRef::CraftResult(idx), ClickKind::ShiftLeft, &mut ContainerRefs::default());
        assert!(inv.crafting_mat.iter().all(|c| c.is_none()), "tüm kütükler işlenmeli");
        let planks: u32 = inv
            .slots
            .iter()
            .chain(inv.main.iter())
            .flatten()
            .filter(|i| i.block_id == 110)
            .map(|i| i.count)
            .sum();
        assert_eq!(planks, 10);
        assert!(inv.dragged_item.is_none());

        // Envanter doluysa malzeme harcanmaz
        let mut full = Inventory::new();
        for cell in full.slots.iter_mut().chain(full.main.iter_mut()) {
            *cell = stack(3, 128);
        }
        full.crafting_mat[0] = stack(4, 2);
        let idx = full.get_craftable_options().iter().position(|o| o.0 == 110).unwrap();
        full.click_slot(SlotRef::CraftResult(idx), ClickKind::ShiftLeft, &mut ContainerRefs::default());
        assert_eq!(full.crafting_mat[0], stack(4, 2), "yer yoksa malzeme harcanmamalı");
        assert!(full.dragged_item.is_none());
    }

    #[test]
    fn full_inventory_reports_overflow_instead_of_deleting() {
        let mut inv = Inventory::new();
        for cell in inv.slots.iter_mut().chain(inv.main.iter_mut()) {
            *cell = stack(3, 128);
        }
        assert_eq!(inv.add_item_data(5, 7, 0), 7, "yer yoksa hepsi geri döner");
        inv.main[4] = stack(5, 125);
        assert_eq!(inv.add_item_data(5, 7, 0), 4, "kısmen sığar, kalan döner");
        assert_eq!(inv.main[4], stack(5, 128));

        // Kapatırken mattaki ve imleçteki eşyalar sığmazsa geri döner (kaybolmaz)
        inv.crafting_mat[0] = stack(4, 2);
        inv.dragged_item = stack(8, 1);
        let left = inv.return_crafting_to_inventory();
        assert_eq!(left, vec![ItemStack { block_id: 4, count: 2, data: 0 }, ItemStack { block_id: 8, count: 1, data: 0 }]);
        assert!(inv.crafting_mat[0].is_none() && inv.dragged_item.is_none());
    }

    #[test]
    fn creative_catalog_clicks() {
        let mut inv = Inventory::new();
        inv.creative_pick(2, ClickKind::Left);
        assert_eq!(inv.dragged_item, stack(2, 128), "boş elle tam yığın");
        inv.creative_pick(5, ClickKind::Left);
        assert!(inv.dragged_item.is_none(), "elde eşyayla tık: eldeki kataloğa geri bırakılır");
        inv.creative_pick(5, ClickKind::Right);
        inv.creative_pick(5, ClickKind::Right);
        assert_eq!(inv.dragged_item, stack(5, 2), "sağ tık birer birer ekler");
        inv.trash_dragged();
        assert!(inv.dragged_item.is_none());
        inv.creative_pick(72, ClickKind::ShiftLeft);
        assert_eq!(inv.slots[0].map(|s| (s.block_id, s.count)), Some((72, 1)), "alet tek adet, hotbar'a");
    }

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

    fn recipe_options(items: &[(u32, u32)]) -> Vec<(u32, u32, std::collections::HashMap<u32, u32>)> {
        let mut inv = Inventory::new();
        for (slot, &(block_id, count)) in items.iter().enumerate() {
            inv.crafting_mat[slot] = Some(ItemStack { block_id, count, data: 0 });
        }
        inv.get_craftable_options()
    }

    #[test]
    fn mechanical_recipes_are_reachable_without_duplicate_output_options() {
        let cases = [
            (crate::blocks::WOODEN_SHAFT_ID, 2, vec![(110, 2), (45, 1)]),
            (crate::blocks::IRON_SHAFT_ID, 2, vec![(60, 2), (45, 2), (46, 1)]),
            (crate::blocks::SMALL_WOODEN_GEAR_ID, 1, vec![(110, 4), (46, 2)]),
            (crate::blocks::LARGE_WOODEN_GEAR_ID, 1, vec![(110, 8), (45, 4), (46, 2)]),
            (crate::blocks::IRON_GEAR_ID, 1, vec![(60, 4), (59, 1), (45, 1)]),
        ];

        for (result_id, expected_yield, items) in cases {
            let options = recipe_options(&items);
            let matching: Vec<_> = options.iter().filter(|option| option.0 == result_id).collect();
            assert_eq!(matching.len(), 1, "mekanik tarif tam bir kez görünmeli: {result_id}");
            assert_eq!(matching[0].1, expected_yield);
        }
    }

    #[test]
    fn powered_machine_recipes_are_exact_and_reachable() {
        let cases = [
            (
                crate::blocks::MECHANICAL_CRUSHER_ID,
                vec![(2, 8), (60, 4), (crate::blocks::IRON_GEAR_ID, 1)],
            ),
            (
                crate::blocks::MECHANICAL_SAW_ID,
                vec![(110, 6), (60, 3), (crate::blocks::IRON_GEAR_ID, 1)],
            ),
        ];
        for (result, ingredients) in cases {
            let options = recipe_options(&ingredients);
            assert_eq!(
                options.iter().filter(|option| option.0 == result).count(),
                1
            );
        }
    }

    #[test]
    fn transport_and_pump_recipes_are_exact_and_reachable() {
        let cases = [
            (
                crate::blocks::CONVEYOR_BELT_ID,
                4,
                vec![(110, 6), (60, 2), (46, 1)],
            ),
            (
                crate::blocks::MECHANICAL_PUMP_ID,
                1,
                vec![(60, 6), (59, 2), (crate::blocks::IRON_GEAR_ID, 1)],
            ),
            (crate::blocks::PIPE_ID, 4, vec![(59, 3)]),
        ];
        for (result, expected_yield, ingredients) in cases {
            let options = recipe_options(&ingredients);
            let matching: Vec<_> = options
                .iter()
                .filter(|option| option.0 == result)
                .collect();
            assert_eq!(matching.len(), 1);
            assert_eq!(matching[0].1, expected_yield);
        }
    }

    #[test]
    fn electrical_progression_recipes_are_exact_and_copper_driven() {
        let cases = [
            (
                crate::blocks::MECHANICAL_GENERATOR_ID,
                1,
                vec![
                    (59, 6),
                    (60, 4),
                    (crate::blocks::IRON_GEAR_ID, 1),
                    (crate::blocks::IRON_SHAFT_ID, 1),
                ],
            ),
            (
                crate::blocks::COPPER_CABLE_ID,
                6,
                vec![(59, 3), (46, 1)],
            ),
            (
                crate::blocks::ELECTRIC_LAMP_ID,
                1,
                vec![(crate::blocks::COPPER_CABLE_ID, 2), (8, 4), (60, 1)],
            ),
        ];
        for (result, expected_yield, ingredients) in cases {
            let options = recipe_options(&ingredients);
            let matching: Vec<_> = options
                .iter()
                .filter(|option| option.0 == result)
                .collect();
            assert_eq!(matching.len(), 1);
            assert_eq!(matching[0].1, expected_yield);
        }
    }

    #[test]
    fn wooden_mechanical_recipes_accept_each_plank_family_but_reject_extra_types() {
        for plank_id in [23, 24, 25, 110, 111, 112, 141] {
            let options = recipe_options(&[(plank_id, 4), (46, 2)]);
            assert!(
                options.iter().any(|option| option.0 == crate::blocks::SMALL_WOODEN_GEAR_ID),
                "kalas türü {plank_id} küçük dişli yapabilmeli"
            );
        }

        let with_extra_type = recipe_options(&[(110, 4), (46, 2), (45, 1)]);
        assert!(
            with_extra_type
                .iter()
                .all(|option| option.0 != crate::blocks::SMALL_WOODEN_GEAR_ID),
            "tarifte olmayan ek tür exact-type eşleşmesini bozmalı"
        );
    }

    #[test]
    fn renewable_source_recipes_accept_every_plank_family_once() {
        for plank_id in [23, 24, 25, 110, 111, 112, 141] {
            let cases = [
                (
                    crate::blocks::WATER_WHEEL_ID,
                    1,
                    vec![
                        (plank_id, 8),
                        (crate::blocks::WOODEN_SHAFT_ID, 1),
                        (46, 2),
                    ],
                ),
                (
                    crate::blocks::WINDMILL_HUB_ID,
                    1,
                    vec![
                        (plank_id, 6),
                        (crate::blocks::IRON_SHAFT_ID, 1),
                        (crate::blocks::SMALL_WOODEN_GEAR_ID, 1),
                    ],
                ),
                (
                    crate::blocks::WINDMILL_BLADE_ID,
                    2,
                    vec![(plank_id, 3), (45, 2), (46, 1)],
                ),
            ];

            for (result_id, expected_yield, ingredients) in cases {
                let options = recipe_options(&ingredients);
                let matching: Vec<_> =
                    options.iter().filter(|option| option.0 == result_id).collect();
                assert_eq!(
                    matching.len(),
                    1,
                    "kaynak tarifi kalas {plank_id} için tek olmalı: {result_id}"
                );
                assert_eq!(matching[0].1, expected_yield);
                assert_eq!(
                    options
                        .iter()
                        .filter(|option| matches!(
                            option.0,
                            crate::blocks::WATER_WHEEL_ID
                                | crate::blocks::WINDMILL_HUB_ID
                                | crate::blocks::WINDMILL_BLADE_ID
                        ))
                        .count(),
                    1,
                    "kaynak tarifleri birbirleriyle çakışmamalı: {result_id}"
                );
            }
        }
    }

    #[test]
    fn renewable_source_recipes_reject_unlisted_item_types() {
        let with_extra_type = recipe_options(&[
            (110, 3),
            (45, 2),
            (46, 1),
            (2, 1),
        ]);
        assert!(
            with_extra_type
                .iter()
                .all(|option| option.0 != crate::blocks::WINDMILL_BLADE_ID),
            "tarifte olmayan taş, kanat tarifini geçersiz kılmalı"
        );
    }
}
