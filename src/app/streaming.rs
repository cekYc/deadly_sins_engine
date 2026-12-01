// ============================================================================
//  CHUNK AKIŞI (streaming): görüş mesafesine göre üretim, örme ve bellekte tutma
// ----------------------------------------------------------------------------
//  * Görüş mesafesi (R) ve dikey mesafe (V) ayarlardan gelir ve oyun içinde
//    değiştirilebilir.
//  * Üretim alanı: yatayda R+1 (daire), dikeyde oyuncu chunk'ı ± (V+1).
//    Örme (mesh) alanı: R ve ± V. Fazladan 1 chunk, kenar chunk'larının yüz
//    elemesi için komşu verisinin hazır olmasını sağlar.
//  * Tutma alanı daha geniştir (veri R+3, mesh R+1): sınırda ileri-geri
//    gidildiğinde chunk'lar sürekli silinip yeniden üretilmez. (Eski sürümde
//    her chunk geçişinde dikey katmanların yarısı silinip yeniden üretiliyordu.)
//  * Taramalar oyuncuya yakından uzağa sıralı ofset listeleri üzerinden ve bir
//    "cephe" (frontier) imleciyle yapılır: zaten hazır olan önek her karede
//    yeniden taranmaz → kare başına sabit ve küçük CPU maliyeti.
// ============================================================================

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use super::VoxelEngineApp;
use crate::settings::{
    horizontal_in_radius, sorted_offsets, WORLD_MAX_CHUNK_Z, WORLD_MIN_CHUNK_Z,
};
use crate::world::mesh::{worker_build_chunk_mesh, ChunkMesh};
use crate::world::terrain::worker_generate_chunk;

/// Bir karede en fazla kaç ofset taranır (tarama maliyeti sınırı).
const SCAN_LIMIT_PER_FRAME: usize = 3072;
/// Yükleme ekranının bitmesi için hazır olması gereken yakın çevre
/// (sıralama anahtarı dx²+dy²+2dz² bu değeri aşmayan ofsetler).
const LOADING_READY_KEY: i32 = 12;
/// Yükleme ekranı en fazla bu kadar sürer (sonra oyun yine de başlar).
const LOADING_TIMEOUT: Duration = Duration::from_secs(30);

/// GPU'ya yüklenmeyi bekleyen mesh'ler: sıra (FIFO ≈ yakından uzağa) + O(1) üyelik.
#[derive(Default)]
pub(crate) struct PendingMeshes {
    order: VecDeque<(i32, i32, i32)>,
    map: HashMap<(i32, i32, i32), ChunkMesh>,
}

impl PendingMeshes {
    /// Aynı chunk için bekleyen eski sonuç varsa yenisiyle değiştirilir.
    pub fn insert(&mut self, coords: (i32, i32, i32), mesh: ChunkMesh) {
        if self.map.insert(coords, mesh).is_none() {
            self.order.push_back(coords);
        }
    }

    pub fn contains(&self, coords: &(i32, i32, i32)) -> bool {
        self.map.contains_key(coords)
    }

    pub fn pop_front(&mut self) -> Option<((i32, i32, i32), ChunkMesh)> {
        while let Some(coords) = self.order.pop_front() {
            if let Some(mesh) = self.map.remove(&coords) {
                return Some((coords, mesh));
            }
        }
        None
    }

    /// Bütçe dolduğunda alınan mesh'i sıranın başına geri koyar.
    pub fn push_front(&mut self, coords: (i32, i32, i32), mesh: ChunkMesh) {
        if self.map.insert(coords, mesh).is_none() {
            self.order.push_front(coords);
        }
    }

    pub fn retain<F: FnMut(&(i32, i32, i32)) -> bool>(&mut self, mut keep: F) {
        self.map.retain(|c, _| keep(c));
        if self.map.is_empty() {
            self.order.clear();
        }
    }

    pub fn clear(&mut self) {
        self.order.clear();
        self.map.clear();
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }
}

