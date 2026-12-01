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
use crate::settings::{
    ChunkSpeed, MAX_MOUSE_SENSITIVITY, MAX_RENDER_DISTANCE, MAX_VERTICAL_DISTANCE, MIN_MOUSE_SENSITIVITY,
    MIN_RENDER_DISTANCE, MIN_VERTICAL_DISTANCE,
};
use crate::vulkan::types::{TextVertex, UniformBufferObject};

use super::VoxelEngineApp;

// ----------------------------------------------------------------------------
//  Yazı çizim yardımcıları (font atlası: 16x16 hücre, 32 px, eşit aralıklı)
// ----------------------------------------------------------------------------

/// Eşit aralıklı fontta karakter genişliği (yazı boyutuna oranla).
pub(crate) const GLYPH_ADVANCE: f32 = 0.55;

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
    // Doğrusal süzmede komşu hücredeki glif sızmasın diye yarım texel içeriden
    let e = 0.5 / 512.0;
    let (u, v) = (u + e, v + e);
    let uw = 32.0 / 512.0 - 2.0 * e;
    let vh = 32.0 / 512.0 - 2.0 * e;
    let params = [0.0; 4]; // mod 0: font glifi
    let v0 = TextVertex { pos_uv: [x, y, u, v], color, params };
    let v1 = TextVertex { pos_uv: [x + size, y, u + uw, v], color, params };
    let v2 = TextVertex { pos_uv: [x, y + size, u, v + vh], color, params };
    let v3 = TextVertex { pos_uv: [x + size, y + size, u + uw, v + vh], color, params };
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
pub(crate) fn push_text_bold(verts: &mut Vec<TextVertex>, s: &str, x: f32, y: f32, size: f32, color: [f32; 4]) {
    let advance = 0.5;
    let off = (size * 0.06).max(1.0).round();
    let bold = (size * 0.035).max(1.0).round();
    let shadow = [0.0, 0.0, 0.0, 0.9 * color[3]];
    push_string_spaced(verts, s, x + off, y + off, size, advance, shadow);
    push_string_spaced(verts, s, x + off + bold, y + off, size, advance, shadow);
    push_string_spaced(verts, s, x, y, size, advance, color);
    push_string_spaced(verts, s, x + bold, y, size, advance, color);
}

pub(crate) fn bold_width(s: &str, size: f32) -> f32 {
    s.chars().count() as f32 * size * 0.5 + (size * 0.035).max(1.0).round()
}

/// Düz renkli dikdörtgen (mod 2).
pub(crate) fn push_rect(verts: &mut Vec<TextVertex>, x: f32, y: f32, w: f32, h: f32, color: [f32; 4]) {
    let params = [2.0, 0.0, 0.0, 0.0];
    let v0 = TextVertex { pos_uv: [x, y, 0.0, 0.0], color, params };
    let v1 = TextVertex { pos_uv: [x + w, y, 0.0, 0.0], color, params };
    let v2 = TextVertex { pos_uv: [x, y + h, 0.0, 0.0], color, params };
    let v3 = TextVertex { pos_uv: [x + w, y + h, 0.0, 0.0], color, params };
    verts.extend_from_slice(&[v0, v1, v2, v2, v1, v3]);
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
    MouseSensitivity,
    Music,
    SfxVolume,
    Back,
}

