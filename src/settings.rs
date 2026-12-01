// ============================================================================
//  GRAFİK / OYUN AYARLARI
// ----------------------------------------------------------------------------
//  Görüş (chunk) mesafesi, dikey chunk mesafesi, chunk yükleme hızı, VSync,
//  FPS sınırı ve FPS göstergesi. Ayarlar `ayarlar.txt` dosyasında basit
//  `anahtar=değer` satırları olarak saklanır; bozuk/eksik satırlar varsayılana
//  döner (dosya elle düzenlenebilir).
// ============================================================================

use std::fmt::Write as _;

pub const SETTINGS_FILE: &str = "ayarlar.txt";

/// Yatay görüş mesafesi sınırları (chunk yarıçapı).
pub const MIN_RENDER_DISTANCE: i32 = 2;
pub const MAX_RENDER_DISTANCE: i32 = 24;
/// Dikey görüş mesafesi sınırları (oyuncunun altı/üstü, chunk).
pub const MIN_VERTICAL_DISTANCE: i32 = 2;
pub const MAX_VERTICAL_DISTANCE: i32 = 12;
/// Fare hassasiyeti aralığı (yüzde).
pub const MIN_MOUSE_SENSITIVITY: u32 = 20;
pub const MAX_MOUSE_SENSITIVITY: u32 = 300;

/// Seçilebilir FPS sınırları (0 = sınırsız).
pub const FPS_LIMITS: [u32; 8] = [0, 30, 60, 75, 120, 144, 165, 240];

/// Chunk üretim/örme hızı: aynı anda arka planda kaç iş çalışabileceğini belirler.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ChunkSpeed {
    /// Çekirdek başına az iş — en akıcı FPS, dünya daha yavaş yüklenir.
    Low,
    /// Dengeli varsayılan.
    Medium,
    /// En hızlı yükleme — yüklenirken FPS'te kısa düşüşler olabilir.
    High,
}

impl ChunkSpeed {
    pub fn label(self) -> &'static str {
        match self {
            ChunkSpeed::Low => "DUSUK",
            ChunkSpeed::Medium => "ORTA",
            ChunkSpeed::High => "YUKSEK",
        }
    }

    fn key(self) -> &'static str {
        match self {
            ChunkSpeed::Low => "dusuk",
            ChunkSpeed::Medium => "orta",
            ChunkSpeed::High => "yuksek",
        }
    }

    fn from_key(value: &str) -> Option<Self> {
        match value {
            "dusuk" | "low" => Some(ChunkSpeed::Low),
            "orta" | "medium" => Some(ChunkSpeed::Medium),
            "yuksek" | "high" => Some(ChunkSpeed::High),
            _ => None,
        }
    }

    pub fn next(self) -> Self {
        match self {
            ChunkSpeed::Low => ChunkSpeed::Medium,
            ChunkSpeed::Medium => ChunkSpeed::High,
            ChunkSpeed::High => ChunkSpeed::Low,
        }
    }

    pub fn prev(self) -> Self {
        match self {
            ChunkSpeed::Low => ChunkSpeed::High,
            ChunkSpeed::Medium => ChunkSpeed::Low,
            ChunkSpeed::High => ChunkSpeed::Medium,
        }
    }

    /// Arka planda aynı anda yürüyebilecek chunk üretim + örme işi sayısı.
    pub fn max_jobs_in_flight(self, worker_threads: usize) -> usize {
        let threads = worker_threads.max(1);
        match self {
            ChunkSpeed::Low => threads.max(2),
            ChunkSpeed::Medium => (threads * 2).max(4),
            ChunkSpeed::High => (threads * 4).max(8),
        }
    }

    /// Bir karede GPU'ya yüklenebilecek en fazla mesh baytı (kare süresini korur).
    pub fn upload_budget_bytes(self) -> usize {
        // Not: kare başı staging alanı 16 MB (vulkan/frame.rs) — YÜKSEK bunu aşmaz.
        match self {
            ChunkSpeed::Low => 2 << 20,
            ChunkSpeed::Medium => 6 << 20,
            ChunkSpeed::High => 16 << 20,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// Yatay görüş mesafesi (chunk yarıçapı, dairesel).
    pub render_distance: i32,
    /// Dikey görüş mesafesi (oyuncu chunk'ının altı ve üstü).
    pub vertical_distance: i32,
    pub chunk_speed: ChunkSpeed,
    /// Kapalıyken FPS ekran yenileme hızına kilitlenmez (IMMEDIATE/MAILBOX).
    pub vsync: bool,
    /// 0 = sınırsız; aksi halde hedef kare hızı.
    pub fps_limit: u32,
    pub show_fps: bool,
    /// Görüş alanı (derece).
    pub fov: f32,
    pub music: bool,
    /// Efekt ses seviyesi (0-100).
    pub sfx_volume: u32,
    /// Fare hassasiyeti (yüzde; 100 = eski sabit değer).
    pub mouse_sensitivity: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            // Eski sabit görüş alanına (13x13 kare, dikey ±4) denk; menüden artırılabilir
            render_distance: 7,
            vertical_distance: 4,
            chunk_speed: ChunkSpeed::Medium,
            vsync: false,
            fps_limit: 0,
            show_fps: true,
            fov: 90.0,
            music: true,
            sfx_volume: 80,
            mouse_sensitivity: 100,
        }
    }
}

