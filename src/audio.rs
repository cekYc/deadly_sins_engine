// ============================================================================
//  SES MOTORU
// ----------------------------------------------------------------------------
//  * Tüm efektler (sounds/*.ogg, tools/assets/generate_sounds.py ile üretilir)
//    exe'ye gömülür ve AÇILIŞTA BİR KEZ çözülüp bellekte tutulur. Eskiden her
//    çalışta OGG yeniden çözülüyordu (adım sesi gibi sık seslerde boşa CPU).
//  * Her efektin birkaç varyasyonu vardır; her çalışta rastgele biri (art arda
//    aynısı değil) ve hafif farklı perde/seviye seçilir → tekrar hissi olmaz.
//  * Efekt seviyesi ve müzik açık/kapalı ayarlardan gelir (ayarlar.txt).
// ============================================================================

use rodio::{Decoder, OutputStream, OutputStreamHandle, Sink, Source};
use std::cell::Cell;
use std::fs::File;
use std::io::BufReader;
use std::sync::Arc;
use std::time::Duration;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum AutomationSoundEvent {
    MechanicalStart,
    CrusherCycle,
    SawStart,
    PumpCycle,
    GeneratorStart,
    LampOn,
}

/// Oyun efekti grupları (her grubun birkaç varyasyonu var).
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Sfx {
    Break,
    Place,
    Step,
    Splash,
    Eat,
}

impl Sfx {
    const ALL: [Sfx; 5] = [Sfx::Break, Sfx::Place, Sfx::Step, Sfx::Splash, Sfx::Eat];

    /// Eski yol tabanlı API ile uyum: "sounds/step.ogg" → Sfx::Step
    pub fn from_path(path: &str) -> Option<Sfx> {
        let name = path.rsplit('/').next().unwrap_or(path);
        let stem = name.split('.').next().unwrap_or(name);
        let base = stem.split('_').next().unwrap_or(stem);
        match base {
            "break" => Some(Sfx::Break),
            "place" => Some(Sfx::Place),
            "step" => Some(Sfx::Step),
            "splash" => Some(Sfx::Splash),
            "eat" => Some(Sfx::Eat),
            _ => None,
        }
    }

    fn index(self) -> usize {
        self as usize
    }

    /// Grup başına karışım seviyesi (sık çalan adım sesi daha kısık).
    fn gain(self) -> f32 {
        match self {
            Sfx::Break => 0.85,
            Sfx::Place => 0.8,
            Sfx::Step => 0.5,
            Sfx::Splash => 0.75,
            Sfx::Eat => 0.8,
        }
    }

    /// Rastgele perde sapması (±).
    fn pitch_spread(self) -> f32 {
        match self {
            Sfx::Step => 0.10,
            Sfx::Splash => 0.08,
            _ => 0.07,
        }
    }

    fn embedded(self) -> &'static [&'static [u8]] {
        match self {
            Sfx::Break => &[
                include_bytes!("../sounds/break_1.ogg"),
                include_bytes!("../sounds/break_2.ogg"),
                include_bytes!("../sounds/break_3.ogg"),
            ],
            Sfx::Place => &[
                include_bytes!("../sounds/place_1.ogg"),
                include_bytes!("../sounds/place_2.ogg"),
                include_bytes!("../sounds/place_3.ogg"),
            ],
            Sfx::Step => &[
                include_bytes!("../sounds/step_1.ogg"),
                include_bytes!("../sounds/step_2.ogg"),
                include_bytes!("../sounds/step_3.ogg"),
                include_bytes!("../sounds/step_4.ogg"),
            ],
            Sfx::Splash => &[
                include_bytes!("../sounds/splash_1.ogg"),
                include_bytes!("../sounds/splash_2.ogg"),
            ],
            Sfx::Eat => &[
                include_bytes!("../sounds/eat_1.ogg"),
                include_bytes!("../sounds/eat_2.ogg"),
            ],
        }
    }
}

impl AutomationSoundEvent {
    fn embedded(self) -> &'static [u8] {
        match self {
            AutomationSoundEvent::MechanicalStart => include_bytes!("../sounds/mech_start.ogg"),
            AutomationSoundEvent::CrusherCycle => include_bytes!("../sounds/crusher.ogg"),
            AutomationSoundEvent::SawStart => include_bytes!("../sounds/saw.ogg"),
            AutomationSoundEvent::PumpCycle => include_bytes!("../sounds/pump.ogg"),
            AutomationSoundEvent::GeneratorStart => include_bytes!("../sounds/generator.ogg"),
            AutomationSoundEvent::LampOn => include_bytes!("../sounds/lamp.ogg"),
        }
    }

    fn gain(self) -> f32 {
        match self {
            AutomationSoundEvent::MechanicalStart => 0.35,
            AutomationSoundEvent::CrusherCycle => 0.4,
            AutomationSoundEvent::SawStart => 0.35,
            AutomationSoundEvent::PumpCycle => 0.35,
            AutomationSoundEvent::GeneratorStart => 0.35,
            AutomationSoundEvent::LampOn => 0.4,
        }
    }

    const ALL: [AutomationSoundEvent; 6] = [
        AutomationSoundEvent::MechanicalStart,
        AutomationSoundEvent::CrusherCycle,
        AutomationSoundEvent::SawStart,
        AutomationSoundEvent::PumpCycle,
        AutomationSoundEvent::GeneratorStart,
        AutomationSoundEvent::LampOn,
    ];
}

