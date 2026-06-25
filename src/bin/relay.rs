// ============================================================================
//  CO-OP RELAY SUNUCU (v0.2.1) — internet bağlanırlığı
// ----------------------------------------------------------------------------
//  Oyun protokolünü BİLMEZ; sadece host ile client'lar arasında HAM BYTE köprüler.
//  Host ve client'lar relay'e GİDEN bağlantı kurar → NAT/firewall arkasında çalışır.
//  Kullanıcı bunu bir sunucuda (VPS) çalıştırır; oyundaki RELAY_ADDR onu gösterir.
//
//  Çalıştır:  cargo run --release --bin relay [port]      (varsayılan port 25566)
//
//  Protokol (her bağlantının İLK SATIRI rolü belirler; satırlar '\n' ile biter):
//    Host  → "HOST"            : relay "CODE <kod>" döner; bu KONTROL kanalı olur.
//                                relay her client için kontrolden "PEER <token>" der.
//    Host  → "ACCEPT <token>"  : PEER'a karşılık açılan VERİ kanalı (client'la eşlenir).
//    Client→ "JOIN <kod>"      : relay host'a PEER der, host'un veri kanalı gelince
//                                client'a "OK" döner, sonra client↔host ham byte pump.
// ============================================================================

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

/// kod → host kontrol kanalı (PEER yazmak için)
type HostMap = Arc<Mutex<HashMap<String, Arc<Mutex<TcpStream>>>>>;
/// token → bekleyen JOIN thread'ine host veri kanalını teslim eden kanal
type PairMap = Arc<Mutex<HashMap<String, Sender<TcpStream>>>>;

static COUNTER: AtomicU64 = AtomicU64::new(0);

/// Karışan karakter yok (0/O, 1/I/L vb. çıkarıldı) — kod elle yazılır/okunur.
const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";

fn gen_str(len: usize) -> String {
    let mut seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x1234_5678)
        ^ COUNTER
            .fetch_add(1, Ordering::Relaxed)
            .wrapping_mul(0x9E37_79B9_7F4A_7C15);
    seed |= 1;
    let mut s = String::with_capacity(len);
    for _ in 0..len {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        s.push(ALPHABET[(seed % ALPHABET.len() as u64) as usize] as char);
    }
    s
}

/// '\n'e kadar tek satır okur (tek-byte read → sonraki ikili veriyi yutmaz).
fn read_line(stream: &mut TcpStream) -> std::io::Result<String> {
    let mut buf = Vec::new();
    let mut byte = [0u8; 1];
    loop {
        stream.read_exact(&mut byte)?;
        if byte[0] == b'\n' {
            break;
        }
        buf.push(byte[0]);
        if buf.len() > 256 {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "satır çok uzun",
            ));
        }
    }
    Ok(String::from_utf8_lossy(&buf).trim().to_string())
}

/// a'dan okuyup b'ye yazar; biri kapanınca ikisini de kapatır (tek yön).
fn pump(mut a: TcpStream, mut b: TcpStream) {
    let mut buf = [0u8; 16 * 1024];
    loop {
        match a.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                if b.write_all(&buf[..n]).is_err() {
                    break;
                }
            }
        }
    }
    let _ = a.shutdown(std::net::Shutdown::Both);
    let _ = b.shutdown(std::net::Shutdown::Both);
}

fn main() {
    let port: u16 = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .unwrap_or(25566);
    let listener = TcpListener::bind(("0.0.0.0", port)).expect("relay portu bağlanamadı");
    println!("🛰  Relay dinleniyor: 0.0.0.0:{port}  (kapatmak için Ctrl+C)");

    let hosts: HostMap = Arc::new(Mutex::new(HashMap::new()));
    let pairs: PairMap = Arc::new(Mutex::new(HashMap::new()));

    for inc in listener.incoming() {
        let mut stream = match inc {
            Ok(s) => s,
            Err(_) => continue,
        };
        let _ = stream.set_nodelay(true);
        let hosts = hosts.clone();
        let pairs = pairs.clone();
        thread::spawn(move || {
            let line = match read_line(&mut stream) {
                Ok(l) => l,
                Err(_) => return,
            };
            let mut it = line.splitn(2, ' ');
            let cmd = it.next().unwrap_or("");
            let arg = it.next().unwrap_or("").to_string();
            match cmd {
                "HOST" => {
                    // benzersiz kod üret (çarpışma çok düşük olasılıklı; yine de kontrol et)
                    let code = loop {
                        let c = gen_str(6);
                        if !hosts.lock().unwrap().contains_key(&c) {
                            break c;
                        }
                    };
                    if stream
                        .write_all(format!("CODE {code}\n").as_bytes())
                        .is_err()
                    {
                        return;
                    }
                    let ctrl = Arc::new(Mutex::new(stream));
                    hosts.lock().unwrap().insert(code.clone(), ctrl.clone());
                    println!("➕ HOST kaydı — kod {code}");
                    // disconnect tespiti: kontrol kanalını oku (host yazmaz → kapanınca EOF)
                    let read_clone = ctrl.lock().unwrap().try_clone().ok();
                    if let Some(mut rs) = read_clone {
                        let mut b = [0u8; 64];
                        loop {
                            match rs.read(&mut b) {
                                Ok(0) | Err(_) => break,
                                Ok(_) => {}
                            }
                        }
                    }
                    hosts.lock().unwrap().remove(&code);
                    println!("➖ HOST ayrıldı — kod {code}");
                }
                "ACCEPT" => {
                    // host'un PEER'a karşılık açtığı veri kanalı — bekleyen JOIN'e teslim et
                    if let Some(tx) = pairs.lock().unwrap().remove(&arg) {
                        let _ = tx.send(stream);
                    }
                }
                "JOIN" => {
                    let code = arg.to_uppercase();
                    let ctrl = hosts.lock().unwrap().get(&code).cloned();
                    let ctrl = match ctrl {
                        Some(c) => c,
                        None => {
                            let _ = stream.write_all(b"ERR kod bulunamadi\n");
                            return;
                        }
                    };
                    let token = gen_str(12);
                    let (tx, rx) = mpsc::channel();
                    pairs.lock().unwrap().insert(token.clone(), tx);
                    // host'tan veri kanalı iste
                    let ask = ctrl
                        .lock()
                        .unwrap()
                        .write_all(format!("PEER {token}\n").as_bytes());
                    if ask.is_err() {
                        pairs.lock().unwrap().remove(&token);
                        let _ = stream.write_all(b"ERR host erisilemez\n");
                        return;
                    }
                    // host'un ACCEPT veri kanalını bekle (zaman aşımlı)
                    let host_data = match rx.recv_timeout(Duration::from_secs(10)) {
                        Ok(s) => s,
                        Err(_) => {
                            pairs.lock().unwrap().remove(&token);
                            let _ = stream.write_all(b"ERR zaman asimi\n");
                            return;
                        }
                    };
                    if stream.write_all(b"OK\n").is_err() {
                        return;
                    }
                    println!("🔗 eşleşme — kod {code}");
                    // çift yönlü ham köprü: client→host (ayrı thread) + host→client (bu thread)
                    if let (Ok(ca), Ok(cb)) = (stream.try_clone(), host_data.try_clone()) {
                        thread::spawn(move || pump(ca, cb));
                    }
                    pump(host_data, stream);
                    println!("✂  eşleşme bitti — kod {code}");
                }
                other => {
                    eprintln!("bilinmeyen komut: {other}");
                }
            }
        });
    }
}