impl Settings {
    /// `ayarlar.txt` dosyasını okur; yoksa varsayılanları döndürür.
    pub fn load() -> Self {
        match std::fs::read_to_string(SETTINGS_FILE) {
            Ok(text) => Self::parse(&text),
            Err(_) => Self::default(),
        }
    }

    pub fn parse(text: &str) -> Self {
        let mut settings = Self::default();
        for line in text.lines() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else { continue };
            let key = key.trim();
            let value = value.trim();
            match key {
                "gorus_mesafesi" => {
                    if let Ok(v) = value.parse::<i32>() {
                        settings.render_distance = v;
                    }
                }
                "dikey_mesafe" => {
                    if let Ok(v) = value.parse::<i32>() {
                        settings.vertical_distance = v;
                    }
                }
                "chunk_hizi" => {
                    if let Some(v) = ChunkSpeed::from_key(value) {
                        settings.chunk_speed = v;
                    }
                }
                "vsync" => settings.vsync = parse_bool(value).unwrap_or(settings.vsync),
                "fps_siniri" => {
                    if let Ok(v) = value.parse::<u32>() {
                        settings.fps_limit = v;
                    }
                }
                "fps_goster" => settings.show_fps = parse_bool(value).unwrap_or(settings.show_fps),
                "gorus_acisi" => {
                    if let Ok(v) = value.parse::<f32>() {
                        settings.fov = v;
                    }
                }
                "muzik" => settings.music = parse_bool(value).unwrap_or(settings.music),
                "efekt_sesi" => {
                    if let Ok(v) = value.parse::<u32>() {
                        settings.sfx_volume = v;
                    }
                }
                "fare_hassasiyeti" => {
                    if let Ok(v) = value.parse::<u32>() {
                        settings.mouse_sensitivity = v;
                    }
                }
                _ => {}
            }
        }
        settings.sanitize();
        settings
    }

    /// Değerleri geçerli aralıklara sıkıştırır.
    pub fn sanitize(&mut self) {
        self.render_distance = self.render_distance.clamp(MIN_RENDER_DISTANCE, MAX_RENDER_DISTANCE);
        self.vertical_distance = self.vertical_distance.clamp(MIN_VERTICAL_DISTANCE, MAX_VERTICAL_DISTANCE);
        if self.fps_limit != 0 {
            self.fps_limit = self.fps_limit.clamp(15, 1000);
        }
        if !self.fov.is_finite() {
            self.fov = 90.0;
        }
        self.fov = self.fov.clamp(60.0, 110.0).round();
        self.sfx_volume = self.sfx_volume.min(100);
        self.mouse_sensitivity = self.mouse_sensitivity.clamp(MIN_MOUSE_SENSITIVITY, MAX_MOUSE_SENSITIVITY);
    }

    /// Fare hareketinin piksel başına derece karşılığı.
    pub fn look_sensitivity(&self) -> f32 {
        0.1 * self.mouse_sensitivity as f32 / 100.0
    }

    pub fn serialize(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "# Project M ayarlari (oyun icinden degistirilebilir)");
        let _ = writeln!(out, "gorus_mesafesi={}", self.render_distance);
        let _ = writeln!(out, "dikey_mesafe={}", self.vertical_distance);
        let _ = writeln!(out, "chunk_hizi={}", self.chunk_speed.key());
        let _ = writeln!(out, "vsync={}", if self.vsync { "acik" } else { "kapali" });
        let _ = writeln!(out, "fps_siniri={}", self.fps_limit);
        let _ = writeln!(out, "fps_goster={}", if self.show_fps { "acik" } else { "kapali" });
        let _ = writeln!(out, "gorus_acisi={}", self.fov as i32);
        let _ = writeln!(out, "muzik={}", if self.music { "acik" } else { "kapali" });
        let _ = writeln!(out, "efekt_sesi={}", self.sfx_volume);
        let _ = writeln!(out, "fare_hassasiyeti={}", self.mouse_sensitivity);
        out
    }

    pub fn save(&self) {
        let tmp = format!("{SETTINGS_FILE}.tmp");
        if std::fs::write(&tmp, self.serialize()).is_ok() {
            if std::fs::rename(&tmp, SETTINGS_FILE).is_err() {
                let _ = std::fs::write(SETTINGS_FILE, self.serialize());
                let _ = std::fs::remove_file(&tmp);
            }
        }
    }

    /// FPS sınırı listesinde bir sonraki/önceki değere geçer.
    pub fn step_fps_limit(&mut self, forward: bool) {
        let idx = FPS_LIMITS.iter().position(|&v| v == self.fps_limit).unwrap_or(0);
        let len = FPS_LIMITS.len();
        let next = if forward { (idx + 1) % len } else { (idx + len - 1) % len };
        self.fps_limit = FPS_LIMITS[next];
    }

    pub fn fps_limit_label(&self) -> String {
        if self.fps_limit == 0 {
            "SINIRSIZ".to_string()
        } else {
            format!("{}", self.fps_limit)
        }
    }
}