/// Bellekte çözülmüş ses (f32 örnekler, araya karışık kanallar).
#[derive(Clone)]
struct Clip {
    samples: Arc<[f32]>,
    channels: u16,
    sample_rate: u32,
}

impl Clip {
    fn decode(bytes: &'static [u8]) -> Option<Clip> {
        let decoder = Decoder::new(std::io::Cursor::new(bytes)).ok()?;
        let channels = decoder.channels();
        let sample_rate = decoder.sample_rate();
        let samples: Vec<f32> = decoder.convert_samples::<f32>().collect();
        if samples.is_empty() || channels == 0 {
            return None;
        }
        Some(Clip { samples: samples.into(), channels, sample_rate })
    }

    fn source(&self) -> ClipSource {
        ClipSource { clip: self.clone(), pos: 0 }
    }
}

/// Paylaşılan örnek dizisinden kopyasız okuyan kaynak.
struct ClipSource {
    clip: Clip,
    pos: usize,
}

impl Iterator for ClipSource {
    type Item = f32;

    fn next(&mut self) -> Option<f32> {
        let v = self.clip.samples.get(self.pos).copied();
        self.pos += 1;
        v
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        let left = self.clip.samples.len().saturating_sub(self.pos);
        (left, Some(left))
    }
}

impl Source for ClipSource {
    fn current_frame_len(&self) -> Option<usize> {
        Some(self.clip.samples.len().saturating_sub(self.pos))
    }

    fn channels(&self) -> u16 {
        self.clip.channels
    }

    fn sample_rate(&self) -> u32 {
        self.clip.sample_rate
    }

    fn total_duration(&self) -> Option<Duration> {
        let frames = self.clip.samples.len() as f64 / self.clip.channels as f64;
        Some(Duration::from_secs_f64(frames / self.clip.sample_rate as f64))
    }
}

/// Müzik kısıklığı: efektlerin arkasında kalsın.
const MUSIC_VOLUME: f32 = 0.5;

pub struct AudioEngine {
    _stream: OutputStream,
    stream_handle: OutputStreamHandle,
    music_sink: Option<Sink>,
    music_enabled: bool,
    sfx_volume: f32,
    sfx: [Vec<Clip>; 5],
    automation: Vec<(AutomationSoundEvent, Clip)>,
    rng: Cell<u64>,
    last_variant: [Cell<usize>; 5],
}

/// Müzik dosyasını çalışma dizininde, sonra exe'nin yanında arar.
fn find_music_file() -> Option<File> {
    if let Ok(file) = File::open("sounds/music.ogg") {
        return Some(file);
    }
    let exe_dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    for dir in [exe_dir.clone(), exe_dir.join(".."), exe_dir.join("../..")] {
        if let Ok(file) = File::open(dir.join("sounds").join("music.ogg")) {
            return Some(file);
        }
    }
    None
}

