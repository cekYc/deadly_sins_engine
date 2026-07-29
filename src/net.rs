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

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Eq, PartialEq)]
pub struct NetItemStack {
    pub block_id: u32,
    pub count: u32,
    pub data: u32,
}

/// Host-authored gameplay snapshot for one loaded automation block.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct AutomationState {
    pub x: i32,
    pub y: i32,
    pub z: i32,
    pub block_id: u32,
    pub running: bool,
    pub rpm: f32,
    pub direction: i8,
    pub produced: f32,
    pub consumed: f32,
    pub capacity: f32,
    pub progress: f32,
    pub error: u8,
    pub input: Option<NetItemStack>,
    pub output: Option<NetItemStack>,
    pub lamp_lit: bool,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Eq, PartialEq)]
pub enum MachineInventoryAction {
    DepositInput(NetItemStack),
    TakeInput { count: u32 },
    TakeOutput { count: u32 },
}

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
    /// client → host intent. Host validates range/state and publishes the
    /// resulting authoritative [`BlockChange`].
    BlockEditRequest {
        player_id: u32,
        x: i32,
        y: i32,
        z: i32,
        block: u32,
    },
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
    /// data: eşyanın dayanıklılık/kalite verisi (v0.2.2).
    GiveItem { target_id: u32, block_id: u32, count: u32, data: u32 },
    /// oyuncudan oyuncuya vuruş (PvP). Saldıran yollar; host herkese relay'ler;
    /// yalnızca target_id == kendi id'si olan oyuncu hasarı+geri itmeyi uygular.
    PlayerHit { target_id: u32, damage: f32, knockback: [f32; 3] },
    /// Host → client: changed automation gameplay states at 5 Hz, or a full
    /// snapshot after joining. Graph internals are deliberately not sent.
    AutomationStates {
        sequence: u64,
        full: bool,
        states: Vec<AutomationState>,
    },
    /// client → host machine inventory intent. Only the host mutates the
    /// machine; withdrawals return through [`GiveItem`].
    MachineInventoryRequest {
        player_id: u32,
        x: i32,
        y: i32,
        z: i32,
        action: MachineInventoryAction,
    },
}

/// Host veya client bağlantısı. Saf taşıma — mantık app'te.
pub struct Net {
    pub is_host: bool,
    /// host: bağlı tüm client soketleri; client: [host soketi]
    streams: Arc<Mutex<Vec<TcpStream>>>,
    /// ağdan gelen mesajların kuyruğu (ana döngü her kare boşaltır)
    pub inbox: Receiver<NetMessage>,
    /// host için dinlenen port (client tarafında 0 — dinlemez)
    pub port: u16,
    /// kapatma bayrağı (accept döngüsünü durdurur)
    shutdown: Arc<AtomicBool>,
}

