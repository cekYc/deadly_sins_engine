// ============================================================================
//  CO-OP app-mantığı (v0.2.1) — net.rs taşıma katmanını oyuna bağlar.
//  Yalnızca LAN (aynı ağ) — sunucusuz doğrudan bağlanma. Host-yetkili: host gelen
//  oyuncu/blok mesajlarını diğer oyunculara yeniden yayınlar.
// ============================================================================
use super::VoxelEngineApp;
use super::notify::NoticeKind;
use crate::net::{Net, NetMessage};
use crate::game_state::{GameMode, GameState};
use crate::entities::Entity;

/// Bir chunk'ın 4096 bloğunu RLE çiftlerine (tekrar_sayısı, blok_id) kodlar.
/// Katmanlı/tekdüze voxel verisinde aktarımı çok küçültür.
fn rle_encode(data: &[u32]) -> Vec<(u32, u32)> {
    let mut out: Vec<(u32, u32)> = Vec::new();
    let mut iter = data.iter().copied();
    if let Some(mut cur) = iter.next() {
        let mut count = 1u32;
        for v in iter {
            if v == cur {
                count += 1;
            } else {
                out.push((count, cur));
                cur = v;
                count = 1;
            }
        }
        out.push((count, cur));
    }
    out
}

/// RLE çiftlerini 4096'lık chunk dizisine geri açar. Toplam tam 4096 değilse None.
fn rle_decode(pairs: &[(u32, u32)]) -> Option<[u32; 4096]> {
    let mut arr = [0u32; 4096];
    let mut i = 0usize;
    for &(count, value) in pairs {
        for _ in 0..count {
            if i >= 4096 {
                return None;
            }
            arr[i] = value;
            i += 1;
        }
    }
    if i == 4096 { Some(arr) } else { None }
}

/// Uzak (ağdaki) bir oyuncunun son bilinen durumu — avatar çizmek için.
pub(crate) struct RemotePlayer {
    /// render edilen (yumuşatılmış) konum — her kare hedefe doğru lerp edilir
    pub x: f32,
    pub y: f32,
    pub z: f32,
    /// hedef konum (gelen son PlayerUpdate) — interpolasyon hedefi
    pub tx: f32,
    pub ty: f32,
    pub tz: f32,
    pub yaw: f32,   // radyan (model yaw'ı)
    pub pitch: f32, // derece (kafa yukarı/aşağı eğimi için)
    /// yürüyüş animasyon fazı (her kare amp'e göre ilerler → bacak/kol salınımı)
    pub move_phase: f32,
    /// salınım genliği — gelen konum güncellemelerindeki hızdan türetilir
    pub amp: f32,
    /// kır/atak/koy vuruş animasyonu (host'tan gelir; 0=boş)
    pub arm_swing: f32,
    /// çömeliyor mu (avatar çömelme animasyonu)
    pub sneak: bool,
}

impl VoxelEngineApp {
    /// Bu dünyayı host'la (port 25565). Host = oyuncu 0.
    pub(crate) fn coop_host(&mut self) {
        if self.net.is_some() {
            self.notify(NoticeKind::Warning, "Zaten açık bir çok oyunculu oturum var");
            return;
        }
        match Net::host(25565, self.world_seed) {
            Ok(net) => {
                println!("🌐 CO-OP AÇIK — host, port 25565. Aynı ağdaki arkadaşların '<ip>:25565' ile katılabilir.");
                self.my_net_id = 0;
                self.net = Some(net);
                self.player_names.clear();
                self.player_names.insert(0, self.nickname.clone());
                // LAN IP'yi HEMEN belirle (ağ trafiği üretmez): aynı ağdaki arkadaşlar
                // bunu yazarak sunucusuz, sıfır kurulumla katılır.
                self.coop_lan_ip = crate::net::local_ipv4();
                match self.coop_lan_ip.clone() {
                    Some(ip) => self.notify(
                        NoticeKind::Success,
                        format!("Dünya paylaşıldı: arkadaşların KATIL ekranına {ip} yazsın"),
                    ),
                    None => self.notify(NoticeKind::Success, "Dünya LAN'da paylaşıldı (port 25565)"),
                }
            }
            Err(e) => self.notify(NoticeKind::Danger, format!("Paylaşım başlatılamadı: {e}")),
        }
    }

