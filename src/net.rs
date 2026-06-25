// ============================================================================
//  CO-OP AĞ KATMANI (v0.2.1) — host-yetkili (listen server)
// ----------------------------------------------------------------------------
//  Host dünyayı çalıştırır + aynı zamanda sunucudur; client'lar ona bağlanır.
//  Saf TAŞIMA katmanı: bağlantı, çerçeveleme (length-prefixed bincode), thread'ler
//  ve gelen mesaj kuyruğu burada. Asıl OYUN MANTIĞI (kimi nasıl uygulayacağı)
//  app tarafında, ana döngüde inbox'tan okunarak işlenir.
//
//  Çerçeve: [u32 little-endian uzunluk][bincode(NetMessage)].
// ============================================================================

use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;

/// Ağ üzerinden gidip gelen mesajlar. (Aşamalı: chunk aktarımı, varlık senkronu,
/// sohbet vb. ilerleyen adımlarda eklenecek.)
#[derive(Serialize, Deserialize, Clone, Debug)]
pub enum NetMessage {
    /// client → host: katılma (isim)
    Hello { name: String },
    /// host → client: kabul — atanan oyuncu id'si + dünya seed'i
    Welcome { player_id: u32, seed: u32 },
    /// oyuncu konum/yön + animasyon güncellemesi (avatar senkronu).
    /// arm_swing: kır/atak/koy vuruş animasyonu (0=boş, >0 vuruyor). sneak: çömelme.
    PlayerUpdate { id: u32, x: f32, y: f32, z: f32, yaw: f32, pitch: f32, arm_swing: f32, sneak: bool },
    /// oyuncu ayrıldı
    PlayerLeft { id: u32 },
    /// blok değişikliği (koy/kır) — host-yetkili yayılır
    BlockChange { x: i32, y: i32, z: i32, block: u32 },
    /// client → host: dünya yüklendi, host'un dünyasını iste
    RequestWorld,
    /// host → client: host'un yüklü chunk'larının verisi (cx,cy,cz, RLE-kodlu bloklar).
    /// Her chunk 4096 blok; RLE çiftleri (tekrar_sayısı, blok_id) — katmanlı/tekdüze
    /// voxel verisinde muazzam küçülme (tek-blok chunk: 16KB → 8 byte).
    WorldChunks { chunks: Vec<(i32, i32, i32, Vec<(u32, u32)>)> },
    /// host → client: tüm varlık durumları
    /// (id, tür[0=Echo,1=Snare,2=Taint], x, y, z, vx, vy, move_phase, anim)
    EntityStates { entities: Vec<(u32, u8, f32, f32, f32, f32, f32, f32, f32)> },
    /// client → host: bir varlığa saldırı (host-yetkili hasar uygular)
    AttackEntity { id: u32, dmg: f32 },
    /// host → client: bir yaratık bir oyuncuya vurdu (yalnızca target_id == kendi id'si
    /// olan client hasarı+geri itmeyi yerel uygular). Host kendi vuruşunu yerel uygular,
    /// bunu yollamaz → yalnızca uzak oyuncular için.
    EntityHitPlayer { target_id: u32, damage: f32, knockback: [f32; 3] },
    /// client → host: oyuncunun istediği ad (Welcome'dan sonra kendi id'siyle yollar).
    /// Host adı benzersizleştirir (aynı isim varsa sonuna (1),(2)...) ve roster yayar.
    PlayerInfo { id: u32, name: String },
    /// host → client: tüm oyuncuların (host dahil) id→ad listesi (isim etiketleri için).
    PlayerRoster { entries: Vec<(u32, String)> },
    /// sohbet mesajı (id = gönderen). Host alıp herkese yayar (gönderen dahil → echo).
    Chat { id: u32, text: String },
    /// host → client: yere düşen ağ eşyalarının durumu (yaratık ganimeti).
    /// (id, blok_id, x, y, z) — client render eder; toplama host-yetkilidir.
    DroppedItemStates { items: Vec<(u32, u32, f32, f32, f32)> },
    /// host → client: bir oyuncuya eşya ver (yere düşen eşyayı uzak oyuncu topladı).
    /// Yalnızca target_id == kendi id'si olan client envanterine ekler.
    GiveItem { target_id: u32, block_id: u32, count: u32 },
    /// oyuncudan oyuncuya vuruş (PvP). Saldıran yollar; host herkese relay'ler;
    /// yalnızca target_id == kendi id'si olan oyuncu hasarı+geri itmeyi uygular.
    PlayerHit { target_id: u32, damage: f32, knockback: [f32; 3] },
}

