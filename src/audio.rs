use rodio::{OutputStream, OutputStreamHandle, Decoder, Sink, Source};
use std::fs::File;
use std::io::BufReader;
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

pub struct AudioEngine {
    _stream: OutputStream,
    stream_handle: OutputStreamHandle,
    music_sink: Option<Sink>,
    is_music_muted: bool,
}

impl AudioEngine {
    pub fn new() -> Option<Self> {
        match OutputStream::try_default() {
            Ok((stream, stream_handle)) => {
                println!("🎵 Ses Motoru başlatıldı!");
                
                let mut music_sink = None;
                if let Ok(sink) = Sink::try_new(&stream_handle) {
                    if let Ok(file) = File::open("sounds/music.ogg") {
                        let buf_reader = BufReader::new(file);
                        if let Ok(source) = Decoder::new(buf_reader) {
                            sink.append(source.repeat_infinite());
                            // Başlangıçta çalmaya başlar
                            music_sink = Some(sink);
                            println!("🎵 Arka plan müziği (sounds/music.ogg) yüklendi ve döngüye alındı.");
                        }
                    }
                }

                Some(Self {
                    _stream: stream,
                    stream_handle,
                    music_sink,
                    is_music_muted: false,
                })
            }
            Err(e) => {
                println!("⚠️ Ses Motoru başlatılamadı: {}", e);
                None
            }
        }
    }

    pub fn play_sound(&self, file_path: &str) {
        let embedded_bytes: Option<&[u8]> = match file_path {
            "sounds/break.ogg" => Some(include_bytes!("../sounds/break.ogg")),
            "sounds/place.ogg" => Some(include_bytes!("../sounds/place.ogg")),
            "sounds/step.ogg" => Some(include_bytes!("../sounds/step.ogg")),
            "sounds/splash.ogg" => Some(include_bytes!("../sounds/splash.ogg")),
            "sounds/eat.ogg" => Some(include_bytes!("../sounds/eat.ogg")),
            _ => None,
        };

        if let Some(data) = embedded_bytes {
            let cursor = std::io::Cursor::new(data);
            if let Ok(source) = Decoder::new(cursor) {
                if let Err(e) = self.stream_handle.play_raw(rodio::Source::convert_samples(source)) {
                    println!("⚠️ Ses çalınamadı ({}): {}", file_path, e);
                }
            } else {
                println!("⚠️ Ses dosyası decodelanamadı: {}", file_path);
            }
        } else {
            // Eğer exe içine gömülü değilse, dosyadan okumayı dene (music.ogg vs. için)
            if let Ok(file) = File::open(file_path) {
                let buf_reader = BufReader::new(file);
                if let Ok(source) = Decoder::new(buf_reader) {
                    if let Err(e) = self.stream_handle.play_raw(rodio::Source::convert_samples(source)) {
                        println!("⚠️ Ses çalınamadı ({}): {}", file_path, e);
                    }
                } else {
                    println!("⚠️ Ses dosyası decodelanamadı: {}", file_path);
                }
            }
        }
    }

    /// Small procedural cues keep automation feedback available even when an
    /// optional sound pack is not installed.
    pub fn play_automation_event(&self, event: AutomationSoundEvent) {
        let (frequency, duration_ms, volume) = match event {
            AutomationSoundEvent::MechanicalStart => (92.0, 180, 0.055),
            AutomationSoundEvent::CrusherCycle => (58.0, 120, 0.085),
            AutomationSoundEvent::SawStart => (176.0, 210, 0.045),
            AutomationSoundEvent::PumpCycle => (124.0, 130, 0.050),
            AutomationSoundEvent::GeneratorStart => (246.0, 160, 0.040),
            AutomationSoundEvent::LampOn => (880.0, 55, 0.025),
        };
        let source = rodio::source::SineWave::new(frequency)
            .take_duration(Duration::from_millis(duration_ms))
            .fade_in(Duration::from_millis(8))
            .amplify(volume);
        if let Err(error) = self.stream_handle.play_raw(source.convert_samples()) {
            println!("⚠️ Otomasyon sesi çalınamadı ({event:?}): {error}");
        }
    }

    pub fn toggle_music(&mut self) {
        self.is_music_muted = !self.is_music_muted;
        if let Some(sink) = &self.music_sink {
            if self.is_music_muted {
                sink.set_volume(0.0);
                println!("🔇 Müzik susturuldu (Arka planda akmaya devam ediyor).");
            } else {
                sink.set_volume(1.0);
                println!("🔊 Müzik açıldı.");
            }
        }
    }
}