    /// Bir host'a katıl (addr = "ip:port"). Connect AYRI THREAD'de yapılır → yanlış/erişilemez
    /// adres ana döngüyü (UI'ı) DONDURMAZ. Sonuç pending_join kanalından gelir; update_net
    /// her kare yoklayıp başarılıysa self.net'i kurar.
    pub(crate) fn coop_join(&mut self, addr: &str) {
        if self.net.is_some() || self.pending_join.is_some() {
            self.notify(NoticeKind::Warning, "Zaten bir bağlantı ya da bağlanma denemesi var");
            return;
        }
        let target = addr.to_string();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(Net::join(&target).map_err(|e| e.to_string()));
        });
        self.pending_join = Some(rx);
        self.notify(NoticeKind::Info, format!("{addr} adresine bağlanılıyor..."));
    }

    /// Welcome alınca (client): host'un dünyasına geç — aynı seed ile yeniden üretilir,
    /// yerel diske KAYDEDİLMEZ (host'un dünyası). Ana menüden de çağrılabilir.
    pub(crate) fn coop_enter_host_world(&mut self, seed: u32) {
        println!("🌍 Host'un dünyasına giriliyor (seed {seed})...");
        // load_world benzeri tam reset (dosya yok — seed'den üretilir)
        self.world_seed = seed;
        self.world_name = String::new(); // host'un dünyası — yerel kayıt yok
        self.chunk_cache.clear();
        self.unloaded_chunk_cache.clear();
        self.persistent_chunks.clear();
        self.mechanical_graph = crate::automation::mechanical::MechanicalGraph::new();
        self.pipe_graph = crate::automation::pipe::PipeGraph::new();
        self.electrical_graph = crate::automation::electrical::ElectricalGraph::new();
        self.mechanical_phases.clear();
        self.mechanical_source_chunks.clear();
        self.wind_blade_chunks.clear();
        self.mechanical_source_states.clear();
        self.mechanical_source_timer = 0.0;
        self.mechanical_machines.clear();
        self.pump_states.clear();
        self.powered_lamps.clear();
        self.light_sources.clear();
        self.automation_net_cache.clear();
        self.remote_automation.clear();
        self.automation_net_sequence = 0;
        self.last_automation_sequence = 0;
        self.automation_full_sync_pending = false;
        self.open_machine_pos = None;
        self.generating_chunks.clear();
        self.chunk_job_tokens.clear();
        self.mesh_cache.clear();
        self.dropped_items.clear();
        self.collapses.clear();
        self.entities.clear();
        self.next_entity_id = 1;
        self.entity_spawn_timer = 6.0;
        self.chunk_allocations.clear();
        if let Some(va) = &mut self.vertex_allocator { va.reset(); }
        if let Some(ia) = &mut self.index_allocator { ia.reset(); }
        self.reset_streaming_for_new_world();
        self.cached_opaque_index_count = 0;
        self.cached_transparent_index_count = 0;
        self.is_noclip = false;
        // Oyuncu durumu sıfırla
        self.inventory.slots = [None; 10];
        self.inventory.main = [None; 30];
        self.inventory.crafting_mat = [None; 5];
        self.inventory.armor = [None; 4];
        self.inventory.dragged_item = None;
        self.chest_inventories.clear();
        self.furnaces.clear();
        self.open_furnace_pos = None;
        self.explored.clear();
        self.explore_timer = 0.0;
        // Joiner'ın önceki oturumdan kalan eşyalarını geri yükle (rejoin'de silinmesin)
        self.load_coop_player();
        self.player_state.health = 20.0;
        self.player_state.hunger = 100.0;
        self.player_state.oxygen = 20.0;
        self.player_state.body_temperature = 37.0;
        self.day_time = 0.25; // önceki dünyanın saati host dünyasına taşınmasın
        self.day_count = 0;
        self.is_new_world = true; // güvenli zemin taraması yapılsın
        self.camera_pos = Some(self.find_spawn());
        self.prev_camera_pos = self.camera_pos;
        self.yaw = 0.0;
        self.pitch = 0.0;
        self.sync_camera_front();
        self.mesh_dirty = true;
        self.game_state = GameState::Loading;
        if let Some(window) = &self.window {
            let _ = window.set_cursor_grab(winit::window::CursorGrabMode::Confined);
            window.set_cursor_visible(false);
        }
    }

    /// Oyuncunun koy/kır aksiyonunu ağa yayınla (net aktifse). (Yalnızca oyuncu
    /// aksiyonunda çağrılır — lighting/su/worldgen değil — yoksa döngü/sel olur.)
    pub(crate) fn player_block_edit(&self, x: i32, y: i32, z: i32, block: u32) {
        if let Some(net) = &self.net {
            if net.is_host {
                net.send_all(&NetMessage::BlockChange { x, y, z, block });
            } else {
                net.send_all(&NetMessage::BlockEditRequest {
                    player_id: self.my_net_id,
                    x,
                    y,
                    z,
                    block,
                });
            }
        }
    }

    /// Co-op oturumunu kapat (dünyadan çıkınca): sunucuyu/bağlantıyı düzgün durdurur,
    /// böylece port serbest kalır ve thread'ler biter.
    pub(crate) fn coop_disconnect(&mut self) {
        let had_session = self.net.is_some();
        // Joiner (client) isek envanteri co-op dosyasına kaydet (rejoin'de geri gelsin).
        // Host kendi dünyasının .player'ına normal kaydeder.
        if self.net.as_ref().map_or(false, |n| !n.is_host) {
            self.save_coop_player();
        }
        if let Some(net) = &self.net {
            net.shutdown();
        }
        self.net = None;
        self.remote_players.clear();
        self.coop_send_queue.clear();
        self.automation_net_cache.clear();
        self.remote_automation.clear();
        self.automation_full_sync_pending = false;
        self.automation_net_sequence = 0;
        self.last_automation_sequence = 0;
        self.pending_join = None;
        self.coop_lan_ip = None;
        self.player_names.clear();
        self.chat_log.clear();
        self.chat_open = false;
        if had_session {
            self.notify(NoticeKind::Info, "Çok oyunculu oturum kapatıldı");
        }
    }

    /// İstenen adı mevcut adlara karşı benzersizleştirir: aynı isim varsa sonuna
    /// " (1)", " (2)"... ekler. for_id, kendi eski adını çakışma saymamak için hariç tutulur.
    pub(crate) fn unique_player_name(&self, requested: &str, for_id: u32) -> String {
        let base = {
            let t = requested.trim();
            if t.is_empty() { "Player".to_string() } else { t.to_string() }
        };
        let taken: std::collections::HashSet<&str> = self
            .player_names
            .iter()
            .filter(|(k, _)| **k != for_id)
            .map(|(_, v)| v.as_str())
            .collect();
        if !taken.contains(base.as_str()) {
            return base;
        }
        let mut n = 1;
        loop {
            let cand = format!("{base} ({n})");
            if !taken.contains(cand.as_str()) {
                return cand;
            }
            n += 1;
        }
    }

    /// Host: güncel id→ad listesini tüm client'lara yayar (isim etiketleri senkron kalsın).
    pub(crate) fn broadcast_roster(&self) {
        if let Some(net) = &self.net {
            let entries: Vec<(u32, String)> =
                self.player_names.iter().map(|(k, v)| (*k, v.clone())).collect();
            net.send_all(&NetMessage::PlayerRoster { entries });
        }
    }

    /// Bir sohbet satırı ekler (10 sn görünür, sonra solar; son 50 ile sınırlı).
    pub(crate) fn push_chat(&mut self, line: String) {
        self.chat_log.push((line, 10.0));
        let len = self.chat_log.len();
        if len > 50 {
            self.chat_log.drain(0..len - 50);
        }
    }

    /// Oyuncunun yazdığı sohbet mesajını yollar. Host kendi mesajını yerel gösterir
    /// (kendine echo gelmez); client göstermez, host'tan gelen echo ile görür.
    pub(crate) fn send_chat(&mut self, text: &str) {
        let is_host = self.net.as_ref().map_or(true, |n| n.is_host);
        if is_host {
            let name = self
                .player_names
                .get(&self.my_net_id)
                .cloned()
                .unwrap_or_else(|| self.nickname.clone());
            self.push_chat(format!("{name}: {text}"));
        }
        if let Some(net) = &self.net {
            net.send_all(&NetMessage::Chat { id: self.my_net_id, text: text.to_string() });
        }
    }

    /// Nickname'i diske kaydeder (sonraki açılışlarda hatırlansın).
    pub(crate) fn save_nickname(&self) {
        let _ = std::fs::write("nickname.txt", self.nickname.trim());
    }

    /// Joiner'ın co-op envanter dosyası (nickname + host dünya seed'ine göre). Host'un
    /// dünyasında oynayan joiner'ın world_name'i boştur → normal .player kaydı çalışmaz.
    /// Seed'e göre anahtarlandığı için her host dünyası AYRI envanter tutar: yeni dünya
    /// = sıfırdan başla, aynı dünyaya rejoin = eşyalar geri gelir.
    fn coop_player_path(&self) -> String {
        let safe: String = self
            .nickname
            .trim()
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        let safe = if safe.is_empty() { "Player".to_string() } else { safe };
        format!("coop_{safe}_{}.dat", self.world_seed)
    }

    /// Joiner: mevcut envanteri (hotbar + ana) co-op dosyasına kaydet. Konum/sandık
    /// host dünyasına özgü olduğu için KAYDEDİLMEZ — sadece eşyalar taşınır.
    pub(crate) fn save_coop_player(&self) {
        use std::io::Write;
        if let Ok(mut f) = std::fs::File::create(self.coop_player_path()) {
            for slot in self.inventory.slots.iter().chain(self.inventory.main.iter()).chain(self.inventory.armor.iter()) {
                if let Some(it) = slot {
                    let _ = writeln!(f, "{},{},{}", it.block_id, it.count, it.data);
                }
            }
        }
    }

    /// Joiner: co-op dosyasındaki eşyaları envantere geri yükler (rejoin'de kaybolmasın).
    /// Önce envanter boşaltılmış olmalı (coop_enter_host_world yapıyor); add_item ile doldurur.
    /// Eski format (id,count) da okunur — data 0 kabul edilir.
    pub(crate) fn load_coop_player(&mut self) {
        let Ok(content) = std::fs::read_to_string(self.coop_player_path()) else { return; };
        for line in content.lines() {
            let p: Vec<&str> = line.split(',').collect();
            if p.len() >= 2 {
                if let (Ok(b), Ok(c)) = (p[0].parse::<u32>(), p[1].parse::<u32>()) {
                    let data = if p.len() >= 3 { p[2].parse::<u32>().unwrap_or(0) } else { 0 };
                    if b > 0 && c > 0 {
                        self.inventory.add_item_data(b, c, data);
                    }
                }
            }
        }
    }

    /// Ağdan gelen bir blok değişikliğini uygular — yerel kır/koy gibi ışık ve destek
    /// (collapse/düşen blok) hesabını da yapar. Ganimet DÜŞÜRMEZ (onu aksiyonu yapan aldı).
    fn apply_remote_block_request(
        &mut self,
        player_id: u32,
        x: i32,
        y: i32,
        z: i32,
        requested: u32,
    ) {
        let in_range = self.remote_players.get(&player_id).is_some_and(|player| {
            let dx = player.x - (x as f32 + 0.5);
            let dy = player.y - (y as f32 + 0.5);
            let dz = player.z - (z as f32 + 0.5);
            dx * dx + dy * dy + dz * dz <= 64.0
        });
        let current_id = self.get_block_at(x, y, z);
        let current_orient = self.get_orient(x, y, z);
        let requested_id = requested & 0xFF;
        let requested_orient = (requested >> 28) & 0xF;
        let replaceable = current_id == 0
            || current_id == 6
            || (100..=106).contains(&current_id);
        let placeable = requested_id > 0 && !crate::blocks::is_pure_item(requested_id);
        let state_transition = requested_id == current_id
            && current_id != crate::blocks::ELECTRIC_LAMP_ID;
        let farming_transition =
            matches!((current_id, requested_id), (1, 90) | (3, 90));
        let break_allowed = requested_id == 0
            && current_id != 0
            && (self.game_mode == GameMode::Creative || !matches!(current_id, 53 | 138));
        let valid = in_range
            && (break_allowed
                || (replaceable && placeable)
                || state_transition
                || farming_transition);

        let authoritative = if valid {
            // Lamp power is derived by the host; client intents may place the
            // lamp but may never author its energized state bit.
            let orient = if requested_id == crate::blocks::ELECTRIC_LAMP_ID {
                0
            } else {
                requested_orient
            };
            let block = requested_id | (orient << 28);
            self.apply_remote_block(x, y, z, block);
            block
        } else {
            current_id | (current_orient << 28)
        };
        if let Some(net) = &self.net {
            net.send_all(&NetMessage::BlockChange {
                x,
                y,
                z,
                block: authoritative,
            });
        }
    }

    pub(crate) fn apply_remote_block(&mut self, x: i32, y: i32, z: i32, block: u32) {
        // Blok id'sinin üst 4 biti yerleştirme yönünü taşır (bit 28-31)
        let id = block & 0xFF;
        let orient = (block >> 28) & 0xF;
        self.set_block(x, y, z, id);
        if orient != 0 {
            self.set_orient(x, y, z, orient);
        }
        let block = id;
        let dirs = [(1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, 1), (0, 0, -1)];
        if block == 0 {
            // Kırıldı: ışığı temizle, komşulardan yay; desteği yeniden değerlendir (düşen bloklar)
            self.light_sources.remove(&(x, y, z));
            self.remove_torchlight(x, y, z);
            self.remove_sunlight(x, y, z);
            for &(dx, dy, dz) in &dirs {
                let t = self.get_torchlight(x + dx, y + dy, z + dz);
                if t > 0 { self.propagate_torchlight(x + dx, y + dy, z + dz, t); }
                let s = self.get_sunlight(x + dx, y + dy, z + dz);
                if s > 0 { self.propagate_sunlight(x + dx, y + dy, z + dz, s); }
            }
            self.remove_support(x, y, z);
        } else if block == crate::blocks::ELECTRIC_LAMP_ID {
            self.apply_remote_lamp_state(
                crate::automation::mechanical::BlockPos::new(x, y, z),
                orient & 1 == 1,
            );
            self.evaluate_and_propagate_support(x, y, z);
        } else if block == 9 {
            // Işık taşı kondu
            self.light_sources.insert((x, y, z));
            self.propagate_torchlight(x, y, z, 15);
            self.evaluate_and_propagate_support(x, y, z);
        } else {
            // Katı/diğer blok kondu: opaksa altındaki ışığı kes; desteği değerlendir
            let transparent = crate::blocks::light_transparent(block);
            if !transparent {
                self.remove_torchlight(x, y, z);
                self.remove_sunlight(x, y, z);
            }
            self.evaluate_and_propagate_support(x, y, z);
        }
    }

    /// Her kare: gelen ağ mesajlarını işle + kendi konumunu periyodik yayınla.
    pub(crate) fn update_net(&mut self, dt: f32) {
        // Bekleyen katılma denemesini yokla (connect ayrı thread'de — UI donmaz)
        if let Some(rx) = &self.pending_join {
            match rx.try_recv() {
                Ok(Ok(net)) => {
                    println!("✅ Bağlantı kuruldu — Welcome bekleniyor...");
                    self.net = Some(net);
                    self.pending_join = None;
                }
                Ok(Err(e)) => {
                    self.notify(NoticeKind::Danger, format!("Bağlanılamadı: {e}"));
                    self.pending_join = None;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {} // hâlâ bağlanıyor
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.pending_join = None;
                }
            }
        }

        if self.net.is_none() {
            return;
        }

        // Sohbet: satırların görünürlük süresini azalt (dolanı sil) + giriş kutusu
        // boştaysa oto-kapan (ekranı kirletmesin).
        self.chat_log.retain_mut(|(_, ttl)| {
            *ttl -= dt;
            *ttl > 0.0
        });
        if self.chat_open {
            self.chat_idle -= dt;
            if self.chat_idle <= 0.0 {
                self.chat_open = false;
                self.input_buffer.clear();
            }
        }

        let is_host = self.net.as_ref().map_or(false, |n| n.is_host);

        // 1) Gelen mesajları topla (kilidi kısa tut)
        let mut msgs = Vec::new();
        let mut host_lost = false;
        if let Some(net) = &self.net {
            loop {
                match net.inbox.try_recv() {
                    Ok(m) => msgs.push(m),
                    Err(std::sync::mpsc::TryRecvError::Empty) => break,
                    Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                        host_lost = true; // tüm gönderici thread'ler öldü = bağlantı koptu
                        break;
                    }
                }
            }
        }
        // Client: host bağlantısı koptuysa ana menüye dön
        if host_lost && !is_host {
            self.notify(NoticeKind::Danger, "Host ile bağlantı koptu, ana menüye dönüldü");
            self.coop_disconnect();
            self.game_state = GameState::MainMenu;
            if let Some(window) = &self.window {
                let _ = window.set_cursor_grab(winit::window::CursorGrabMode::None);
                window.set_cursor_visible(true);
            }
            return;
        }

        // 2) İşle
        for m in msgs {
            match m {
                NetMessage::Welcome { player_id, seed } => {
                    self.my_net_id = player_id;
                    println!("✅ Sunucuya katıldın — oyuncu id {player_id}.");
                    self.notify(NoticeKind::Success, "Oyuna katıldın, dünya yükleniyor");
                    // Adımızı host'a bildir (host benzersizleştirip roster yayar)
                    if let Some(net) = &self.net {
                        net.send_all(&NetMessage::PlayerInfo { id: player_id, name: self.nickname.clone() });
                    }
                    // Host'un dünyasına gir (kendi dünyasına girmeden de olur)
                    self.coop_enter_host_world(seed);
                }
                NetMessage::Hello { name } => {
                    if is_host {
                        self.notify(NoticeKind::Info, format!("{name} oyuna katıldı"));
                    }
                }
                NetMessage::PlayerUpdate { id, x, y, z, yaw, pitch, arm_swing, sneak } => {
                    if id != self.my_net_id {
                        // Avatar animasyonu: gelen iki konum arası yatay hızdan salınım
                        // genliği türet (güncellemeler ~20/sn → dt≈0.05). Faz her kare
                        // (aşağıda) amp'e göre ilerler → akıcı yürüyüş.
                        let rp = self.remote_players.entry(id).or_insert(RemotePlayer {
                            x, y, z, tx: x, ty: y, tz: z, yaw, pitch, move_phase: 0.0, amp: 0.0, arm_swing: 0.0, sneak: false,
                        });
                        // Hız: önceki HEDEFE göre (render konumu lerp ile geride olabilir)
                        let dx = x - rp.tx;
                        let dy = y - rp.ty;
                        let speed = (dx * dx + dy * dy).sqrt() / 0.05;
                        rp.amp = (speed * 0.13).clamp(0.0, 0.7);
                        // Hedefi güncelle — render konumu (x/y/z) 2.4'te hedefe doğru yumuşatılır
                        rp.tx = x; rp.ty = y; rp.tz = z; rp.yaw = yaw; rp.pitch = pitch;
                        rp.arm_swing = arm_swing;
                        rp.sneak = sneak;
                        if is_host {
                            if let Some(net) = &self.net {
                                net.send_all(&NetMessage::PlayerUpdate { id, x, y, z, yaw, pitch, arm_swing, sneak });
                            }
                        }
                    }
                }
                NetMessage::PlayerLeft { id } => {
                    self.remote_players.remove(&id);
                    if is_host {
                        self.player_names.remove(&id);
                        if let Some(net) = &self.net {
                            net.send_all(&NetMessage::PlayerLeft { id });
                        }
                        self.broadcast_roster(); // ayrılanı herkesin listesinden düşür
                    }
                }
                NetMessage::BlockChange { x, y, z, block } => {
                    // Only clients consume authoritative changes. Client-originated
                    // edits use BlockEditRequest and are validated below.
                    if !is_host {
                        self.apply_remote_block(x, y, z, block);
                    }
                }
                NetMessage::BlockEditRequest {
                    player_id,
                    x,
                    y,
                    z,
                    block,
                } => {
                    if is_host {
                        self.apply_remote_block_request(player_id, x, y, z, block);
                    }
                }
                NetMessage::RequestWorld => {
                    // Host: yüklü tüm chunk'ları KADEMELİ gönder (tek mesajda değil — yoksa
                    // birkaç MB'lık serialize+write ana thread'i dondurur). Koordinatları
                    // kuyruğa al; update_net her kare küçük bir batch yollar.
                    if is_host {
                        self.coop_send_queue = self.chunk_cache.keys().copied().collect();
                        self.automation_full_sync_pending = true;
                        println!("📦 Dünya gönderimi kuyruğa alındı ({} chunk).", self.coop_send_queue.len());
                    }
                }
                NetMessage::EntityStates { entities } => {
                    // Client: host'un varlıklarını render için senkronla. clear+rebuild YERİNE
                    // id ile eşle → mevcut varlığın HEDEFİNİ (tx/ty/tz) güncelle (render konumu
                    // her kare hedefe lerp edilir → akıcı), yeni varlığı konuma snap'le, snapshot'ta
                    // olmayanı sil. (Yerel AI çalışmaz; konum/animasyon host-yetkili.)
                    if !is_host {
                        let mut seen: std::collections::HashSet<u32> = std::collections::HashSet::new();
                        for (id, kind, x, y, z, vx, vy, mp, anim) in entities {
                            seen.insert(id);
                            // Üst bit yavru bayrağı taşır (v0.2.3)
                            let is_baby = kind & 0x80 != 0;
                            let etype = crate::entities::kind_from_id(kind & 0x7F);
                            if let Some(e) = self.entities.iter_mut().find(|e| e.id == id) {
                                e.tx = x; e.ty = y; e.tz = z; // hedef (render konumu lerp ile yaklaşır)
                                e.vx = vx; e.vy = vy;          // animasyon hız/yön için
                                e.is_baby = is_baby;
                            } else {
                                let mut e = Entity::new(id, etype, x, y, z); // yeni → snap
                                e.vx = vx; e.vy = vy; e.move_phase = mp; e.anim = anim;
                                e.is_baby = is_baby;
                                self.entities.push(e);
                            }
                        }
                        self.entities.retain(|e| seen.contains(&e.id)); // ölen/giden sil
                    }
                }
                NetMessage::AttackEntity { id, dmg } => {
                    // Host: client'ın saldırısını uygula (host-yetkili)
                    if is_host {
                        if let Some(e) = self.entities.iter_mut().find(|e| e.id == id) {
                            e.health -= dmg;
                            e.on_damage();
                        }
                    }
                }
                NetMessage::EntityHitPlayer { target_id, damage, knockback } => {
                    // Bir yaratık bizi vurdu (host yalnızca uzak oyunculara yollar).
                    // Yalnızca hedef olan client hasarı+geri itmeyi yerel uygular.
                    if target_id == self.my_net_id {
                        self.apply_local_entity_hit(damage, knockback);
                    }
                }
                NetMessage::PlayerInfo { id, name } => {
                    // Host: gelen adı benzersizleştir, roster'a yaz, herkese yay.
                    if is_host {
                        let unique = self.unique_player_name(&name, id);
                        println!("🏷  Oyuncu {id} adı: {unique}");
                        self.player_names.insert(id, unique);
                        self.broadcast_roster();
                    }
                }
                NetMessage::PlayerRoster { entries } => {
                    // Client: host-yetkili id→ad listesini benimse (kendi adımız dahil)
                    if !is_host {
                        self.player_names = entries.into_iter().collect();
                    }
                }
                NetMessage::Chat { id, text } => {
                    let name = self.player_names.get(&id).cloned()
                        .unwrap_or_else(|| format!("Oyuncu{id}"));
                    self.push_chat(format!("{name}: {text}"));
                    if is_host {
                        // gönderen dahil herkese yay (gönderen echo ile görür)
                        if let Some(net) = &self.net {
                            net.send_all(&NetMessage::Chat { id, text });
                        }
                    }
                }
                NetMessage::DroppedItemStates { items } => {
                    // Client: host-yetkili yere düşen eşyaları (id>0) senkronla; yerel (id==0) dokunma
                    if !is_host {
                        let mut seen: std::collections::HashSet<u32> = std::collections::HashSet::new();
                        for (id, block_id, x, y, z) in items {
                            seen.insert(id);
                            if let Some(it) = self.dropped_items.iter_mut().find(|d| d.id == id) {
                                it.x = x; it.y = y; it.z = z; it.block_id = block_id;
                            } else {
                                self.dropped_items.push(crate::physics::DroppedItem {
                                    id, x, y, z, vx: 0.0, vy: 0.0, vz: 0.0, block_id, count: 1, data: 0, age: 1.0,
                                });
                            }
                        }
                        // Host'ta kalkan (toplanan/despawn) ağ eşyalarını sil
                        self.dropped_items.retain(|d| d.id == 0 || seen.contains(&d.id));
                    }
                }
                NetMessage::GiveItem { target_id, block_id, count, data } => {
                    // Uzak oyuncu yere düşen eşyayı topladı → hedefse envantere ekle
                    // Bu paket yalnızca hosttan istemciye gider; host istemciden
                    // gelen sahte bir GiveItem ile kendi envanterini değiştirmez.
                    if !is_host && target_id == self.my_net_id {
                        self.inventory.add_item_data(block_id, count, data);
                    }
                }
                NetMessage::PlayerHit { target_id, damage, knockback } => {
                    // PvP: hedefsek hasarı+geri itmeyi uygula; host isek herkese relay'le
                    // (client→client vuruşu host üzerinden geçer).
                    if target_id == self.my_net_id {
                        self.apply_local_entity_hit(damage, knockback);
                    }
                    if is_host {
                        if let Some(net) = &self.net {
                            net.send_all(&NetMessage::PlayerHit { target_id, damage, knockback });
                        }
                    }
                }
                NetMessage::AutomationStates {
                    sequence,
                    full,
                    states,
                } => {
                    if !is_host {
                        self.apply_automation_states(sequence, full, states);
                    }
                }
                NetMessage::MachineInventoryRequest {
                    player_id,
                    x,
                    y,
                    z,
                    action,
                } => {
                    if is_host {
                        self.apply_machine_inventory_request(
                            player_id,
                            crate::automation::mechanical::BlockPos::new(x, y, z),
                            action,
                        );
                    }
                }
                NetMessage::WorldChunks { chunks } => {
                    println!("📥 Host'un dünyası alınıyor ({} chunk)...", chunks.len());
                    for (cx, cy, cz, pairs) in chunks {
                        let arr = match rle_decode(&pairs) { Some(a) => a, None => continue };
                        let coords = (cx, cy, cz);
                        // Sadece farklı chunk'ları güncelle → mevcut oyuncularda gereksiz remesh olmaz
                        let changed = self.chunk_cache.get(&coords).map_or(true, |e| *e != arr);
                        if changed {
                            self.deactivate_mechanical_chunk(coords);
                            self.chunk_cache.insert(coords, arr);
                            self.activate_mechanical_chunk(coords);
                            self.dirty_meshes.insert(coords);
                            self.mesh_dirty = true;
                        }
                    }
                }
            }
        }

        // 2.4) Uzak oyuncu: konumu hedefe doğru YUMUŞAT (20/sn snapshot → akıcı hareket) +
        // yürüyüş animasyon fazını amp'e göre ilerlet, amp'i yavaşça söndür.
        let lerp = (dt * 12.0).min(1.0);
        for rp in self.remote_players.values_mut() {
            rp.x += (rp.tx - rp.x) * lerp;
            rp.y += (rp.ty - rp.y) * lerp;
            rp.z += (rp.tz - rp.z) * lerp;
            rp.move_phase += rp.amp * dt * 17.0;
            rp.amp *= (1.0 - dt * 3.0).max(0.0);
        }

        // 2.45) Client: yaratık konumlarını hedefe yumuşat + animasyon fazını lokal ilerlet
        // (20/sn snapshot'tan değil → akıcı). Host yaratıkları kendi update_entities'te yürütür.
        if !is_host {
            for e in self.entities.iter_mut() {
                e.x += (e.tx - e.x) * lerp;
                e.y += (e.ty - e.y) * lerp;
                e.z += (e.tz - e.z) * lerp;
                let hspeed = (e.vx * e.vx + e.vy * e.vy).sqrt();
                e.move_phase += hspeed * dt * 2.2; // Echo bacak salınımı
                e.anim += dt;                       // Taint dönüş/süzülme
            }
        }

        // 2.5) Host: kuyruktaki dünya chunk'larını kademeli yolla (her kare bir batch).
        // RLE ile yükler çok küçüldü → batch'i büyütüp aktarımı hızlandırabiliriz.
        if !self.coop_send_queue.is_empty() {
            let mut batch: Vec<(i32, i32, i32, Vec<(u32, u32)>)> = Vec::new();
            let n = self.coop_send_queue.len().min(64);
            for _ in 0..n {
                if let Some(coord) = self.coop_send_queue.pop() {
                    if let Some(data) = self.chunk_cache.get(&coord) {
                        batch.push((coord.0, coord.1, coord.2, rle_encode(data)));
                    }
                }
            }
            if !batch.is_empty() {
                if let Some(net) = &self.net {
                    net.send_all(&NetMessage::WorldChunks { chunks: batch });
                }
            }
        }
        self.update_automation_network(dt);

        // 3) Kendi konumunu yayınla (~20/sn)
        self.net_send_timer -= dt;
        if self.net_send_timer <= 0.0 {
            self.net_send_timer = 0.05;
            if let Some(cam) = self.camera_pos {
                let msg = NetMessage::PlayerUpdate {
                    id: self.my_net_id,
                    x: cam.x,
                    y: cam.y,
                    z: cam.z,
                    yaw: self.yaw.to_radians(),
                    pitch: self.pitch,
                    arm_swing: self.arm_swing,
                    sneak: self.is_sneaking,
                };
                if let Some(net) = &self.net {
                    net.send_all(&msg);
                }
            }
            // Host: tüm varlık durumlarını yay (client'lar render eder, yerel AI çalışmaz)
            if is_host {
                let ents: Vec<(u32, u8, f32, f32, f32, f32, f32, f32, f32)> = self
                    .entities
                    .iter()
                    .map(|e| {
                        // Üst bit yavru bayrağı (v0.2.3): kind = tür | 0x80
                        let kind = crate::entities::kind_id(e.entity_type)
                            | if e.is_baby { 0x80 } else { 0 };
                        (e.id, kind, e.x, e.y, e.z, e.vx, e.vy, e.move_phase, e.anim)
                    })
                    .collect();
                if let Some(net) = &self.net {
                    net.send_all(&NetMessage::EntityStates { entities: ents });
                }

                // Uzak oyuncuların yere düşen AĞ eşyalarını (id>0) toplaması (host-yetkili).
                // Yakınsa GiveItem yolla + eşyayı sil. (Host'un kendi toplaması fizikte olur.)
                let players: Vec<(u32, f32, f32, f32)> = self
                    .remote_players
                    .iter()
                    .map(|(id, rp)| (*id, rp.x, rp.y, rp.z - 0.9))
                    .collect();
                let mut picks: Vec<(u32, u32, u32, u32)> = Vec::new(); // (target_id, block_id, count, data)
                self.dropped_items.retain(|d| {
                    if d.id == 0 || d.age < 0.4 {
                        return true; // yerel eşya ya da daha toplama gecikmesinde
                    }
                    for (pid, px, py, pz) in &players {
                        let dx = px - d.x;
                        let dy = py - d.y;
                        let dz = pz - d.z;
                        if dx * dx + dy * dy + dz * dz < 2.25 {
                            picks.push((*pid, d.block_id, d.count, d.data));
                            return false; // toplandı → sil
                        }
                    }
                    true
                });
                for (pid, block_id, count, data) in picks {
                    if let Some(net) = &self.net {
                        net.send_all(&NetMessage::GiveItem { target_id: pid, block_id, count, data });
                    }
                }

                // Kalan ağ eşyalarının (id>0) durumunu yay (client'lar render eder)
                let drops: Vec<(u32, u32, f32, f32, f32)> = self
                    .dropped_items
                    .iter()
                    .filter(|d| d.id != 0)
                    .map(|d| (d.id, d.block_id, d.x, d.y, d.z))
                    .collect();
                if let Some(net) = &self.net {
                    net.send_all(&NetMessage::DroppedItemStates { items: drops });
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{rle_decode, rle_encode};

    /// Host'un dünyası joiner'a RLE ile aktarılır; kodla-çöz turu bit-birebir olmalı.
    #[test]
    fn rle_roundtrip_preserves_chunk() {
        // Katmanlı tipik chunk: taban taş, üstü hava, birkaç serpiştirilmiş blok.
        let mut chunk = [0u32; 4096];
        for (i, v) in chunk.iter_mut().enumerate() {
            *v = if i < 1024 { 1 } else if i < 1088 { 3 } else { 0 };
        }
        chunk[2000] = 9;
        chunk[4095] = 42;

        let encoded = rle_encode(&chunk);
        let decoded = rle_decode(&encoded).expect("4096 bloğa geri açılmalı");
        assert_eq!(decoded, chunk, "RLE kodla-çöz turu chunk'ı bozdu");
    }

    /// Bozuk/eksik RLE (toplam 4096 değil) sessizce yutulmayıp None dönmeli.
    #[test]
    fn rle_decode_rejects_wrong_length() {
        assert!(rle_decode(&[(10, 1)]).is_none(), "kısa RLE None dönmeli");
        assert!(rle_decode(&[(5000, 1)]).is_none(), "taşan RLE None dönmeli");
    }
}
