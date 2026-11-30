// ============================================================================
//  HUD / MENÜ YAZILARI: FPS göstergesi, F3 paneli, Ayarlar menüsü ve mevcut
//  oyun içi yazılar (isim etiketleri, sohbet, eşya sayıları, menüler).
// ----------------------------------------------------------------------------
//  Okunabilirlik: tüm gösterge yazıları yarı saydam koyu bir panelin üstünde,
//  1-2 piksellik gölgeyle çizilir — açık gökyüzü/kar üstünde de net okunur.
// ============================================================================

use ash::vk;
use cgmath::Point3;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

use crate::game_state::{GameMode, GameState};
use crate::settings::{ChunkSpeed, MAX_RENDER_DISTANCE, MAX_VERTICAL_DISTANCE, MIN_RENDER_DISTANCE, MIN_VERTICAL_DISTANCE};
use crate::vulkan::types::{TextVertex, UniformBufferObject};

use super::VoxelEngineApp;

// ----------------------------------------------------------------------------
//  Yazı çizim yardımcıları (font atlası: 16x16 hücre, 32 px, eşit aralıklı)
// ----------------------------------------------------------------------------

/// Eşit aralıklı fontta karakter genişliği (yazı boyutuna oranla).
pub(crate) const GLYPH_ADVANCE: f32 = 0.55;
/// Font atlasında düz beyaz hücre (255): renkli dikdörtgenler için.
const SOLID_CELL_UV: f32 = (15.0 * 32.0 + 16.0) / 512.0;

fn glyph_index(c: char) -> u32 {
    let code = c as u32;
    if code <= 255 {
        return code;
    }
    match c {
        'Ç' => 128,
        'ç' => 129,
        'Ğ' => 130,
        'ğ' => 131,
        'İ' => 132,
        'ı' => 133,
        'Ö' => 134,
        'ö' => 135,
        'Ş' => 136,
        'ş' => 137,
        'Ü' => 138,
        'ü' => 139,
        _ => 63, // '?'
    }
}

pub(crate) fn push_char(verts: &mut Vec<TextVertex>, c: char, x: f32, y: f32, size: f32, color: [f32; 4]) {
    let idx = glyph_index(c);
    let u = (idx % 16) as f32 * (32.0 / 512.0);
    let v = (idx / 16) as f32 * (32.0 / 512.0);
    let uw = 32.0 / 512.0;
    let vh = 32.0 / 512.0;
    let v0 = TextVertex { pos_uv: [x, y, u, v], color };
    let v1 = TextVertex { pos_uv: [x + size, y, u + uw, v], color };
    let v2 = TextVertex { pos_uv: [x, y + size, u, v + vh], color };
    let v3 = TextVertex { pos_uv: [x + size, y + size, u + uw, v + vh], color };
    verts.extend_from_slice(&[v0, v1, v2, v2, v1, v3]);
}

pub(crate) fn push_string(verts: &mut Vec<TextVertex>, s: &str, x: f32, y: f32, size: f32, color: [f32; 4]) {
    push_string_spaced(verts, s, x, y, size, GLYPH_ADVANCE, color);
}

fn push_string_spaced(verts: &mut Vec<TextVertex>, s: &str, mut x: f32, y: f32, size: f32, advance: f32, color: [f32; 4]) {
    for c in s.chars() {
        if c != ' ' {
            push_char(verts, c, x, y, size, color);
        }
        x += size * advance;
    }
}

/// Gösterge yazısı: sıkı aralıklı, kalın (yatayda 2 kez) ve gölgeli — her
/// zeminde (kar, gökyüzü, karanlık mağara) okunur.
fn push_text_bold(verts: &mut Vec<TextVertex>, s: &str, x: f32, y: f32, size: f32, color: [f32; 4]) {
    let advance = 0.5;
    let off = (size * 0.06).max(1.0).round();
    let bold = (size * 0.035).max(1.0).round();
    let shadow = [0.0, 0.0, 0.0, 0.9 * color[3]];
    push_string_spaced(verts, s, x + off, y + off, size, advance, shadow);
    push_string_spaced(verts, s, x + off + bold, y + off, size, advance, shadow);
    push_string_spaced(verts, s, x, y, size, advance, color);
    push_string_spaced(verts, s, x + bold, y, size, advance, color);
}

fn bold_width(s: &str, size: f32) -> f32 {
    s.chars().count() as f32 * size * 0.5 + (size * 0.035).max(1.0).round()
}

pub(crate) fn text_width(s: &str, size: f32) -> f32 {
    s.chars().count() as f32 * size * GLYPH_ADVANCE
}

/// Düz renkli dikdörtgen (fontun düz beyaz hücresinden örneklenir).
pub(crate) fn push_rect(verts: &mut Vec<TextVertex>, x: f32, y: f32, w: f32, h: f32, color: [f32; 4]) {
    let uv = SOLID_CELL_UV;
    let v0 = TextVertex { pos_uv: [x, y, uv, uv], color };
    let v1 = TextVertex { pos_uv: [x + w, y, uv, uv], color };
    let v2 = TextVertex { pos_uv: [x, y + h, uv, uv], color };
    let v3 = TextVertex { pos_uv: [x + w, y + h, uv, uv], color };
    verts.extend_from_slice(&[v0, v1, v2, v2, v1, v3]);
}

/// Gölgeli yazı: önce koyu gölge (sağ-alt), sonra asıl renk.
pub(crate) fn push_text_shadowed(verts: &mut Vec<TextVertex>, s: &str, x: f32, y: f32, size: f32, color: [f32; 4]) {
    let off = (size * 0.07).max(1.0).round();
    push_string(verts, s, x + off, y + off, size, [0.0, 0.0, 0.0, 0.85 * color[3]]);
    push_string(verts, s, x, y, size, color);
}

pub(crate) fn push_text_centered(verts: &mut Vec<TextVertex>, s: &str, cx: f32, y: f32, size: f32, color: [f32; 4]) {
    push_text_shadowed(verts, s, cx - text_width(s, size) / 2.0, y, size, color);
}

// ----------------------------------------------------------------------------
//  Menü yerleşimi (çizim ve tıklama aynı hesaplamayı kullanır)
// ----------------------------------------------------------------------------

/// Menü ölçeği: hem genişliğe hem yüksekliğe göre (ultra geniş ekranda taşmasın).
pub(crate) fn menu_scale(extent: vk::Extent2D) -> f32 {
    (extent.width as f32 / 600.0)
        .min(extent.height as f32 / 340.0)
        .floor()
        .max(1.0)
}

/// Göstergeler (FPS paneli, F3) için ölçek.
pub(crate) fn hud_scale(extent: vk::Extent2D) -> f32 {
    (extent.width as f32 / 640.0)
        .min(extent.height as f32 / 360.0)
        .floor()
        .max(1.0)
}

pub(crate) fn main_menu_title_y(extent: vk::Extent2D) -> f32 {
    extent.height as f32 / 2.0 - 110.0 * menu_scale(extent)
}

/// Ana menü / duraklatma menüsü düğmesinin yazı üst kenarı.
pub(crate) fn menu_button_y(extent: vk::Extent2D, index: usize) -> f32 {
    let m = menu_scale(extent);
    extent.height as f32 / 2.0 - 45.0 * m + index as f32 * 38.0 * m
}