impl AudioEngine {
    pub fn new() -> Option<Self> {
        match OutputStream::try_default() {
            Ok((stream, stream_handle)) => {
                println!("🎵 Ses Motoru başlatıldı!");

                let mut music_sink = None;
                if let Ok(sink) = Sink::try_new(&stream_handle) {
                    if let Some(file) = find_music_file() {
                        if let Ok(source) = Decoder::new(BufReader::new(file)) {
                            sink.append(source.repeat_infinite());
                            sink.set_volume(MUSIC_VOLUME);
                            music_sink = Some(sink);
                            println!("🎵 Arka plan müziği (sounds/music.ogg) yüklendi ve döngüye alındı.");
                        }
                    }
                }

                let sfx = Sfx::ALL.map(|group| {
                    group
                        .embedded()
                        .iter()
                        .filter_map(|bytes| Clip::decode(bytes))
                        .collect::<Vec<_>>()
                });
                let automation = AutomationSoundEvent::ALL
                    .iter()
                    .filter_map(|&ev| Clip::decode(ev.embedded()).map(|clip| (ev, clip)))
                    .collect();
                let seed = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_nanos() as u64)
                    .unwrap_or(0x9E37_79B9_7F4A_7C15)
                    | 1;

                Some(Self {
                    _stream: stream,
                    stream_handle,
                    music_sink,
                    music_enabled: true,
                    sfx_volume: 0.8,
                    sfx,
                    automation,
                    rng: Cell::new(seed),
                    last_variant: Default::default(),
                })
            }
            Err(e) => {
                println!("⚠️ Ses Motoru başlatılamadı: {}", e);
                None
            }
        }
    }

    /// 0..1 arası xorshift rastgele sayı.
    fn rand(&self) -> f32 {
        let mut x = self.rng.get();
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng.set(x);
        ((x >> 40) as f32) / ((1u64 << 24) as f32)
    }

    /// Bir efekt grubunu çalar (rastgele varyasyon + hafif perde/seviye farkı).
    pub fn play(&self, group: Sfx) {
        let clips = &self.sfx[group.index()];
        if clips.is_empty() || self.sfx_volume <= 0.0 {
            return;
        }
        // Art arda aynı varyasyon gelmesin
        let last = &self.last_variant[group.index()];
        let mut idx = (self.rand() * clips.len() as f32) as usize % clips.len();
        if clips.len() > 1 && idx == last.get() {
            idx = (idx + 1) % clips.len();
        }
        last.set(idx);
        let pitch = 1.0 + (self.rand() - 0.5) * 2.0 * group.pitch_spread();
        let volume = self.sfx_volume * group.gain() * (0.85 + self.rand() * 0.15);
        let source = clips[idx].source().speed(pitch).amplify(volume);
        if let Err(e) = self.stream_handle.play_raw(source) {
            println!("⚠️ Ses çalınamadı ({group:?}): {}", e);
        }
    }

    /// Eski yol tabanlı API (oyun kodu "sounds/step.ogg" gibi yollar kullanır).
    pub fn play_sound(&self, file_path: &str) {
        if let Some(group) = Sfx::from_path(file_path) {
            self.play(group);
            return;
        }
        // Gömülü olmayan (ör. kullanıcı tarafından eklenmiş) dosyayı diskten dene
        if let Ok(file) = File::open(file_path) {
            if let Ok(source) = Decoder::new(BufReader::new(file)) {
                let source = source.convert_samples::<f32>().amplify(self.sfx_volume);
                if let Err(e) = self.stream_handle.play_raw(source) {
                    println!("⚠️ Ses çalınamadı ({}): {}", file_path, e);
                }
            } else {
                println!("⚠️ Ses dosyası çözülemedi: {}", file_path);
            }
        }
    }

    /// Otomasyon olayları için kısa mekanik/elektrik sesleri.
    pub fn play_automation_event(&self, event: AutomationSoundEvent) {
        if self.sfx_volume <= 0.0 {
            return;
        }
        let Some((_, clip)) = self.automation.iter().find(|(ev, _)| *ev == event) else {
            return;
        };
        let pitch = 1.0 + (self.rand() - 0.5) * 0.08;
        let source = clip.source().speed(pitch).amplify(self.sfx_volume * event.gain());
        if let Err(error) = self.stream_handle.play_raw(source) {
            println!("⚠️ Otomasyon sesi çalınamadı ({event:?}): {error}");
        }
    }

    pub fn set_music_enabled(&mut self, enabled: bool) {
        self.music_enabled = enabled;
        if let Some(sink) = &self.music_sink {
            if enabled {
                sink.set_volume(MUSIC_VOLUME);
                sink.play();
            } else {
                // Duraklat: kapalıyken çözme işi de durur (eskiden ses 0'da akmaya devam ediyordu)
                sink.pause();
            }
        }
    }

    pub fn set_sfx_volume(&mut self, volume: f32) {
        self.sfx_volume = volume.clamp(0.0, 1.0);
    }

    pub fn toggle_music(&mut self) {
        let enabled = !self.music_enabled;
        self.set_music_enabled(enabled);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn legacy_paths_map_to_groups() {
        assert_eq!(Sfx::from_path("sounds/step.ogg"), Some(Sfx::Step));
        assert_eq!(Sfx::from_path("sounds/break.ogg"), Some(Sfx::Break));
        assert_eq!(Sfx::from_path("sounds/splash_2.ogg"), Some(Sfx::Splash));
        assert_eq!(Sfx::from_path("eat.ogg"), Some(Sfx::Eat));
        assert_eq!(Sfx::from_path("sounds/music.ogg"), None);
    }

    #[test]
    fn embedded_sounds_decode() {
        for group in Sfx::ALL {
            assert!(!group.embedded().is_empty());
            for bytes in group.embedded() {
                let clip = Clip::decode(bytes).expect("gömülü efekt çözülemedi");
                assert!(clip.samples.len() > 1000);
                assert!(clip.samples.iter().all(|s| s.is_finite() && s.abs() <= 1.0));
            }
        }
        for ev in AutomationSoundEvent::ALL {
            assert!(Clip::decode(ev.embedded()).is_some(), "{ev:?}");
        }
    }

    #[test]
    fn music_file_decodes_as_stereo_loop() {
        let file = File::open("sounds/music.ogg").expect("sounds/music.ogg bulunamadı");
        let decoder = Decoder::new(BufReader::new(file)).expect("müzik çözülemedi");
        assert_eq!(decoder.channels(), 2);
        let duration = decoder.total_duration();
        let first: Vec<f32> = decoder.convert_samples::<f32>().take(44_100 * 2).collect();
        assert_eq!(first.len(), 44_100 * 2);
        assert!(first.iter().any(|s| s.abs() > 0.001), "müziğin başı sessiz olmamalı");
        if let Some(d) = duration {
            assert!(d.as_secs() >= 60, "döngü en az bir dakika olmalı");
        }
    }
}
