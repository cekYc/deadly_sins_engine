// ============================================================================
//  MENÜLER — ana menü, dünya listesi, dünya oluşturma, katılma, oyuncu adı,
//  duraklatma ve ölüm ekranı
// ----------------------------------------------------------------------------
//  Envanterle aynı tasarım dili: yuvarlatılmış koyu paneller, vurgulu düğmeler,
//  okunaklı kalın yazı. Her ekranın yerleşimi tek bir fonksiyonda hesaplanır
//  (menu_layout); çizim ve tıklama aynı düğme dikdörtgenlerini kullanır
//  (eskiden her menünün tıklama koordinatları ayrıca elle yazılmıştı).
//  Katmanlar: en üstteki katman etkileşimlidir (ör. silme onayı penceresi).
// ============================================================================

use std::time::Instant;

use ash::vk;
use winit::event_loop::ActiveEventLoop;
use winit::window::CursorGrabMode;

use super::hud::{bold_width, push_rect, push_text_bold};
use super::inventory_ui::inventory_scale;
use super::notify::NoticeKind;
use super::ui_draw::{rounded_outline, rounded_rect, soft_shadow, Rect};
use super::VoxelEngineApp;
use crate::game_state::{GameMode, GameState, Season};
use crate::vulkan::types::TextVertex;

// Renkler doğrusal uzayda (swapchain sRGB)
const TEXT: [f32; 4] = [0.92, 0.94, 0.98, 1.0];
const TEXT_DIM: [f32; 4] = [0.36, 0.40, 0.48, 1.0];
const TEXT_SOFT: [f32; 4] = [0.62, 0.66, 0.74, 1.0];
const GREEN: [f32; 4] = [0.20, 0.72, 0.30, 1.0];
const RED: [f32; 4] = [1.0, 0.16, 0.12, 1.0];
const BLUE: [f32; 4] = [0.18, 0.45, 1.0, 1.0];
const PANEL_TOP: [f32; 4] = [0.030, 0.034, 0.048, 0.95];
const PANEL_BOTTOM: [f32; 4] = [0.016, 0.018, 0.026, 0.96];

/// Dünya listesinde bir satırın yüksekliği + aralığı (menü birimi cinsinden).
const ROW_H: f32 = 28.0;
const ROW_GAP: f32 = 4.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ButtonKind {
    Primary,
    Normal,
    Danger,
    /// Seçenek düğmesi (seçiliyse vurgulu)
    Toggle(bool),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MenuAction {
    // Ana menü
    SinglePlayer,
    JoinGame,
    EditNickname,
    OpenSettings,
    QuitGame,
    // Dünya listesi
    SelectWorld(usize),
    PlayWorld,
    NewWorld,
    DeleteWorld,
    ConfirmDelete,
    CancelDelete,
    BackToMain,
    // Dünya oluşturma
    SetMode(GameMode),
    CreateWorld,
    CancelCreate,
    // Katılma / oyuncu adı
    Connect,
    SaveNickname,
    // Duraklatma
    Resume,
    ShareLan,
    SaveAndQuit,
    // Ölüm ekranı
    Respawn,
    DeathToMenu,
}

pub(crate) struct MenuButton {
    pub action: MenuAction,
    pub rect: Rect,
    pub label: String,
    pub kind: ButtonKind,
    pub enabled: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Align {
    Left,
    Center,
}

pub(crate) struct MenuText {
    pub text: String,
    pub x: f32,
    /// Yazının dikey ortası
    pub cy: f32,
    pub size: f32,
    pub color: [f32; 4],
    pub align: Align,
}

pub(crate) struct WorldRow {
    pub index: usize,
    pub rect: Rect,
}

pub(crate) struct ListScroll {
    pub track: Rect,
    pub first: usize,
    pub visible: usize,
    pub total: usize,
}

#[derive(Default)]
pub(crate) struct Layer {
    /// Bu katmandan önce tüm ekrana çizilen renk (karartma)
    pub dim: Option<[f32; 4]>,
    pub panels: Vec<Rect>,
    pub texts: Vec<MenuText>,
    pub buttons: Vec<MenuButton>,
    pub rows: Vec<WorldRow>,
    pub field: Option<Rect>,
    pub scroll: Option<ListScroll>,
}

impl Layer {
    fn text(&mut self, text: impl Into<String>, x: f32, cy: f32, size: f32, color: [f32; 4], align: Align) {
        self.texts.push(MenuText { text: text.into(), x, cy, size, color, align });
    }

    fn button(&mut self, action: MenuAction, rect: Rect, label: impl Into<String>, kind: ButtonKind, enabled: bool) {
        self.buttons.push(MenuButton { action, rect, label: label.into(), kind, enabled });
    }
}

pub(crate) struct MenuLayout {
    pub u: f32,
    pub layers: Vec<Layer>,
}

impl MenuLayout {
    /// Etkileşimli (en üst) katmanda fare altındaki etkin düğme.
    pub fn button_at(&self, x: f32, y: f32) -> Option<&MenuButton> {
        self.layers.last()?.buttons.iter().find(|b| b.enabled && b.rect.contains(x, y))
    }

    pub fn row_at(&self, x: f32, y: f32) -> Option<usize> {
        self.layers.last()?.rows.iter().find(|r| r.rect.contains(x, y)).map(|r| r.index)
    }

    #[cfg(test)]
    pub fn button(&self, action: MenuAction) -> Option<&MenuButton> {
        self.layers.last()?.buttons.iter().find(|b| b.action == action)
    }
}

/// Menü ölçü birimi (envanter penceresiyle aynı: 720p = 2, 1080p = 3).
pub(crate) fn menu_unit(extent: vk::Extent2D) -> f32 {
    inventory_scale(extent)
}

/// UNIX saniyesini gün.ay.yıl biçimine çevirir (UTC; harici kütüphane yok).
pub(crate) fn format_date(secs: u64) -> String {
    let days = (secs / 86_400) as i64;
    // Howard Hinnant'ın civil_from_days algoritması
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{d:02}.{m:02}.{y}")
}

/// Dünya adı / oyuncu adı için izin verilen karakter (yazı tipinde olan ve dosya
/// adında sorun çıkarmayanlar): harf, rakam, Türkçe harfler, boşluk, _ ve -.
pub(crate) fn is_name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || " _-".contains(c) || "çğıöşüÇĞİÖŞÜ".contains(c)
}

fn mode_label(mode: GameMode) -> &'static str {
    match mode {
        GameMode::Survival => "Hayatta Kalma",
        GameMode::Creative => "Yaratıcı",
    }
}