/// Host veya client bağlantısı. Saf taşıma — mantık app'te.
pub struct Net {
    pub is_host: bool,
    /// host: bağlı tüm client soketleri; client: [host soketi]
    streams: Arc<Mutex<Vec<TcpStream>>>,
    /// ağdan gelen mesajların kuyruğu (ana döngü her kare boşaltır)
    pub inbox: Receiver<NetMessage>,
    /// host için dinlenen port (relay modunda 0 — doğrudan dinleme yok)
    pub port: u16,
    /// kapatma bayrağı (accept döngüsünü durdurur)
    shutdown: Arc<AtomicBool>,
    /// relay modunda host'un kontrol kanalı (PEER bildirimleri buradan gelir).
    /// shutdown'da kapatılınca kontrol-okuma thread'i uyanıp biter. Doğrudan modda None.
    relay_control: Option<TcpStream>,
}

const MAX_MSG: usize = 64 * 1024 * 1024; // 64 MB güvenlik kıskacı

fn write_msg(stream: &mut TcpStream, msg: &NetMessage) -> std::io::Result<()> {
    let bytes = bincode::serialize(msg)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
    let len = bytes.len() as u32;
    stream.write_all(&len.to_le_bytes())?;
    stream.write_all(&bytes)?;
    Ok(())
}

/// Bir soketten '\n'e kadar tek bir metin satırı okur (relay el sıkışması). Trimlenmiş döner.
/// Tek-byte read_exact ile okur → satırdan sonraki ikili veriyi (oyun protokolü) yutmaz.
fn read_line_net(stream: &mut TcpStream) -> std::io::Result<String> {
    let mut buf = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        stream.read_exact(&mut byte)?;
        if byte[0] == b'\n' {
            break;
        }
        buf.push(byte[0]);
        if buf.len() > 256 {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "satır çok uzun"));
        }
    }
    Ok(String::from_utf8_lossy(&buf).trim().to_string())
}

fn read_msg(stream: &mut TcpStream) -> std::io::Result<NetMessage> {
    let mut len_buf = [0u8; 4];
    stream.read_exact(&mut len_buf)?;
    let len = u32::from_le_bytes(len_buf) as usize;
    if len > MAX_MSG {
        return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "mesaj çok büyük"));
    }
    let mut buf = vec![0u8; len];
    stream.read_exact(&mut buf)?;
    bincode::deserialize(&buf)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))
}

/// Bir soketten sürekli okuyup gelen mesajları kuyruğa iter. Bağlantı kopunca biter.
/// peer_id Some ise (host tarafındaki bir client) kopuşta PlayerLeft bildirir.
fn reader_loop(mut stream: TcpStream, tx: Sender<NetMessage>, peer_id: Option<u32>) {
    loop {
        match read_msg(&mut stream) {
            Ok(msg) => {
                if tx.send(msg).is_err() {
                    break; // ana taraf kapandı
                }
            }
            Err(_) => break, // bağlantı koptu / hatalı veri
        }
    }
    // Bağlantı koptu: host'a bu client'ın ayrıldığını bildir (avatarı silinsin)
    if let Some(id) = peer_id {
        let _ = tx.send(NetMessage::PlayerLeft { id });
    }
}