fn parse_bool(value: &str) -> Option<bool> {
    match value.to_ascii_lowercase().as_str() {
        "1" | "true" | "acik" | "evet" | "on" => Some(true),
        "0" | "false" | "kapali" | "hayir" | "off" => Some(false),
        _ => None,
    }
}

// ============================================================================
//  CHUNK ALANI YARDIMCILARI
// ----------------------------------------------------------------------------
//  Görüş mesafesi dairesel (yatay) + dikey bant olarak tanımlanır. Üretim alanı
//  çizim alanından 1 chunk geniştir (kenar chunk'larının yüz elemesi için komşu
//  verisi hazır olsun); tutma alanı ise ileri-geri gidişte sürekli sil/üret
//  döngüsü olmasın diye birkaç chunk daha geniştir (histerezis).
// ============================================================================

/// Dünyanın dikey chunk sınırları (z = -128 .. 384 blok).
pub const WORLD_MIN_CHUNK_Z: i32 = -8;
pub const WORLD_MAX_CHUNK_Z: i32 = 23;

#[inline]
pub fn horizontal_in_radius(dx: i32, dy: i32, radius: i32) -> bool {
    // +0.5: kare köşelerini yumuşak kırpar, eksenler boyunca tam yarıçap korunur
    let r = radius as f32 + 0.5;
    ((dx * dx + dy * dy) as f32) <= r * r
}

/// Oyuncuya yakından uzağa sıralı (dx, dy, dz) ofset listesi.
pub fn sorted_offsets(radius: i32, vertical: i32) -> Vec<(i32, i32, i32)> {
    let mut offsets = Vec::new();
    for dz in -vertical..=vertical {
        for dy in -radius..=radius {
            for dx in -radius..=radius {
                if horizontal_in_radius(dx, dy, radius) {
                    offsets.push((dx, dy, dz));
                }
            }
        }
    }
    offsets.sort_by_key(|&(dx, dy, dz)| {
        // Dikey mesafe biraz daha ağır: önce oyuncunun bulunduğu katman dolsun
        dx * dx + dy * dy + dz * dz * 2
    });
    offsets
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_roundtrip() {
        let mut s = Settings::default();
        s.render_distance = 12;
        s.vertical_distance = 7;
        s.chunk_speed = ChunkSpeed::High;
        s.vsync = true;
        s.fps_limit = 144;
        s.show_fps = false;
        s.fov = 100.0;
        s.music = false;
        s.sfx_volume = 35;
        let parsed = Settings::parse(&s.serialize());
        assert_eq!(parsed, s);
    }

    #[test]
    fn settings_parse_clamps_and_ignores_garbage() {
        let s = Settings::parse("gorus_mesafesi=999\ndikey_mesafe=-4\nvsync=belki\nbozuk satir\nfps_siniri=5\n");
        assert_eq!(s.render_distance, MAX_RENDER_DISTANCE);
        assert_eq!(s.vertical_distance, MIN_VERTICAL_DISTANCE);
        assert!(!s.vsync); // geçersiz değer → varsayılan
        assert_eq!(s.fps_limit, 15);
    }

    #[test]
    fn mouse_sensitivity_is_saved_and_clamped() {
        let mut s = Settings::default();
        assert_eq!(s.mouse_sensitivity, 100);
        assert!((s.look_sensitivity() - 0.1).abs() < 1e-6, "varsayılan eski sabit hız");
        s.mouse_sensitivity = 150;
        assert_eq!(Settings::parse(&s.serialize()).mouse_sensitivity, 150);
        assert_eq!(Settings::parse("fare_hassasiyeti=5000").mouse_sensitivity, MAX_MOUSE_SENSITIVITY);
        assert_eq!(Settings::parse("fare_hassasiyeti=1").mouse_sensitivity, MIN_MOUSE_SENSITIVITY);
    }

    #[test]
    fn fps_limit_steps_wrap() {
        let mut s = Settings::default();
        assert_eq!(s.fps_limit, 0);
        s.step_fps_limit(false);
        assert_eq!(s.fps_limit, *FPS_LIMITS.last().unwrap());
        s.step_fps_limit(true);
        assert_eq!(s.fps_limit, 0);
        s.step_fps_limit(true);
        assert_eq!(s.fps_limit, 30);
    }

    #[test]
    fn offsets_are_sorted_and_circular() {
        let offsets = sorted_offsets(4, 1);
        assert_eq!(offsets[0], (0, 0, 0));
        assert!(offsets.iter().all(|&(dx, dy, _)| horizontal_in_radius(dx, dy, 4)));
        assert!(!offsets.contains(&(4, 4, 0))); // köşe kırpıldı
        assert!(offsets.contains(&(4, 0, 0))); // eksen boyunca tam yarıçap
        let keys: Vec<i32> = offsets.iter().map(|&(x, y, z)| x * x + y * y + z * z * 2).collect();
        assert!(keys.windows(2).all(|w| w[0] <= w[1]));
    }
}