impl VoxelEngineApp {
    /// O anki ekranın menü yerleşimi (menü yoksa None).
    pub(crate) fn menu_layout(&self, extent: vk::Extent2D) -> Option<MenuLayout> {
        let u = menu_unit(extent);
        let layers = match self.game_state {
            GameState::MainMenu => vec![self.main_menu_layer(extent, u)],
            GameState::PauseMenu => vec![self.pause_layer(extent, u)],
            GameState::WorldSelect => {
                let mut v = vec![self.world_select_layer(extent, u)];
                if let Some(i) = self.confirm_delete {
                    v.push(self.confirm_delete_layer(extent, u, i));
                }
                v
            }
            GameState::WorldCreate => vec![self.world_create_layer(extent, u)],
            GameState::JoinInput => vec![self.join_layer(extent, u)],
            GameState::NicknameInput => vec![self.nickname_layer(extent, u)],
            GameState::Playing if self.death.is_some() => vec![self.death_layer(extent, u)],
            _ => return None,
        };
        Some(MenuLayout { u, layers })
    }

    fn main_menu_layer(&self, extent: vk::Extent2D, u: f32) -> Layer {
        let mut l = Layer::default();
        let (w, h) = (extent.width as f32, extent.height as f32);
        let cx = w / 2.0;
        let (bw, bh, gap) = (170.0 * u, 22.0 * u, 6.0 * u);
        let n = 5.0;
        let block = n * bh + (n - 1.0) * gap;
        let title_h = 46.0 * u;
        let top = ((h - (title_h + block)) / 2.0).max(8.0 * u);
        l.text("PROJECT M", cx, top + 14.0 * u, 28.0 * u, TEXT, Align::Center);
        l.text(format!("ALPHA v{}", env!("CARGO_PKG_VERSION")), cx, top + 34.0 * u, 7.5 * u, [1.0, 0.30, 0.22, 1.0], Align::Center);
        let x = cx - bw / 2.0;
        let mut y = top + title_h;
        let items = [
            (MenuAction::SinglePlayer, "TEK OYUNCULU".to_string(), ButtonKind::Primary),
            (MenuAction::JoinGame, "ÇOK OYUNCULU: KATIL".to_string(), ButtonKind::Normal),
            (MenuAction::EditNickname, format!("İSİM: {}", self.nickname), ButtonKind::Normal),
            (MenuAction::OpenSettings, "AYARLAR".to_string(), ButtonKind::Normal),
            (MenuAction::QuitGame, "OYUNDAN ÇIK".to_string(), ButtonKind::Danger),
        ];
        for (action, label, kind) in items {
            l.button(action, Rect::new(x, y, bw, bh), label, kind, true);
            y += bh + gap;
        }
        let tips = "WASD yürü   E envanter   Q at   T sohbet   F3 performans   F5 kamera";
        let size = (6.5 * u).min((w - 16.0 * u) / (tips.chars().count() as f32 * 0.5));
        l.text(tips, cx, h - 10.0 * u, size, TEXT_DIM, Align::Center);
        l
    }

    fn pause_layer(&self, extent: vk::Extent2D, u: f32) -> Layer {
        let mut l = Layer::default();
        let (w, h) = (extent.width as f32, extent.height as f32);
        let cx = w / 2.0;
        let (bw, bh, gap) = (190.0 * u, 22.0 * u, 6.0 * u);
        let is_hosting = self.net.as_ref().is_some_and(|n| n.is_host);
        let is_client = self.net.as_ref().is_some_and(|n| !n.is_host);
        let block = 4.0 * bh + 3.0 * gap + if is_hosting { 44.0 * u } else { 0.0 };
        let top = ((h - (40.0 * u + block)) / 2.0).max(20.0 * u);
        // Karlı/parlak zeminde de okunsun diye her şey bir panelin içinde
        let pad = 12.0 * u;
        l.panels.push(Rect::new(cx - bw / 2.0 - pad, top - 12.0 * u, bw + 2.0 * pad, 40.0 * u + block + pad + 12.0 * u));
        l.text("DURAKLATILDI", cx, top + 10.0 * u, 22.0 * u, TEXT, Align::Center);
        let season = Season::from_day(self.day_count);
        let sub = if self.world_name.is_empty() {
            format!("Gün {} - {}", self.day_count + 1, season.name())
        } else {
            format!("{} - Gün {}, {}", self.world_name, self.day_count + 1, season.name())
        };
        l.text(sub, cx, top + 26.0 * u, 7.5 * u, TEXT_SOFT, Align::Center);
        let x = cx - bw / 2.0;
        let mut y = top + 40.0 * u;
        let (lan_label, lan_kind, lan_enabled) = if is_hosting {
            ("ÇOK OYUNCU AÇIK (LAN)", ButtonKind::Toggle(true), true)
        } else if is_client {
            ("ÇOK OYUNCULU OYUNDASIN", ButtonKind::Toggle(true), false)
        } else {
            ("DÜNYAYI PAYLAŞ (LAN)", ButtonKind::Normal, true)
        };
        let items = [
            (MenuAction::Resume, "OYUNA DÖN", ButtonKind::Primary, true),
            (MenuAction::ShareLan, lan_label, lan_kind, lan_enabled),
            (MenuAction::OpenSettings, "AYARLAR", ButtonKind::Normal, true),
            (MenuAction::SaveAndQuit, "KAYDET VE ANA MENÜYE DÖN", ButtonKind::Danger, true),
        ];
        for (action, label, kind, enabled) in items {
            l.button(action, Rect::new(x, y, bw, bh), label, kind, enabled);
            y += bh + gap;
        }
        if is_hosting {
            let card = Rect::new(x, y + 2.0 * u, bw, 38.0 * u);
            l.panels.push(card);
            l.text("Arkadaşın KATIL ekranına şunu yazsın:", cx, card.y + 11.0 * u, 6.5 * u, TEXT_SOFT, Align::Center);
            let (addr, col) = match &self.coop_lan_ip {
                Some(ip) => (ip.clone(), GREEN),
                None => ("IP bulunamadı (ipconfig ile bak)".to_string(), [1.0, 0.45, 0.10, 1.0]),
            };
            l.text(addr, cx, card.y + 26.0 * u, 11.0 * u, col, Align::Center);
        }
        l
    }

