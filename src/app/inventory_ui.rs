// ============================================================================
//  ENVANTER ARAYÜZÜ — hayatta kalma ve yaratıcı mod
// ----------------------------------------------------------------------------
//  * Yerleşim tek bir fonksiyonda hesaplanır (compute_layout); hem çizim hem
//    tıklama aynı yuva dikdörtgenlerini kullanır (eskiden üç ayrı yerde elle
//    yazılmış koordinatlar vardı).
//  * Hayatta kalma: zırh, oyuncu durumu, üretim matı + sonuçlar, çanta (3x10),
//    hotbar. Sandık / fırın / makine açıkken üst bölüm kabın paneli olur.
//  * Yaratıcı: sekmeli eşya kataloğu (Tümü, Yapı, Doğa, Araç, Yemek, Mekanik,
//    Malzeme), arama kutusu, kaydırma, çöp kutusu ve Çanta sekmesi.
//  * İpuçları: ad, dayanıklılık, tokluk, saldırı, koruma, yakıt ve fırın bilgisi.
//  * Eldeki eşya imleçte çizilir; Shift + tık hızlı taşır; 1-0 tuşları hotbar.
// ============================================================================

use ash::vk;

use super::hud::{bold_width, push_rect, push_text_bold};
use super::ui_draw::{item_icon, rounded_outline, rounded_rect, soft_shadow, Rect};
use super::VoxelEngineApp;
use crate::game_state::GameMode;
use crate::inventory::{ClickKind, ContainerRefs, ItemStack, SlotRef};
use crate::vulkan::types::TextVertex;

// ============================================================================
//  YARATICI KATALOG
// ============================================================================

/// Katalog sekmeleri: 0 = Tümü, 1..=6 kategoriler, 7 = Çanta.
pub(crate) const TAB_ALL: usize = 0;
pub(crate) const TAB_BAG: usize = 7;
pub(crate) const TAB_COUNT: usize = 8;
const TAB_LABELS: [&str; TAB_COUNT] = ["TÜMÜ", "YAPI", "DOĞA", "ARAÇ", "YEMEK", "MEKANİK", "MALZEME", "ÇANTA"];

/// Kategori adı + o kategorideki eşyalar (gösterim sırası).
const CATEGORIES: [(&str, &[u32]); 6] = [
    (
        "Yapı Blokları",
        &[
            2, 21, 22, 20, 13, 172, 173, 174, 137, 110, 111, 112, 141, 115, 116, 117, 118, 119, 120, 4, 33, 34, 139, 8, 94, 35, 9,
            66, 68, 70, 39, 37, 36, 38, 89, 19, 53,
        ],
    ),
    (
        "Doğa",
        &[
            1, 169, 170, 3, 90, 5, 171, 10, 11, 12, 14, 15, 16, 17, 18, 7, 40, 41, 140, 142, 143, 144, 26, 27, 28, 29,
            30, 31, 32, 175, 176, 177, 178, 179, 180, 181, 54, 138,
        ],
    ),
    (
        "Aletler ve Zırh",
        &[
            47, 113, 114, 121, 125, 72, 73, 74, 122, 126, 75, 76, 77, 123, 127, 78, 79, 80, 124, 128, 81, 82, 83, 84,
            85, 86, 87, 88, 62, 63, 64, 108, 109, 65, 145, 146,
        ],
    ),
    (
        "Yiyecek ve Tarım",
        &[42, 95, 96, 97, 98, 99, 129, 130, 131, 132, 133, 134, 135, 136, 161, 160],
    ),
    (
        "Mekanik ve Elektrik",
        &[147, 148, 149, 150, 151, 152, 153, 154, 155, 156, 163, 164, 165, 166, 167, 168],
    ),
    (
        "Malzemeler",
        &[43, 49, 44, 45, 46, 55, 162, 56, 157, 59, 57, 158, 60, 58, 61, 107, 159],
    ),
];

/// Bir eşyanın katalog kategorisi.
pub(crate) fn category_of(id: u32) -> Option<&'static str> {
    CATEGORIES.iter().find(|(_, items)| items.contains(&id)).map(|(name, _)| *name)
}

/// Türkçe harf duyarlı küçük harfe çevirip aksanları sadeleştirir:
/// "KILIÇ", "kılıç" ve "kilic" aynı şekilde eşleşir.
pub(crate) fn search_key(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    // 'İ' küçültülünce "i" + birleşen nokta (U+0307) olur; nokta atılır
    for ch in s.chars().flat_map(char::to_lowercase) {
        let folded = match ch {
            'ı' => 'i',
            'ş' => 's',
            'ğ' => 'g',
            'ü' => 'u',
            'ö' => 'o',
            'ç' => 'c',
            '\u{307}' => continue,
            other => other,
        };
        out.push(folded);
    }
    out
}

/// Sekmeye ve arama metnine göre katalog listesi.
pub(crate) fn catalog_items(tab: usize, search: &str) -> Vec<u32> {
    let mut items: Vec<u32> = match tab {
        1..=6 => CATEGORIES[tab - 1].1.to_vec(),
        _ => CATEGORIES.iter().flat_map(|(_, items)| items.iter().copied()).collect(),
    };
    let query = search_key(search.trim());
    if !query.is_empty() {
        items.retain(|&id| search_key(display_name(id)).contains(&query));
    }
    items
}

/// Eşyanın gösterim adı.
pub(crate) fn display_name(id: u32) -> &'static str {
    crate::blocks::def(id).name
}