#[derive(Default)]
pub(crate) struct StreamingState {
    /// Üretim ofsetleri (R+1, V+1) — yakından uzağa.
    gen_offsets: Vec<(i32, i32, i32)>,
    /// Örme ofsetleri (R, V) — yakından uzağa.
    mesh_offsets: Vec<(i32, i32, i32)>,
    /// Ofsetlerin hangi (R, V) için kurulduğu.
    config: Option<(i32, i32)>,
    /// Taramaların göreli olduğu oyuncu chunk'ı.
    center: Option<(i32, i32, i32)>,
    /// Bu indeksten önceki tüm üretim ofsetleri yüklü (ya da üretiliyor).
    gen_frontier: usize,
    /// Bu indeksten önceki tüm örme ofsetleri GPU'da hazır.
    mesh_frontier: usize,
    /// Yükleme ekranı için gerekli yakın çevre ofset sayısı.
    loading_ready_count: usize,
    loading_started: Option<Instant>,
    last_rescan: Option<Instant>,
    /// Megabuffer doldu uyarısı yalnızca bir kez yazılsın.
    pub warned_full: bool,
}

impl StreamingState {
    /// Taramayı baştan başlat (oyuncu chunk değiştirdi, ayar değişti, dünya yüklendi...).
    pub fn reset_scan(&mut self) {
        self.gen_frontier = 0;
        self.mesh_frontier = 0;
    }

    pub fn reset_all(&mut self) {
        self.reset_scan();
        self.center = None;
        self.loading_started = None;
    }

    pub fn mesh_frontier(&self) -> usize {
        self.mesh_frontier
    }
}

#[inline]
fn add(a: (i32, i32, i32), b: (i32, i32, i32)) -> (i32, i32, i32) {
    (a.0 + b.0, a.1 + b.1, a.2 + b.2)
}

#[inline]
fn in_world(c: (i32, i32, i32)) -> bool {
    c.2 >= WORLD_MIN_CHUNK_Z && c.2 <= WORLD_MAX_CHUNK_Z
}

/// Chunk'ta en az bir (hava olmayan) blok var mı? Hiç bloğu olmayan chunk
/// komşularından bağımsız olarak hiç yüz üretmez.
#[inline]
fn has_any_block(data: &[u32; 4096]) -> bool {
    data.iter().any(|&d| d & 0xFF != 0)
}

impl VoxelEngineApp {
    /// Oyuncunun bulunduğu (dikeyde dünya sınırlarına sıkıştırılmış) chunk.
    pub(crate) fn player_chunk(&self) -> (i32, i32, i32) {
        let cam = self.camera_pos.unwrap_or(cgmath::Point3::new(0.0, 0.0, 80.0));
        (
            (cam.x / 16.0).floor() as i32,
            (cam.y / 16.0).floor() as i32,
            ((cam.z / 16.0).floor() as i32).clamp(WORLD_MIN_CHUNK_Z, WORLD_MAX_CHUNK_Z),
        )
    }

    fn ensure_stream_offsets(&mut self) {
        let r = self.settings.render_distance;
        let v = self.settings.vertical_distance;
        if self.streaming.config == Some((r, v)) {
            return;
        }
        self.streaming.gen_offsets = sorted_offsets(r + 1, v + 1);
        self.streaming.mesh_offsets = sorted_offsets(r, v);
        self.streaming.loading_ready_count = self
            .streaming
            .mesh_offsets
            .iter()
            .take_while(|&&(x, y, z)| x * x + y * y + z * z * 2 <= LOADING_READY_KEY)
            .count();
        self.streaming.config = Some((r, v));
        self.streaming.reset_scan();
        // Mesafe küçüldüyse dışarıda kalanlar hemen bırakılsın
        if let Some(center) = self.streaming.center {
            self.apply_chunk_retention(center);
        }
    }

    /// Yükleme ekranının bitmesi için hazır olması gereken ofset sayısı.
    pub(crate) fn streaming_loading_target(&self) -> usize {
        self.streaming.loading_ready_count
    }

    /// Görüş/dikey mesafe değişince çağrılır.
    pub(crate) fn on_render_distance_changed(&mut self) {
        self.streaming.config = None;
        self.ensure_stream_offsets();
    }