    /// Dünya listesi paneli ve satır yerleşimi.
    fn world_list_geometry(&self, extent: vk::Extent2D, u: f32) -> (Rect, Rect, usize) {
        let (w, h) = (extent.width as f32, extent.height as f32);
        let pw = (340.0 * u).min(w - 16.0 * u);
        let ph = (320.0 * u).min(h - 16.0 * u);
        let panel = Rect::new(((w - pw) / 2.0).round(), ((h - ph) / 2.0).round(), pw, ph);
        let pad = 12.0 * u;
        let list = Rect::new(panel.x + pad, panel.y + 44.0 * u, pw - 2.0 * pad, ph - 44.0 * u - 22.0 * u - 2.0 * pad);
        let visible = (((list.h + ROW_GAP * u) / ((ROW_H + ROW_GAP) * u)).floor() as usize).max(1);
        (panel, list, visible)
    }

    fn world_select_layer(&self, extent: vk::Extent2D, u: f32) -> Layer {
        let mut l = Layer::default();
        let (panel, list, visible) = self.world_list_geometry(extent, u);
        let pad = 12.0 * u;
        l.panels.push(panel);
        let cx = panel.x + panel.w / 2.0;
        l.text("DÜNYALAR", cx, panel.y + 16.0 * u, 16.0 * u, TEXT, Align::Center);
        let count = self.worlds_list.len();
        let sub = if count == 0 { "Kayıtlı dünya yok".to_string() } else { format!("{count} kayıtlı dünya") };
        l.text(sub, cx, panel.y + 31.0 * u, 7.0 * u, TEXT_SOFT, Align::Center);

        let total = count;
        let first = self.world_scroll.min(total.saturating_sub(visible));
        let row_w = list.w - if total > visible { 8.0 * u } else { 0.0 };
        for (slot, index) in (first..total.min(first + visible)).enumerate() {
            let rect = Rect::new(list.x, list.y + slot as f32 * (ROW_H + ROW_GAP) * u, row_w, ROW_H * u);
            l.rows.push(WorldRow { index, rect });
        }
        if total > visible {
            l.scroll = Some(ListScroll { track: Rect::new(list.right() - 3.0 * u, list.y, 3.0 * u, list.h), first, visible, total });
        }
        if total == 0 {
            let (lcx, lcy) = list.center();
            l.text("Henüz dünya yok", lcx, lcy - 6.0 * u, 10.0 * u, TEXT_SOFT, Align::Center);
            l.text("YENİ DÜNYA ile bir tane oluştur", lcx, lcy + 8.0 * u, 7.0 * u, TEXT_DIM, Align::Center);
        }

        let gap = 6.0 * u;
        let bw = (panel.w - 2.0 * pad - 3.0 * gap) / 4.0;
        let by = panel.bottom() - pad - 22.0 * u;
        let has = total > 0;
        let buttons = [
            (MenuAction::PlayWorld, "OYNA", ButtonKind::Primary, has),
            (MenuAction::NewWorld, "YENİ DÜNYA", ButtonKind::Normal, true),
            (MenuAction::DeleteWorld, "SİL", ButtonKind::Danger, has),
            (MenuAction::BackToMain, "GERİ", ButtonKind::Normal, true),
        ];
        for (i, (action, label, kind, enabled)) in buttons.into_iter().enumerate() {
            l.button(action, Rect::new(panel.x + pad + i as f32 * (bw + gap), by, bw, 22.0 * u), label, kind, enabled);
        }
        l
    }

    fn confirm_delete_layer(&self, extent: vk::Extent2D, u: f32, index: usize) -> Layer {
        let mut l = Layer { dim: Some([0.0, 0.0, 0.0, 0.55]), ..Default::default() };
        let (w, h) = (extent.width as f32, extent.height as f32);
        let pw = (250.0 * u).min(w - 16.0 * u);
        let ph = 100.0 * u;
        let panel = Rect::new(((w - pw) / 2.0).round(), ((h - ph) / 2.0).round(), pw, ph);
        l.panels.push(panel);
        let cx = panel.x + pw / 2.0;
        let name = self.worlds_list.get(index).map(|w| w.name.as_str()).unwrap_or("?");
        l.text("Dünya silinsin mi?", cx, panel.y + 16.0 * u, 11.0 * u, TEXT, Align::Center);
        l.text(format!("\"{name}\""), cx, panel.y + 33.0 * u, 9.0 * u, [1.0, 0.45, 0.10, 1.0], Align::Center);
        l.text("Bu işlem geri alınamaz.", cx, panel.y + 48.0 * u, 7.0 * u, TEXT_SOFT, Align::Center);
        let pad = 12.0 * u;
        let gap = 6.0 * u;
        let bw = (pw - 2.0 * pad - gap) / 2.0;
        let by = panel.bottom() - pad - 22.0 * u;
        l.button(MenuAction::ConfirmDelete, Rect::new(panel.x + pad, by, bw, 22.0 * u), "SİL", ButtonKind::Danger, true);
        l.button(MenuAction::CancelDelete, Rect::new(panel.x + pad + bw + gap, by, bw, 22.0 * u), "VAZGEÇ", ButtonKind::Normal, true);
        l
    }

    /// Ortak form paneli: başlık + alt başlık + etiketli yazı alanı.
    fn form_panel(&self, extent: vk::Extent2D, u: f32, ph: f32, title: &str, subtitle: &str) -> (Layer, Rect) {
        let mut l = Layer::default();
        let (w, h) = (extent.width as f32, extent.height as f32);
        let pw = (300.0 * u).min(w - 16.0 * u);
        let panel = Rect::new(((w - pw) / 2.0).round(), ((h - ph) / 2.0).max(8.0 * u).round(), pw, ph);
        l.panels.push(panel);
        let cx = panel.x + pw / 2.0;
        l.text(title, cx, panel.y + 16.0 * u, 15.0 * u, TEXT, Align::Center);
        if !subtitle.is_empty() {
            l.text(subtitle, cx, panel.y + 31.0 * u, 7.0 * u, TEXT_SOFT, Align::Center);
        }
        (l, panel)
    }