// ============================================================================
//  YERLEŞİM
// ============================================================================

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Container {
    None,
    Chest,
    Furnace,
    Machine,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum UiButton {
    Tab(usize),
    Search,
    ScrollTrack,
}

pub(crate) struct CatalogView {
    pub grid: Rect,
    pub first: usize,
    pub total_rows: usize,
    pub visible_rows: usize,
    pub track: Rect,
}

pub(crate) struct FurnaceView {
    pub flame: Rect,
    pub arrow: Rect,
    pub gauge: Rect,
}

pub(crate) struct MachineView {
    pub arrow: Rect,
    pub rpm_bar: Rect,
    pub status_y: f32,
}

pub(crate) struct InvLayout {
    pub u: f32,
    pub window: Rect,
    pub slots: Vec<(SlotRef, Rect)>,
    pub buttons: Vec<(UiButton, Rect)>,
    pub labels: Vec<(&'static str, f32, f32)>,
    pub catalog: Option<CatalogView>,
    pub furnace: Option<FurnaceView>,
    pub machine: Option<MachineView>,
    pub stats: Option<Rect>,
}

impl InvLayout {
    pub fn slot_at(&self, x: f32, y: f32) -> Option<(SlotRef, Rect)> {
        self.slots.iter().copied().find(|(_, r)| r.contains(x, y))
    }

    pub fn button_at(&self, x: f32, y: f32) -> Option<(UiButton, Rect)> {
        self.buttons.iter().copied().find(|(_, r)| r.contains(x, y))
    }

    #[cfg(test)]
    pub fn button_rect(&self, button: UiButton) -> Option<Rect> {
        self.buttons.iter().find(|(b, _)| *b == button).map(|(_, r)| *r)
    }

    #[cfg(test)]
    pub fn slot_rect(&self, slot: SlotRef) -> Option<Rect> {
        self.slots.iter().find(|(s, _)| *s == slot).map(|(_, r)| *r)
    }
}

pub(crate) struct LayoutInput {
    pub extent: vk::Extent2D,
    pub creative: bool,
    pub container: Container,
    pub tab: usize,
    pub catalog_len: usize,
    pub scroll: usize,
}

/// Envanter penceresi ölçeği (yarım adımlarla; 720p = 2, 1080p = 3).
pub(crate) fn inventory_scale(extent: vk::Extent2D) -> f32 {
    let raw = (extent.width as f32 / 640.0).min(extent.height as f32 / 360.0);
    ((raw * 2.0).floor() / 2.0).max(1.0)
}

/// Katalogda görünen satır/sütun.
pub(crate) const CATALOG_COLS: usize = 10;
pub(crate) const CATALOG_ROWS: usize = 5;

pub(crate) fn compute_layout(inp: &LayoutInput) -> InvLayout {
    let u = inventory_scale(inp.extent);
    let s = 20.0 * u; // yuva
    let g = 2.0 * u; // yuva aralığı
    let p = s + g; // adım
    let pad = 8.0 * u;
    let title_h = 16.0 * u;
    let label_h = 10.0 * u;
    let gap = 6.0 * u;
    let inner_w = 10.0 * p - g;
    let win_w = inner_w + 2.0 * pad;

    let tabs = inp.creative && inp.container == Container::None;
    let catalog_mode = tabs && inp.tab != TAB_BAG;

    // --- toplam yükseklik
    let mut h = pad + title_h + 4.0 * u;
    if tabs {
        h += 12.0 * u + 4.0 * u;
    }
    if inp.container != Container::None {
        h += 3.0 * p - g + gap + label_h + 3.0 * p - g + gap;
    } else if catalog_mode {
        h += s + 4.0 * u + CATALOG_ROWS as f32 * p - g + gap;
    } else {
        h += 4.0 * p - g + gap + label_h + 3.0 * p - g + gap;
    }
    h += s + pad;

    let sw = inp.extent.width as f32;
    let sh = inp.extent.height as f32;
    let window = Rect::new(((sw - win_w) / 2.0).round(), ((sh - h) / 2.0).max(0.0).round(), win_w, h);
    let ox = window.x + pad;
    let mut y = window.y + pad + title_h + 4.0 * u;

    let mut slots = Vec::new();
    let mut buttons = Vec::new();
    let mut labels = Vec::new();
    let mut catalog = None;
    let mut furnace = None;
    let mut machine = None;
    let mut stats = None;
    let cell = |col: f32, row: f32, oy: f32| Rect::new(ox + col * p, oy + row * p, s, s);

    if tabs {
        let tab_w = (inner_w - 7.0 * g) / TAB_COUNT as f32;
        for i in 0..TAB_COUNT {
            buttons.push((UiButton::Tab(i), Rect::new(ox + i as f32 * (tab_w + g), y, tab_w, 12.0 * u)));
        }
        y += 12.0 * u + 4.0 * u;
    }

    let bag_section = |y: &mut f32, slots: &mut Vec<(SlotRef, Rect)>, labels: &mut Vec<(&'static str, f32, f32)>| {
        labels.push(("ÇANTA", ox, *y));
        *y += label_h;
        for r in 0..3 {
            for c in 0..10 {
                slots.push((SlotRef::Main(r * 10 + c), cell(c as f32, r as f32, *y)));
            }
        }
        *y += 3.0 * p - g + gap;
    };

    match inp.container {
        Container::Chest => {
            for r in 0..3 {
                for c in 0..8 {
                    slots.push((SlotRef::Chest(r * 8 + c), cell(c as f32 + 1.0, r as f32, y)));
                }
            }
            y += 3.0 * p - g + gap;
            bag_section(&mut y, &mut slots, &mut labels);
        }
        Container::Furnace => {
            slots.push((SlotRef::FurnaceInput, cell(3.0, 0.0, y)));
            slots.push((SlotRef::FurnaceFuel, cell(3.0, 2.0, y)));
            slots.push((SlotRef::FurnaceOutput, cell(6.5, 1.0, y)));
            // Etiketler yuvanın soluna, dikeyde ortalı (çizimde 6.5u boyut, -1u kayma)
            let beside = |text: &'static str, row: f32| {
                let size = 6.5 * u;
                (text, ox + 3.0 * p - 5.0 * u - bold_width(text, size), y + row * p + s / 2.0 - 0.53 * size + 1.0 * u)
            };
            labels.push(beside("GİRDİ", 0.0));
            labels.push(beside("YAKIT", 2.0));
            labels.push(("ÇIKTI", ox + 6.5 * p, y + 0.35 * p));
            furnace = Some(FurnaceView {
                flame: cell(3.0, 1.0, y).inset(4.0 * u),
                arrow: Rect::new(ox + 4.0 * p + 2.0 * u, y + 1.0 * p + s / 2.0 - 3.0 * u, 2.5 * p - 6.0 * u, 6.0 * u),
                gauge: Rect::new(ox + 8.6 * p, y, 6.0 * u, 3.0 * p - g),
            });
            y += 3.0 * p - g + gap;
            bag_section(&mut y, &mut slots, &mut labels);
        }
        Container::Machine => {
            slots.push((SlotRef::MachineInput, cell(2.5, 1.0, y)));
            slots.push((SlotRef::MachineOutput, cell(6.5, 1.0, y)));
            machine = Some(MachineView {
                arrow: Rect::new(ox + 3.5 * p + 2.0 * u, y + 1.0 * p + s / 2.0 - 3.0 * u, 3.0 * p - 6.0 * u, 6.0 * u),
                rpm_bar: Rect::new(ox + 2.5 * p, y + 2.0 * p + 6.0 * u, 5.0 * p - g, 5.0 * u),
                status_y: y + 4.0 * u,
            });
            y += 3.0 * p - g + gap;
            bag_section(&mut y, &mut slots, &mut labels);
        }
        Container::None if catalog_mode => {
            let sb = Rect::new(ox, y + 3.0 * u, 9.0 * p - g - 4.0 * u, s - 6.0 * u);
            buttons.push((UiButton::Search, sb));
            slots.push((SlotRef::Trash, cell(9.0, 0.0, y)));
            y += s + 4.0 * u;
            let total_rows = inp.catalog_len.div_ceil(CATALOG_COLS);
            let max_scroll = total_rows.saturating_sub(CATALOG_ROWS);
            let scroll = inp.scroll.min(max_scroll);
            let first = scroll * CATALOG_COLS;
            for r in 0..CATALOG_ROWS {
                for c in 0..CATALOG_COLS {
                    let idx = first + r * CATALOG_COLS + c;
                    if idx < inp.catalog_len {
                        slots.push((SlotRef::Catalog(idx), cell(c as f32, r as f32, y)));
                    }
                }
            }
            let grid = Rect::new(ox, y, inner_w, CATALOG_ROWS as f32 * p - g);
            let track = Rect::new(window.right() - pad + 2.5 * u, y, 3.0 * u, grid.h);
            buttons.push((UiButton::ScrollTrack, Rect::new(track.x - 2.0 * u, track.y, track.w + 4.0 * u, track.h)));
            catalog = Some(CatalogView { grid, first, total_rows, visible_rows: CATALOG_ROWS, track });
        }
        Container::None => {
            // Üst bölüm: zırh sütunu + oyuncu durumu + (hayatta kalmada) üretim
            for r in 0..4 {
                slots.push((SlotRef::Armor(r), cell(0.0, r as f32, y)));
            }
            stats = Some(Rect::new(ox + p + 2.0 * u, y, 4.0 * p - 6.0 * u, 4.0 * p - g));
            if inp.creative {
                slots.push((SlotRef::Trash, cell(9.0, 3.0, y)));
                labels.push(("ÇÖP", ox + 9.0 * p, y + 3.0 * p - label_h));
            } else {
                let top = y + 11.0 * u;
                labels.push(("ÜRETİM", ox + 5.0 * p, top));
                let mat_y = top + label_h;
                for i in 0..5 {
                    slots.push((SlotRef::Craft(i), Rect::new(ox + (5 + i) as f32 * p, mat_y, s, s)));
                }
                let res_label = mat_y + s + 4.0 * u;
                labels.push(("SONUÇLAR", ox + 5.0 * p, res_label));
                for i in 0..5 {
                    slots.push((SlotRef::CraftResult(i), Rect::new(ox + (5 + i) as f32 * p, res_label + label_h, s, s)));
                }
            }
            y += 4.0 * p - g + gap;
            bag_section(&mut y, &mut slots, &mut labels);
        }
    }

    // Hotbar satırı (pencerenin en altında)
    let hb_y = window.bottom() - pad - s;
    for i in 0..10 {
        slots.push((SlotRef::Hotbar(i), cell(i as f32, 0.0, hb_y)));
    }

    InvLayout { u, window, slots, buttons, labels, catalog, furnace, machine, stats }
}

// ============================================================================
//  RENKLER
// ============================================================================

// Not: swapchain sRGB; renkler doğrusal uzayda verilir (0.2 ≈ ekranda %48 parlaklık).
const TEXT: [f32; 4] = [0.92, 0.94, 0.98, 1.0];
const TEXT_DIM: [f32; 4] = [0.36, 0.40, 0.48, 1.0];
const SURVIVAL_ACCENT: [f32; 4] = [0.20, 0.72, 0.30, 1.0];
const CREATIVE_ACCENT: [f32; 4] = [0.18, 0.45, 1.0, 1.0];
const WARN: [f32; 4] = [1.0, 0.45, 0.12, 1.0];
const PANEL_TOP: [f32; 4] = [0.030, 0.034, 0.048, 0.96];
const PANEL_BOTTOM: [f32; 4] = [0.016, 0.018, 0.026, 0.97];

fn with_alpha(c: [f32; 4], a: f32) -> [f32; 4] {
    [c[0], c[1], c[2], a]
}

fn durability_color(f: f32) -> [f32; 4] {
    let f = f.clamp(0.0, 1.0);
    if f > 0.5 {
        let t = (f - 0.5) * 2.0;
        [1.0 - 0.6 * t, 0.85 + 0.1 * t, 0.25, 1.0]
    } else {
        let t = f * 2.0;
        [0.95, 0.25 + 0.6 * t, 0.2, 1.0]
    }
}

/// Yazının dikey ortalanması için üst kenar (fontta glif hücrenin ~%25'inde başlar).
fn text_top(center_y: f32, size: f32) -> f32 {
    center_y - size * 0.53
}

// ============================================================================
//  ÇİZİM
// ============================================================================

impl VoxelEngineApp {
    pub(crate) fn open_container(&self) -> Container {
        if self.open_chest_pos.is_some_and(|p| self.chest_inventories.contains_key(&p)) {
            Container::Chest
        } else if self.open_furnace_pos.is_some_and(|p| self.furnaces.contains_key(&p)) {
            Container::Furnace
        } else if self.open_machine_pos.is_some() {
            Container::Machine
        } else {
            Container::None
        }
    }

    fn creative_catalog(&self) -> Vec<u32> {
        catalog_items(self.creative_tab, &self.creative_search)
    }

    pub(crate) fn current_inventory_layout(&self, extent: vk::Extent2D) -> (InvLayout, Vec<u32>) {
        let creative = self.game_mode == GameMode::Creative;
        let catalog = if creative { self.creative_catalog() } else { Vec::new() };
        let layout = compute_layout(&LayoutInput {
            extent,
            creative,
            container: self.open_container(),
            tab: self.creative_tab,
            catalog_len: catalog.len(),
            scroll: self.creative_scroll,
        });
        (layout, catalog)
    }

    /// Yuvada gösterilecek eşya.
    fn slot_item(&self, slot: SlotRef, catalog: &[u32], crafts: &[(u32, u32, std::collections::HashMap<u32, u32>)]) -> Option<ItemStack> {
        match slot {
            SlotRef::Hotbar(_) | SlotRef::Main(_) | SlotRef::Craft(_) | SlotRef::Armor(_) => self.inventory.player_slot(slot),
            SlotRef::CraftResult(i) => crafts.get(i).map(|o| ItemStack { block_id: o.0, count: o.1, data: 0 }),
            SlotRef::Chest(i) => self
                .open_chest_pos
                .and_then(|p| self.chest_inventories.get(&p))
                .and_then(|c| c.get(i).copied().flatten()),
            SlotRef::FurnaceInput | SlotRef::FurnaceFuel | SlotRef::FurnaceOutput => {
                let f = self.open_furnace_pos.and_then(|p| self.furnaces.get(&p))?;
                match slot {
                    SlotRef::FurnaceInput => f.input,
                    SlotRef::FurnaceFuel => f.fuel,
                    _ => f.output,
                }
            }
            SlotRef::MachineInput | SlotRef::MachineOutput => {
                let m = self.open_machine_pos.and_then(|p| self.mechanical_machines.get(&p))?;
                if slot == SlotRef::MachineInput { m.input } else { m.output }
            }
            SlotRef::Catalog(i) => catalog.get(i).map(|&id| ItemStack { block_id: id, count: 1, data: 0 }),
            SlotRef::Trash => None,
        }
    }

    /// Oyun içi HUD hotbar'ı (envanter kapalıyken) ya da envanter penceresi.
    pub(crate) fn push_inventory_ui(&mut self, verts: &mut Vec<TextVertex>, extent: vk::Extent2D) {
        if self.inventory.is_open {
            self.push_inventory_window(verts, extent);
        } else {
            self.push_hud_hotbar(verts, extent);
        }
    }

    /// Bir yuvanın arka planı + içeriği (ikon, sayı, dayanıklılık).
    #[allow(clippy::too_many_arguments)]
    fn draw_slot(
        &self,
        verts: &mut Vec<TextVertex>,
        r: Rect,
        u: f32,
        item: Option<ItemStack>,
        hovered: bool,
        accent: [f32; 4],
        dim: bool,
        show_count: bool,
    ) {
        let radius = 3.0 * u;
        let top = if hovered { [0.13, 0.16, 0.22, 0.92] } else { [0.0, 0.0, 0.0, 0.38] };
        let bottom = if hovered { [0.09, 0.11, 0.16, 0.92] } else { [0.0, 0.0, 0.0, 0.50] };
        rounded_rect(verts, r, radius, top, bottom);
        rounded_outline(
            verts,
            r,
            radius,
            if hovered { 1.5 * u } else { 1.0 },
            if hovered { accent } else { [1.0, 1.0, 1.0, 0.07] },
        );
        if let Some(it) = item {
            let icon = r.inset(r.w * 0.1);
            item_icon(verts, it.block_id, icon, if dim { 0.45 } else { 1.0 });
            let frac = crate::blocks::durability_fraction(it.block_id, it.data);
            if frac >= 0.0 && frac < 0.995 {
                let bar = Rect::new(r.x + 3.0 * u, r.bottom() - 4.0 * u, r.w - 6.0 * u, 1.6 * u);
                push_rect(verts, bar.x, bar.y, bar.w, bar.h, [0.0, 0.0, 0.0, 0.8]);
                push_rect(verts, bar.x, bar.y, bar.w * frac, bar.h, durability_color(frac));
            }
            if show_count && it.count > 1 {
                let txt = it.count.to_string();
                let size = 7.5 * u;
                let w = bold_width(&txt, size);
                push_text_bold(verts, &txt, r.right() - w - 1.5 * u, r.bottom() - size * 0.86, size, TEXT);
            }
        }
    }

    fn push_hud_hotbar(&self, verts: &mut Vec<TextVertex>, extent: vk::Extent2D) {
        if self.game_state != crate::game_state::GameState::Playing {
            return;
        }
        // Kalp/açlık göstergeleriyle hizalı kalsın diye eski hotbar ölçüsü (ui.frag ile aynı)
        let w = extent.width as f32;
        let h = extent.height as f32;
        let ui_scale = (w / 600.0).floor().max(2.0);
        let slot = 28.0 * ui_scale;
        let start_x = (w - slot * 10.0) / 2.0;
        let start_y = h - slot - 10.0 * ui_scale;
        let u = slot / 22.0; // envanter penceresiyle aynı oranlar (yuva ≈ 20 birim)
        let accent = if self.game_mode == GameMode::Creative { CREATIVE_ACCENT } else { SURVIVAL_ACCENT };
        let bar = Rect::new(start_x - 1.5 * u, start_y - 1.5 * u, slot * 10.0 + 3.0 * u, slot + 3.0 * u);
        soft_shadow(verts, bar, 5.0 * u, [0.0, 0.0, 0.0, 0.35]);
        rounded_rect(verts, bar, 5.0 * u, [0.020, 0.023, 0.032, 0.72], [0.010, 0.012, 0.018, 0.80]);
        for i in 0..10 {
            let r = Rect::new(start_x + i as f32 * slot, start_y, slot, slot).inset(1.5 * u);
            let selected = i == self.inventory.selected_slot;
            let item = self.inventory.slots[i];
            self.draw_slot(verts, r, u, item, false, accent, false, true);
            if selected {
                rounded_outline(verts, r.inset(-1.0 * u), 4.0 * u, 1.5 * u, accent);
            }
            // Kısayol numarası (1..9, 0)
            let key = if i == 9 { "0".to_string() } else { (i + 1).to_string() };
            let ks = 5.0 * u;
            push_text_bold(verts, &key, r.x + 1.5 * u, r.y - ks * 0.12, ks, with_alpha(TEXT_DIM, if selected { 1.0 } else { 0.75 }));
        }
    }

    fn push_inventory_window(&mut self, verts: &mut Vec<TextVertex>, extent: vk::Extent2D) {
        let (layout, catalog) = self.current_inventory_layout(extent);
        let u = layout.u;
        let creative = self.game_mode == GameMode::Creative;
        let accent = if creative { CREATIVE_ACCENT } else { SURVIVAL_ACCENT };
        let crafts = if creative { Vec::new() } else { self.inventory.get_craftable_options() };
        let (mx, my) = (self.mouse_pos.0 as f32, self.mouse_pos.1 as f32);
        let hovered = layout.slot_at(mx, my);
        let win = layout.window;

        // --- pencere
        soft_shadow(verts, win, 14.0 * u, [0.0, 0.0, 0.0, 0.55]);
        rounded_rect(verts, win, 7.0 * u, PANEL_TOP, PANEL_BOTTOM);
        rounded_outline(verts, win, 7.0 * u, 1.0, [1.0, 1.0, 1.0, 0.10]);

        // --- başlık + mod rozeti
        let container = self.open_container();
        let title: String = match container {
            Container::Chest => "SANDIK".into(),
            Container::Furnace => "KİL FIRIN".into(),
            Container::Machine => self
                .open_machine_pos
                .and_then(|p| self.mechanical_machines.get(&p))
                .map(|m| match m.kind {
                    crate::automation::machines::MachineKind::Crusher => "MEKANİK KIRICI",
                    crate::automation::machines::MachineKind::Saw => "MEKANİK TESTERE",
                })
                .unwrap_or("MAKİNE")
                .into(),
            Container::None => {
                if creative { "YARATICI ENVANTER".into() } else { "ENVANTER".into() }
            }
        };
        let pad = 8.0 * u;
        let title_size = 11.0 * u;
        let title_cy = win.y + pad + 8.0 * u;
        push_text_bold(verts, &title, win.x + pad, text_top(title_cy, title_size), title_size, TEXT);
        let badge = if creative { "YARATICI" } else { "HAYATTA KALMA" };
        let bs = 6.5 * u;
        let bw = bold_width(badge, bs) + 8.0 * u;
        let badge_r = Rect::new(win.right() - pad - bw, title_cy - 6.0 * u, bw, 12.0 * u);
        rounded_rect(verts, badge_r, 6.0 * u, with_alpha(accent, 0.22), with_alpha(accent, 0.16));
        rounded_outline(verts, badge_r, 6.0 * u, 1.0, with_alpha(accent, 0.7));
        push_text_bold(verts, badge, badge_r.x + 4.0 * u, text_top(title_cy, bs), bs, accent);

        // --- sekmeler / arama / kaydırma
        for (btn, r) in &layout.buttons {
            match btn {
                UiButton::Tab(i) => {
                    let active = *i == self.creative_tab;
                    let hover = r.contains(mx, my);
                    let (t, b) = if active {
                        (with_alpha(accent, 0.38), with_alpha(accent, 0.24))
                    } else if hover {
                        ([1.0, 1.0, 1.0, 0.12], [1.0, 1.0, 1.0, 0.08])
                    } else {
                        ([1.0, 1.0, 1.0, 0.05], [1.0, 1.0, 1.0, 0.03])
                    };
                    rounded_rect(verts, *r, 4.0 * u, t, b);
                    if active {
                        rounded_outline(verts, *r, 4.0 * u, 1.0, with_alpha(accent, 0.8));
                    }
                    let label = TAB_LABELS[*i];
                    let mut size = 6.5 * u;
                    let maxw = r.w - 3.0 * u;
                    if bold_width(label, size) > maxw {
                        size *= maxw / bold_width(label, size);
                    }
                    let (cx, cy) = r.center();
                    push_text_bold(verts, label, cx - bold_width(label, size) / 2.0, text_top(cy, size), size, if active { TEXT } else { TEXT_DIM });
                }
                UiButton::Search => {
                    let focus = self.creative_search_focus;
                    rounded_rect(verts, *r, 4.0 * u, [0.0, 0.0, 0.0, 0.45], [0.0, 0.0, 0.0, 0.35]);
                    rounded_outline(verts, *r, 4.0 * u, if focus { 1.5 * u } else { 1.0 }, if focus { accent } else { [1.0, 1.0, 1.0, 0.12] });
                    let size = 7.0 * u;
                    let (_, cy) = r.center();
                    let (text, col) = if self.creative_search.is_empty() && !focus {
                        ("Ara... (tıkla ve yaz)".to_string(), TEXT_DIM)
                    } else {
                        let caret = if focus && (self.start_time.map_or(0, |t| t.elapsed().as_millis()) / 500) % 2 == 0 { "_" } else { " " };
                        (format!("{}{}", self.creative_search, caret), TEXT)
                    };
                    push_text_bold(verts, &text, r.x + 4.0 * u, text_top(cy, size), size, col);
                    let count = format!("{} eşya", catalog.len());
                    let cs = 6.0 * u;
                    push_text_bold(verts, &count, r.right() - bold_width(&count, cs) - 4.0 * u, text_top(cy, cs), cs, TEXT_DIM);
                }
                UiButton::ScrollTrack => {}
            }
        }
        if let Some(cv) = &layout.catalog {
            let t = cv.track;
            rounded_rect(verts, t, t.w / 2.0, [1.0, 1.0, 1.0, 0.06], [1.0, 1.0, 1.0, 0.06]);
            if cv.total_rows > cv.visible_rows {
                let frac_h = cv.visible_rows as f32 / cv.total_rows as f32;
                let max_scroll = (cv.total_rows - cv.visible_rows) as f32;
                let pos = (cv.first / CATALOG_COLS) as f32 / max_scroll;
                let th = (t.h * frac_h).max(8.0 * u);
                let ty = t.y + (t.h - th) * pos;
                rounded_rect(verts, Rect::new(t.x, ty, t.w, th), t.w / 2.0, with_alpha(accent, 0.85), with_alpha(accent, 0.65));
            }
            if catalog.is_empty() {
                let msg = "Aramayla eşleşen eşya yok";
                let size = 8.0 * u;
                let (cx, cy) = cv.grid.center();
                push_text_bold(verts, msg, cx - bold_width(msg, size) / 2.0, text_top(cy, size), size, TEXT_DIM);
            }
        }

        // --- bölüm etiketleri
        for (label, x, y) in &layout.labels {
            push_text_bold(verts, label, *x, *y - 1.0 * u, 6.5 * u, TEXT_DIM);
        }

        // --- oyuncu durumu paneli
        if let Some(sr) = layout.stats {
            rounded_rect(verts, sr, 4.0 * u, [1.0, 1.0, 1.0, 0.04], [1.0, 1.0, 1.0, 0.02]);
            let armor: f32 = self
                .inventory
                .armor
                .iter()
                .flatten()
                .map(|a| crate::blocks::armor_reduction(a.block_id))
                .fold(0.0, |acc, v| acc + v); // boş toplam -0.0 olmasın ("%-0")
            let lines: Vec<(String, [f32; 4])> = if creative {
                vec![
                    ("YARATICI MOD".into(), CREATIVE_ACCENT),
                    ("Sınırsız eşya, hasar yok".into(), TEXT_DIM),
                    (format!("Zırh koruması %{:.0}", armor * 100.0), TEXT),
                    ("Eşya almak için sekme seç".into(), TEXT_DIM),
                ]
            } else {
                let ps = &self.player_state;
                vec![
                    (format!("Can {:.0}/{:.0}", ps.health, ps.max_health), [1.0, 0.28, 0.28, 1.0]),
                    (format!("Tokluk {:.0}/{:.0}", ps.hunger, ps.max_hunger), [1.0, 0.55, 0.16, 1.0]),
                    (format!("Vücut {:.1}°C", ps.body_temperature), [0.30, 0.65, 1.0, 1.0]),
                    (format!("Zırh koruması %{:.0}", armor * 100.0), [0.62, 0.68, 0.78, 1.0]),
                ]
            };
            let size = 7.0 * u;
            let lh = (sr.h - 6.0 * u) / lines.len() as f32;
            for (i, (line, col)) in lines.iter().enumerate() {
                let cy = sr.y + 3.0 * u + lh * (i as f32 + 0.5);
                let mut sz = size;
                if bold_width(line, sz) > sr.w - 8.0 * u {
                    sz *= (sr.w - 8.0 * u) / bold_width(line, sz);
                }
                push_rect(verts, sr.x + 4.0 * u, cy - 1.0 * u, 2.0 * u, 2.0 * u, *col);
                push_text_bold(verts, line, sr.x + 8.0 * u, text_top(cy, sz), sz, *col);
            }
        }

        // --- fırın / makine göstergeleri
        if let (Some(fv), Some(f)) = (&layout.furnace, self.open_furnace_pos.and_then(|p| self.furnaces.get(&p))) {
            // Alev: tutuşma / yanma
            let lit = if f.burn_left > 0.0 { 1.0 } else { f.ignition * 0.6 };
            rounded_rect(verts, fv.flame, 3.0 * u, [0.0, 0.0, 0.0, 0.35], [0.0, 0.0, 0.0, 0.35]);
            if lit > 0.01 {
                let hgt = fv.flame.h * lit.clamp(0.0, 1.0);
                let fr = Rect::new(fv.flame.x, fv.flame.bottom() - hgt, fv.flame.w, hgt);
                rounded_rect(verts, fr, 3.0 * u, [1.0, 0.85, 0.25, 0.95], [0.92, 0.28, 0.06, 0.95]);
            }
            // Pişme ilerlemesi
            let progress = f
                .input
                .and_then(|i| crate::app::furnace::smelt_recipe(i.block_id))
                .map(|(_, _, _, need)| (f.cook / need).clamp(0.0, 1.0))
                .unwrap_or(0.0);
            self.draw_progress_arrow(verts, fv.arrow, progress, u, accent);
            // Sıcaklık göstergesi + ideal bant
            let g = fv.gauge;
            rounded_rect(verts, g, g.w / 2.0, [0.0, 0.0, 0.0, 0.5], [0.0, 0.0, 0.0, 0.5]);
            let t = (f.temp / 1300.0).clamp(0.0, 1.0);
            if let Some((_, lo, hi, _)) = f.input.and_then(|i| crate::app::furnace::smelt_recipe(i.block_id)) {
                let lo_y = g.bottom() - g.h * (lo / 1300.0).clamp(0.0, 1.0);
                let hi_y = g.bottom() - g.h * (hi / 1300.0).clamp(0.0, 1.0);
                push_rect(verts, g.x - 2.0 * u, hi_y, g.w + 4.0 * u, lo_y - hi_y, [0.2, 0.9, 0.35, 0.35]);
            }
            let fh = g.h * t;
            let col_hot = [1.0 - 0.0 * t, 0.25 + 0.5 * (1.0 - t), 0.1 + 0.6 * (1.0 - t), 1.0];
            rounded_rect(verts, Rect::new(g.x, g.bottom() - fh, g.w, fh), g.w / 2.0, col_hot, [0.3, 0.4, 0.95, 1.0]);
            let txt = format!("{:.0}°C", f.temp);
            let ts = 6.5 * u;
            push_text_bold(verts, &txt, g.right() + 3.0 * u, text_top(g.y + g.h / 2.0, ts), ts, TEXT);
        }
        if let (Some(mv), Some(m)) = (&layout.machine, self.open_machine_pos.and_then(|p| self.mechanical_machines.get(&p))) {
            let status = m.error.message();
            let col = if m.running { SURVIVAL_ACCENT } else { WARN };
            let size = 7.5 * u;
            let (cx, _) = win.center();
            push_text_bold(verts, status, cx - bold_width(status, size) / 2.0, mv.status_y, size, col);
            self.draw_progress_arrow(verts, mv.arrow, m.progress.clamp(0.0, 1.0), u, accent);
            let b = mv.rpm_bar;
            rounded_rect(verts, b, b.h / 2.0, [0.0, 0.0, 0.0, 0.5], [0.0, 0.0, 0.0, 0.5]);
            let f = (m.rpm / 40.0).clamp(0.0, 1.0);
            if f > 0.0 {
                rounded_rect(verts, Rect::new(b.x, b.y, b.w * f, b.h), b.h / 2.0, with_alpha(accent, 1.0), with_alpha(accent, 0.7));
            }
            let txt = format!("{:.0} RPM", m.rpm);
            let ts = 6.5 * u;
            push_text_bold(verts, &txt, b.right() + 4.0 * u, text_top(b.y + b.h / 2.0, ts), ts, TEXT);
        }

        // --- yuvalar
        for &(slot, r) in &layout.slots {
            let item = self.slot_item(slot, &catalog, &crafts);
            let is_hover = hovered.is_some_and(|(s, _)| s == slot);
            let show_count = !matches!(slot, SlotRef::Catalog(_));
            match slot {
                SlotRef::Trash => {
                    self.draw_slot(verts, r, u, None, is_hover, [1.0, 0.45, 0.4, 1.0], false, false);
                    // çöp kutusu simgesi
                    let ic = r.inset(r.w * 0.28);
                    push_rect(verts, ic.x, ic.y + ic.h * 0.18, ic.w, ic.h * 0.1, [1.0, 0.5, 0.45, 0.9]);
                    rounded_rect(verts, Rect::new(ic.x + ic.w * 0.12, ic.y + ic.h * 0.34, ic.w * 0.76, ic.h * 0.66), 1.5 * u, [1.0, 0.5, 0.45, 0.8], [0.8, 0.3, 0.28, 0.8]);
                    push_rect(verts, ic.x + ic.w * 0.36, ic.y, ic.w * 0.28, ic.h * 0.14, [1.0, 0.5, 0.45, 0.9]);
                }
                SlotRef::Armor(row) if item.is_none() => {
                    self.draw_slot(verts, r, u, None, is_hover, accent, false, false);
                    // boş zırh yuvasında silik parça simgesi (demir kask/zırh/tozluk/kolluk)
                    let ghost = [85, 86, 87, 88][row.min(3)];
                    item_icon(verts, ghost, r.inset(r.w * 0.18), 0.16);
                }
                SlotRef::CraftResult(_) => {
                    let hover = is_hover && item.is_some();
                    self.draw_slot(verts, r, u, item, hover, accent, false, true);
                    if item.is_some() {
                        rounded_outline(verts, r, 3.0 * u, 1.0, with_alpha(accent, 0.55));
                    }
                }
                SlotRef::FurnaceFuel if item.is_none() => {
                    self.draw_slot(verts, r, u, None, is_hover, accent, false, false);
                    item_icon(verts, 55, r.inset(r.w * 0.2), 0.16); // silik kömür
                }
                _ => self.draw_slot(verts, r, u, item, is_hover, accent, false, show_count),
            }
            if let SlotRef::Hotbar(i) = slot {
                if i == self.inventory.selected_slot {
                    rounded_outline(verts, r.inset(-1.0 * u), 4.0 * u, 2.0 * u, with_alpha(accent, 0.9));
                }
            }
        }

        // --- ipucu ya da eldeki eşya
        if let Some(dragged) = self.inventory.dragged_item {
            let size = 20.0 * u;
            let r = Rect::new(mx - size / 2.0, my - size / 2.0, size, size);
            soft_shadow(verts, r.inset(size * 0.2), 4.0 * u, [0.0, 0.0, 0.0, 0.45]);
            item_icon(verts, dragged.block_id, r.inset(size * 0.08), 1.0);
            if dragged.count > 1 {
                let txt = dragged.count.to_string();
                let ts = 7.5 * u;
                push_text_bold(verts, &txt, r.right() - bold_width(&txt, ts), r.bottom() - ts * 0.86, ts, [1.0, 1.0, 0.6, 1.0]);
            }
        } else if let Some((slot, _)) = hovered {
            let lines = self.tooltip_lines(slot, &catalog, &crafts);
            if !lines.is_empty() {
                draw_tooltip(verts, &lines, mx, my, u, extent);
            }
        }
    }

    fn draw_progress_arrow(&self, verts: &mut Vec<TextVertex>, r: Rect, progress: f32, u: f32, accent: [f32; 4]) {
        let shaft = Rect::new(r.x, r.y + r.h * 0.25, r.w - r.h, r.h * 0.5);
        rounded_rect(verts, shaft, shaft.h / 2.0, [1.0, 1.0, 1.0, 0.10], [1.0, 1.0, 1.0, 0.10]);
        if progress > 0.0 {
            rounded_rect(verts, Rect::new(shaft.x, shaft.y, shaft.w * progress, shaft.h), shaft.h / 2.0, accent, with_alpha(accent, 0.75));
        }
        // ok ucu: küçülen bloklar
        let tip_col = if progress >= 0.999 { accent } else { [1.0, 1.0, 1.0, 0.25] };
        for k in 0..3 {
            let kh = r.h * (1.0 - k as f32 * 0.3);
            push_rect(verts, shaft.right() + k as f32 * r.h / 3.0, r.y + (r.h - kh) / 2.0, r.h / 3.0 + 0.5, kh, tip_col);
        }
        let _ = u;
    }

    /// Bir yuvadaki eşyanın ipucu satırları (ilk satır ad).
    fn tooltip_lines(&self, slot: SlotRef, catalog: &[u32], crafts: &[(u32, u32, std::collections::HashMap<u32, u32>)]) -> Vec<(String, [f32; 4])> {
        let mut lines = Vec::new();
        let item = self.slot_item(slot, catalog, crafts);
        let Some(it) = item else {
            let hint = match slot {
                SlotRef::Armor(0) => "Kask yuvası",
                SlotRef::Armor(1) => "Göğüs zırhı yuvası",
                SlotRef::Armor(2) => "Tozluk yuvası",
                SlotRef::Armor(3) => "Kolluk yuvası",
                SlotRef::FurnaceFuel => "Yakıt: çubuk, kalas, kütük, kömür",
                SlotRef::FurnaceInput => "İşlenecek eşya (cevher, kum, et...)",
                SlotRef::MachineInput => "Makine girdisi",
                SlotRef::Trash => "Çöp: bırakılan eşya silinir",
                SlotRef::Craft(_) => "Malzemeleri buraya koy",
                _ => "",
            };
            if !hint.is_empty() {
                lines.push((hint.to_string(), TEXT_DIM));
            }
            return lines;
        };
        let id = it.block_id;
        lines.push((display_name(id).to_string(), TEXT));
        if let SlotRef::CraftResult(i) = slot {
            if let Some(opt) = crafts.get(i) {
                if opt.1 > 1 {
                    lines.push((format!("Üretilir: {} adet", opt.1), SURVIVAL_ACCENT));
                }
                let mut need: Vec<_> = opt.2.iter().filter(|(_, c)| **c > 0).collect();
                need.sort_by_key(|(id, _)| **id);
                let parts: Vec<String> = need.iter().map(|(id, c)| format!("{}x {}", c, display_name(**id))).collect();
                if !parts.is_empty() {
                    lines.push((format!("Gerekli: {}", parts.join(", ")), TEXT_DIM));
                }
                lines.push(("Tıkla: üret   Shift+tık: hepsini üret".into(), TEXT_DIM));
            }
            return lines;
        }
        if let SlotRef::Catalog(_) = slot {
            if let Some(cat) = category_of(id) {
                lines.push((cat.to_string(), CREATIVE_ACCENT));
            }
        }
        let max = crate::blocks::max_durability(id);
        if max > 0 {
            let left = if it.data == 0 { max } else { it.data.min(max) };
            let frac = left as f32 / max as f32;
            lines.push((format!("Dayanıklılık {}/{}", left, max), durability_color(frac)));
        }
        let food = crate::blocks::food_value(id);
        if food > 0.0 {
            lines.push((format!("Tokluk +{:.0}", food), [1.0, 0.78, 0.45, 1.0]));
        }
        let dmg = crate::blocks::attack_damage(id);
        if dmg > 0.75 {
            lines.push((format!("Saldırı hasarı {:.1}", dmg), [1.0, 0.55, 0.5, 1.0]));
        }
        let tier = crate::blocks::pickaxe_tier(id);
        if tier > 0 {
            lines.push((format!("Kazma seviyesi {}", tier), [0.8, 0.85, 0.95, 1.0]));
        }
        let armor = crate::blocks::armor_reduction(id);
        if armor > 0.0 {
            lines.push((format!("Hasar azaltma %{:.0}", armor * 100.0), [0.75, 0.85, 1.0, 1.0]));
        }
        if matches!(id, 59..=61) && it.data > 0 {
            lines.push((format!("Fırın kalitesi %{}", it.data.min(100)), [0.95, 0.85, 0.5, 1.0]));
        }
        if let Some((secs, temp)) = crate::app::furnace::fuel_stats(id) {
            lines.push((format!("Yakıt: {:.0} sn, {:.0}°C", secs, temp), [1.0, 0.7, 0.35, 1.0]));
        }
        if let Some((out, lo, hi, _)) = crate::app::furnace::smelt_recipe(id) {
            lines.push((format!("Fırında: {} ({:.0}-{:.0}°C)", display_name(out), lo, hi), [1.0, 0.45, 0.16, 1.0]));
        }
        if it.count > 1 && !matches!(slot, SlotRef::Catalog(_)) {
            lines.push((format!("Adet: {}", it.count), TEXT_DIM));
        }
        if let SlotRef::Catalog(_) = slot {
            lines.push(("Tık: yığın al   Sağ tık: 1 tane   Shift: envantere".into(), TEXT_DIM));
        }
        lines
    }
}

fn draw_tooltip(verts: &mut Vec<TextVertex>, lines: &[(String, [f32; 4])], mx: f32, my: f32, u: f32, extent: vk::Extent2D) {
    let title_size = 8.0 * u;
    let size = 6.5 * u;
    let lh_title = title_size * 0.95;
    let lh = size * 1.05;
    let pad = 5.0 * u;
    let w = lines
        .iter()
        .enumerate()
        .map(|(i, (l, _))| bold_width(l, if i == 0 { title_size } else { size }))
        .fold(0.0f32, f32::max)
        + pad * 2.0;
    let h = lh_title + (lines.len().saturating_sub(1)) as f32 * lh + pad * 1.6;
    let sw = extent.width as f32;
    let sh = extent.height as f32;
    let mut x = mx + 12.0 * u;
    let mut y = my + 10.0 * u;
    if x + w > sw - 4.0 {
        x = (mx - 12.0 * u - w).max(4.0);
    }
    if y + h > sh - 4.0 {
        y = (my - 10.0 * u - h).max(4.0);
    }
    let r = Rect::new(x, y, w, h);
    soft_shadow(verts, r, 6.0 * u, [0.0, 0.0, 0.0, 0.5]);
    rounded_rect(verts, r, 4.0 * u, [0.022, 0.025, 0.040, 0.97], [0.012, 0.014, 0.022, 0.97]);
    rounded_outline(verts, r, 4.0 * u, 1.0, [1.0, 1.0, 1.0, 0.16]);
    let mut ty = y + pad * 0.8;
    for (i, (line, col)) in lines.iter().enumerate() {
        let s = if i == 0 { title_size } else { size };
        push_text_bold(verts, line, x + pad, ty - s * 0.2, s, *col);
        ty += if i == 0 { lh_title } else { lh };
    }
}

// ============================================================================
//  ETKİLEŞİM
// ============================================================================

impl VoxelEngineApp {
    /// Arama kutusu klavyeyi yakalıyor mu (yalnızca yaratıcı katalog görünürken).
    pub(crate) fn inventory_search_active(&self) -> bool {
        self.inventory.is_open
            && self.creative_search_focus
            && self.game_mode == GameMode::Creative
            && self.creative_tab != TAB_BAG
            && self.open_container() == Container::None
    }

    /// Envanteri açar ve imleci serbest bırakır.
    pub(crate) fn open_inventory(&mut self) {
        self.inventory.is_open = true;
        self.creative_search_focus = false;
        if let Some(window) = &self.window {
            let _ = window.set_cursor_grab(winit::window::CursorGrabMode::None);
            window.set_cursor_visible(true);
        }
    }

    /// Envanteri kapatır: üretim matı ve eldeki eşya çantaya döner, açık kap
    /// (sandık/fırın/makine) kapanır, imleç yeniden kilitlenir.
    pub(crate) fn close_inventory(&mut self) {
        self.inventory.is_open = false;
        // Envanter doluysa sığmayanlar oyuncunun önüne düşer (kaybolmaz)
        for stack in self.inventory.return_crafting_to_inventory() {
            self.drop_stack_from_player(stack);
        }
        self.open_chest_pos = None;
        self.open_furnace_pos = None;
        self.open_machine_pos = None;
        self.chest_anim_opening = false; // kapak kapanma animasyonu
        self.creative_search_focus = false;
        if let Some(window) = &self.window {
            let _ = window.set_cursor_grab(winit::window::CursorGrabMode::Confined);
            window.set_cursor_visible(false);
        }
    }

    /// Yığını oyuncunun önüne fırlatır (Q ile atma gibi). Yaratıcı modda eşyalar
    /// sınırsız olduğundan sığmayan yığın yalnızca silinir.
    pub(crate) fn drop_stack_from_player(&mut self, stack: ItemStack) {
        if stack.block_id == 0 || stack.count == 0 || self.game_mode == GameMode::Creative {
            return;
        }
        let (Some(cam), Some(front)) = (self.camera_pos, self.camera_front) else { return };
        let len = (front.x * front.x + front.y * front.y).sqrt();
        let (fx, fy) = if len > 0.001 { (front.x / len, front.y / len) } else { (1.0, 0.0) };
        let (mut x, mut y) = (cam.x + fx * 0.6, cam.y + fy * 0.6);
        let z = cam.z - 0.3;
        if !self.item_cell_passable(x.floor() as i32, y.floor() as i32, (z + 0.1).floor() as i32) {
            x = cam.x;
            y = cam.y;
        }
        self.dropped_items.push(crate::physics::DroppedItem {
            id: 0,
            x,
            y,
            z,
            vx: fx * 3.0,
            vy: fy * 3.0,
            vz: 1.5,
            block_id: stack.block_id,
            count: stack.count,
            data: stack.data,
            age: -1.0, // hemen geri toplanmasın
        });
    }

    /// Envanter açıkken fare tıklaması.
    pub(crate) fn handle_inventory_mouse(&mut self, button: winit::event::MouseButton, shift: bool) {
        let Some(extent) = self.swapchain_extent else { return };
        let (layout, catalog) = self.current_inventory_layout(extent);
        let (mx, my) = (self.mouse_pos.0 as f32, self.mouse_pos.1 as f32);

        if let Some((btn, r)) = layout.button_at(mx, my) {
            match btn {
                UiButton::Tab(i) => {
                    self.creative_tab = i;
                    self.creative_scroll = 0;
                    self.creative_search_focus = false;
                }
                UiButton::Search => {
                    self.creative_search_focus = true;
                    if button == winit::event::MouseButton::Right {
                        self.creative_search.clear(); // sağ tık: aramayı temizle
                        self.creative_scroll = 0;
                    }
                }
                UiButton::ScrollTrack => {
                    if let Some(cv) = &layout.catalog {
                        let max_scroll = cv.total_rows.saturating_sub(cv.visible_rows);
                        let t = ((my - r.y) / r.h).clamp(0.0, 1.0);
                        self.creative_scroll = (t * max_scroll as f32).round() as usize;
                    }
                }
            }
            return;
        }
        self.creative_search_focus = false;

        let Some((slot, _)) = layout.slot_at(mx, my) else { return };
        let click = match (button, shift) {
            (winit::event::MouseButton::Left, true) => ClickKind::ShiftLeft,
            (winit::event::MouseButton::Left, false) => ClickKind::Left,
            (winit::event::MouseButton::Right, _) => ClickKind::Right,
            _ => return,
        };
        match slot {
            SlotRef::Catalog(i) => {
                if let Some(&id) = catalog.get(i) {
                    self.inventory.creative_pick(id, click);
                }
            }
            SlotRef::Trash => self.inventory.trash_dragged(),
            SlotRef::MachineInput | SlotRef::MachineOutput
                if self.net.as_ref().is_some_and(|net| !net.is_host) =>
            {
                // Co-op istemci: makine envanteri host'ta, istek gönderilir
                self.handle_remote_machine_inventory_click(slot, click == ClickKind::Right);
            }
            _ => {
                let chest = self.open_chest_pos.and_then(|p| self.chest_inventories.get_mut(&p));
                let furnace = self.open_furnace_pos.and_then(|p| self.furnaces.get_mut(&p));
                let machine = self.open_machine_pos.and_then(|p| self.mechanical_machines.get_mut(&p));
                let mut refs = ContainerRefs { chest, furnace, machine };
                self.inventory.click_slot(slot, click, &mut refs);
            }
        }
    }

    /// Envanter açıkken tekerlek: yaratıcı katalogda kaydırır. Kullanıldıysa true.
    pub(crate) fn handle_inventory_wheel(&mut self, lines: f32) -> bool {
        if !self.inventory.is_open || self.game_mode != GameMode::Creative {
            return false;
        }
        let Some(extent) = self.swapchain_extent else { return false };
        let (layout, _) = self.current_inventory_layout(extent);
        let Some(cv) = layout.catalog else { return false };
        let max_scroll = cv.total_rows.saturating_sub(cv.visible_rows);
        let current = (cv.first / CATALOG_COLS) as i32;
        let step = if lines > 0.0 { -1 } else if lines < 0.0 { 1 } else { 0 };
        self.creative_scroll = (current + step).clamp(0, max_scroll as i32) as usize;
        true
    }

    /// Yaratıcı arama kutusu odaktayken klavye. Kullanıldıysa true.
    pub(crate) fn handle_inventory_text(&mut self, key: &winit::keyboard::Key) -> bool {
        use winit::keyboard::{Key, NamedKey};
        if !self.inventory_search_active() {
            return false;
        }
        match key {
            Key::Named(NamedKey::Backspace) => {
                self.creative_search.pop();
            }
            Key::Named(NamedKey::Escape) | Key::Named(NamedKey::Enter) => self.creative_search_focus = false,
            Key::Named(NamedKey::Space) => {
                if self.creative_search.chars().count() < 24 {
                    self.creative_search.push(' ');
                }
            }
            Key::Character(c) => {
                for ch in c.chars() {
                    if (ch.is_alphanumeric() || ch == ' ') && self.creative_search.chars().count() < 24 {
                        self.creative_search.push(ch);
                    }
                }
            }
            _ => {}
        }
        self.creative_scroll = 0;
        true
    }

    /// 1..9, 0 tuşları: envanter kapalıyken hotbar seçer; açıkken fare altındaki
    /// yuvayla o hotbar yuvasını değiş tokuş eder.
    pub(crate) fn handle_hotbar_number(&mut self, index: usize) {
        if index >= 10 {
            return;
        }
        if !self.inventory.is_open {
            self.inventory.selected_slot = index;
            return;
        }
        let Some(extent) = self.swapchain_extent else { return };
        let (layout, catalog) = self.current_inventory_layout(extent);
        let (mx, my) = (self.mouse_pos.0 as f32, self.mouse_pos.1 as f32);
        let Some((slot, _)) = layout.slot_at(mx, my) else { return };
        match slot {
            // Yaratıcı katalog: o hotbar yuvasına tam yığın koy
            SlotRef::Catalog(i) => {
                if let Some(&id) = catalog.get(i) {
                    self.inventory.slots[index] = Some(ItemStack { block_id: id, count: ItemStack::stack_limit(id), data: 0 });
                }
            }
            SlotRef::Main(i) => std::mem::swap(&mut self.inventory.main[i], &mut self.inventory.slots[index]),
            SlotRef::Hotbar(i) => self.inventory.slots.swap(i, index),
            SlotRef::Chest(i) => {
                if let Some(chest) = self.open_chest_pos.and_then(|p| self.chest_inventories.get_mut(&p)) {
                    if let Some(cell) = chest.get_mut(i) {
                        std::mem::swap(cell, &mut self.inventory.slots[index]);
                    }
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn click_at(app: &mut VoxelEngineApp, r: Rect, button: winit::event::MouseButton, shift: bool) {
        let (x, y) = r.center();
        app.mouse_pos = (x as f64, y as f64);
        app.handle_inventory_mouse(button, shift);
    }

    #[test]
    fn clicks_and_number_keys_use_the_drawn_layout() {
        let mut app = VoxelEngineApp::default();
        let extent = vk::Extent2D { width: 1280, height: 720 };
        app.swapchain_extent = Some(extent);
        app.game_mode = GameMode::Survival;
        app.inventory.is_open = true;
        app.inventory.main[12] = Some(ItemStack { block_id: 2, count: 9, data: 0 });
        let (layout, _) = app.current_inventory_layout(extent);
        let (cx, cy) = layout.slot_rect(SlotRef::Main(12)).unwrap().center();
        app.mouse_pos = (cx as f64, cy as f64);
        app.handle_hotbar_number(3);
        assert!(app.inventory.main[12].is_none(), "fare altındaki eşya hotbar'a gitmeli");
        assert_eq!(app.inventory.slots[3].map(|s| s.count), Some(9));
        click_at(&mut app, layout.slot_rect(SlotRef::Hotbar(3)).unwrap(), winit::event::MouseButton::Left, false);
        assert_eq!(app.inventory.dragged_item.map(|s| s.count), Some(9), "sol tık yığını alır");
        click_at(&mut app, layout.slot_rect(SlotRef::Main(29)).unwrap(), winit::event::MouseButton::Left, false);
        assert_eq!(app.inventory.main[29].map(|s| s.count), Some(9), "boş yuvaya bırakır");
        // Kapatınca eldeki eşya ve üretim matı çantaya döner
        app.inventory.dragged_item = Some(ItemStack { block_id: 5, count: 3, data: 0 });
        app.inventory.crafting_mat[0] = Some(ItemStack { block_id: 4, count: 1, data: 0 });
        app.close_inventory();
        assert!(!app.inventory.is_open);
        assert!(app.inventory.dragged_item.is_none() && app.inventory.crafting_mat[0].is_none());
    }

    #[test]
    fn closing_with_full_inventory_drops_leftovers_in_front_of_player() {
        let mut app = VoxelEngineApp::default();
        app.game_mode = GameMode::Survival;
        app.camera_pos = Some(cgmath::Point3::new(0.5, 0.5, 70.0));
        app.camera_front = Some(cgmath::Vector3::new(1.0, 0.0, 0.0));
        for cell in app.inventory.slots.iter_mut().chain(app.inventory.main.iter_mut()) {
            *cell = Some(ItemStack { block_id: 3, count: 128, data: 0 });
        }
        app.inventory.is_open = true;
        app.inventory.crafting_mat[2] = Some(ItemStack { block_id: 59, count: 3, data: 80 });
        app.close_inventory();
        assert_eq!(app.dropped_items.len(), 1, "sığmayan yığın yere düşmeli");
        let d = &app.dropped_items[0];
        assert_eq!((d.block_id, d.count, d.data), (59, 3, 80), "kalite verisi korunur");
        assert!(d.age < 0.0, "hemen geri toplanmamalı");
    }

    #[test]
    fn creative_tabs_search_and_catalog_pick() {
        let mut app = VoxelEngineApp::default();
        let extent = vk::Extent2D { width: 1920, height: 1080 };
        app.swapchain_extent = Some(extent);
        app.game_mode = GameMode::Creative;
        app.open_inventory();
        // Araç sekmesi
        let (layout, _) = app.current_inventory_layout(extent);
        let tab = layout.button_rect(UiButton::Tab(3)).unwrap();
        click_at(&mut app, tab, winit::event::MouseButton::Left, false);
        assert_eq!(app.creative_tab, 3);
        // Arama: kutuya tıkla ve Türkçe karakterle yaz; E envanteri kapatmamalı
        let (layout, _) = app.current_inventory_layout(extent);
        click_at(&mut app, layout.button_rect(UiButton::Search).unwrap(), winit::event::MouseButton::Left, false);
        assert!(app.inventory_search_active());
        app.handle_inventory_text(&winit::keyboard::Key::Character("kılıç".into()));
        assert_eq!(app.creative_search, "kılıç");
        let (layout, catalog) = app.current_inventory_layout(extent);
        assert!(!catalog.is_empty());
        assert!(catalog.iter().all(|&id| search_key(display_name(id)).contains("kilic")));
        // İlk katalog yuvası → elde tam yığın; çöp → silinir
        click_at(&mut app, layout.slot_rect(SlotRef::Catalog(0)).unwrap(), winit::event::MouseButton::Left, false);
        assert!(!app.creative_search_focus, "yuvaya tıklamak arama odağını bırakır");
        assert_eq!(app.inventory.dragged_item.map(|s| s.block_id), Some(catalog[0]));
        click_at(&mut app, layout.slot_rect(SlotRef::Trash).unwrap(), winit::event::MouseButton::Left, false);
        assert!(app.inventory.dragged_item.is_none());
        // Shift + tık: doğrudan hotbar'a
        click_at(&mut app, layout.slot_rect(SlotRef::Catalog(1)).unwrap(), winit::event::MouseButton::Left, true);
        assert_eq!(app.inventory.slots[0].map(|s| s.block_id), Some(catalog[1]));
    }

    #[test]
    fn creative_catalog_scrolls_with_wheel_and_clamps() {
        let mut app = VoxelEngineApp::default();
        let extent = vk::Extent2D { width: 1280, height: 720 };
        app.swapchain_extent = Some(extent);
        app.game_mode = GameMode::Creative;
        app.inventory.is_open = true;
        let total_rows = catalog_items(TAB_ALL, "").len().div_ceil(CATALOG_COLS);
        assert!(total_rows > CATALOG_ROWS, "tüm eşyalar tek sayfaya sığmamalı (kaydırma sınanır)");
        for _ in 0..100 {
            assert!(app.handle_inventory_wheel(-1.0));
        }
        assert_eq!(app.creative_scroll, total_rows - CATALOG_ROWS, "en alta kaydırılınca durur");
        let (layout, catalog) = app.current_inventory_layout(extent);
        let last = catalog.len() - 1;
        assert!(layout.slot_rect(SlotRef::Catalog(last)).is_some(), "son eşya görünür");
        for _ in 0..100 {
            app.handle_inventory_wheel(1.0);
        }
        assert_eq!(app.creative_scroll, 0);
        // Hayatta kalmada tekerlek kataloğu kaydırmaz
        app.game_mode = GameMode::Survival;
        assert!(!app.handle_inventory_wheel(-1.0));
    }

    fn layout(w: u32, h: u32, creative: bool, container: Container, tab: usize) -> InvLayout {
        let len = catalog_items(tab, "").len();
        compute_layout(&LayoutInput {
            extent: vk::Extent2D { width: w, height: h },
            creative,
            container,
            tab,
            catalog_len: len,
            scroll: 0,
        })
    }

    #[test]
    fn layouts_fit_on_screen_and_slots_do_not_overlap() {
        let resolutions = [(1280, 720), (1920, 1080), (1366, 768), (2560, 1440), (2560, 1080), (800, 600), (1600, 900)];
        let modes = [
            (false, Container::None, 0),
            (false, Container::Chest, 0),
            (false, Container::Furnace, 0),
            (false, Container::Machine, 0),
            (true, Container::None, TAB_ALL),
            (true, Container::None, 3),
            (true, Container::None, TAB_BAG),
            (true, Container::Chest, TAB_ALL),
        ];
        for (w, h) in resolutions {
            for &(creative, container, tab) in &modes {
                let l = layout(w, h, creative, container, tab);
                let win = l.window;
                assert!(win.x >= 0.0 && win.y >= 0.0, "{w}x{h} {container:?} pencere ekran dışında");
                assert!(win.right() <= w as f32 && win.bottom() <= h as f32, "{w}x{h} {container:?} {tab} taşma");
                for (i, (a, ra)) in l.slots.iter().enumerate() {
                    assert!(ra.x >= win.x && ra.right() <= win.right() && ra.y >= win.y && ra.bottom() <= win.bottom(), "{a:?} pencere dışında");
                    for (b, rb) in l.slots.iter().skip(i + 1) {
                        let overlap = ra.x < rb.right() && rb.x < ra.right() && ra.y < rb.bottom() && rb.y < ra.bottom();
                        assert!(!overlap, "{w}x{h}: {a:?} ile {b:?} çakışıyor");
                    }
                }
                // her yuva, merkezinden tıklanınca kendini bulur
                for (s, r) in &l.slots {
                    let (cx, cy) = r.center();
                    assert_eq!(l.slot_at(cx, cy).map(|x| x.0), Some(*s));
                }
            }
        }
    }

    #[test]
    fn survival_layout_has_every_player_slot() {
        let l = layout(1280, 720, false, Container::None, 0);
        for i in 0..10 {
            assert!(l.slot_rect(SlotRef::Hotbar(i)).is_some());
        }
        for i in 0..30 {
            assert!(l.slot_rect(SlotRef::Main(i)).is_some());
        }
        for i in 0..4 {
            assert!(l.slot_rect(SlotRef::Armor(i)).is_some());
        }
        for i in 0..5 {
            assert!(l.slot_rect(SlotRef::Craft(i)).is_some());
            assert!(l.slot_rect(SlotRef::CraftResult(i)).is_some());
        }
        assert!(l.slot_rect(SlotRef::Trash).is_none(), "hayatta kalmada çöp yok");
        let chest = layout(1280, 720, false, Container::Chest, 0);
        for i in 0..24 {
            assert!(chest.slot_rect(SlotRef::Chest(i)).is_some());
        }
    }

    #[test]
    fn catalog_lists_every_item_once_with_names_and_icons() {
        let all = catalog_items(TAB_ALL, "");
        let mut seen = std::collections::HashSet::new();
        for &id in &all {
            assert!(seen.insert(id), "{id} katalogda iki kez");
            let d = crate::blocks::def(id);
            assert!(!matches!(d.render, crate::blocks::RenderType::Air), "{id} hava");
            assert!(!d.name.is_empty());
        }
        // iç kullanım bloklar katalogda olmamalı
        for internal in [0u32, 6, 23, 24, 25, 48, 50, 51, 52, 67, 69, 71, 91, 92, 93, 100, 106] {
            assert!(!seen.contains(&internal), "{internal} katalogda olmamalı");
        }
        // tüm dünya blokları ve eşyalar erişilebilir: oyunun tanımladığı her kullanılabilir id
        for id in 1u32..=168 {
            let d = crate::blocks::def(id);
            if matches!(d.render, crate::blocks::RenderType::Air) {
                continue;
            }
            let internal = matches!(id, 6 | 23..=25 | 48 | 50..=52 | 67 | 69 | 71 | 91..=93 | 100..=106);
            assert!(internal || seen.contains(&id), "{id} ({}) katalogda yok", d.name);
        }
    }

    #[test]
    fn search_is_turkish_and_accent_insensitive() {
        assert_eq!(search_key("KILIÇ"), "kilic");
        assert_eq!(search_key("İşlenmiş"), "islenmis");
        let swords = catalog_items(TAB_ALL, "kilic");
        assert!(swords.contains(&72) && swords.contains(&75) && swords.contains(&47));
        assert!(catalog_items(TAB_ALL, "KILIÇ").len() == swords.len());
        assert!(catalog_items(TAB_ALL, "zzzz").is_empty());
        // sekme filtresi
        assert!(catalog_items(5, "").contains(&crate::blocks::MECHANICAL_SAW_ID));
        assert!(!catalog_items(5, "").contains(&72));
    }
}