    /// Dünya değişti/sıfırlandı: eski işlerin sonuçları geçersiz.
    pub(crate) fn reset_streaming_for_new_world(&mut self) {
        self.mesh_epoch = self.mesh_epoch.wrapping_add(1).max(1);
        self.chunk_light.clear();
        self.generated_tops.clear();
        self.generating_meshes.clear();
        self.pending_meshes.clear();
        self.dirty_meshes.clear();
        self.urgent_upload_chunks.clear();
        self.streaming.reset_all();
        self.streaming.warned_full = false;
    }

    /// Tutma alanı dışına çıkan chunk verilerini ve mesh'leri bırakır.
    fn apply_chunk_retention(&mut self, center: (i32, i32, i32)) {
        let r = self.settings.render_distance;
        let v = self.settings.vertical_distance;
        let keep_data = |c: &(i32, i32, i32)| {
            horizontal_in_radius(c.0 - center.0, c.1 - center.1, r + 3) && (c.2 - center.2).abs() <= v + 3
        };
        let keep_mesh = |c: &(i32, i32, i32)| {
            horizontal_in_radius(c.0 - center.0, c.1 - center.1, r + 1) && (c.2 - center.2).abs() <= v + 1
        };

        let meshes_out: Vec<_> = self.mesh_cache.keys().copied().filter(|c| !keep_mesh(c)).collect();
        for coords in meshes_out {
            self.remove_mesh(coords);
        }
        // GPU'ya yüklenmeyi bekleyen ama artık uzakta kalan mesh'ler
        self.pending_meshes.retain(|c| keep_mesh(c));

        let chunks_out: Vec<_> = self.chunk_cache.keys().copied().filter(|c| !keep_data(c)).collect();
        for coords in chunks_out {
            self.unload_chunk_data(coords);
        }
        self.generating_chunks.retain(|c| keep_data(c));
        let generating = &self.generating_chunks;
        self.chunk_job_tokens.retain(|coords, _| generating.contains(coords));
        self.dirty_meshes.retain(|c| keep_mesh(c));
        self.urgent_upload_chunks.retain(|c| keep_mesh(c));
        self.prune_light_caches(center, r + 5);
    }

    /// Arka plandan gelen üretilmiş chunk'ları alır.
    fn receive_generated_chunks(&mut self) {
        let Some(receiver) = self.chunk_receiver.take() else { return };
        while let Ok((coords, token, data)) = receiver.try_recv() {
            if !self.claim_chunk_job(coords, token) {
                continue;
            }
            self.deactivate_mechanical_chunk(coords);
            self.chunk_cache.insert(coords, data);
            self.activate_mechanical_chunk(coords);
            self.mesh_dirty = true;

            let (cx, cy, cz) = coords;
            // Işık Taşı (9) kaynaklarını kaydet + ısı yay
            for (i, &raw) in data.iter().enumerate() {
                if raw & 0xFF == 9 {
                    let i = i as i32;
                    let (x, y, z) = (i % 16, (i / 16) % 16, i / 256);
                    let (wx, wy, wz) = (cx * 16 + x, cy * 16 + y, cz * 16 + z);
                    self.light_sources.insert((wx, wy, wz));
                    self.propagate_heat(wx, wy, wz, 160);
                }
            }

            // Zaten örülmüş komşular sınır yüzlerini ve ışığını yeniden hesaplasın
            self.on_chunk_arrived(coords);
        }
        self.chunk_receiver = Some(receiver);
    }

    /// Örülmüş mesh'leri alıp GPU yükleme kuyruğuna koyar.
    fn receive_built_meshes(&mut self) {
        let Some(receiver) = self.mesh_receiver.take() else { return };
        while let Ok((coords, epoch, mesh)) = receiver.try_recv() {
            if epoch != self.mesh_epoch {
                continue; // önceki dünyadan kalma
            }
            self.generating_meshes.remove(&coords);
            if !self.chunk_cache.contains_key(&coords) {
                continue; // bu arada bellekten çıkarıldı
            }
            let mut mesh = mesh;
            if let Some(light) = mesh.light.take() {
                // Dinamik nesneler ışığı blok verisinden okur
                self.apply_light_writeback(coords, &light);
            }
            self.pending_meshes.insert(coords, mesh);
        }
        self.mesh_receiver = Some(receiver);
    }