/// Fare yüksekliği hangi menü düğmesinin üstünde?
pub(crate) fn menu_button_at(extent: vk::Extent2D, mouse_y: f32, count: usize) -> Option<usize> {
    let m = menu_scale(extent);
    (0..count).find(|&i| {
        let y = menu_button_y(extent, i);
        mouse_y >= y - 4.0 * m && mouse_y < y + 26.0 * m
    })
}

// ----------------------------------------------------------------------------
//  Ayarlar menüsü
// ----------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum SettingRow {
    RenderDistance,
    VerticalDistance,
    ChunkSpeed,
    VSync,
    FpsLimit,
    ShowFps,
    Fov,
    Music,
    SfxVolume,
    Back,
}

pub(crate) const SETTING_ROWS: [SettingRow; 10] = [
    SettingRow::RenderDistance,
    SettingRow::VerticalDistance,
    SettingRow::ChunkSpeed,
    SettingRow::VSync,
    SettingRow::FpsLimit,
    SettingRow::ShowFps,
    SettingRow::Fov,
    SettingRow::Music,
    SettingRow::SfxVolume,
    SettingRow::Back,
];

fn settings_title_y(extent: vk::Extent2D) -> f32 {
    let m = menu_scale(extent);
    (extent.height as f32 / 2.0 - 172.0 * m).max(4.0)
}

pub(crate) fn settings_row_y(extent: vk::Extent2D, index: usize) -> f32 {
    let m = menu_scale(extent);
    settings_title_y(extent) + 40.0 * m + index as f32 * 25.0 * m
}

pub(crate) fn settings_row_at(extent: vk::Extent2D, mouse_y: f32) -> Option<usize> {
    let m = menu_scale(extent);
    (0..SETTING_ROWS.len()).find(|&i| {
        let y = settings_row_y(extent, i);
        mouse_y >= y - 3.0 * m && mouse_y < y + 22.0 * m
    })
}

// ----------------------------------------------------------------------------
//  FPS ölçümü
// ----------------------------------------------------------------------------

/// Son ~1 saniyenin kare süreleri; gösterge 4 kez/sn güncellenir (titremesin).
#[derive(Default)]
pub(crate) struct FrameStats {
    samples: VecDeque<f32>,
    sum: f32,
    last_update: Option<Instant>,
    pub fps: f32,
    pub avg_ms: f32,
    /// En yavaş %1 karenin ortalamasına karşılık gelen FPS.
    pub low_1_fps: f32,
}

impl FrameStats {
    pub fn record(&mut self, dt: f32, now: Instant) {
        if !(dt > 0.0) || !dt.is_finite() {
            return;
        }
        let dt = dt.min(1.0);
        self.samples.push_back(dt);
        self.sum += dt;
        while self.sum > 1.0 && self.samples.len() > 1 {
            self.sum -= self.samples.pop_front().unwrap();
        }
        let due = self
            .last_update
            .map_or(true, |t| now.duration_since(t) >= Duration::from_millis(250));
        if !due {
            return;
        }
        self.last_update = Some(now);
        let n = self.samples.len();
        let sum: f32 = self.samples.iter().sum();
        self.sum = sum;
        if n == 0 || sum <= 0.0 {
            return;
        }
        self.fps = n as f32 / sum;
        self.avg_ms = sum / n as f32 * 1000.0;
        let mut sorted: Vec<f32> = self.samples.iter().copied().collect();
        sorted.sort_unstable_by(|a, b| b.total_cmp(a));
        let k = ((n as f32 * 0.01).ceil() as usize).clamp(1, n);
        let worst = sorted[..k].iter().sum::<f32>() / k as f32;
        self.low_1_fps = 1.0 / worst.max(1e-6);
    }
}

/// Son karenin çizim istatistikleri.
#[derive(Default, Clone, Copy)]
pub(crate) struct DrawStats {
    pub drawn_chunks: u32,
    pub culled_chunks: u32,
    pub total_chunks: u32,
    pub triangles: u64,
    pub uploaded_bytes: u64,
    pub uploaded_meshes: u32,
    /// Karenin CPU tarafı süresi (mantık + kayıt; GPU beklemesi hariç), ms.
    pub cpu_ms: f32,
}

fn fps_color(fps: f32) -> [f32; 4] {
    if fps >= 60.0 {
        [0.45, 1.0, 0.5, 1.0]
    } else if fps >= 30.0 {
        [1.0, 0.85, 0.3, 1.0]
    } else {
        [1.0, 0.4, 0.35, 1.0]
    }
}

fn on_off(v: bool) -> &'static str {
    if v { "AÇIK" } else { "KAPALI" }
}

impl VoxelEngineApp {
    /// Ayarlardaki müzik / efekt sesini ses motoruna uygular.
    pub(crate) fn apply_audio_settings(&mut self) {
        let music = self.settings.music;
        let volume = self.settings.sfx_volume as f32 / 100.0;
        if let Some(audio) = &mut self.audio_engine {
            audio.set_music_enabled(music);
            audio.set_sfx_volume(volume);
        }
    }

    pub(crate) fn open_settings(&mut self, from: GameState) {
        self.settings_return = from;
        self.settings_selection = 0;
        self.game_state = GameState::Settings;
    }

    pub(crate) fn close_settings(&mut self) {
        self.settings.save();
        self.game_state = self.settings_return;
    }

    fn setting_label(&self, row: SettingRow) -> String {
        let s = &self.settings;
        match row {
            SettingRow::RenderDistance => format!("GÖRÜŞ MESAFESİ: {} CHUNK", s.render_distance),
            SettingRow::VerticalDistance => format!("DİKEY MESAFE: {} CHUNK", s.vertical_distance),
            SettingRow::ChunkSpeed => format!("CHUNK YÜKLEME HIZI: {}", s.chunk_speed.label()),
            SettingRow::VSync => format!("VSYNC: {}", on_off(s.vsync)),
            SettingRow::FpsLimit => format!("FPS SINIRI: {}", s.fps_limit_label()),
            SettingRow::ShowFps => format!("FPS GÖSTERGESİ: {}", on_off(s.show_fps)),
            SettingRow::Fov => format!("GÖRÜŞ AÇISI: {}°", s.fov as i32),
            SettingRow::Music => format!("MÜZİK: {}", on_off(s.music)),
            SettingRow::SfxVolume => format!("EFEKT SESİ: %{}", s.sfx_volume),
            SettingRow::Back => "[ GERİ ]".to_string(),
        }
    }