impl Net {
    /// Host ol: porta bağlan ve client kabul etmeye başla. Katılan her client'a
    /// Welcome (id + seed) gönderilir.
    pub fn host(port: u16, seed: u32) -> std::io::Result<Net> {
        let listener = TcpListener::bind(("0.0.0.0", port))?;
        let (tx, rx) = mpsc::channel();
        let streams: Arc<Mutex<Vec<TcpStream>>> = Arc::new(Mutex::new(Vec::new()));
        let streams_accept = streams.clone();
        let shutdown = Arc::new(AtomicBool::new(false));
        let shutdown_accept = shutdown.clone();

        thread::spawn(move || {
            let mut next_id: u32 = 1;
            for incoming in listener.incoming() {
                if shutdown_accept.load(Ordering::Relaxed) {
                    break; // kapatıldı
                }
                let mut stream = match incoming {
                    Ok(s) => s,
                    Err(_) => continue,
                };
                let _ = stream.set_nodelay(true);
                let id = next_id;
                next_id += 1;

                // Kabul: önce Welcome
                if write_msg(&mut stream, &NetMessage::Welcome { player_id: id, seed }).is_err() {
                    continue;
                }
                // Yayın listesine ekle
                if let Ok(clone) = stream.try_clone() {
                    streams_accept.lock().unwrap().push(clone);
                }
                // Bu client'ı okumaya başla (kopuşta PlayerLeft için id ver)
                let txc = tx.clone();
                thread::spawn(move || reader_loop(stream, txc, Some(id)));
            }
        });

        Ok(Net { is_host: true, streams, inbox: rx, port, shutdown, relay_control: None })
    }

    /// Bir host'a bağlan (addr = "ip:port"). Bağlanır bağlanmaz Hello yollar;
    /// host'tan gelen Welcome inbox'a düşer.
    pub fn join(addr: &str) -> std::io::Result<Net> {
        let mut stream = TcpStream::connect(addr)?;
        let _ = stream.set_nodelay(true);
        write_msg(&mut stream, &NetMessage::Hello { name: "Oyuncu".into() })?;

        let (tx, rx) = mpsc::channel();
        let send_clone = stream.try_clone()?;
        let streams = Arc::new(Mutex::new(vec![send_clone]));
        thread::spawn(move || reader_loop(stream, tx, None));

        Ok(Net { is_host: false, streams, inbox: rx, port: 0, shutdown: Arc::new(AtomicBool::new(false)), relay_control: None })
    }