pub(crate) const SETTING_ROWS: [SettingRow; 11] = [
    SettingRow::RenderDistance,
    SettingRow::VerticalDistance,
    SettingRow::ChunkSpeed,
    SettingRow::VSync,
    SettingRow::FpsLimit,
    SettingRow::ShowFps,
    SettingRow::Fov,
    SettingRow::MouseSensitivity,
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

    fn setting_name(row: SettingRow) -> &'static str {
        match row {
            SettingRow::RenderDistance => "Görüş mesafesi",
            SettingRow::VerticalDistance => "Dikey mesafe",
            SettingRow::ChunkSpeed => "Chunk yükleme hızı",
            SettingRow::VSync => "VSync",
            SettingRow::FpsLimit => "FPS sınırı",
            SettingRow::ShowFps => "FPS göstergesi",
            SettingRow::Fov => "Görüş açısı",
            SettingRow::MouseSensitivity => "Fare hassasiyeti",
            SettingRow::Music => "Müzik",
            SettingRow::SfxVolume => "Efekt sesi",
            SettingRow::Back => "GERİ",
        }
    }

    /// Değer metni ve (kaydırıcı satırları için) 0..1 doluluk.
    fn setting_value(&self, row: SettingRow) -> (String, Option<f32>) {
        let s = &self.settings;
        let frac = |v: f32, lo: f32, hi: f32| Some(((v - lo) / (hi - lo)).clamp(0.0, 1.0));
        match row {
            SettingRow::RenderDistance => (
                format!("{} chunk", s.render_distance),
                frac(s.render_distance as f32, MIN_RENDER_DISTANCE as f32, MAX_RENDER_DISTANCE as f32),
            ),
            SettingRow::VerticalDistance => (
                format!("{} chunk", s.vertical_distance),
                frac(s.vertical_distance as f32, MIN_VERTICAL_DISTANCE as f32, MAX_VERTICAL_DISTANCE as f32),
            ),
            SettingRow::ChunkSpeed => (s.chunk_speed.label().to_string(), None),
            SettingRow::VSync => (on_off(s.vsync).to_string(), None),
            SettingRow::FpsLimit => (s.fps_limit_label(), None),
            SettingRow::ShowFps => (on_off(s.show_fps).to_string(), None),
            SettingRow::Fov => (format!("{}°", s.fov as i32), frac(s.fov, 60.0, 110.0)),
            SettingRow::MouseSensitivity => (
                format!("%{}", s.mouse_sensitivity),
                frac(s.mouse_sensitivity as f32, MIN_MOUSE_SENSITIVITY as f32, MAX_MOUSE_SENSITIVITY as f32),
            ),
            SettingRow::Music => (on_off(s.music).to_string(), None),
            SettingRow::SfxVolume => (format!("%{}", s.sfx_volume), frac(s.sfx_volume as f32, 0.0, 100.0)),
            SettingRow::Back => (String::new(), None),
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
            SettingRow::MouseSensitivity => "Fareyle etrafa bakma hızı. %100 = varsayılan.",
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
            SettingRow::MouseSensitivity => {
                self.settings.mouse_sensitivity = (self.settings.mouse_sensitivity as i32 + 10 * step)
                    .clamp(MIN_MOUSE_SENSITIVITY as i32, MAX_MOUSE_SENSITIVITY as i32) as u32;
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
        use super::ui_draw::{rounded_outline, rounded_rect, Rect};
        let m = menu_scale(extent);
        let w = extent.width as f32;
        let cx = w / 2.0;
        // Satır geometrisi tıklamayla aynı (settings_row_y / settings_row_at)
        let panel_w = (w - 24.0 * m).min(420.0 * m);
        let x0 = cx - panel_w / 2.0;
        let title_y = settings_title_y(extent);
        let hint_y = settings_row_y(extent, SETTING_ROWS.len()) + 6.0 * m;
        let card = Rect::new(x0 - 10.0 * m, (title_y - 6.0 * m).max(0.0), panel_w + 20.0 * m, hint_y + 26.0 * m - (title_y - 6.0 * m).max(0.0));
        super::menu_ui::draw_panel(verts, card, m);
        let title = "AYARLAR";
        let ts = 16.0 * m;
        push_text_bold(verts, title, cx - bold_width(title, ts) / 2.0, title_y + 14.0 * m - ts * 0.53, ts, [0.92, 0.94, 0.98, 1.0]);

        let green = [0.20, 0.72, 0.30, 1.0];
        let dim = [0.36, 0.40, 0.48, 1.0];
        for (i, row) in SETTING_ROWS.iter().enumerate() {
            let y = settings_row_y(extent, i);
            let r = Rect::new(x0, y - 3.0 * m, panel_w, 22.0 * m);
            let selected = i == self.settings_selection;
            let cy = r.y + r.h / 2.0;
            if *row == SettingRow::Back {
                let b = Rect::new(cx - 60.0 * m, r.y, 120.0 * m, r.h);
                let (t, bt) = if selected {
                    ([0.10, 0.115, 0.155, 0.96], [0.065, 0.075, 0.10, 0.96])
                } else {
                    ([0.055, 0.062, 0.085, 0.92], [0.035, 0.040, 0.056, 0.94])
                };
                rounded_rect(verts, b, 6.0 * m, t, bt);
                rounded_outline(verts, b, 6.0 * m, if selected { (1.5 * m).round() } else { 1.0 }, if selected { [0.55, 0.60, 0.70, 1.0] } else { [1.0, 1.0, 1.0, 0.10] });
                let s = 9.0 * m;
                push_text_bold(verts, "GERİ", cx - bold_width("GERİ", s) / 2.0, cy - s * 0.53, s, [0.92, 0.94, 0.98, 1.0]);
                continue;
            }
            let (top, bottom) = if selected {
                ([0.20, 0.72, 0.30, 0.16], [0.20, 0.72, 0.30, 0.10])
            } else {
                ([1.0, 1.0, 1.0, 0.035], [1.0, 1.0, 1.0, 0.02])
            };
            rounded_rect(verts, r, 5.0 * m, top, bottom);
            if selected {
                rounded_outline(verts, r, 5.0 * m, (1.5 * m).round(), [0.20, 0.72, 0.30, 0.85]);
            }
            let size = 8.5 * m;
            let arrow_col = if selected { [0.92, 0.94, 0.98, 1.0] } else { dim };
            push_text_bold(verts, "<", r.x + 7.0 * m, cy - size * 0.53, size, arrow_col);
            push_text_bold(verts, ">", r.right() - 7.0 * m - bold_width(">", size), cy - size * 0.53, size, arrow_col);
            let name = Self::setting_name(*row);
            push_text_bold(verts, name, r.x + 20.0 * m, cy - size * 0.53, size, if selected { [0.92, 0.94, 0.98, 1.0] } else { [0.62, 0.66, 0.74, 1.0] });
            let (value, fill) = self.setting_value(*row);
            let value_col = match value.as_str() {
                "AÇIK" => green,
                "KAPALI" => [1.0, 0.30, 0.22, 1.0],
                _ => [0.92, 0.94, 0.98, 1.0],
            };
            let vx = r.right() - 20.0 * m - bold_width(&value, size);
            push_text_bold(verts, &value, vx, cy - size * 0.53, size, value_col);
            if let Some(f) = fill {
                // değer sütununun solunda, tüm satırlarda aynı hizada kaydırıcı
                let value_col_w = 52.0 * m;
                let track = Rect::new(r.right() - 20.0 * m - value_col_w - 10.0 * m - 80.0 * m, cy - 1.5 * m, 80.0 * m, 3.0 * m);
                rounded_rect(verts, track, track.h / 2.0, [1.0, 1.0, 1.0, 0.10], [1.0, 1.0, 1.0, 0.10]);
                if f > 0.0 {
                    let fr = Rect::new(track.x, track.y, track.w * f, track.h);
                    rounded_rect(verts, fr, track.h / 2.0, green, green);
                }
                let knob = Rect::new(track.x + track.w * f - 3.5 * m, cy - 3.5 * m, 7.0 * m, 7.0 * m);
                rounded_rect(verts, knob, 3.5 * m, [0.92, 0.94, 0.98, 1.0], [0.80, 0.83, 0.88, 1.0]);
            }
        }
        let hint = self.setting_hint(SETTING_ROWS[self.settings_selection]);
        let max_w = panel_w;
        let hint_size = (7.5 * m).min(max_w / (hint.chars().count() as f32 * 0.5));
        push_text_bold(verts, hint, cx - bold_width(hint, hint_size) / 2.0, hint_y + 4.0 * m - hint_size * 0.53, hint_size, [0.45, 0.65, 1.0, 1.0]);
        let keys = "Sol tık: < azalt  > artır    Sağ tık: azalt    Ok tuşları, Enter, Esc";
        let keys_size = (6.5 * m).min(max_w / (keys.chars().count() as f32 * 0.5));
        push_text_bold(verts, keys, cx - bold_width(keys, keys_size) / 2.0, hint_y + 16.0 * m - keys_size * 0.53, keys_size, dim);
    }

    fn push_loading_screen(&self, verts: &mut Vec<TextVertex>, extent: vk::Extent2D) {
        use super::ui_draw::{rounded_rect, Rect};
        let m = menu_scale(extent);
        let cx = extent.width as f32 / 2.0;
        let cy = extent.height as f32 / 2.0;
        let title = "DÜNYA YÜKLENİYOR";
        let ts = 16.0 * m;
        push_text_bold(verts, title, cx - bold_width(title, ts) / 2.0, cy - 30.0 * m - ts * 0.53, ts, [0.92, 0.94, 0.98, 1.0]);
        if !self.world_name.is_empty() {
            let s = 8.0 * m;
            let name = self.world_name.as_str();
            push_text_bold(verts, name, cx - bold_width(name, s) / 2.0, cy - 15.0 * m - s * 0.53, s, [0.62, 0.66, 0.74, 1.0]);
        }
        let (done, target) = self.loading_progress();
        let progress = if target == 0 { 0.0 } else { (done as f32 / target as f32).clamp(0.0, 1.0) };
        let bar = Rect::new(cx - 120.0 * m, cy, 240.0 * m, 6.0 * m);
        rounded_rect(verts, bar, bar.h / 2.0, [1.0, 1.0, 1.0, 0.10], [1.0, 1.0, 1.0, 0.10]);
        if progress > 0.0 {
            let fill = Rect::new(bar.x, bar.y, (bar.w * progress).max(bar.h), bar.h);
            rounded_rect(verts, fill, bar.h / 2.0, [0.30, 0.85, 0.40, 1.0], [0.14, 0.52, 0.20, 1.0]);
        }
        let pct = format!("%{}", (progress * 100.0).round() as i32);
        let ps = 8.0 * m;
        push_text_bold(verts, &pct, cx - bold_width(&pct, ps) / 2.0, cy + 16.0 * m - ps * 0.53, ps, [0.92, 0.94, 0.98, 1.0]);
        // Yüklenirken dönen ipuçları
        const TIPS: [&str; 8] = [
            "Shift + tık eşyaları hotbar, çanta ve sandık arasında hızlıca taşır.",
            "Üretim sonucuna Shift + tıklarsan malzeme bitene kadar üretir.",
            "1-9 tuşları hotbar seçer; envanterde fare altındaki eşyayı o yuvaya koyar.",
            "Fırında yakıt kadar sıcaklık da önemli: ideal bandın dışında kalite düşer.",
            "Işık Taşı çevresindeki lanetli toprağı yavaşça temizler.",
            "Ölünce eşyaların öldüğün yere düşer; ölüm ekranı koordinatı gösterir.",
            "Kışın ekinler büyümez; ilkbaharda en hızlı büyürler.",
            "Yaratıcı envanterde arama kutusu Türkçe harf duyarsızdır (kilic = kılıç).",
        ];
        let secs = self.start_time.map_or(0, |t| t.elapsed().as_secs());
        let tip = format!("İpucu: {}", TIPS[(secs / 4) as usize % TIPS.len()]);
        let max_w = extent.width as f32 - 24.0 * m;
        let tip_size = (7.0 * m).min(max_w / (tip.chars().count() as f32 * 0.5));
        push_text_bold(verts, &tip, cx - bold_width(&tip, tip_size) / 2.0, extent.height as f32 - 22.0 * m - tip_size * 0.53, tip_size, [0.45, 0.65, 1.0, 1.0]);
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
                    "BİYOM: {}",
                    crate::world::terrain::biome_at(self.world_seed, cam.x.floor() as i32, cam.y.floor() as i32)
                        .name()
                        .to_uppercase()
                ),
                [0.75, 1.0, 0.75, 1.0],
            ),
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
        // hotbar üst kenarı (inventory_ui.rs ve ui.frag ile aynı ölçü)
        let start_y = current_extent.height as f32 - slot_size - 10.0 * ui_scale;

        // === HARİTA OVERLAY (v0.2.4): harita elde tutulunca kuşbakışı görünüm ===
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
                            Some(9) => [0.18, 0.40, 0.34, 0.92], // tayga
                            Some(10) => [0.90, 0.93, 0.97, 0.92], // karlı tundra
                            Some(11) => [0.70, 0.66, 0.32, 0.92], // savan
                            Some(12) => [0.30, 0.38, 0.24, 0.92], // bataklık
                            Some(_) => [0.62, 0.42, 0.58, 0.92], // mantar
                            None => [0.05, 0.05, 0.08, 0.85],    // keşfedilmemiş
                        };
                        push_rect(&mut text_vertices, x0 + (dx + view) as f32 * cell, y0 + (dy + view) as f32 * cell, cell, cell, color);
                    }
                }
                // Oyuncu işareti (merkez, kırmızı)
                push_rect(&mut text_vertices, mcx - cell * 0.35, mcy - cell * 0.35, cell * 0.7, cell * 0.7, [1.0, 0.15, 0.1, 1.0]);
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

            // Seçili eşyanın adı: hotbar değişince 3 sn görünür, son saniyede söner
            let selected_block_id = self.inventory.get_selected_block_id();
            let elapsed_time = self.last_slot_change_time.elapsed().as_secs_f32();

            if selected_block_id > 0 && elapsed_time < 3.0 && !self.inventory.is_open {
                let name = crate::blocks::def(selected_block_id).name;
                let size = 9.0 * ui_scale;
                let alpha = if elapsed_time > 2.0 { 3.0 - elapsed_time } else { 1.0 };
                let w = bold_width(name, size);
                let cx = current_extent.width as f32 / 2.0;
                // sıcaklık/oksijen satırının (start_y - 36·ölçek) üstünde
                let pill_h = size + 3.0 * ui_scale;
                let pill = super::ui_draw::Rect::new(cx - w / 2.0 - 6.0 * ui_scale, start_y - 40.0 * ui_scale - pill_h, w + 12.0 * ui_scale, pill_h);
                super::ui_draw::rounded_rect(&mut text_vertices, pill, pill.h / 2.0, [0.05, 0.06, 0.09, 0.55 * alpha], [0.03, 0.04, 0.06, 0.62 * alpha]);
                let text_y = pill.y + pill_h / 2.0 - size * 0.53;
                push_text_bold(&mut text_vertices, name, cx - w / 2.0, text_y, size, [0.96, 0.97, 1.0, alpha]);
            }

            // Hotbar ya da açık envanter penceresi (inventory_ui.rs) — en üstte çizilir
            self.push_inventory_ui(&mut text_vertices, current_extent);
            // Ölüm ekranı (death.rs + menu_ui.rs)
            if self.death.is_some() {
                self.push_menu_ui(&mut text_vertices, current_extent);
            }
        } else if self.game_state == GameState::Loading {
            self.push_loading_screen(&mut text_vertices, current_extent);
        } else if matches!(
            self.game_state,
            GameState::MainMenu
                | GameState::WorldSelect
                | GameState::WorldCreate
                | GameState::JoinInput
                | GameState::NicknameInput
                | GameState::PauseMenu
        ) {
            // Menüler: menu_ui.rs (çizim ve tıklama aynı yerleşimden)
            self.push_menu_ui(&mut text_vertices, current_extent);
        } else if self.game_state == GameState::Settings {
            self.push_settings_menu(&mut text_vertices, current_extent);
        }


        // === BİLDİRİMLER (tüm ekranlarda, pencere ve menülerin üstünde) ===
        self.push_notices(&mut text_vertices, current_extent);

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
            assert!(settings_row_y(e, SETTING_ROWS.len()) + 30.0 * m <= h as f32, "{w}x{h} settings");
            assert!(settings_title_y(e) >= 0.0);
            // Tıklama alanları çakışmaz
            for i in 0..SETTING_ROWS.len() {
                let y = settings_row_y(e, i) + 8.0 * m;
                assert_eq!(settings_row_at(e, y), Some(i));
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