    fn world_create_layer(&self, extent: vk::Extent2D, u: f32) -> Layer {
        let (mut l, panel) = self.form_panel(extent, u, 186.0 * u, "YENİ DÜNYA", "");
        let pad = 12.0 * u;
        let x = panel.x + pad;
        let iw = panel.w - 2.0 * pad;
        l.text("Dünya adı", x, panel.y + 36.0 * u, 7.0 * u, TEXT_SOFT, Align::Left);
        l.field = Some(Rect::new(x, panel.y + 42.0 * u, iw, 22.0 * u));
        l.text("Oyun modu", x, panel.y + 76.0 * u, 7.0 * u, TEXT_SOFT, Align::Left);
        let gap = 6.0 * u;
        let hw = (iw - gap) / 2.0;
        let my = panel.y + 82.0 * u;
        let survival = self.game_mode == GameMode::Survival;
        l.button(MenuAction::SetMode(GameMode::Survival), Rect::new(x, my, hw, 22.0 * u), "HAYATTA KALMA", ButtonKind::Toggle(survival), true);
        l.button(MenuAction::SetMode(GameMode::Creative), Rect::new(x + hw + gap, my, hw, 22.0 * u), "YARATICI", ButtonKind::Toggle(!survival), true);
        let desc = if survival {
            "Can, açlık ve vücut ısısı var; eşyaları topla, üret, hayatta kal."
        } else {
            "Sınırsız eşya ve uçuş (V); hasar ve açlık yok."
        };
        let size = (6.5 * u).min(iw / (desc.chars().count() as f32 * 0.5));
        l.text(desc, panel.x + panel.w / 2.0, my + 33.0 * u, size, TEXT_SOFT, Align::Center);
        let by = panel.bottom() - pad - 22.0 * u;
        l.button(MenuAction::CreateWorld, Rect::new(x, by, hw, 22.0 * u), "OLUŞTUR", ButtonKind::Primary, true);
        l.button(MenuAction::CancelCreate, Rect::new(x + hw + gap, by, hw, 22.0 * u), "İPTAL", ButtonKind::Normal, true);
        l
    }

    fn join_layer(&self, extent: vk::Extent2D, u: f32) -> Layer {
        let (mut l, panel) = self.form_panel(extent, u, 168.0 * u, "ÇOK OYUNCULUYA KATIL", "Aynı ağdaki (LAN) bir oyuna bağlan");
        let pad = 12.0 * u;
        let x = panel.x + pad;
        let iw = panel.w - 2.0 * pad;
        let cx = panel.x + panel.w / 2.0;
        l.text("Host'un IP adresi", x, panel.y + 46.0 * u, 7.0 * u, TEXT_SOFT, Align::Left);
        l.field = Some(Rect::new(x, panel.y + 52.0 * u, iw, 22.0 * u));
        l.text("Host bu adresi DURAKLATILDI > DÜNYAYI PAYLAŞ ile görür.", cx, panel.y + 86.0 * u, 6.0 * u, TEXT_DIM, Align::Center);
        l.text("Port yazmazsan 25565 kullanılır.", cx, panel.y + 96.0 * u, 6.0 * u, TEXT_DIM, Align::Center);
        let connecting = self.pending_join.is_some();
        if connecting {
            l.text("Bağlanılıyor...", cx, panel.y + 110.0 * u, 7.5 * u, BLUE, Align::Center);
        }
        let gap = 6.0 * u;
        let hw = (iw - gap) / 2.0;
        let by = panel.bottom() - pad - 22.0 * u;
        let can_connect = !connecting && !self.input_buffer.trim().is_empty();
        l.button(MenuAction::Connect, Rect::new(x, by, hw, 22.0 * u), "BAĞLAN", ButtonKind::Primary, can_connect);
        l.button(MenuAction::BackToMain, Rect::new(x + hw + gap, by, hw, 22.0 * u), "GERİ", ButtonKind::Normal, true);
        l
    }

    fn nickname_layer(&self, extent: vk::Extent2D, u: f32) -> Layer {
        let (mut l, panel) = self.form_panel(extent, u, 140.0 * u, "OYUNCU ADI", "Çok oyunculu oyunda diğer oyuncular bu adı görür");
        let pad = 12.0 * u;
        let x = panel.x + pad;
        let iw = panel.w - 2.0 * pad;
        l.text("Adın (en fazla 16 karakter)", x, panel.y + 46.0 * u, 7.0 * u, TEXT_SOFT, Align::Left);
        l.field = Some(Rect::new(x, panel.y + 52.0 * u, iw, 22.0 * u));
        let gap = 6.0 * u;
        let hw = (iw - gap) / 2.0;
        let by = panel.bottom() - pad - 22.0 * u;
        l.button(MenuAction::SaveNickname, Rect::new(x, by, hw, 22.0 * u), "KAYDET", ButtonKind::Primary, true);
        l.button(MenuAction::BackToMain, Rect::new(x + hw + gap, by, hw, 22.0 * u), "İPTAL", ButtonKind::Normal, true);
        l
    }

    fn death_layer(&self, extent: vk::Extent2D, u: f32) -> Layer {
        let mut l = Layer { dim: Some([0.16, 0.0, 0.0, 0.55]), ..Default::default() };
        let (w, h) = (extent.width as f32, extent.height as f32);
        let cx = w / 2.0;
        let cy = h / 2.0;
        let Some(info) = self.death else { return l };
        l.text("ÖLDÜN", cx, cy - 62.0 * u, 30.0 * u, RED, Align::Center);
        l.text(info.cause.death_message(), cx, cy - 36.0 * u, 11.0 * u, TEXT, Align::Center);
        if info.dropped_stacks > 0 {
            l.text(
                format!("Eşyaların burada kaldı: X {:.0}   Y {:.0}   Z {:.0}", info.x, info.y, info.z),
                cx,
                cy - 20.0 * u,
                7.5 * u,
                TEXT_SOFT,
                Align::Center,
            );
        }
        let (bw, bh) = (170.0 * u, 22.0 * u);
        l.button(MenuAction::Respawn, Rect::new(cx - bw / 2.0, cy - 4.0 * u, bw, bh), "YENİDEN DOĞ", ButtonKind::Primary, true);
        l.button(MenuAction::DeathToMenu, Rect::new(cx - bw / 2.0, cy + 24.0 * u, bw, bh), "ANA MENÜYE DÖN", ButtonKind::Normal, true);
        l
    }