    fn mesh_jobs_budget(&self) -> usize {
        self.settings
            .chunk_speed
            .max_jobs_in_flight(rayon::current_num_threads())
    }

    /// Eksik chunk'ları yakından uzağa üretir (veya diskten/önbellekten geri alır).
    fn dispatch_chunk_generation(&mut self, center: (i32, i32, i32)) {
        let budget = self.mesh_jobs_budget();
        if self.generating_chunks.len() >= budget {
            return;
        }
        let Some(sender) = self.chunk_sender.clone() else { return };
        // Taranan her ofset ya yüklü, ya üretiliyor ya da şimdi gönderiliyor;
        // bütçe dolduğunda cephe gönderilemeyen ofsette kalır.
        let total = self.streaming.gen_offsets.len();
        let mut idx = self.streaming.gen_frontier;
        let mut scanned = 0;
        while idx < total && scanned < SCAN_LIMIT_PER_FRAME {
            let coords = add(center, self.streaming.gen_offsets[idx]);
            idx += 1;
            scanned += 1;
            if !in_world(coords) || self.chunk_cache.contains_key(&coords) || self.generating_chunks.contains(&coords) {
                self.streaming.gen_frontier = idx;
                continue;
            }
            if self.restore_unloaded_chunk(coords) {
                self.mesh_dirty = true;
                self.on_chunk_arrived(coords);
                self.streaming.gen_frontier = idx;
                continue;
            }
            if self.generating_chunks.len() >= budget {
                break;
            }
            // Bu chunk artık "üretiliyor": cephe ilerleyebilir
            self.generating_chunks.insert(coords);
            let token = self.next_chunk_job_token;
            self.next_chunk_job_token = self.next_chunk_job_token.wrapping_add(1).max(1);
            self.chunk_job_tokens.insert(coords, token);
            let tx = sender.clone();
            let seed = self.world_seed;
            rayon::spawn(move || {
                let data = worker_generate_chunk(coords.0, coords.1, coords.2, seed);
                let _ = tx.send((coords, token, data));
            });
            self.streaming.gen_frontier = idx;
        }
    }