/// Bu makinenin LAN IPv4'ü (internet rotasının kaynak adresi). Ağ trafiği ÜRETMEZ —
/// UDP soketine hedef atamak yerel yönlendirme tablosundan kaynak adresi seçer, anında döner.
/// Host paylaştığında aynı ağdaki arkadaşların yazacağı adresi göstermek için kullanılır.
pub fn local_ipv4() -> Option<String> {
    use std::net::{IpAddr, UdpSocket};
    let sock = UdpSocket::bind("0.0.0.0:0").ok()?;
    sock.connect("8.8.8.8:80").ok()?;
    match sock.local_addr().ok()?.ip() {
        IpAddr::V4(ip) => Some(ip.to_string()),
        IpAddr::V6(_) => None,
    }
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

        Ok(Net { is_host: true, streams, inbox: rx, port, shutdown })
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

        Ok(Net { is_host: false, streams, inbox: rx, port: 0, shutdown: Arc::new(AtomicBool::new(false)) })
    }

    /// Oturumu kapat: accept döngüsünü durdur (host) ve tüm bağlantıları kes.
    /// Net düştükten sonra port serbest kalır, reader thread'leri biter.
    pub fn shutdown(&self) {
        self.shutdown.store(true, Ordering::Relaxed);
        if self.is_host && self.port != 0 {
            // host: accept thread'i incoming()'de bloklu — kendine bağlanıp uyandır
            let _ = TcpStream::connect(("127.0.0.1", self.port));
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// inbox'tan belirli bir mesaj tipi gelene kadar bekler (kısa poll döngüsü).
    fn wait_recv(net: &Net, timeout: Duration) -> Option<NetMessage> {
        let start = Instant::now();
        loop {
            if let Ok(m) = net.inbox.try_recv() {
                return Some(m);
            }
            if start.elapsed() > timeout {
                return None;
            }
            thread::sleep(Duration::from_millis(10));
        }
    }

    /// Boş bir TCP portu bul (0'a bağlan → OS atar → portu al → serbest bırak).
    fn free_port() -> u16 {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        l.local_addr().unwrap().port()
    }

    /// Sunucusuz doğrudan LAN bağlanması: host↔join el sıkışması ve blok
    /// değişikliğinin iki yönde de aktığını doğrular.
    #[test]
    fn direct_host_join_roundtrip() {
        let port = free_port();
        let host = Net::host(port, 4242).expect("host bind");
        let joiner = Net::join(&format!("127.0.0.1:{port}")).expect("join connect");

        // Joiner, host'tan Welcome (id + seed) almalı.
        let welcome = wait_recv(&joiner, Duration::from_secs(3)).expect("Welcome gelmedi");
        match welcome {
            NetMessage::Welcome { player_id, seed } => {
                assert_eq!(player_id, 1, "ilk client id=1 olmalı");
                assert_eq!(seed, 4242, "host seed'i aktarılmalı");
            }
            other => panic!("Welcome beklenirken {other:?} geldi"),
        }

        // Host, joiner'ın Hello'sunu almalı.
        let hello = wait_recv(&host, Duration::from_secs(3)).expect("Hello gelmedi");
        assert!(matches!(hello, NetMessage::Hello { .. }), "Hello beklendi, {hello:?}");
        assert_eq!(host.peer_count(), 1, "host'a 1 client bağlı olmalı");

        // Host bir blok değişikliği yayar → joiner almalı (host-yetkili senkron).
        host.send_all(&NetMessage::BlockChange { x: 5, y: 6, z: 7, block: 9 });
        let bc = wait_recv(&joiner, Duration::from_secs(3)).expect("BlockChange gelmedi");
        match bc {
            NetMessage::BlockChange { x, y, z, block } => {
                assert_eq!((x, y, z, block), (5, 6, 7, 9));
            }
            other => panic!("BlockChange beklenirken {other:?} geldi"),
        }

        // Joiner → host yönü de çalışmalı (client blok koyunca host'a ulaşır).
        joiner.send_all(&NetMessage::BlockChange { x: 1, y: 2, z: 3, block: 4 });
        let bc2 = wait_recv(&host, Duration::from_secs(3)).expect("host'a BlockChange gelmedi");
        assert!(matches!(bc2, NetMessage::BlockChange { x: 1, y: 2, z: 3, block: 4 }), "{bc2:?}");

        // Joiner ayrılınca (üretimde coop_disconnect → net.shutdown ile sokete Shutdown
        // uygulanır) host PlayerLeft görmeli → avatarı silinsin.
        joiner.shutdown();
        let left = wait_recv(&host, Duration::from_secs(3)).expect("PlayerLeft gelmedi");
        assert!(matches!(left, NetMessage::PlayerLeft { id: 1 }), "{left:?}");

        host.shutdown();
    }

    #[test]
    fn automation_packet_serialization_preserves_machine_state() {
        let message = NetMessage::AutomationStates {
            sequence: 42,
            full: true,
            states: vec![AutomationState {
                x: -17,
                y: 3,
                z: 9,
                block_id: crate::blocks::MECHANICAL_CRUSHER_ID,
                running: true,
                rpm: 18.5,
                direction: -1,
                produced: 32.0,
                consumed: 12.0,
                capacity: 64.0,
                progress: 0.625,
                error: 0,
                input: Some(NetItemStack {
                    block_id: 56,
                    count: 2,
                    data: 0,
                }),
                output: Some(NetItemStack {
                    block_id: crate::blocks::CRUSHED_COPPER_ORE_ID,
                    count: 1,
                    data: 0,
                }),
                lamp_lit: false,
            }],
        };
        let bytes = bincode::serialize(&message).unwrap();
        let decoded: NetMessage = bincode::deserialize(&bytes).unwrap();
        match decoded {
            NetMessage::AutomationStates {
                sequence,
                full,
                states,
            } => {
                assert_eq!(sequence, 42);
                assert!(full);
                assert_eq!(states.len(), 1);
                assert_eq!(states[0].direction, -1);
                assert_eq!(states[0].input.unwrap().count, 2);
                assert!((states[0].progress - 0.625).abs() < f32::EPSILON);
            }
            other => panic!("AutomationStates beklenirken {other:?} geldi"),
        }
    }
}