    // ------------------------------------------------------------------
    //  ÇİZİM
    // ------------------------------------------------------------------

    pub(crate) fn push_menu_ui(&self, verts: &mut Vec<TextVertex>, extent: vk::Extent2D) {
        let Some(layout) = self.menu_layout(extent) else { return };
        let u = layout.u;
        let (mx, my) = (self.mouse_pos.0 as f32, self.mouse_pos.1 as f32);
        let top = layout.layers.len().saturating_sub(1);
        for (li, layer) in layout.layers.iter().enumerate() {
            let interactive = li == top;
            if let Some(c) = layer.dim {
                push_rect(verts, 0.0, 0.0, extent.width as f32, extent.height as f32, c);
            }
            for p in &layer.panels {
                draw_panel(verts, *p, u);
            }
            for row in &layer.rows {
                self.draw_world_row(verts, row, u, interactive && row.rect.contains(mx, my));
            }
            if let Some(sc) = &layer.scroll {
                let t = sc.track;
                rounded_rect(verts, t, t.w / 2.0, [1.0, 1.0, 1.0, 0.06], [1.0, 1.0, 1.0, 0.06]);
                let th = (t.h * sc.visible as f32 / sc.total as f32).max(10.0 * u);
                let max_first = (sc.total - sc.visible).max(1) as f32;
                let ty = t.y + (t.h - th) * (sc.first as f32 / max_first);
                rounded_rect(verts, Rect::new(t.x, ty, t.w, th), t.w / 2.0, with_alpha(GREEN, 0.9), with_alpha(GREEN, 0.7));
            }
            if let Some(f) = layer.field {
                self.draw_field(verts, f, u);
            }
            for t in &layer.texts {
                let x = match t.align {
                    Align::Left => t.x,
                    Align::Center => t.x - bold_width(&t.text, t.size) / 2.0,
                };
                push_text_bold(verts, &t.text, x, t.cy - t.size * 0.53, t.size, t.color);
            }
            for b in &layer.buttons {
                let hovered = interactive && b.enabled && b.rect.contains(mx, my);
                draw_button(verts, b, u, hovered);
            }
        }
    }

    fn draw_world_row(&self, verts: &mut Vec<TextVertex>, row: &WorldRow, u: f32, hovered: bool) {
        let Some(world) = self.worlds_list.get(row.index) else { return };
        let r = row.rect;
        let selected = row.index == self.menu_selection;
        let (top, bottom) = if selected {
            (with_alpha(GREEN, 0.20), with_alpha(GREEN, 0.12))
        } else if hovered {
            ([1.0, 1.0, 1.0, 0.09], [1.0, 1.0, 1.0, 0.06])
        } else {
            ([1.0, 1.0, 1.0, 0.04], [1.0, 1.0, 1.0, 0.025])
        };
        rounded_rect(verts, r, 5.0 * u, top, bottom);
        if selected {
            rounded_outline(verts, r, 5.0 * u, (1.5 * u).round(), with_alpha(GREEN, 0.9));
        }
        // mod rozeti rengi
        let mode_col = if world.mode == GameMode::Creative { BLUE } else { GREEN };
        let dot = Rect::new(r.x + 8.0 * u, r.y + r.h / 2.0 - 3.0 * u, 6.0 * u, 6.0 * u);
        rounded_rect(verts, dot, 3.0 * u, mode_col, mode_col);
        let name_size = 9.0 * u;
        let mut name = world.name.clone();
        let max_w = r.w - 24.0 * u;
        while bold_width(&name, name_size) > max_w && name.chars().count() > 3 {
            name.pop();
            if bold_width(&format!("{name}..."), name_size) <= max_w {
                name.push_str("...");
                break;
            }
        }
        push_text_bold(verts, &name, r.x + 20.0 * u, r.y + 9.0 * u - name_size * 0.53, name_size, TEXT);
        let mut info = format!("{}   Tohum {}", mode_label(world.mode), world.seed);
        if world.created_at > 0 {
            info.push_str(&format!("   {}", format_date(world.created_at)));
        }
        let info_size = 6.5 * u;
        push_text_bold(verts, &info, r.x + 20.0 * u, r.y + 20.0 * u - info_size * 0.53, info_size, TEXT_SOFT);
    }

    fn draw_field(&self, verts: &mut Vec<TextVertex>, r: Rect, u: f32) {
        rounded_rect(verts, r, 5.0 * u, [0.0, 0.0, 0.0, 0.55], [0.0, 0.0, 0.0, 0.45]);
        rounded_outline(verts, r, 5.0 * u, (1.5 * u).round(), with_alpha(GREEN, 0.85));
        let size = 9.0 * u;
        let placeholder = match self.game_state {
            GameState::WorldCreate => "dünyam",
            GameState::JoinInput => "örn. 192.168.1.5",
            GameState::NicknameInput => "Player",
            _ => "",
        };
        let caret = self.start_time.map_or(0, |t| t.elapsed().as_millis()) / 500 % 2 == 0;
        let cy = r.y + r.h / 2.0;
        if self.input_buffer.is_empty() {
            push_text_bold(verts, placeholder, r.x + 8.0 * u, cy - size * 0.53, size, TEXT_DIM);
            if caret {
                push_rect(verts, r.x + 7.0 * u, cy - 5.0 * u, 1.5 * u, 10.0 * u, TEXT);
            }
        } else {
            // Uzun metinde son kısım görünsün
            let mut shown: String = self.input_buffer.clone();
            while bold_width(&shown, size) > r.w - 18.0 * u && !shown.is_empty() {
                shown.remove(0);
            }
            push_text_bold(verts, &shown, r.x + 8.0 * u, cy - size * 0.53, size, TEXT);
            if caret {
                let cx = r.x + 8.0 * u + bold_width(&shown, size) + 2.5 * u;
                push_rect(verts, cx, cy - 5.0 * u, 1.5 * u, 10.0 * u, TEXT);
            }
        }
    }

    // ------------------------------------------------------------------
    //  ETKİLEŞİM
    // ------------------------------------------------------------------