    /// Örme için gereken komşu veriler hazır mı? Işık ve sınır yüzleri için
    /// 26 komşunun tamamı beklenir; dünya dışındakiler ve üretim alanının
    /// dışında kaldığı için hiç gelmeyecek olanlar beklenmez.
    fn mesh_neighbors_ready(&self, coords: (i32, i32, i32)) -> bool {
        let Some(center) = self.streaming.center else { return true };
        let r = self.settings.render_distance;
        let v = self.settings.vertical_distance;
        for dz in -1..=1 {
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let n = (coords.0 + dx, coords.1 + dy, coords.2 + dz);
                    if n == coords || !in_world(n) || self.chunk_cache.contains_key(&n) {
                        continue;
                    }
                    let generated_here = horizontal_in_radius(n.0 - center.0, n.1 - center.1, r + 1)
                        && (n.2 - center.2).abs() <= v + 1;
                    if generated_here {
                        return false;
                    }
                }
            }
        }
        true
    }

    /// Bir chunk'ı örmek için arka plana gönderir. Komşu verisi eksikse (ve
    /// gelecekse) bekler: aksi halde kenarda fazladan yüz ve yanlış ışık üretilip
    /// komşu gelince tekrar örmek gerekirdi.
    fn try_dispatch_mesh(&mut self, coords: (i32, i32, i32), require_neighbors: bool) -> bool {
        let Some(center_data) = self.chunk_cache.get(&coords) else { return false };
        let empty = !has_any_block(center_data);
        if require_neighbors && !self.mesh_neighbors_ready(coords) {
            return false;
        }
        // Işığı etkileyen bir değişiklik varsa etkilenen diğer chunk'lar da örülür
        self.refresh_chunk_light(coords);
        let sky = self.sky_mask_for(coords);
        if empty && self.trivially_sky_lit(coords, &sky) {
            // Bloksuz, gökyüzüne açık chunk: boş mesh + gündüz ışığı, işçiye gerek yok
            self.fill_daylight(coords);
            self.dirty_meshes.remove(&coords);
            self.pending_meshes.insert(coords, ChunkMesh::default());
            return true;
        }
        let Some(sender) = self.mesh_sender.clone() else { return false };
        // Bloksuz ama karanlık/ışık kaynağına yakın chunk: yalnızca ışığı hesaplanır
        let input = self.build_mesh_input(coords, sky, empty);
        self.dirty_meshes.remove(&coords);
        self.generating_meshes.insert(coords);
        let epoch = self.mesh_epoch;
        rayon::spawn(move || {
            let mesh = worker_build_chunk_mesh(&input);
            let _ = sender.send((coords, epoch, mesh));
        });
        true
    }

    fn dispatch_mesh_builds(&mut self, center: (i32, i32, i32)) {
        let budget = self.mesh_jobs_budget();
        let r = self.settings.render_distance;
        let v = self.settings.vertical_distance;
        let in_mesh_range = |c: &(i32, i32, i32)| {
            horizontal_in_radius(c.0 - center.0, c.1 - center.1, r) && (c.2 - center.2).abs() <= v
        };

        // 1) Düzenlenen (kirli) chunk'lar önce: oyuncunun yaptığı değişiklik hemen görünsün.
        if !self.dirty_meshes.is_empty() {
            let mut dirty: Vec<(i32, i32, i32)> = self.dirty_meshes.iter().copied().collect();
            dirty.sort_by_key(|c| {
                let urgent = self.urgent_upload_chunks.contains(c);
                let d = (c.0 - center.0).pow(2) + (c.1 - center.1).pow(2) + (c.2 - center.2).pow(2);
                (!urgent, d)
            });
            for coords in dirty {
                if self.generating_meshes.len() >= budget {
                    break;
                }
                if !in_mesh_range(&coords) {
                    // Görüş dışında: eski mesh'i bırak, geri gelince sıfırdan örülür
                    self.dirty_meshes.remove(&coords);
                    self.urgent_upload_chunks.remove(&coords);
                    if self.mesh_cache.contains_key(&coords) {
                        self.remove_mesh(coords);
                    }
                    continue;
                }
                if self.generating_meshes.contains(&coords) {
                    continue; // eski iş bitince tekrar örülecek
                }
                if !self.chunk_cache.contains_key(&coords) {
                    self.dirty_meshes.remove(&coords);
                    continue;
                }
                // Düzenlemelerde komşu beklenmez (komşular zaten yüklü olur)
                self.try_dispatch_mesh(coords, false);
            }
        }

        // 2) Yakından uzağa eksik mesh'ler
        if self.generating_meshes.len() >= budget {
            return;
        }
        let total = self.streaming.mesh_offsets.len();
        let mut idx = self.streaming.mesh_frontier;
        let mut contiguous = true;
        let mut scanned = 0;
        while idx < total && scanned < SCAN_LIMIT_PER_FRAME {
            let coords = add(center, self.streaming.mesh_offsets[idx]);
            idx += 1;
            scanned += 1;
            if !in_world(coords) {
                if contiguous {
                    self.streaming.mesh_frontier = idx;
                }
                continue;
            }
            if self.mesh_cache.contains_key(&coords) {
                if contiguous {
                    self.streaming.mesh_frontier = idx;
                }
                continue;
            }
            // Henüz hazır değil (veri yok / örülüyor / yükleme bekliyor): cephe burada durur
            contiguous = false;
            if self.generating_meshes.contains(&coords) || self.pending_meshes.contains(&coords) {
                continue;
            }
            if self.generating_meshes.len() >= budget {
                break;
            }
            self.try_dispatch_mesh(coords, true);
        }
    }

    /// Her kare: chunk/mesh sonuçlarını al, gerekirse tutma alanını uygula,
    /// yeni işleri dağıt, yükleme ekranını yönet.
    pub(crate) fn update_chunk_streaming(&mut self) {
        self.ensure_stream_offsets();
        self.receive_generated_chunks();
        self.receive_built_meshes();

        let center = self.player_chunk();
        if self.streaming.center != Some(center) {
            self.streaming.center = Some(center);
            self.current_chunk = center;
            self.apply_chunk_retention(center);
            self.streaming.reset_scan();
        }
        // Emniyet: ara sıra taramayı baştan başlat (kaybolan iş / dış değişiklik)
        let now = Instant::now();
        if self
            .streaming
            .last_rescan
            .map_or(true, |t| now.duration_since(t) > Duration::from_secs(2))
        {
            self.streaming.last_rescan = Some(now);
            self.streaming.reset_scan();
        }

        self.dispatch_chunk_generation(center);
        self.dispatch_mesh_builds(center);
        self.update_loading_state();
    }

    fn update_loading_state(&mut self) {
        if self.game_state != crate::game_state::GameState::Loading {
            self.streaming.loading_started = None;
            return;
        }
        let started = *self.streaming.loading_started.get_or_insert_with(Instant::now);
        let ready = self.streaming.mesh_frontier >= self.streaming.loading_ready_count
            && self.streaming.loading_ready_count > 0;
        if !ready && started.elapsed() < LOADING_TIMEOUT {
            return;
        }
        self.game_state = crate::game_state::GameState::Playing;
        println!(
            "✅ Dünya başarıyla yüklendi! ({} mesh hazır, {:.1} sn)",
            self.mesh_cache.len(),
            started.elapsed().as_secs_f32()
        );
        self.streaming.loading_started = None;

        // Co-op client: dünya yüklendi, host'un değişikliklerini iste
        if let Some(net) = &self.net {
            if !net.is_host {
                net.send_all(&crate::net::NetMessage::RequestWorld);
            }
        }
        if self.is_new_world {
            println!("🌍 Yeni dünyadasınız, güvenli zemin aranıyor...");
            // find_spawn'ın seçtiği sütunda tara; settle_spawn_z yaprağı zemin sayar
            let sp = self.camera_pos.unwrap_or(cgmath::Point3::new(0.5, 0.5, 100.0));
            let spawn_z = self.settle_spawn_z(sp.x.floor() as i32, sp.y.floor() as i32, 100.0);
            println!("📍 Karakter ({:.1}, {:.1}, {:.1}) noktasına indiriliyor.", sp.x, sp.y, spawn_z);
            self.camera_pos = Some(cgmath::Point3::new(sp.x, sp.y, spawn_z));
            self.prev_camera_pos = self.camera_pos;
            self.is_new_world = false;
        } else {
            // Kayıtlı dünya: arazi üreticisi değişmiş olabilir; oyuncu artık bir
            // bloğun içinde kalıyorsa üstteki ilk boş yere çıkar
            self.unstick_player();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retention_unloads_far_chunks_but_keeps_near() {
        let mut app = VoxelEngineApp::default();
        app.settings.render_distance = 4;
        app.settings.vertical_distance = 2;
        app.camera_pos = Some(cgmath::Point3::new(8.0, 8.0, 8.0));
        app.chunk_cache.insert((0, 0, 0), [0u32; 4096]);
        app.chunk_cache.insert((6, 0, 0), [0u32; 4096]); // R+2: veri tutulur
        app.chunk_cache.insert((9, 0, 0), [0u32; 4096]); // R+5: bırakılır
        app.chunk_cache.insert((0, 0, 7), [0u32; 4096]); // dikey V+5: bırakılır
        app.update_chunk_streaming();
        assert!(app.chunk_cache.contains_key(&(0, 0, 0)));
        assert!(app.chunk_cache.contains_key(&(6, 0, 0)));
        assert!(!app.chunk_cache.contains_key(&(9, 0, 0)));
        assert!(!app.chunk_cache.contains_key(&(0, 0, 7)));
    }

    #[test]
    fn generation_is_nearest_first_and_bounded() {
        let mut app = VoxelEngineApp::default();
        let (tx, rx) = std::sync::mpsc::channel();
        app.chunk_sender = Some(tx);
        app.chunk_receiver = Some(rx);
        app.settings.render_distance = 3;
        app.settings.vertical_distance = 1;
        app.camera_pos = Some(cgmath::Point3::new(8.0, 8.0, 88.0));
        app.update_chunk_streaming();
        let budget = app.mesh_jobs_budget();
        assert!(!app.generating_chunks.is_empty());
        assert!(app.generating_chunks.len() <= budget);
        // İlk işlerden biri oyuncunun kendi chunk'ı olmalı
        assert!(app.generating_chunks.contains(&(0, 0, 5)));
    }

    #[test]
    fn empty_sky_chunk_gets_empty_mesh_and_daylight_without_worker() {
        let mut app = VoxelEngineApp::default();
        app.world_seed = 12345;
        app.chunk_cache.insert((0, 0, 20), [0u32; 4096]);
        assert!(app.try_dispatch_mesh((0, 0, 20), true));
        assert!(app.generating_meshes.is_empty());
        assert_eq!(app.pending_meshes.len(), 1);
        assert_eq!(app.get_sunlight(5, 5, 20 * 16 + 3), 15);
    }

    #[test]
    fn empty_underground_chunk_still_gets_its_light_computed() {
        let mut app = VoxelEngineApp::default();
        app.world_seed = 12345;
        let (tx, rx) = std::sync::mpsc::channel();
        app.mesh_sender = Some(tx);
        app.mesh_receiver = Some(rx);
        let mut cave = [0u32; 4096];
        cave[(8 << 8) | (8 << 4) | 8] = 9; // ışık taşı (bloklu chunk komşuda)
        app.chunk_cache.insert((0, 0, -4), [0u32; 4096]);
        app.chunk_cache.insert((1, 0, -4), cave);
        assert!(app.try_dispatch_mesh((0, 0, -4), false));
        assert!(app.generating_meshes.contains(&(0, 0, -4)));
        let deadline = Instant::now() + Duration::from_secs(10);
        while app.generating_meshes.contains(&(0, 0, -4)) && Instant::now() < deadline {
            app.receive_built_meshes();
        }
        // Işık taşı (24,8,-56) → komşu chunk'ın x=15 hücresine 15-9=6 seviye
        assert_eq!(app.get_torchlight(15, 8, -4 * 16 + 8), 6);
        assert_eq!(app.get_sunlight(15, 8, -4 * 16 + 8), 0);
    }

    /// Akışı (üretim + örme işçileri) gerçekten çalıştırır; dengeye gelince
    /// her örülmüş chunk'ın blok verisindeki ışık, o anki veriyle sıfırdan
    /// hesaplanan ışıkla aynı olmalı (eksik/geç tetiklenen yeniden aydınlatma yok).
    fn settle_streaming(app: &mut VoxelEngineApp) {
        let deadline = Instant::now() + Duration::from_secs(120);
        let mut quiet = 0;
        while Instant::now() < deadline {
            app.update_chunk_streaming();
            // GPU yüklemesi yerine: bekleyen mesh'ler doğrudan hazır sayılır
            while let Some((c, m)) = app.pending_meshes.pop_front() {
                app.mesh_cache.insert(c, m);
            }
            let busy = !app.generating_chunks.is_empty()
                || !app.generating_meshes.is_empty()
                || !app.dirty_meshes.is_empty();
            quiet = if busy { 0 } else { quiet + 1 };
            if quiet > 50 {
                return;
            }
            std::thread::sleep(Duration::from_millis(2));
        }
        panic!("akış dengeye gelmedi");
    }

    fn stale_light_chunks(app: &mut VoxelEngineApp) -> Vec<((i32, i32, i32), usize)> {
        let mut stale = Vec::new();
        let coords: Vec<_> = app.mesh_cache.iter().filter(|(_, m)| !m.vertices.is_empty()).map(|(c, _)| *c).collect();
        for c in coords {
            let sky = app.sky_mask_for(c);
            let input = app.build_mesh_input(c, sky, true);
            let fresh = crate::world::light::compute_light(&input.nb, &input.sky).packed_center();
            let data = app.chunk_cache[&c];
            let diff = data.iter().zip(fresh.iter()).filter(|(d, f)| ((**d >> 8) & 0xFF) as u8 != **f).count();
            if diff > 0 {
                stale.push((c, diff));
            }
        }
        stale
    }

    fn streaming_app(seed: u32) -> VoxelEngineApp {
        let mut app = VoxelEngineApp::default();
        app.world_seed = seed;
        app.settings.render_distance = 3;
        app.settings.vertical_distance = 1;
        let (tx, rx) = std::sync::mpsc::channel();
        app.chunk_sender = Some(tx);
        app.chunk_receiver = Some(rx);
        let (tx, rx) = std::sync::mpsc::channel();
        app.mesh_sender = Some(tx);
        app.mesh_receiver = Some(rx);
        let h = crate::world::terrain::make_height_fn(seed)(8, 8);
        app.camera_pos = Some(cgmath::Point3::new(8.5, 8.5, h as f32 + 2.0));
        app
    }

    #[test]
    fn streamed_world_light_matches_a_fresh_computation() {
        let mut app = streaming_app(424242);
        settle_streaming(&mut app);
        assert!(app.mesh_cache.len() > 50);
        let stale = stale_light_chunks(&mut app);
        assert!(stale.is_empty(), "eski ışıkla kalan chunk'lar: {:?}", stale);

        // Oyuncu yürüdü: yeni chunk'lar geldi, eskileri tutuldu
        app.camera_pos = Some(cgmath::Point3::new(8.5 + 40.0, 8.5 + 24.0, app.camera_pos.unwrap().z));
        settle_streaming(&mut app);
        let stale = stale_light_chunks(&mut app);
        assert!(stale.is_empty(), "yürüdükten sonra eski ışıkla kalan chunk'lar: {:?}", stale);
    }

    #[test]
    fn edits_relight_every_affected_chunk() {
        let mut app = streaming_app(424242);
        settle_streaming(&mut app);
        let cam = app.camera_pos.unwrap();
        let (x, y) = (cam.x.floor() as i32, cam.y.floor() as i32);
        let z = cam.z.floor() as i32;
        // Başın üstüne geniş bir tavan + yanına ışık taşı + bir kuyu kaz
        for dx in -6..=6 {
            for dy in -6..=6 {
                app.set_block_at(x + dx, y + dy, z + 3, 2);
            }
        }
        app.set_block_at(x + 2, y, z, 9);
        for dz in 1..12 {
            app.set_block_at(x - 3, y - 3, z - dz, 0);
        }
        settle_streaming(&mut app);
        let stale = stale_light_chunks(&mut app);
        assert!(stale.is_empty(), "düzenlemeden sonra eski ışıkla kalan chunk'lar: {:?}", stale);
        assert!(app.get_torchlight(x + 3, y, z) >= 13, "ışık taşının yanı aydınlık");
        assert!(app.get_sunlight(x, y, z + 1) < 15, "tavanın altı gölgede");
    }

    #[test]
    fn meshing_waits_for_all_neighbours_inside_the_generation_area() {
        let mut app = VoxelEngineApp::default();
        app.world_seed = 12345;
        app.settings.render_distance = 4;
        app.settings.vertical_distance = 2;
        app.streaming.center = Some((0, 0, 4));
        let mut stone = [0u32; 4096];
        stone[0] = 2;
        for dz in -1..=1 {
            for dy in -1..=1 {
                for dx in -1..=1 {
                    if (dx, dy, dz) != (1, 1, 1) {
                        app.chunk_cache.insert((dx, dy, 4 + dz), stone);
                    }
                }
            }
        }
        assert!(!app.mesh_neighbors_ready((0, 0, 4)), "köşe komşusu (1,1,5) gelecek");
        app.chunk_cache.insert((1, 1, 5), stone);
        assert!(app.mesh_neighbors_ready((0, 0, 4)));
    }
}