    fn setting_hint(&self, row: SettingRow) -> &'static str {
        match row {
            SettingRow::RenderDistance => "Yatay görüş yarıçapı. Yüksek değer daha uzağı gösterir, daha çok GPU/RAM ister.",
            SettingRow::VerticalDistance => "Oyuncunun altında/üstünde çizilen chunk katmanı (dağlar, vadiler).",
            SettingRow::ChunkSpeed => "Arka planda aynı anda üretilen chunk sayısı. DÜŞÜK = en akıcı FPS.",
            SettingRow::VSync => "KAPALI: FPS ekran yenileme hızına kilitlenmez (IMMEDIATE/MAILBOX).",
            SettingRow::FpsLimit => "İsteğe bağlı üst sınır. SINIRSIZ = ekran kartının verebildiği kadar.",
            SettingRow::ShowFps => "Sol üstte FPS, kare süresi ve %1 düşük FPS. F3: ayrıntılı panel.",
            SettingRow::Fov => "Dikey görüş açısı (derece).",
            SettingRow::Music => "Arka plan müziği (oyunda M tuşu da açar/kapatır).",
            SettingRow::SfxVolume => "Kırma, koyma, adım ve diğer efektlerin ses seviyesi.",
            SettingRow::Back => "Ayarlar otomatik kaydedilir (ayarlar.txt).",
        }
    }

    /// Bir ayarı bir adım ileri/geri değiştirir, uygular ve kaydeder.
    pub(crate) fn change_setting(&mut self, row: SettingRow, forward: bool) {
        let step = if forward { 1 } else { -1 };
        match row {
            SettingRow::RenderDistance => {
                self.settings.render_distance =
                    (self.settings.render_distance + step).clamp(MIN_RENDER_DISTANCE, MAX_RENDER_DISTANCE);
                self.on_render_distance_changed();
            }
            SettingRow::VerticalDistance => {
                self.settings.vertical_distance =
                    (self.settings.vertical_distance + step).clamp(MIN_VERTICAL_DISTANCE, MAX_VERTICAL_DISTANCE);
                self.on_render_distance_changed();
            }
            SettingRow::ChunkSpeed => {
                self.settings.chunk_speed = if forward {
                    self.settings.chunk_speed.next()
                } else {
                    self.settings.chunk_speed.prev()
                };
            }
            SettingRow::VSync => {
                self.settings.vsync = !self.settings.vsync;
                // Sunum modu değişti: swapchain bir sonraki karenin başında yeniden kurulur
                self.window_resized = true;
            }
            SettingRow::FpsLimit => {
                self.settings.step_fps_limit(forward);
                self.next_frame_at = None;
            }
            SettingRow::ShowFps => self.settings.show_fps = !self.settings.show_fps,
            SettingRow::Fov => {
                self.settings.fov = (self.settings.fov + 5.0 * step as f32).clamp(60.0, 110.0);
                self.fov_current = self.settings.fov;
            }
            SettingRow::Music => {
                self.settings.music = !self.settings.music;
                self.apply_audio_settings();
            }
            SettingRow::SfxVolume => {
                self.settings.sfx_volume = (self.settings.sfx_volume as i32 + 10 * step).clamp(0, 100) as u32;
                self.apply_audio_settings();
            }
            SettingRow::Back => {}
        }
        self.settings.sanitize();
        self.settings.save();
    }

    /// Ayarlar menüsünde fare tıklaması. Sol tık: satırın sol yarısında azalt,
    /// sağ yarısında artır. Sağ tık: azalt.
    pub(crate) fn handle_settings_click(&mut self, mouse_x: f32, mouse_y: f32, right_button: bool) {
        let Some(extent) = self.swapchain_extent else { return };
        let Some(index) = settings_row_at(extent, mouse_y) else { return };
        self.settings_selection = index;
        let row = SETTING_ROWS[index];
        if row == SettingRow::Back {
            if !right_button {
                self.close_settings();
            }
            return;
        }
        let forward = !right_button && mouse_x >= extent.width as f32 / 2.0;
        self.change_setting(row, forward);
    }

    /// Ayarlar menüsünde klavye: ↑/↓ seç, ←/→ değiştir, Enter/Esc geri.
    pub(crate) fn handle_settings_key(&mut self, key: winit::keyboard::KeyCode) {
        use winit::keyboard::KeyCode;
        let n = SETTING_ROWS.len();
        match key {
            KeyCode::ArrowUp | KeyCode::KeyW => self.settings_selection = (self.settings_selection + n - 1) % n,
            KeyCode::ArrowDown | KeyCode::KeyS => self.settings_selection = (self.settings_selection + 1) % n,
            KeyCode::ArrowLeft | KeyCode::KeyA => {
                let row = SETTING_ROWS[self.settings_selection];
                if row != SettingRow::Back {
                    self.change_setting(row, false);
                }
            }
            KeyCode::ArrowRight | KeyCode::KeyD => {
                let row = SETTING_ROWS[self.settings_selection];
                if row != SettingRow::Back {
                    self.change_setting(row, true);
                }
            }
            KeyCode::Enter | KeyCode::Space => {
                let row = SETTING_ROWS[self.settings_selection];
                if row == SettingRow::Back {
                    self.close_settings();
                } else {
                    self.change_setting(row, true);
                }
            }
            KeyCode::Escape => self.close_settings(),
            _ => {}
        }
    }

    fn push_settings_menu(&mut self, verts: &mut Vec<TextVertex>, extent: vk::Extent2D) {
        let m = menu_scale(extent);
        let cx = extent.width as f32 / 2.0;
        let w = extent.width as f32;
        push_text_centered(verts, "AYARLAR", cx, settings_title_y(extent), 24.0 * m, [1.0, 1.0, 1.0, 1.0]);

        let size = 14.0 * m;
        let panel_w = (w * 0.86).min(560.0 * m);
        for (i, row) in SETTING_ROWS.iter().enumerate() {
            let y = settings_row_y(extent, i);
            let selected = i == self.settings_selection;
            if selected {
                push_rect(verts, cx - panel_w / 2.0, y - 2.0 * m, panel_w, 20.0 * m, [1.0, 1.0, 1.0, 0.10]);
            }
            let label = self.setting_label(*row);
            let color = if selected { [1.0, 1.0, 0.35, 1.0] } else { [0.92, 0.92, 0.92, 1.0] };
            push_text_centered(verts, &label, cx, y, size, color);
            if *row != SettingRow::Back {
                let arrow_color = if selected { [1.0, 1.0, 0.35, 1.0] } else { [0.6, 0.6, 0.6, 1.0] };
                push_text_shadowed(verts, "<", cx - panel_w / 2.0 + 6.0 * m, y, size, arrow_color);
                push_text_shadowed(verts, ">", cx + panel_w / 2.0 - 6.0 * m - text_width(">", size), y, size, arrow_color);
            }
        }
        let hint_y = settings_row_y(extent, SETTING_ROWS.len()) + 6.0 * m;
        let hint = self.setting_hint(SETTING_ROWS[self.settings_selection]);
        let hint_size = (8.5 * m).max(10.0);
        let max_w = w - 16.0 * m;
        let hint_size = if text_width(hint, hint_size) > max_w { max_w / (hint.chars().count() as f32 * GLYPH_ADVANCE) } else { hint_size };
        push_text_centered(verts, hint, cx, hint_y, hint_size, [0.75, 0.85, 1.0, 1.0]);
        let keys = "SOL TIK: < AZALT | > ARTIR    SAĞ TIK: AZALT    OK TUŞLARI + ESC";
        let keys_size = (7.5 * m).max(9.0).min(max_w / (keys.chars().count() as f32 * GLYPH_ADVANCE));
        push_text_centered(verts, keys, cx, hint_y + 14.0 * m, keys_size, [0.6, 0.6, 0.6, 1.0]);
    }

    fn push_loading_screen(&self, verts: &mut Vec<TextVertex>, extent: vk::Extent2D) {
        let m = menu_scale(extent);
        let cx = extent.width as f32 / 2.0;
        let cy = extent.height as f32 / 2.0;
        push_text_centered(verts, "DÜNYA YÜKLENİYOR...", cx, cy - 30.0 * m, 20.0 * m, [1.0, 1.0, 1.0, 1.0]);
        let (done, target) = self.loading_progress();
        let progress = if target == 0 { 0.0 } else { (done as f32 / target as f32).clamp(0.0, 1.0) };
        let bar_w = 220.0 * m;
        let bar_h = 8.0 * m;
        let x = cx - bar_w / 2.0;
        let y = cy + 2.0 * m;
        push_rect(verts, x - m, y - m, bar_w + 2.0 * m, bar_h + 2.0 * m, [0.0, 0.0, 0.0, 0.7]);
        push_rect(verts, x, y, bar_w * progress, bar_h, [0.45, 0.85, 0.45, 1.0]);
        let pct = format!("%{}", (progress * 100.0).round() as i32);
        push_text_centered(verts, &pct, cx, y + bar_h + 6.0 * m, 11.0 * m, [0.85, 0.85, 0.85, 1.0]);
    }

    /// Sol üstteki okunabilir FPS göstergesi: büyük kalın FPS sayısı (renk
    /// kodlu: yeşil ≥60, sarı ≥30, kırmızı <30) + kare süresi ve %1 düşük FPS,
    /// yarı saydam koyu panel üzerinde.
    fn push_fps_overlay(&self, verts: &mut Vec<TextVertex>, extent: vk::Extent2D) {
        let s = hud_scale(extent);
        let stats = &self.frame_stats;
        if stats.fps <= 0.0 {
            return;
        }
        let big = 19.0 * s;
        let small = 10.0 * s;
        let fps_text = format!("{:.0}", stats.fps);
        let label = "FPS";
        let line2 = format!("{:.1} ms   %1 düşük: {:.0}", stats.avg_ms, stats.low_1_fps);
        let pad = 5.0 * s;
        let accent = 2.0 * s;
        let line1_w = bold_width(&fps_text, big) + 3.0 * s + bold_width(label, small);
        let w = line1_w.max(bold_width(&line2, small)) + pad * 2.0 + accent;
        let h = big * 0.72 + small * 0.8 + pad * 1.6;
        let x = 6.0 * s;
        let y = 6.0 * s;
        let color = fps_color(stats.fps);
        push_rect(verts, x, y, w, h, [0.03, 0.04, 0.06, 0.72]);
        push_rect(verts, x, y, accent, h, color); // renkli kenar şeridi
        let tx = x + accent + pad;
        // Font hücresinde glifler hücrenin ~%25 altından başlar: hizalamak için yukarı kaydır
        let ty = y + pad - big * 0.24;
        push_text_bold(verts, &fps_text, tx, ty, big, color);
        let label_x = tx + bold_width(&fps_text, big) + 3.0 * s;
        push_text_bold(verts, label, label_x, ty + big * 0.36, small, [0.92, 0.94, 0.98, 1.0]);
        push_text_bold(verts, &line2, tx, y + pad + big * 0.62 - small * 0.22, small, [0.86, 0.89, 0.95, 1.0]);
    }

    /// F3: ekranda ayrıntılı performans / dünya paneli.
    fn push_debug_panel(&self, verts: &mut Vec<TextVertex>, extent: vk::Extent2D) {
        let s = hud_scale(extent);
        let size = 9.0 * s;
        let line_h = size * 0.9;
        let stats = &self.frame_stats;
        let cam = self.camera_pos.unwrap_or(Point3::new(0.0, 0.0, 0.0));
        let pc = self.player_chunk();
        let used_pct = |a: &Option<crate::vulkan::allocator::MegabufferAllocator>| {
            a.as_ref().map_or(0.0, |a| a.used_bytes() as f32 / a.capacity.max(1) as f32 * 100.0)
        };
        let selected = self.inventory.get_selected_block_id();
        let lines: Vec<(String, [f32; 4])> = vec![
            (
                format!(
                    "{:.0} FPS  ({:.2} ms, CPU {:.2} ms)   %1 DÜŞÜK: {:.0}",
                    stats.fps, stats.avg_ms, self.draw_stats.cpu_ms, stats.low_1_fps
                ),
                fps_color(stats.fps),
            ),
            (
                format!(
                    "SUNUM: {}   VSYNC: {}   SINIR: {}",
                    super::vulkan::present_mode_name(self.present_mode),
                    on_off(self.settings.vsync),
                    self.settings.fps_limit_label()
                ),
                [0.85, 0.9, 1.0, 1.0],
            ),
            (format!("KONUM: {:.1} {:.1} {:.1}   CHUNK: {} {} {}", cam.x, cam.y, cam.z, pc.0, pc.1, pc.2), [1.0, 1.0, 1.0, 1.0]),
            (format!("YÖN: {:.1} / {:.1}   NOCLIP: {}", self.yaw, self.pitch, on_off(self.is_noclip)), [1.0, 1.0, 1.0, 1.0]),
            (
                format!(
                    "GÖRÜŞ: {} CHUNK (DİKEY {})   YÜKLEME: {}",
                    self.settings.render_distance,
                    self.settings.vertical_distance,
                    self.settings.chunk_speed.label()
                ),
                [1.0, 1.0, 1.0, 1.0],
            ),
            (
                format!(
                    "CHUNK: {} BELLEKTE  {} HAZIR  {} ÜRETİLİYOR  {} ÖRÜLÜYOR  {} KUYRUKTA",
                    self.chunk_cache.len(),
                    self.mesh_cache.len(),
                    self.generating_chunks.len(),
                    self.generating_meshes.len(),
                    self.pending_meshes.len()
                ),
                [1.0, 1.0, 1.0, 1.0],
            ),
            (
                format!(
                    "ÇİZİM: {} / {} CHUNK GÖRÜNÜR   {:.2} M ÜÇGEN",
                    self.draw_stats.drawn_chunks,
                    self.draw_stats.total_chunks,
                    self.draw_stats.triangles as f64 / 1_000_000.0
                ),
                [1.0, 1.0, 1.0, 1.0],
            ),
            (
                format!(
                    "GPU MESH BELLEĞİ: KÖŞE %{:.0}  İNDEKS %{:.0}   YÜKLEME: {} KB",
                    used_pct(&self.vertex_allocator),
                    used_pct(&self.index_allocator),
                    self.draw_stats.uploaded_bytes / 1024
                ),
                [1.0, 1.0, 1.0, 1.0],
            ),
            (
                format!(
                    "MEKANİK: {}/{}  BORU: {}/{}  ELEKTRİK: {}/{} (DÜĞÜM/AĞ)",
                    self.mechanical_graph.node_count(),
                    self.mechanical_graph.network_count(),
                    self.pipe_graph.node_count(),
                    self.pipe_graph.network_count(),
                    self.electrical_graph.node_count(),
                    self.electrical_graph.network_count()
                ),
                [0.85, 0.85, 0.85, 1.0],
            ),
            (
                format!("CPU: %{:.0}   RAM: {} / {} MB", self.debug_cpu_usage, self.debug_ram_used_mb, self.debug_ram_total_mb),
                [0.85, 0.85, 0.85, 1.0],
            ),
            (
                format!(
                    "SEÇİLİ: SLOT {} - {} ({})",
                    self.inventory.selected_slot,
                    crate::blocks::def(selected).name,
                    selected
                ),
                [0.85, 0.85, 0.85, 1.0],
            ),
        ];
        let pad = 4.0 * s;
        let w = lines.iter().map(|(l, _)| bold_width(l, size)).fold(0.0, f32::max) + pad * 2.0;
        let h = lines.len() as f32 * line_h + pad * 1.5;
        let x = 6.0 * s;
        let y = 6.0 * s;
        push_rect(verts, x, y, w.min(extent.width as f32 - x * 2.0), h, [0.02, 0.03, 0.05, 0.66]);
        for (i, (line, color)) in lines.iter().enumerate() {
            push_text_bold(verts, line, x + pad, y + pad * 0.5 + i as f32 * line_h - size * 0.12, size, *color);
        }
    }

    /// F3 paneli için CPU / RAM ölçümlerini yarım saniyede bir yeniler.
    pub(crate) fn update_debug_metrics(&mut self, now: Instant) {
        if !self.show_debug_menu {
            return;
        }
        let due = self
            .last_debug_update
            .map_or(true, |t| now.duration_since(t) >= Duration::from_millis(500));
        if !due {
            return;
        }
        self.last_debug_update = Some(now);
        self.sys.refresh_memory();
        self.sys.refresh_cpu_usage();
        self.debug_cpu_usage = self.sys.global_cpu_usage();
        self.debug_ram_used_mb = self.sys.used_memory() / 1_048_576;
        self.debug_ram_total_mb = self.sys.total_memory() / 1_048_576;
    }

    fn loading_progress(&self) -> (usize, usize) {
        let target = self.streaming_loading_target();
        (self.streaming.mesh_frontier().min(target), target)
    }

    /// Oyun içi tüm yazı/dikdörtgen köşelerini üretir.
    pub(crate) fn build_text_vertices(
        &mut self,
        ubo: &UniformBufferObject,
        render_eye: Point3<f32>,
        current_extent: vk::Extent2D,
    ) -> Vec<TextVertex> {
        // === METİN MOTORU (TEXT ENGINE) VERTEX OLUŞTURMA ===
        if self.inventory.selected_slot != self.last_selected_slot {
            self.last_selected_slot = self.inventory.selected_slot;
            self.last_slot_change_time = Instant::now();
        }

        let mut text_vertices = Vec::new();
        let ui_scale = ((current_extent.width as f32) / 600.0).floor().max(2.0);
        let slot_size = 28.0 * ui_scale;
        let hotbar_width = slot_size * 10.0;
        let start_x = (current_extent.width as f32 - hotbar_width) / 2.0;
        let start_y = current_extent.height as f32 - slot_size - 10.0 * ui_scale;

        // === HARİTA OVERLAY (v0.2.4): harita elde tutulunca kuşbakışı görünüm ===
        // ('ÿ' = font atlasındaki solid beyaz hücre 255 → renkli kare piksel)
        if self.game_state == GameState::Playing
            && !self.inventory.is_open
            && self.inventory.get_selected_block_id() == 146
        {
            if let Some(cp) = self.camera_pos {
                let pcx = (cp.x / 16.0).floor() as i32;
                let pcy = (cp.y / 16.0).floor() as i32;
                let view = 12i32; // ±12 chunk → 25×25 hücre
                let cell = 6.0 * ui_scale;
                let mcx = current_extent.width as f32 / 2.0;
                let mcy = current_extent.height as f32 / 2.0 - 20.0 * ui_scale;
                let x0 = mcx - (view as f32 + 0.5) * cell;
                let y0 = mcy - (view as f32 + 0.5) * cell;
                for dy in -view..=view {
                    for dx in -view..=view {
                        // Kuzey yukarı: ekran +y aşağı = dünya -y
                        let key = (pcx + dx, pcy - dy);
                        let color = match self.explored.get(&key) {
                            Some(0) => [0.15, 0.32, 0.85, 0.92], // su
                            Some(1) => [0.86, 0.78, 0.50, 0.92], // sahil
                            Some(2) => [0.35, 0.68, 0.30, 0.92], // çayır
                            Some(3) => [0.16, 0.45, 0.17, 0.92], // orman
                            Some(4) => [0.87, 0.71, 0.34, 0.92], // çöl
                            Some(5) => [0.80, 0.82, 0.85, 0.92], // dağ/kar
                            Some(6) => [0.45, 0.12, 0.08, 0.95], // volkan
                            Some(7) => [0.72, 0.15, 0.20, 0.92], // kızıl orman
                            Some(_) => [0.62, 0.42, 0.58, 0.92], // mantar
                            None => [0.05, 0.05, 0.08, 0.85],    // keşfedilmemiş
                        };
                        push_char(&mut text_vertices, 'ÿ', x0 + (dx + view) as f32 * cell, y0 + (dy + view) as f32 * cell, cell, color);
                    }
                }
                // Oyuncu işareti (merkez, kırmızı)
                push_char(&mut text_vertices, 'ÿ', mcx - cell * 0.35, mcy - cell * 0.35, cell * 0.7, [1.0, 0.15, 0.1, 1.0]);
            }
        }

        if self.game_state == GameState::Playing {
            // === CO-OP HUD: isim etiketleri (avatar üstü) + sohbet ===
            if self.net.is_some() {
                let w = current_extent.width as f32;
                let h = current_extent.height as f32;
                let vp = ubo.proj * ubo.view;
                // İsim etiketleri: uzak oyuncu kafasını ekrana projeksiyonla yansıt
                for (id, rp) in &self.remote_players {
                    let name = self.player_names.get(id).map(|s| s.as_str()).unwrap_or("");
                    if name.is_empty() { continue; }
                    let dx = rp.x - render_eye.x;
                    let dy = rp.y - render_eye.y;
                    let dz = rp.z - render_eye.z;
                    let dist = (dx * dx + dy * dy + dz * dz).sqrt();
                    if dist > 80.0 || dist < 0.3 { continue; }
                    let clip = vp * cgmath::Vector4::new(rp.x, rp.y, rp.z + 0.55, 1.0);
                    if clip.w <= 0.05 { continue; } // kamera arkası
                    let ndc_x = clip.x / clip.w;
                    let ndc_y = clip.y / clip.w;
                    if ndc_x < -1.1 || ndc_x > 1.1 || ndc_y < -1.1 || ndc_y > 1.1 { continue; }
                    let sx = (ndc_x * 0.5 + 0.5) * w;
                    let sy = (ndc_y * 0.5 + 0.5) * h;
                    let nsize = (300.0 / dist).clamp(10.0, 26.0);
                    let tw = name.chars().count() as f32 * nsize * 0.55;
                    push_string(&mut text_vertices, name, sx - tw / 2.0, sy - nsize * 1.6, nsize, [1.0, 1.0, 0.5, 1.0]);
                }
                // Sohbet: sol-altta son satırlar + (açıksa) giriş satırı
                let cs = 13.0 * ui_scale;
                let lh = cs + 3.0;
                let input_y = h - 70.0 * ui_scale;
                let show = 7usize;
                let start = self.chat_log.len().saturating_sub(show);
                let shown = &self.chat_log[start..];
                for (i, (line, ttl)) in shown.iter().enumerate() {
                    let y = input_y - (shown.len() as f32 - i as f32) * lh;
                    let alpha = ttl.min(1.0); // son 1 sn'de yumuşak sol
                    push_string(&mut text_vertices, line, 10.0 * ui_scale, y, cs, [0.95, 0.95, 0.95, alpha]);
                }
                if self.chat_open {
                    let prompt = format!("> {}_", self.input_buffer);
                    push_string(&mut text_vertices, &prompt, 10.0 * ui_scale, input_y, cs, [0.6, 1.0, 0.6, 1.0]);
                }
            }

            if let Some(hud) = self.automation_hud() {
                let size = 10.0 * ui_scale;
                let line_height = size * 1.15;
                let mut y =
                    current_extent.height as f32 * 0.5 + 34.0 * ui_scale;
                for (index, line) in hud.lines.iter().enumerate() {
                    let width = line.chars().count() as f32 * size * 0.55;
                    let x = (current_extent.width as f32 - width) * 0.5;
                    let color = if index == 0 {
                        if hud.running {
                            [0.55, 1.0, 0.55, 0.96]
                        } else {
                            [1.0, 0.72, 0.38, 0.96]
                        }
                    } else {
                        [0.92, 0.92, 0.92, 0.92]
                    };
                    push_string(
                        &mut text_vertices,
                        line,
                        x,
                        y,
                        size,
                        color,
                    );
                    y += line_height;
                }
            }

            // Envanterdeki eşya sayılarını (count) yaz
            let text_size = 10.0 * ui_scale;

            let _draw_count = |_verts: &mut Vec<TextVertex>, count: u32, slot_x: f32, slot_y: f32| {
                if count > 1 {
                    let text = format!("{}", count);
                    let text_width = text.chars().count() as f32 * text_size * 0.55;
                    let _text_x = slot_x + slot_size - text_width - 2.0 * ui_scale;
                    let _text_y = slot_y + slot_size - text_size - 2.0 * ui_scale; // Sağ alt köşe
                    // push_string cannot be captured directly if mutably borrowing verts, so we inline it
                    // Actually, let's just use push_string (which we will redefine outside or just inline the logic here)
                }
            };

            // We will inline the logic since push_string takes &mut Vec<TextVertex>
            let _draw_item_count = |_verts: &mut Vec<TextVertex>, count: u32, slot_x: f32, slot_y: f32| {
                if count > 1 {
                    let text = format!("{}", count);
                    let text_width = text.chars().count() as f32 * text_size * 0.55;
                    let _cx = slot_x + slot_size - text_width - 2.0 * ui_scale;
                    let _cy = slot_y + slot_size - text_size - 2.0 * ui_scale;
                    for _c in text.chars() {
                        // Inline push_char logic here? No, push_string is available
                        // But push_string is defined above, we can just call it
                    }
                }
            };

            // Let's just use a macro or inline loop for counts
            // Hotbar
            for (i, slot) in self.inventory.slots.iter().enumerate() {
                if let Some(item) = slot {
                    if item.count > 1 {
                        let text = format!("{}", item.count);
                        let text_width = text.chars().count() as f32 * text_size * 0.55;
                        let slot_x = start_x + (i as f32) * slot_size;
                        let text_x = slot_x + slot_size - text_width - 2.0 * ui_scale;
                        let text_y = start_y + slot_size - text_size - 2.0 * ui_scale;
                        push_string(&mut text_vertices, &text, text_x, text_y, text_size, [0.75, 0.75, 0.75, 1.0]);
                    }
                }
            }

            if self.inventory.is_open {
                let cx = current_extent.width as f32 / 2.0;
                let cy = current_extent.height as f32 / 2.0;

                // Left Main
                let left_start_x = cx - 8.0 * slot_size;
                let main_start_y = cy - 1.5 * slot_size;
                for row in 0..3 {
                    for col in 0..5 {
                        if let Some(item) = self.inventory.main[row * 5 + col] {
                            if item.count > 1 {
                                let text = format!("{}", item.count);
                                let text_width = text.chars().count() as f32 * text_size * 0.55;
                                let slot_x = left_start_x + col as f32 * slot_size;
                                let slot_y = main_start_y + row as f32 * slot_size;
                                push_string(&mut text_vertices, &text, slot_x + slot_size - text_width - 2.0 * ui_scale, slot_y + slot_size - text_size - 2.0 * ui_scale, text_size, [0.75, 0.75, 0.75, 1.0]);
                            }
                        }
                    }
                }

                // Right Main
                let right_start_x = cx + 3.0 * slot_size;
                for row in 0..3 {
                    for col in 0..5 {
                        if let Some(item) = self.inventory.main[15 + row * 5 + col] {
                            if item.count > 1 {
                                let text = format!("{}", item.count);
                                let text_width = text.chars().count() as f32 * text_size * 0.55;
                                let slot_x = right_start_x + col as f32 * slot_size;
                                let slot_y = main_start_y + row as f32 * slot_size;
                                push_string(&mut text_vertices, &text, slot_x + slot_size - text_width - 2.0 * ui_scale, slot_y + slot_size - text_size - 2.0 * ui_scale, text_size, [0.75, 0.75, 0.75, 1.0]);
                            }
                        }
                    }
                }

                // Crafting Mat
                let mat_start_x = cx - 2.5 * slot_size;
                let mat_y = cy - slot_size / 2.0;
                for i in 0..5 {
                    if let Some(item) = self.inventory.crafting_mat[i] {
                        if item.count > 1 {
                            let text = format!("{}", item.count);
                            let text_width = text.chars().count() as f32 * text_size * 0.55;
                            let slot_x = mat_start_x + i as f32 * slot_size;
                            push_string(&mut text_vertices, &text, slot_x + slot_size - text_width - 2.0 * ui_scale, mat_y + slot_size - text_size - 2.0 * ui_scale, text_size, [0.75, 0.75, 0.75, 1.0]);
                        }
                    }
                }

                // Cursor Item Text
                if let Some(item) = self.inventory.dragged_item {
                    if item.count > 1 {
                        let text = format!("{}", item.count);
                        let text_width = text.chars().count() as f32 * text_size * 0.55;
                        let slot_x = self.mouse_pos.0 as f32 - slot_size / 2.0;
                        let slot_y = self.mouse_pos.1 as f32 - slot_size / 2.0;
                        push_string(&mut text_vertices, &text, slot_x + slot_size - text_width - 2.0 * ui_scale, slot_y + slot_size - text_size - 2.0 * ui_scale, text_size, [1.0, 1.0, 0.5, 1.0]);
                    }
                }
            }

            // Seçili bloğun adını yaz (3 saniye sonra kaybolsun)
            let selected_block_id = self.inventory.get_selected_block_id();
            let elapsed_time = self.last_slot_change_time.elapsed().as_secs_f32();

            if selected_block_id > 0 && elapsed_time < 3.0 {
                let name = crate::blocks::def(selected_block_id).name;

                let size = 16.0 * ui_scale;
                let text_width = name.chars().count() as f32 * size * 0.55;
                let cx = (current_extent.width as f32 - text_width) / 2.0;
                let cy = start_y - size - 35.0 * ui_scale; 

                let alpha = if elapsed_time > 2.0 { 3.0 - elapsed_time } else { 1.0 };
                push_string(&mut text_vertices, name, cx, cy, size, [0.75, 0.75, 0.75, alpha]);
            }
        } else if self.game_state == GameState::Loading {
            self.push_loading_screen(&mut text_vertices, current_extent);
        } else if self.game_state == GameState::MainMenu {
            let cx = current_extent.width as f32 / 2.0;
            let m = menu_scale(current_extent);
            let title = "PROJECT M - Alpha v0.2.3";
            let title_size = 24.0 * m * 1.15;
            push_text_centered(&mut text_vertices, title, cx, main_menu_title_y(current_extent), title_size, [1.0, 0.2, 0.2, 1.0]);
            let labels = [
                ("[ TEK OYUNCULU ]".to_string(), [1.0, 1.0, 1.0, 1.0]),
                ("[ ÇOK OYUNCU - KATIL ]".to_string(), [0.4, 0.8, 1.0, 1.0]),
                (format!("[ İSİM: {} ]", self.nickname), [1.0, 0.85, 0.4, 1.0]),
                ("[ AYARLAR ]".to_string(), [0.75, 0.95, 0.75, 1.0]),
                ("[ OYUNDAN ÇIK ]".to_string(), [1.0, 1.0, 1.0, 1.0]),
            ];
            let hovered = menu_button_at(current_extent, self.mouse_pos.1 as f32, labels.len());
            for (i, (label, color)) in labels.iter().enumerate() {
                let y = menu_button_y(current_extent, i);
                let color = if hovered == Some(i) { [1.0, 1.0, 0.35, 1.0] } else { *color };
                push_text_centered(&mut text_vertices, label, cx, y, 20.0 * m, color);
            }

        } else if self.game_state == GameState::WorldSelect {
            let cx = current_extent.width as f32 / 2.0;
            let size = 16.0 * ui_scale;
            let mut cy = 50.0 * ui_scale;

            let title = "DUNYALAR";
            push_string(&mut text_vertices, title, cx - (title.chars().count() as f32 * size * 0.55) / 2.0, cy, size * 1.5, [1.0, 1.0, 1.0, 1.0]);
            cy += 60.0 * ui_scale;

            for (i, w) in self.worlds_list.iter().enumerate() {
                let mut color = [0.8, 0.8, 0.8, 1.0];
                if i == self.menu_selection { color = [1.0, 1.0, 0.2, 1.0]; }
                let text = format!("{} ({:?})", w.name, w.mode);
                push_string(&mut text_vertices, &text, cx - (text.chars().count() as f32 * size * 0.55) / 2.0, cy, size, color);
                cy += 30.0 * ui_scale;
            }

            cy += 20.0 * ui_scale;
            if self.worlds_list.is_empty() {
                let text = "Hic dunya yok!";
                push_string(&mut text_vertices, text, cx - (text.chars().count() as f32 * size * 0.55) / 2.0, cy, size, [0.5, 0.5, 0.5, 1.0]);
                cy += 30.0 * ui_scale;
            } else {
                let btn_load = "[ SECILENI YUKLE ]";
                push_string(&mut text_vertices, btn_load, cx - (btn_load.chars().count() as f32 * size * 0.55) / 2.0, cy, size, [0.4, 1.0, 0.4, 1.0]);
                cy += 30.0 * ui_scale;
                let btn_del = "[ SECILENI SIL ]";
                push_string(&mut text_vertices, btn_del, cx - (btn_del.chars().count() as f32 * size * 0.55) / 2.0, cy, size, [1.0, 0.4, 0.4, 1.0]);
                cy += 30.0 * ui_scale;
            }

            cy += 20.0 * ui_scale;
            let btn_new = "[ YENI DUNYA OLUSTUR ]";
            push_string(&mut text_vertices, btn_new, cx - (btn_new.chars().count() as f32 * size * 0.55) / 2.0, cy, size, [1.0, 1.0, 1.0, 1.0]);
            cy += 30.0 * ui_scale;
            let btn_back = "[ GERI ]";
            push_string(&mut text_vertices, btn_back, cx - (btn_back.chars().count() as f32 * size * 0.55) / 2.0, cy, size, [1.0, 1.0, 1.0, 1.0]);

        } else if self.game_state == GameState::WorldCreate {
            let cx = current_extent.width as f32 / 2.0;
            let size = 16.0 * ui_scale;
            let mut cy = 100.0 * ui_scale;

            let title = "YENI DUNYA OLUSTUR";
            push_string(&mut text_vertices, title, cx - (title.chars().count() as f32 * size * 0.55) / 2.0, cy, size * 1.5, [1.0, 1.0, 1.0, 1.0]);
            cy += 80.0 * ui_scale;

            let input_text = format!("DUNYA ADI: {}", self.input_buffer);
            push_string(&mut text_vertices, &input_text, cx - (input_text.chars().count() as f32 * size * 0.55) / 2.0, cy, size, [1.0, 1.0, 0.2, 1.0]);
            cy += 60.0 * ui_scale;

            let mode_str = match self.game_mode { GameMode::Survival => "HAYATTA KALMA", GameMode::Creative => "YARATICILIK" };
            let mode_text = format!("[ MOD: {} ]", mode_str);
            push_string(&mut text_vertices, &mode_text, cx - (mode_text.chars().count() as f32 * size * 0.55) / 2.0, cy, size, [0.4, 0.8, 1.0, 1.0]);
            cy += 60.0 * ui_scale;

            let btn_create = "[ OLUSTUR VE BASLA ]";
            push_string(&mut text_vertices, btn_create, cx - (btn_create.chars().count() as f32 * size * 0.55) / 2.0, cy, size, [0.4, 1.0, 0.4, 1.0]);
            cy += 40.0 * ui_scale;
            let btn_back = "[ IPTAL ]";
            push_string(&mut text_vertices, btn_back, cx - (btn_back.chars().count() as f32 * size * 0.55) / 2.0, cy, size, [1.0, 1.0, 1.0, 1.0]);
        } else if self.game_state == GameState::JoinInput {
            let cx = current_extent.width as f32 / 2.0;
            let size = 16.0 * ui_scale;
            let mut cy = 120.0 * ui_scale;
            let title = "COK OYUNCUYA KATIL (LAN)";
            push_string(&mut text_vertices, title, cx - (title.chars().count() as f32 * size * 0.55) / 2.0, cy, size * 1.5, [1.0, 1.0, 1.0, 1.0]);
            cy += 70.0 * ui_scale;
            let input_text = format!("IP: {}", self.input_buffer);
            push_string(&mut text_vertices, &input_text, cx - (input_text.chars().count() as f32 * size * 0.55) / 2.0, cy, size, [1.0, 1.0, 0.2, 1.0]);
            cy += 50.0 * ui_scale;
            let hint1 = "Host'un ayni agdaki IP'sini yaz (orn. 192.168.1.5)";
            push_string(&mut text_vertices, hint1, cx - (hint1.chars().count() as f32 * size * 0.55) / 2.0, cy, size, [0.6, 0.8, 0.6, 1.0]);
            cy += 30.0 * ui_scale;
            let hint2 = "Host bu IP'yi DUNYAYI PAYLAS ekraninda gorur";
            push_string(&mut text_vertices, hint2, cx - (hint2.chars().count() as f32 * size * 0.55) / 2.0, cy, size, [0.55, 0.7, 0.9, 1.0]);
            cy += 30.0 * ui_scale;
            let hint = "ENTER = baglan    ESC = geri";
            push_string(&mut text_vertices, hint, cx - (hint.chars().count() as f32 * size * 0.55) / 2.0, cy, size, [0.6, 0.6, 0.6, 1.0]);
        } else if self.game_state == GameState::NicknameInput {
            let cx = current_extent.width as f32 / 2.0;
            let size = 16.0 * ui_scale;
            let mut cy = 140.0 * ui_scale;
            let title = "OYUNCU ADI";
            push_string(&mut text_vertices, title, cx - (title.chars().count() as f32 * size * 0.55) / 2.0, cy, size * 1.5, [1.0, 1.0, 1.0, 1.0]);
            cy += 80.0 * ui_scale;
            let input_text = format!("AD: {}", self.input_buffer);
            push_string(&mut text_vertices, &input_text, cx - (input_text.chars().count() as f32 * size * 0.55) / 2.0, cy, size, [1.0, 1.0, 0.2, 1.0]);
            cy += 60.0 * ui_scale;
            let hint = "ENTER = kaydet    ESC = iptal";
            push_string(&mut text_vertices, hint, cx - (hint.chars().count() as f32 * size * 0.55) / 2.0, cy, size, [0.6, 0.6, 0.6, 1.0]);
        } else if self.game_state == GameState::PauseMenu {
            let cx = current_extent.width as f32 / 2.0;
            let m = menu_scale(current_extent);
            push_text_centered(&mut text_vertices, "DURAKLATILDI", cx, main_menu_title_y(current_extent), 30.0 * m, [1.0, 1.0, 1.0, 1.0]);

            // Co-op DÜNYA PAYLAŞ butonu (LAN host). Aktifken durum etiketine döner;
            // paylaşılacak LAN adresi butonların altında ayrı satırda gösterilir.
            let is_hosting = self.net.as_ref().map_or(false, |n| n.is_host);
            let lan_text = if is_hosting { "[ ÇOK OYUNCU AÇIK (LAN) ]" } else { "[ DÜNYAYI PAYLAŞ (LAN) ]" };
            let lan_color = if self.net.is_some() { [0.4, 0.8, 1.0, 1.0] } else { [1.0, 1.0, 0.4, 1.0] };
            let labels = [
                ("[ OYUNA DÖN ]", [0.4, 1.0, 0.4, 1.0]),
                (lan_text, lan_color),
                ("[ AYARLAR ]", [0.75, 0.95, 0.75, 1.0]),
                ("[ KAYDET VE MENÜYE DÖN ]", [1.0, 0.4, 0.4, 1.0]),
            ];
            let hovered = menu_button_at(current_extent, self.mouse_pos.1 as f32, labels.len());
            for (i, (label, color)) in labels.iter().enumerate() {
                let y = menu_button_y(current_extent, i);
                let color = if hovered == Some(i) { [1.0, 1.0, 0.35, 1.0] } else { *color };
                push_text_centered(&mut text_vertices, label, cx, y, 20.0 * m, color);
            }

            // Host isek: arkadaşların KATIL ekranına yazacağı LAN adresini buton
            // bloğunun ALTINDA göster (aynı ağ = sunucusuz, sıfır kurulum).
            if is_hosting {
                let mut iy = menu_button_y(current_extent, labels.len()) + 4.0 * m;
                push_text_centered(&mut text_vertices, "AYNI AĞDAKİ ARKADAŞIN KATIL EKRANINA YAZSIN:", cx, iy, 11.0 * m, [0.85, 0.85, 0.85, 1.0]);
                iy += 14.0 * m;
                let addr = match &self.coop_lan_ip {
                    Some(ip) => ip.clone(),
                    None => "(IP bulunamadı - ipconfig ile bak)".to_string(),
                };
                let addr_col = if self.coop_lan_ip.is_some() { [0.6, 1.0, 0.7, 1.0] } else { [1.0, 0.7, 0.5, 1.0] };
                push_text_centered(&mut text_vertices, &addr, cx, iy, 20.0 * m, addr_col);
            }
        } else if self.game_state == GameState::Settings {
            self.push_settings_menu(&mut text_vertices, current_extent);
        }


        // === FPS GÖSTERGESİ / F3 PANELİ (en üstte çizilir) ===
        if self.show_debug_menu && self.game_state == GameState::Playing {
            self.push_debug_panel(&mut text_vertices, current_extent);
        } else if self.settings.show_fps {
            self.push_fps_overlay(&mut text_vertices, current_extent);
        }
        let _ = GameMode::Survival;
        let _ = ChunkSpeed::Medium;
        text_vertices
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_stats_measure_fps_and_lows() {
        let mut stats = FrameStats::default();
        let start = Instant::now();
        let mut t = start;
        // 99 hızlı (5 ms) + 1 yavaş (50 ms) kare
        for i in 0..100 {
            let dt = if i == 50 { 0.050 } else { 0.005 };
            t += Duration::from_secs_f32(dt);
            stats.record(dt, t);
        }
        stats.record(0.005, t + Duration::from_secs(1));
        assert!(stats.fps > 100.0 && stats.fps < 220.0, "fps {}", stats.fps);
        // 101 örneğin %1'i → en yavaş 2 kare: (50 + 5) / 2 ms → ~36 FPS
        assert!(stats.low_1_fps > 30.0 && stats.low_1_fps < 40.0, "low {}", stats.low_1_fps);
    }

    #[test]
    fn menu_layout_fits_common_resolutions() {
        for (w, h) in [(1280, 720), (1920, 1080), (2560, 1440), (2560, 1080), (1366, 768), (800, 600)] {
            let e = vk::Extent2D { width: w, height: h };
            let m = menu_scale(e);
            assert!(menu_button_y(e, 4) + 26.0 * m <= h as f32, "{w}x{h} main menu");
            assert!(settings_row_y(e, SETTING_ROWS.len()) + 30.0 * m <= h as f32, "{w}x{h} settings");
            assert!(settings_title_y(e) >= 0.0);
            // Tıklama alanları çakışmaz
            for i in 0..SETTING_ROWS.len() {
                let y = settings_row_y(e, i) + 8.0 * m;
                assert_eq!(settings_row_at(e, y), Some(i));
            }
            for i in 0..5 {
                let y = menu_button_y(e, i) + 10.0 * m;
                assert_eq!(menu_button_at(e, y, 5), Some(i));
            }
        }
    }

    #[test]
    fn turkish_glyphs_map_to_font_cells() {
        assert_eq!(glyph_index('A'), 65);
        assert_eq!(glyph_index('Ş'), 136);
        assert_eq!(glyph_index('ı'), 133);
        assert_eq!(glyph_index('°'), 176);
        assert_eq!(glyph_index('€'), 63);
    }
}