    /// Menü ekranında sol tık. Bir menü öğesi işlendiyse true.
    pub(crate) fn handle_menu_click(&mut self, event_loop: &ActiveEventLoop) -> bool {
        let Some(extent) = self.swapchain_extent else { return false };
        let Some(layout) = self.menu_layout(extent) else { return false };
        let (mx, my) = (self.mouse_pos.0 as f32, self.mouse_pos.1 as f32);
        if let Some(b) = layout.button_at(mx, my) {
            let action = b.action;
            self.do_menu_action(action, Some(event_loop));
            return true;
        }
        if let Some(index) = layout.row_at(mx, my) {
            self.do_menu_action(MenuAction::SelectWorld(index), Some(event_loop));
            return true;
        }
        false
    }

    /// Dünya listesinde tekerlek. Kullanıldıysa true.
    pub(crate) fn handle_menu_wheel(&mut self, lines: f32) -> bool {
        if self.game_state != GameState::WorldSelect || self.confirm_delete.is_some() {
            return false;
        }
        let Some(extent) = self.swapchain_extent else { return false };
        let (_, _, visible) = self.world_list_geometry(extent, menu_unit(extent));
        let max_first = self.worlds_list.len().saturating_sub(visible);
        let current = self.world_scroll.min(max_first) as i64;
        let step = if lines > 0.0 { -1 } else if lines < 0.0 { 1 } else { 0 };
        self.world_scroll = (current + step).clamp(0, max_first as i64) as usize;
        true
    }

    /// Seçili dünyayı görünür tutar (klavyeyle gezinirken).
    fn keep_selection_visible(&mut self) {
        let Some(extent) = self.swapchain_extent else { return };
        let (_, _, visible) = self.world_list_geometry(extent, menu_unit(extent));
        if self.menu_selection < self.world_scroll {
            self.world_scroll = self.menu_selection;
        } else if self.menu_selection >= self.world_scroll + visible {
            self.world_scroll = self.menu_selection + 1 - visible;
        }
    }

    /// Dünya listesinde ok tuşları / Enter / Delete / Esc.
    pub(crate) fn handle_world_select_key(&mut self, key: winit::keyboard::KeyCode) {
        use winit::keyboard::KeyCode;
        if self.confirm_delete.is_some() {
            match key {
                KeyCode::Enter | KeyCode::NumpadEnter => self.do_menu_action(MenuAction::ConfirmDelete, None),
                KeyCode::Escape => self.do_menu_action(MenuAction::CancelDelete, None),
                _ => {}
            }
            return;
        }
        let n = self.worlds_list.len();
        match key {
            KeyCode::ArrowUp if n > 0 => {
                self.menu_selection = (self.menu_selection + n - 1) % n;
                self.keep_selection_visible();
            }
            KeyCode::ArrowDown if n > 0 => {
                self.menu_selection = (self.menu_selection + 1) % n;
                self.keep_selection_visible();
            }
            KeyCode::Enter | KeyCode::NumpadEnter if n > 0 => self.do_menu_action(MenuAction::PlayWorld, None),
            KeyCode::Delete if n > 0 => self.do_menu_action(MenuAction::DeleteWorld, None),
            KeyCode::Escape => self.do_menu_action(MenuAction::BackToMain, None),
            _ => {}
        }
    }

    fn grab_cursor(&self, grab: bool) {
        if let Some(window) = &self.window {
            if grab {
                let _ = window.set_cursor_grab(CursorGrabMode::Confined);
                window.set_cursor_visible(false);
            } else {
                let _ = window.set_cursor_grab(CursorGrabMode::None);
                window.set_cursor_visible(true);
            }
        }
    }

    pub(crate) fn do_menu_action(&mut self, action: MenuAction, event_loop: Option<&ActiveEventLoop>) {
        match action {
            MenuAction::SinglePlayer => {
                self.load_worlds_list();
                if self.worlds_list.is_empty() {
                    self.open_world_create();
                } else {
                    self.menu_selection = 0;
                    self.world_scroll = 0;
                    self.confirm_delete = None;
                    self.game_state = GameState::WorldSelect;
                }
            }
            MenuAction::JoinGame => {
                self.game_state = GameState::JoinInput;
                self.input_buffer.clear();
            }
            MenuAction::EditNickname => {
                self.game_state = GameState::NicknameInput;
                self.input_buffer = self.nickname.clone();
            }
            MenuAction::OpenSettings => {
                let back = if self.game_state == GameState::PauseMenu { GameState::PauseMenu } else { GameState::MainMenu };
                self.open_settings(back);
            }
            MenuAction::QuitGame => {
                if let Some(el) = event_loop {
                    el.exit();
                }
            }
            MenuAction::SelectWorld(i) => {
                if i < self.worlds_list.len() {
                    let double = self.menu_selection == i
                        && self.last_world_click.is_some_and(|(j, t)| j == i && t.elapsed().as_millis() < 450);
                    self.menu_selection = i;
                    self.last_world_click = Some((i, Instant::now()));
                    if double {
                        self.do_menu_action(MenuAction::PlayWorld, event_loop);
                    }
                }
            }
            MenuAction::PlayWorld => {
                let Some(meta) = self.worlds_list.get(self.menu_selection).cloned() else { return };
                self.world_name = meta.name;
                self.game_mode = meta.mode;
                self.world_seed = meta.seed;
                self.last_world_click = None;
                self.load_world();
                self.game_state = GameState::Loading;
                self.grab_cursor(true);
            }
            MenuAction::NewWorld => self.open_world_create(),
            MenuAction::DeleteWorld => {
                if self.menu_selection < self.worlds_list.len() {
                    self.confirm_delete = Some(self.menu_selection);
                }
            }
            MenuAction::ConfirmDelete => {
                let Some(i) = self.confirm_delete.take() else { return };
                let Some(meta) = self.worlds_list.get(i).cloned() else { return };
                for ext in ["meta", "bin", "bin.bak", "bin.tmp", "player", "player.bak", "player.tmp"] {
                    let _ = std::fs::remove_file(format!("worlds/{}.{}", meta.name, ext));
                }
                self.load_worlds_list();
                self.menu_selection = self.menu_selection.min(self.worlds_list.len().saturating_sub(1));
                self.notify(NoticeKind::Info, format!("\"{}\" silindi", meta.name));
            }
            MenuAction::CancelDelete => self.confirm_delete = None,
            MenuAction::BackToMain => {
                self.confirm_delete = None;
                self.game_state = GameState::MainMenu;
                self.input_buffer.clear();
            }
            MenuAction::SetMode(mode) => self.game_mode = mode,
            MenuAction::CreateWorld => self.create_world_from_input(),
            MenuAction::CancelCreate => {
                self.input_buffer.clear();
                self.load_worlds_list();
                self.game_state = if self.worlds_list.is_empty() { GameState::MainMenu } else { GameState::WorldSelect };
            }
            MenuAction::Connect => {
                // Yalnızca LAN: girilen host'un IP'si (port yazılmadıysa 25565 eklenir)
                let raw = self.input_buffer.trim().to_string();
                if !raw.is_empty() {
                    let addr = if raw.contains(':') { raw } else { format!("{raw}:25565") };
                    self.coop_join(&addr);
                }
            }
            MenuAction::SaveNickname => {
                let n = self.input_buffer.trim();
                self.nickname = if n.is_empty() { "Player".to_string() } else { n.to_string() };
                self.save_nickname();
                self.input_buffer.clear();
                self.game_state = GameState::MainMenu;
            }
            MenuAction::Resume => {
                self.game_state = GameState::Playing;
                self.keys_down.clear();
                self.grab_cursor(true);
            }
            MenuAction::ShareLan => {
                if self.net.is_none() {
                    self.coop_host();
                }
                self.do_menu_action(MenuAction::Resume, event_loop);
            }
            MenuAction::SaveAndQuit => {
                self.coop_disconnect(); // bağlantıyı kapat (port serbest kalsın)
                self.save_world();
                self.save_player_data();
                self.game_state = GameState::MainMenu;
                self.grab_cursor(false);
            }
            MenuAction::Respawn => self.respawn_player(),
            MenuAction::DeathToMenu => {
                self.respawn_player();
                self.do_menu_action(MenuAction::SaveAndQuit, event_loop);
            }
        }
    }