    /// RELAY üzerinden host ol: relay'e GİDEN bir kontrol bağlantısı kur (NAT/firewall
    /// sorununu çözer), relay bir KOD üretip döner. Relay her yeni client için kontrol
    /// kanalından `PEER <token>` bildirir; buna karşılık relay'e yeni bir VERİ bağlantısı
    /// açıp client'ı normal bir client gibi (Welcome + reader_loop) bağlarız. Oyun
    /// protokolü tünelin üstünden değişmeden akar. Dönen String paylaşılacak kod.
    pub fn host_relay(relay_addr: &str, seed: u32) -> std::io::Result<(Net, String)> {
        let mut ctrl = TcpStream::connect(relay_addr)?;
        let _ = ctrl.set_nodelay(true);
        ctrl.write_all(b"HOST\n")?;
        let resp = read_line_net(&mut ctrl)?;
        let code = resp
            .strip_prefix("CODE ")
            .map(|s| s.to_string())
            .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::Other, format!("relay beklenmeyen yanıt: {resp}")))?;

        let (tx, rx) = mpsc::channel();
        let streams: Arc<Mutex<Vec<TcpStream>>> = Arc::new(Mutex::new(Vec::new()));
        let shutdown = Arc::new(AtomicBool::new(false));

        let streams_c = streams.clone();
        let shutdown_c = shutdown.clone();
        let relay_addr_s = relay_addr.to_string();
        let mut ctrl_reader = ctrl.try_clone()?;
        thread::spawn(move || {
            let mut next_id: u32 = 1;
            loop {
                if shutdown_c.load(Ordering::Relaxed) {
                    break;
                }
                let line = match read_line_net(&mut ctrl_reader) {
                    Ok(l) => l,
                    Err(_) => break, // kontrol kanalı koptu (relay/host kapandı)
                };
                if let Some(token) = line.strip_prefix("PEER ") {
                    // Yeni client geldi: relay'e veri bağlantısı aç, ACCEPT <token> yolla
                    let mut data = match TcpStream::connect(&relay_addr_s) {
                        Ok(s) => s,
                        Err(_) => continue,
                    };
                    let _ = data.set_nodelay(true);
                    if data.write_all(format!("ACCEPT {token}\n").as_bytes()).is_err() {
                        continue;
                    }
                    let id = next_id;
                    next_id += 1;
                    if write_msg(&mut data, &NetMessage::Welcome { player_id: id, seed }).is_err() {
                        continue;
                    }
                    if let Ok(clone) = data.try_clone() {
                        streams_c.lock().unwrap().push(clone);
                    }
                    let txc = tx.clone();
                    thread::spawn(move || reader_loop(data, txc, Some(id)));
                }
            }
        });

        Ok((
            Net { is_host: true, streams, inbox: rx, port: 0, shutdown, relay_control: Some(ctrl) },
            code,
        ))
    }

    /// RELAY üzerinden bir koda katıl: relay'e bağlanıp `JOIN <kod>` yolla, `OK` bekle,
    /// sonra tünel canlı → normal join gibi Hello yollayıp reader_loop başlat.
    pub fn join_relay(relay_addr: &str, code: &str) -> std::io::Result<Net> {
        let mut stream = TcpStream::connect(relay_addr)?;
        let _ = stream.set_nodelay(true);
        stream.write_all(format!("JOIN {}\n", code.trim()).as_bytes())?;
        let resp = read_line_net(&mut stream)?;
        if resp != "OK" {
            return Err(std::io::Error::new(std::io::ErrorKind::Other, format!("relay: {resp}")));
        }
        write_msg(&mut stream, &NetMessage::Hello { name: "Oyuncu".into() })?;

        let (tx, rx) = mpsc::channel();
        let send_clone = stream.try_clone()?;
        let streams = Arc::new(Mutex::new(vec![send_clone]));
        thread::spawn(move || reader_loop(stream, tx, None));

        Ok(Net { is_host: false, streams, inbox: rx, port: 0, shutdown: Arc::new(AtomicBool::new(false)), relay_control: None })
    }

    /// Oturumu kapat: accept döngüsünü durdur (host) ve tüm bağlantıları kes.
    /// Net düştükten sonra port serbest kalır, reader thread'leri biter.
    pub fn shutdown(&self) {
        self.shutdown.store(true, Ordering::Relaxed);
        if self.is_host && self.port != 0 {
            // doğrudan host: accept thread'i incoming()'de bloklu — kendine bağlanıp uyandır
            let _ = TcpStream::connect(("127.0.0.1", self.port));
        }
        if let Some(ctrl) = &self.relay_control {
            // relay host: kontrol-okuma thread'i read'de bloklu — kanalı kapatıp uyandır
            let _ = ctrl.shutdown(std::net::Shutdown::Both);
        }
        if let Ok(streams) = self.streams.lock() {
            for s in streams.iter() {
                let _ = s.shutdown(std::net::Shutdown::Both);
            }
        }
    }

    /// Tüm bağlantılara mesaj gönder (host: client'lar; client: host).
    /// Kopan bağlantıları listeden düşürür.
    pub fn send_all(&self, msg: &NetMessage) {
        let mut streams = self.streams.lock().unwrap();
        streams.retain_mut(|s| write_msg(s, msg).is_ok());
    }

    /// Bağlı eş sayısı (host için bağlı client sayısı).
    pub fn peer_count(&self) -> usize {
        self.streams.lock().unwrap().len()
    }
}