    fn open_world_create(&mut self) {
        self.input_buffer.clear();
        self.game_mode = GameMode::Survival;
        self.game_state = GameState::WorldCreate;
    }

    /// Yazılan adla yeni dünya oluşturup başlatır (ad boşsa "dünyam", varsa
    /// "ad (2)" gibi benzersizleştirilir).
    pub(crate) fn create_world_from_input(&mut self) {
        let exists = |name: &str| std::path::Path::new(&format!("worlds/{name}.meta")).exists();
        let base = self.input_buffer.trim().to_string();
        let base = if base.is_empty() { "dünyam".to_string() } else { base };
        let mut name = base.clone();
        let mut idx = 2;
        while exists(&name) {
            name = format!("{base} ({idx})");
            idx += 1;
        }
        self.input_buffer.clear();
        self.world_name = name;
        self.world_seed = 0; // yeni tohum üretilsin
        self.save_metadata();
        self.chunk_cache.clear();
        self.mesh_cache.clear();
        self.load_world();
        self.game_state = GameState::Loading;
        self.grab_cursor(true);
    }
}

fn with_alpha(c: [f32; 4], a: f32) -> [f32; 4] {
    [c[0], c[1], c[2], a]
}

/// Yuvarlatılmış, gölgeli koyu panel.
pub(crate) fn draw_panel(verts: &mut Vec<TextVertex>, r: Rect, u: f32) {
    soft_shadow(verts, r, 14.0 * u, [0.0, 0.0, 0.0, 0.55]);
    rounded_rect(verts, r, 7.0 * u, PANEL_TOP, PANEL_BOTTOM);
    rounded_outline(verts, r, 7.0 * u, 1.0, [1.0, 1.0, 1.0, 0.10]);
}

/// Menü düğmesi: gradyanlı dolgu, üstüne gelince parlar ve vurgu çerçevesi alır.
pub(crate) fn draw_button(verts: &mut Vec<TextVertex>, b: &MenuButton, u: f32, hovered: bool) {
    let r = b.rect;
    let radius = 6.0 * u;
    let accent = match b.kind {
        ButtonKind::Primary => GREEN,
        ButtonKind::Danger => RED,
        ButtonKind::Normal => [0.55, 0.60, 0.70, 1.0],
        ButtonKind::Toggle(_) => BLUE,
    };
    let (top, bottom) = match (b.kind, hovered) {
        _ if !b.enabled => ([0.02, 0.022, 0.03, 0.75], [0.015, 0.017, 0.024, 0.75]),
        (ButtonKind::Primary, false) => (with_alpha(GREEN, 0.42), with_alpha([0.10, 0.40, 0.16, 1.0], 0.55)),
        (ButtonKind::Primary, true) => (with_alpha([0.30, 0.85, 0.40, 1.0], 0.70), with_alpha([0.14, 0.52, 0.20, 1.0], 0.80)),
        (ButtonKind::Toggle(true), _) => (with_alpha(BLUE, if hovered { 0.55 } else { 0.40 }), with_alpha([0.10, 0.25, 0.65, 1.0], 0.55)),
        (_, false) => ([0.055, 0.062, 0.085, 0.92], [0.035, 0.040, 0.056, 0.94]),
        (_, true) => ([0.10, 0.115, 0.155, 0.96], [0.065, 0.075, 0.10, 0.96]),
    };
    if b.enabled {
        soft_shadow(verts, r, 4.0 * u, [0.0, 0.0, 0.0, 0.35]);
    }
    rounded_rect(verts, r, radius, top, bottom);
    let outline = if !b.enabled {
        [1.0, 1.0, 1.0, 0.04]
    } else if hovered || matches!(b.kind, ButtonKind::Toggle(true)) {
        with_alpha(accent, 0.95)
    } else {
        [1.0, 1.0, 1.0, 0.10]
    };
    rounded_outline(verts, r, radius, if hovered { (1.5 * u).round() } else { 1.0 }, outline);
    let mut size = 9.0 * u;
    let maxw = r.w - 10.0 * u;
    if bold_width(&b.label, size) > maxw {
        size *= maxw / bold_width(&b.label, size);
    }
    let color = if !b.enabled {
        TEXT_DIM
    } else if b.kind == ButtonKind::Danger && hovered {
        [1.0, 0.55, 0.50, 1.0]
    } else {
        TEXT
    };
    let (cx, cy) = r.center();
    push_text_bold(verts, &b.label, cx - bold_width(&b.label, size) / 2.0, cy - size * 0.53, size, color);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game_state::WorldMetadata;

    fn app_with(state: GameState, w: u32, h: u32) -> VoxelEngineApp {
        let mut app = VoxelEngineApp::default();
        app.swapchain_extent = Some(vk::Extent2D { width: w, height: h });
        app.game_state = state;
        app
    }

    fn worlds(n: usize) -> Vec<WorldMetadata> {
        (0..n)
            .map(|i| WorldMetadata { name: format!("dünya {i}"), mode: GameMode::Survival, created_at: 1_764_547_200, seed: i as u32 })
            .collect()
    }

    #[test]
    fn dates_are_formatted_in_turkish_order() {
        assert_eq!(format_date(0), "01.01.1970");
        assert_eq!(format_date(1_764_547_200), "01.12.2025");
        assert_eq!(format_date(951_782_400), "29.02.2000"); // artık yıl
    }

    #[test]
    fn name_filter_allows_turkish_letters_but_not_path_characters() {
        for c in "dünyam Çiftlik_2-ĞİŞ".chars() {
            assert!(is_name_char(c), "{c} izinli olmalı");
        }
        for c in "/\\:*?\"<>|.".chars() {
            assert!(!is_name_char(c), "{c} dosya adında sorun çıkarır");
        }
    }

    #[test]
    fn every_menu_fits_on_screen_without_overlapping_buttons() {
        let states = [
            GameState::MainMenu,
            GameState::PauseMenu,
            GameState::WorldSelect,
            GameState::WorldCreate,
            GameState::JoinInput,
            GameState::NicknameInput,
        ];
        for (w, h) in [(1280, 720), (1920, 1080), (800, 600), (1366, 768), (2560, 1440)] {
            for state in states {
                let mut app = app_with(state, w, h);
                app.worlds_list = worlds(25);
                let layout = app.menu_layout(vk::Extent2D { width: w, height: h }).expect("menü olmalı");
                let layer = layout.layers.last().unwrap();
                assert!(!layer.buttons.is_empty(), "{state:?} düğmesiz");
                for (i, a) in layer.buttons.iter().enumerate() {
                    let r = a.rect;
                    assert!(r.x >= 0.0 && r.y >= 0.0 && r.right() <= w as f32 && r.bottom() <= h as f32, "{state:?} {w}x{h}: {} ekran dışında", a.label);
                    for b in layer.buttons.iter().skip(i + 1) {
                        let o = b.rect;
                        let overlap = r.x < o.right() && o.x < r.right() && r.y < o.bottom() && o.y < r.bottom();
                        assert!(!overlap, "{state:?} {w}x{h}: {} ile {} çakışıyor", a.label, b.label);
                    }
                }
                for row in &layer.rows {
                    for b in &layer.buttons {
                        let (r, o) = (row.rect, b.rect);
                        assert!(!(r.x < o.right() && o.x < r.right() && r.y < o.bottom() && o.y < r.bottom()), "satır düğmeyle çakışıyor");
                    }
                }
            }
        }
    }

    #[test]
    fn world_list_scrolls_and_keyboard_keeps_selection_visible() {
        let mut app = app_with(GameState::WorldSelect, 1280, 720);
        app.worlds_list = worlds(30);
        let layout = app.menu_layout(vk::Extent2D { width: 1280, height: 720 }).unwrap();
        let visible = layout.layers[0].rows.len();
        assert!(visible >= 4 && visible < 30);
        for _ in 0..100 {
            app.handle_menu_wheel(-1.0);
        }
        assert_eq!(app.world_scroll, 30 - visible, "en alta kadar kayar");
        let layout = app.menu_layout(vk::Extent2D { width: 1280, height: 720 }).unwrap();
        assert_eq!(layout.layers[0].rows.last().unwrap().index, 29);
        // Yukarı ok ile başa sarınca liste de başa döner
        app.menu_selection = 0;
        app.handle_world_select_key(winit::keyboard::KeyCode::ArrowUp);
        assert_eq!(app.menu_selection, 29);
        app.handle_world_select_key(winit::keyboard::KeyCode::ArrowDown);
        assert_eq!(app.menu_selection, 0);
        assert_eq!(app.world_scroll, 0);
    }

    #[test]
    fn deleting_a_world_asks_for_confirmation_first() {
        let mut app = app_with(GameState::WorldSelect, 1280, 720);
        app.worlds_list = worlds(3);
        app.menu_selection = 1;
        app.do_menu_action(MenuAction::DeleteWorld, None);
        assert_eq!(app.confirm_delete, Some(1));
        let layout = app.menu_layout(vk::Extent2D { width: 1280, height: 720 }).unwrap();
        assert_eq!(layout.layers.len(), 2, "onay penceresi üst katmanda");
        // Onay açıkken arkadaki düğmeler tıklanamaz
        assert!(layout.button(MenuAction::PlayWorld).is_none());
        assert!(layout.button(MenuAction::ConfirmDelete).is_some());
        app.handle_world_select_key(winit::keyboard::KeyCode::Escape);
        assert_eq!(app.confirm_delete, None, "Esc onayı kapatır");
        assert_eq!(app.worlds_list.len(), 3, "hiçbir şey silinmedi");
        assert_eq!(app.game_state, GameState::WorldSelect);
    }

    #[test]
    fn death_screen_offers_respawn() {
        let mut app = app_with(GameState::Playing, 1280, 720);
        assert!(app.menu_layout(vk::Extent2D { width: 1280, height: 720 }).is_none(), "canlıyken menü yok");
        app.death = Some(super::super::death::DeathInfo {
            x: 1.0,
            y: 2.0,
            z: 3.0,
            cause: super::super::death::DamageCause::Fall,
            dropped_stacks: 4,
        });
        let layout = app.menu_layout(vk::Extent2D { width: 1280, height: 720 }).unwrap();
        assert!(layout.button(MenuAction::Respawn).is_some());
        let texts: Vec<_> = layout.layers[0].texts.iter().map(|t| t.text.clone()).collect();
        assert!(texts.iter().any(|t| t == "Yüksekten düştün"));
        assert!(texts.iter().any(|t| t.contains("X 1")));
    }
}
