// ============================================================================
//  Dünya: blok erişimi, ışık/ısı/destek yayılımı, collapse, mesh üreticileri,
//  blok tick'leri — app/mod.rs'ten ayrıldı.
// ============================================================================
use super::VoxelEngineApp;
use super::notify::NoticeKind;
use cgmath::Vector3;
use crate::vulkan::types::Vertex;
use crate::physics::CollapseGroup;
use crate::physics::DroppedItem;
use crate::game_state::GameMode;
use crate::world::mesh::worker_add_face;
use std::time::Instant;

impl VoxelEngineApp {
    /// Claims a generated chunk result only if it belongs to the newest job
    /// for that coordinate. Late workers from an unloaded or previous world
    /// are ignored instead of overwriting newer/persistent data.
    pub(crate) fn claim_chunk_job(
        &mut self,
        coords: (i32, i32, i32),
        token: u64,
    ) -> bool {
        if self.chunk_job_tokens.get(&coords).copied() != Some(token) {
            return false;
        }
        self.chunk_job_tokens.remove(&coords);
        self.generating_chunks.remove(&coords);
        true
    }

    /// Bir chunk'ı disk/backing-store ömrüne yükseltir.
    pub(crate) fn mark_chunk_persistent(&mut self, coords: (i32, i32, i32)) {
        self.persistent_chunks.insert(coords);
    }

    /// Görüş alanından çıkan chunk'ı kaldırır; yalnızca kalıcı olanların verisini saklar.
    pub(crate) fn unload_chunk_data(&mut self, coords: (i32, i32, i32)) {
        self.deactivate_mechanical_chunk(coords);
        let Some(data) = self.chunk_cache.remove(&coords) else {
            return;
        };
        if self.persistent_chunks.contains(&coords) {
            self.unloaded_chunk_cache.insert(coords, data);
        } else {
            self.unloaded_chunk_cache.remove(&coords);
        }
    }

    /// Daha önce unload edilmiş kalıcı bir chunk'ı aktif cache'e geri taşır.
    pub(crate) fn restore_unloaded_chunk(&mut self, coords: (i32, i32, i32)) -> bool {
        let Some(data) = self.unloaded_chunk_cache.remove(&coords) else {
            return false;
        };
        self.chunk_cache.insert(coords, data);
        self.activate_mechanical_chunk(coords);
        true
    }

    pub(crate) fn initialize_sunlight(&mut self) {
        println!("🌞 Güneş ışıkları başlatılıyor...");
        let mut columns = std::collections::HashSet::new();
        for &(cx, cy, _) in self.chunk_cache.keys() {
            columns.insert((cx, cy));
        }

        let mut queue = std::collections::VecDeque::new();

        for &(cx, cy) in &columns {
            for lx in 0..16 {
                for ly in 0..16 {
                    let world_x = cx * 16 + lx;
                    let world_y = cy * 16 + ly;
                    let mut hit_opaque = false;
                    
                    // Z'yi yukarıdan aşağıya tara
                    for world_z in (-128i32..384i32).rev() {
                        let chunk_z = world_z.div_euclid(16);
                        let local_z = world_z.rem_euclid(16);
                        
                        if let Some(data) = self.chunk_cache.get_mut(&(cx, cy, chunk_z)) {
                            let idx = (local_z * 256) + (ly * 16) + lx;
                            let b = data[idx as usize] & 0xFF;
                            let is_transparent = crate::blocks::light_transparent(b);
                            
                            if is_transparent && !hit_opaque {
                                data[idx as usize] = (data[idx as usize] & 0xFFFFF0FF) | (15 << 8);
                                queue.push_back((world_x, world_y, world_z, 15));
                            } else {
                                hit_opaque = true;
                            }
                        }
                    }
                }
            }
        }
        
        // Yatay yayılım (Sadece 1 adım BFS ile tünel ağızlarını hafif aydınlat)
        let dirs = [(1,0,0), (-1,0,0), (0,1,0), (0,-1,0)]; // Sadece yatay
        while let Some((x, y, z, light)) = queue.pop_front() {
            if light <= 14 { continue; } // Sadece çok hızlı, 1 birimlik sızma yapalım şimdilik
            for &(dx, dy, dz) in &dirs {
                let nx = x + dx;
                let ny = y + dy;
                let nz = z + dz;
                let n_light = self.get_sunlight(nx, ny, nz);
                if n_light < light - 1 {
                    let b = self.get_block_at(nx, ny, nz);
                    let is_transparent = crate::blocks::light_transparent(b);
                    if is_transparent {
                        self.set_sunlight(nx, ny, nz, light - 1);
                    }
                }
            }
        }
        println!("🌞 Güneş ışıkları tamamlandı.");
    }
    // Mesh kaldırırken aynı zamanda Megabuffer'daki yerini de serbest bırakmalıyız
    pub(crate) fn remove_mesh(&mut self, coords: (i32, i32, i32)) {
        self.mesh_cache.remove(&coords);
        if let Some(alloc) = self.chunk_allocations.remove(&coords) {
            if let Some(va) = &mut self.vertex_allocator {
                va.free(
                    alloc.vertex_offset as u32 * std::mem::size_of::<Vertex>() as u32,
                    alloc.vertex_size_bytes,
                );
            }
            if let Some(ia) = &mut self.index_allocator {
                // Index allocator operates on bytes
                ia.free(
                    alloc.index_offset as u32 * std::mem::size_of::<u32>() as u32,
                    alloc.index_size_bytes,
                );
            }
        }
    }
    // impl VoxelEngineApp içindeki fonksiyonlar:
    pub(crate) fn spawn_drop(&mut self, bx: i32, by: i32, bz: i32, block_id: u32, count: u32) {
        self.spawn_drop_data(bx, by, bz, block_id, count, 0);
    }

    /// data (dayanıklılık/kalite) taşıyan düşürme — sandık içeriği gibi
    /// aşınmış eşyalar dökülürken veri kaybolmasın.
    pub(crate) fn spawn_drop_data(&mut self, bx: i32, by: i32, bz: i32, block_id: u32, count: u32, data: u32) {
        if block_id == 0 || count == 0 { return; }
        // Creative'de fiziksel düşme yok, direkt envantere (eski davranış)
        if self.game_mode == GameMode::Creative {
            self.inventory.add_item_data(block_id, count, data);
            return;
        }
        let n = self.dropped_items.len() as u32;
        let h = ((bx.wrapping_mul(7) ^ by.wrapping_mul(13) ^ bz.wrapping_mul(17)) as u32)
            ^ n.wrapping_mul(2654435761);
        let jx = ((h & 0xFF) as f32 / 255.0 - 0.5) * 0.4;
        let jy = (((h >> 8) & 0xFF) as f32 / 255.0 - 0.5) * 0.4;
        self.dropped_items.push(DroppedItem {
            id: 0, // yerel: kendi madenciliğin (her oyuncu kendi düşüşünü alır)
            x: bx as f32 + 0.5 + jx,
            y: by as f32 + 0.5 + jy,
            z: bz as f32 + 0.3,
            vx: 0.0,
            vy: 0.0,
            vz: 1.5, // küçük zıplama
            block_id,
            count,
            data,
            age: 0.0,
        });
    }

    /// Co-op: HOST-yetkili yere düşen eşya (yaratık ganimeti). id atanır → herkese
    /// senkronlanır, herkes görür ve toplayabilir. Tek oyuncuda da çalışır (id verilir
    /// ama ağ yoksa sadece yerel toplanır).
    pub(crate) fn spawn_drop_networked(&mut self, bx: i32, by: i32, bz: i32, block_id: u32, count: u32) {
        if block_id == 0 || count == 0 { return; }
        let id = self.next_drop_id;
        self.next_drop_id += 1;
        let n = self.dropped_items.len() as u32;
        let h = ((bx.wrapping_mul(7) ^ by.wrapping_mul(13) ^ bz.wrapping_mul(17)) as u32)
            ^ n.wrapping_mul(2654435761);
        let jx = ((h & 0xFF) as f32 / 255.0 - 0.5) * 0.4;
        let jy = (((h >> 8) & 0xFF) as f32 / 255.0 - 0.5) * 0.4;
        self.dropped_items.push(DroppedItem {
            id,
            x: bx as f32 + 0.5 + jx,
            y: by as f32 + 0.5 + jy,
            z: bz as f32 + 0.3,
            vx: 0.0,
            vy: 0.0,
            vz: 1.5,
            block_id,
            count,
            data: 0,
            age: 0.0,
        });
    }

    pub(crate) fn execute_block_break(
        &mut self,
        map_x: i32, map_y: i32, map_z: i32,
        chunk_x: i32, chunk_y: i32, chunk_z: i32,
        local_x: i32, local_y: i32, local_z: i32,
        block_type: u32,
    ) {
        if let Some(audio) = &self.audio_engine {
            audio.play_sound("sounds/break.ogg");
        }
        let hash = (map_x.wrapping_mul(73856093) ^ map_y.wrapping_mul(19349663) ^ map_z.wrapping_mul(83492791)) as u32;
        
        let tool_id = self.inventory.get_selected_block_id();
        let can_harvest = crate::blocks::can_harvest_block(tool_id, block_type);
        
        if can_harvest || self.game_mode == GameMode::Creative {
            match block_type {
                // Taş (Kırıldığında Kırık Taş düşer)
                2 => {
                    self.spawn_drop(map_x, map_y, map_z, 21, 1);
                }
                // Sandık (Kırıldığında içindekiler düşer)
                39 => {
                    if let Some(chest) = self.chest_inventories.remove(&(map_x, map_y, map_z)) {
                        for item_opt in chest {
                            if let Some(item) = item_opt {
                                self.spawn_drop_data(map_x, map_y, map_z, item.block_id, item.count, item.data);
                            }
                        }
                    }
                    if self.open_chest_pos == Some((map_x, map_y, map_z)) {
                        self.close_inventory();
                    }
                    // Kırılan sandığın kapak animasyonunu anında durdur
                    if self.chest_anim_pos == Some((map_x, map_y, map_z)) {
                        self.chest_anim_pos = None;
                        self.chest_anim_t = 0.0;
                    }
                    self.spawn_drop(map_x, map_y, map_z, 39, 1); // Sandığın kendisi
                }
                // Yapraklar: %10 elma, %20 çubuk
                7 | 40 | 41 => {
                    if hash % 10 == 0 {
                        self.spawn_drop(map_x, map_y, map_z, 42, 1);
                    } else if hash % 5 == 0 {
                        self.spawn_drop(map_x, map_y, map_z, 45, 1);
                    }
                }
                // Çimen Bloğu: Toprak düşürür
                1 => {
                    self.spawn_drop(map_x, map_y, map_z, 3, 1); // Toprak (Dirt)
                }
                // Uzun Çimen: %50 bitki halatı + %40 buğday tohumu (tarımın başlangıcı)
                26 => {
                    if hash % 2 == 0 {
                        self.spawn_drop(map_x, map_y, map_z, 46, 1);
                    }
                    if hash % 5 < 2 {
                        self.spawn_drop(map_x, map_y, map_z, 96, 1);
                    }
                }
                // Çakıl: Kendini ve %20 ihtimalle çakmak taşı
                10 => {
                    self.spawn_drop(map_x, map_y, map_z, 10, 1);
                    if hash % 5 == 0 {
                        self.spawn_drop(map_x, map_y, map_z, 43, 1);
                    }
                }
                // Cevherler artık blok değil ITEM düşürür (v0.2.2)
                16 => { self.spawn_drop(map_x, map_y, map_z, 55, 1); } // Kömür
                17 => { self.spawn_drop(map_x, map_y, map_z, 56, 1); } // Ham Bakır
                18 => { self.spawn_drop(map_x, map_y, map_z, 57, 1); } // Ham Demir
                19 => { self.spawn_drop(map_x, map_y, map_z, 58, 1); } // Obsidyen Parçası
                // Kapılar: hangi yarısı kırılırsa kırılsın tek kapı eşyası düşer
                66..=71 => {
                    let alt = if crate::blocks::door_is_top(block_type) { block_type - 1 } else { block_type };
                    self.spawn_drop(map_x, map_y, map_z, alt, 1);
                }
                // Sürülmüş toprak: toprak düşürür
                90 => {
                    self.spawn_drop(map_x, map_y, map_z, 3, 1);
                }
                // Ekinler (v0.2.3): olgunsa ürün + tohum, değilse yalnız tohum/fide
                91 => { // buğday
                    let stage = self.get_orient(map_x, map_y, map_z) & 3;
                    if stage >= crate::blocks::CROP_MAX_STAGE {
                        self.spawn_drop(map_x, map_y, map_z, 95, 1);          // buğday
                        self.spawn_drop(map_x, map_y, map_z, 96, 1 + (hash % 2)); // tohum
                    } else {
                        self.spawn_drop(map_x, map_y, map_z, 96, 1);
                    }
                }
                92 => { // patates
                    let stage = self.get_orient(map_x, map_y, map_z) & 3;
                    let n = if stage >= crate::blocks::CROP_MAX_STAGE { 2 + (hash % 2) } else { 1 };
                    self.spawn_drop(map_x, map_y, map_z, 97, n);
                }
                93 => { // domates
                    let stage = self.get_orient(map_x, map_y, map_z) & 3;
                    let n = if stage >= crate::blocks::CROP_MAX_STAGE { 2 + (hash % 2) } else { 1 };
                    self.spawn_drop(map_x, map_y, map_z, 98, n);
                }
                // Crafting aşamaları
                48 => {
                    self.spawn_drop(map_x, map_y, map_z, 43, 1);
                }
                49 => {
                    self.spawn_drop(map_x, map_y, map_z, 49, 1);
                }
                50 => {
                    self.spawn_drop(map_x, map_y, map_z, 49, 1);
                }
                51 => {
                    self.spawn_drop(map_x, map_y, map_z, 49, 2);
                }
                52 => {
                    self.spawn_drop(map_x, map_y, map_z, 49, 2);
                    self.spawn_drop(map_x, map_y, map_z, 45, 1); // Çubuk geri verilir
                }
                // Diğerleri kendini düşürür
                _ => {
                    self.spawn_drop(map_x, map_y, map_z, block_type, 1);
                }
            }
        } else {
            let need = crate::blocks::required_pickaxe_tier(block_type);
            let tool = match need {
                1 => "Çakmak Taşı Kazma",
                2 => "Bakır Kazma",
                _ => "Demir Kazma",
            };
            self.notify(
                NoticeKind::Warning,
                format!("{} için en az {} gerekli (hiçbir şey düşmedi)", crate::blocks::def(block_type).name, tool),
            );
        }

        // Alet blok kırınca aşınır (creative hariç; alet olmayan eşyalar etkilenmez)
        if self.game_mode != GameMode::Creative {
            let tool_name = crate::blocks::def(self.inventory.get_selected_block_id()).name;
            if self.inventory.wear_selected() {
                self.notify(NoticeKind::Danger, format!("{tool_name} kırıldı!"));
                if let Some(audio) = &self.audio_engine {
                    audio.play_sound("sounds/break.ogg");
                }
            }
        }

        let mechanical_changed = crate::blocks::is_mechanical_block(block_type);
        if let Some(chunk_data) = self.chunk_cache.get_mut(&(chunk_x, chunk_y, chunk_z)) {
            let block_index = (local_z * 256) + (local_y * 16) + local_x;
            chunk_data[block_index as usize] = (chunk_data[block_index as usize] & 0x0FFFFF00) | 0;
            self.mark_chunk_persistent((chunk_x, chunk_y, chunk_z));
        }
        if mechanical_changed {
            self.sync_mechanical_node_at(map_x, map_y, map_z);
        } else {
            self.mark_mechanical_sources_near(crate::automation::mechanical::BlockPos::new(
                map_x, map_y, map_z,
            ));
        }

        // Kapının diğer yarısı da eş zamanlı yok olur (v0.2.2)
        if crate::blocks::is_door(block_type) {
            let oz = if crate::blocks::door_is_top(block_type) { map_z - 1 } else { map_z + 1 };
            if crate::blocks::is_door(self.get_block_at(map_x, map_y, oz)) {
                self.set_block_at(map_x, map_y, oz, 0);
                self.queue_surrounding_blocks(map_x, map_y, oz);
                self.player_block_edit(map_x, map_y, oz, 0);
            }
            if self.door_anim_pos == Some((map_x, map_y, map_z.min(oz))) {
                self.door_anim_pos = None;
            }
        }

        // Üstteki desteksiz bitkileri (cross-quad) ve düz dekorları (çakıl taşı 44)
        // zincirleme kır — ve eşyalarını yere düşür.
        let mut pz = map_z + 1;
        while pz < map_z + 8 {
            let above = self.get_block_at(map_x, map_y, pz);
            let is_plant = matches!(crate::blocks::def(above).render, crate::blocks::RenderType::Cross { .. });
            let is_flat_decor = above == 44; // çakıl taşı
            if is_plant || is_flat_decor {
                self.set_block_at(map_x, map_y, pz, 0);
                self.queue_surrounding_blocks(map_x, map_y, pz);
                // Eşyasını düşür (uzun çimen %50 halat, ekinler tohum/fide, diğerleri kendini)
                if above == 26 {
                    let h = (map_x.wrapping_mul(13) ^ map_y.wrapping_mul(7) ^ pz.wrapping_mul(17)) as u32;
                    if h % 2 == 0 { self.spawn_drop(map_x, map_y, pz, 46, 1); }
                } else if crate::blocks::is_crop(above) {
                    let seed_item = match above { 91 => 96, 92 => 97, _ => 98 };
                    self.spawn_drop(map_x, map_y, pz, seed_item, 1);
                } else {
                    self.spawn_drop(map_x, map_y, pz, above, 1);
                }
                pz += 1;
            } else {
                break;
            }
        }

        self.light_sources.remove(&(map_x, map_y, map_z));
        self.remove_torchlight(map_x, map_y, map_z);
        self.remove_sunlight(map_x, map_y, map_z);
        
        let dirs = [(1,0,0), (-1,0,0), (0,1,0), (0,-1,0), (0,0,1), (0,0,-1)];
        for &(dx, dy, dz) in &dirs {
            let t_val = self.get_torchlight(map_x + dx, map_y + dy, map_z + dz);
            if t_val > 0 { self.propagate_torchlight(map_x + dx, map_y + dy, map_z + dz, t_val); }
            let s_val = self.get_sunlight(map_x + dx, map_y + dy, map_z + dz);
            if s_val > 0 { self.propagate_sunlight(map_x + dx, map_y + dy, map_z + dz, s_val); }
        }

        self.invalidate_mesh_cache_for_block(chunk_x, chunk_y, chunk_z, local_x, local_y, local_z);
        self.queue_surrounding_blocks(map_x, map_y, map_z);
        self.remove_support(map_x, map_y, map_z);

        // Co-op: kırılan bloğun yeni hâlini (genelde hava) kaydet + yay
        let new_block = self.get_block_at(map_x, map_y, map_z);
        self.player_block_edit(map_x, map_y, map_z, new_block);
    }

    pub(crate) fn invalidate_mesh_cache_for_block(
        &mut self,
        chunk_x: i32,
        chunk_y: i32,
        chunk_z: i32,
        local_x: i32,
        local_y: i32,
        local_z: i32,
    ) {
        self.dirty_meshes.insert((chunk_x, chunk_y, chunk_z));
        self.urgent_upload_chunks
            .insert((chunk_x, chunk_y, chunk_z));

        if local_x == 0 {
            self.dirty_meshes.insert((chunk_x - 1, chunk_y, chunk_z));
            self.urgent_upload_chunks
                .insert((chunk_x - 1, chunk_y, chunk_z));
        } else if local_x == 15 {
            self.dirty_meshes.insert((chunk_x + 1, chunk_y, chunk_z));
            self.urgent_upload_chunks
                .insert((chunk_x + 1, chunk_y, chunk_z));
        }

        if local_y == 0 {
            self.dirty_meshes.insert((chunk_x, chunk_y - 1, chunk_z));
            self.urgent_upload_chunks
                .insert((chunk_x, chunk_y - 1, chunk_z));
        } else if local_y == 15 {
            self.dirty_meshes.insert((chunk_x, chunk_y + 1, chunk_z));
            self.urgent_upload_chunks
                .insert((chunk_x, chunk_y + 1, chunk_z));
        }

        if local_z == 0 {
            self.dirty_meshes.insert((chunk_x, chunk_y, chunk_z - 1));
            self.urgent_upload_chunks
                .insert((chunk_x, chunk_y, chunk_z - 1));
        } else if local_z == 15 {
            self.dirty_meshes.insert((chunk_x, chunk_y, chunk_z + 1));
            self.urgent_upload_chunks
                .insert((chunk_x, chunk_y, chunk_z + 1));
        }
    }

    // Güvenli blok okuma aracı (Sınır dışına çıkarsa 'Hava' döner)
    pub(crate) fn get_block_type(
        &self,
        chunk_x: i32,
        chunk_y: i32,
        chunk_z: i32,
        x: i32,
        y: i32,
        z: i32,
    ) -> u32 {
        let mut target_cx = chunk_x;
        let mut target_cy = chunk_y;
        let mut target_cz = chunk_z;
        let mut lx = x;
        let mut ly = y;
        let mut lz = z;

        if lx < 0 {
            lx = 15;
            target_cx -= 1;
        } else if lx > 15 {
            lx = 0;
            target_cx += 1;
        }
        if ly < 0 {
            ly = 15;
            target_cy -= 1;
        } else if ly > 15 {
            ly = 0;
            target_cy += 1;
        }
        if lz < 0 {
            lz = 15;
            target_cz -= 1;
        } else if lz > 15 {
            lz = 0;
            target_cz += 1;
        }

        // Dünyanın dikey sınırları (-128 ile 384)
        if target_cz < -8 || target_cz > 23 {
            return 0;
        }

        if let Some(data) = self.chunk_cache.get(&(target_cx, target_cy, target_cz)) {
            let block_index = (lz * 256) + (ly * 16) + lx;
            (data[block_index as usize] & 0xFF) as u32
        } else {
            0
        }
    }

    pub fn get_block_from_cache(&self, target_cx: i32, target_cy: i32, target_cz: i32, local_x: i32, local_y: i32, local_z: i32) -> u32 {
        if let Some(data) = self.chunk_cache.get(&(target_cx, target_cy, target_cz)) {
            let block_index = (local_z * 256) + (local_y * 16) + local_x;
            (data[block_index as usize] & 0xFF) as u32
        } else {
            0
        }
    }

    pub fn get_torchlight(&self, world_x: i32, world_y: i32, world_z: i32) -> u8 {
        let chunk_x = world_x.div_euclid(16);
        let chunk_y = world_y.div_euclid(16);
        let chunk_z = world_z.div_euclid(16);
        let local_x = world_x.rem_euclid(16);
        let local_y = world_y.rem_euclid(16);
        let local_z = world_z.rem_euclid(16);

        if let Some(data) = self.chunk_cache.get(&(chunk_x, chunk_y, chunk_z)) {
            let block_index = (local_z * 256) + (local_y * 16) + local_x;
            ((data[block_index as usize] >> 12) & 0xF) as u8
        } else {
            0
        }
    }

    pub fn set_torchlight(&mut self, world_x: i32, world_y: i32, world_z: i32, light: u8) {
        let chunk_x = world_x.div_euclid(16);
        let chunk_y = world_y.div_euclid(16);
        let chunk_z = world_z.div_euclid(16);
        let local_x = world_x.rem_euclid(16);
        let local_y = world_y.rem_euclid(16);
        let local_z = world_z.rem_euclid(16);

        if let Some(chunk_data) = self.chunk_cache.get_mut(&(chunk_x, chunk_y, chunk_z)) {
            let block_index = (local_z * 256) + (local_y * 16) + local_x;
            chunk_data[block_index as usize] = (chunk_data[block_index as usize] & 0xFFFF0FFF) | ((light as u32 & 0xF) << 12);
        }
    }

    pub fn get_heat(&self, world_x: i32, world_y: i32, world_z: i32) -> u8 {
        let chunk_x = world_x.div_euclid(16);
        let chunk_y = world_y.div_euclid(16);
        let chunk_z = world_z.div_euclid(16);
        let local_x = world_x.rem_euclid(16);
        let local_y = world_y.rem_euclid(16);
        let local_z = world_z.rem_euclid(16);

        if let Some(data) = self.chunk_cache.get(&(chunk_x, chunk_y, chunk_z)) {
            let block_index = (local_z * 256) + (local_y * 16) + local_x;
            ((data[block_index as usize] >> 16) & 0xFF) as u8
        } else {
            128 // Default neutral heat
        }
    }

    pub fn set_heat(&mut self, world_x: i32, world_y: i32, world_z: i32, heat: u8) {
        let chunk_x = world_x.div_euclid(16);
        let chunk_y = world_y.div_euclid(16);
        let chunk_z = world_z.div_euclid(16);
        let local_x = world_x.rem_euclid(16);
        let local_y = world_y.rem_euclid(16);
        let local_z = world_z.rem_euclid(16);

        if let Some(chunk_data) = self.chunk_cache.get_mut(&(chunk_x, chunk_y, chunk_z)) {
            let block_index = (local_z * 256) + (local_y * 16) + local_x;
            chunk_data[block_index as usize] = (chunk_data[block_index as usize] & 0xFF00FFFF) | ((heat as u32 & 0xFF) << 16);
        }
    }

    pub fn get_sunlight(&self, world_x: i32, world_y: i32, world_z: i32) -> u8 {
        let chunk_x = world_x.div_euclid(16);
        let chunk_y = world_y.div_euclid(16);
        let chunk_z = world_z.div_euclid(16);
        let local_x = world_x.rem_euclid(16);
        let local_y = world_y.rem_euclid(16);
        let local_z = world_z.rem_euclid(16);

        if let Some(data) = self.chunk_cache.get(&(chunk_x, chunk_y, chunk_z)) {
            let block_index = (local_z * 256) + (local_y * 16) + local_x;
            ((data[block_index as usize] >> 8) & 0xF) as u8
        } else {
            0
        }
    }

    /// Blok yönü (bit 28-31): 0 = varsayılan. Anlamı blok türüne göre
    /// (crate::blocks::orient_kind) yorumlanır.
    pub fn get_orient(&self, world_x: i32, world_y: i32, world_z: i32) -> u32 {
        let chunk_x = world_x.div_euclid(16);
        let chunk_y = world_y.div_euclid(16);
        let chunk_z = world_z.div_euclid(16);
        let local_x = world_x.rem_euclid(16);
        let local_y = world_y.rem_euclid(16);
        let local_z = world_z.rem_euclid(16);

        if let Some(data) = self.chunk_cache.get(&(chunk_x, chunk_y, chunk_z)) {
            let block_index = (local_z * 256) + (local_y * 16) + local_x;
            (data[block_index as usize] >> 28) & 0xF
        } else {
            0
        }
    }

    pub fn set_orient(&mut self, world_x: i32, world_y: i32, world_z: i32, orient: u32) {
        let chunk_x = world_x.div_euclid(16);
        let chunk_y = world_y.div_euclid(16);
        let chunk_z = world_z.div_euclid(16);
        let local_x = world_x.rem_euclid(16);
        let local_y = world_y.rem_euclid(16);
        let local_z = world_z.rem_euclid(16);

        let mut mechanical_changed = false;
        if let Some(data) = self.chunk_cache.get_mut(&(chunk_x, chunk_y, chunk_z)) {
            let block_index = (local_z * 256) + (local_y * 16) + local_x;
            mechanical_changed =
                crate::blocks::is_mechanical_block(data[block_index as usize] & 0xFF);
            data[block_index as usize] = (data[block_index as usize] & 0x0FFF_FFFF) | ((orient & 0xF) << 28);
            self.mark_chunk_persistent((chunk_x, chunk_y, chunk_z));
        }
        if mechanical_changed {
            self.sync_mechanical_node_at(world_x, world_y, world_z);
        } else {
            self.mark_mechanical_sources_near(crate::automation::mechanical::BlockPos::new(
                world_x, world_y, world_z,
            ));
        }
    }

    pub fn get_support(&self, world_x: i32, world_y: i32, world_z: i32) -> u8 {
        let chunk_x = world_x.div_euclid(16);
        let chunk_y = world_y.div_euclid(16);
        let chunk_z = world_z.div_euclid(16);
        let local_x = world_x.rem_euclid(16);
        let local_y = world_y.rem_euclid(16);
        let local_z = world_z.rem_euclid(16);

        if let Some(data) = self.chunk_cache.get(&(chunk_x, chunk_y, chunk_z)) {
            let block_index = (local_z * 256) + (local_y * 16) + local_x;
            ((data[block_index as usize] >> 24) & 0xF) as u8
        } else {
            0
        }
    }

    pub fn set_support(&mut self, world_x: i32, world_y: i32, world_z: i32, val: u8) {
        let chunk_x = world_x.div_euclid(16);
        let chunk_y = world_y.div_euclid(16);
        let chunk_z = world_z.div_euclid(16);
        let local_x = world_x.rem_euclid(16);
        let local_y = world_y.rem_euclid(16);
        let local_z = world_z.rem_euclid(16);

        if let Some(data) = self.chunk_cache.get_mut(&(chunk_x, chunk_y, chunk_z)) {
            let block_index = (local_z * 256) + (local_y * 16) + local_x;
            let current = data[block_index as usize];
            data[block_index as usize] = (current & 0xF0FFFFFF) | ((val as u32 & 0xF) << 24);
            self.mesh_dirty = true;
        }
    }

    pub fn get_block_support_drop(block_type: u32) -> u8 {
        match block_type {
            0 => 15,
            2 => 1,
            3 => 3,
            4 => 3,
            5 => 15, // Sand drops 15 support horizontally
            6 => 15, // Water
            7 => 2,  // Leaves
            10 => 15, // Gravel
            15 => 5, // Glass
            16..=23 => 1,
            24 => 2,
            33..=34 => 1,
            _ => 1,
        }
    }

    pub fn trigger_collapse(&mut self, x: i32, y: i32, z: i32, block_id: u32) {
        // Break block without support update
        let chunk_x = x.div_euclid(16);
        let chunk_y = y.div_euclid(16);
        let chunk_z = z.div_euclid(16);
        if let Some(chunk_data) = self.chunk_cache.get_mut(&(chunk_x, chunk_y, chunk_z)) {
            let local_x = x.rem_euclid(16);
            let local_y = y.rem_euclid(16);
            let local_z = z.rem_euclid(16);
            let block_index = (local_z * 256) + (local_y * 16) + local_x;
            chunk_data[block_index as usize] = (chunk_data[block_index as usize] & 0x0FFFFF00) | 0;
            self.mark_chunk_persistent((chunk_x, chunk_y, chunk_z));
            self.invalidate_mesh_cache_for_block(chunk_x, chunk_y, chunk_z, local_x, local_y, local_z);
            self.mesh_dirty = true;
        }
        if crate::blocks::is_mechanical_block(block_id) {
            self.sync_mechanical_node_at(x, y, z);
        } else {
            self.mark_mechanical_sources_near(crate::automation::mechanical::BlockPos::new(
                x, y, z,
            ));
        }

        self.light_sources.remove(&(x, y, z));
        self.remove_torchlight(x, y, z);
        self.remove_sunlight(x, y, z);
        self.queue_surrounding_blocks(x, y, z);

        self.collapses.push(CollapseGroup {
            base_x: x,
            base_y: y,
            base_z: z as f32,
            velocity_z: 0.0,
            blocks: vec![(0, 0, 0, block_id)],
        });
    }

    pub fn spawn_collapse_group(&mut self, blocks: Vec<(i32, i32, i32, u32)>) {
        if blocks.is_empty() { return; }
        
        let mut min_x = blocks[0].0;
        let mut min_y = blocks[0].1;
        let mut min_z = blocks[0].2;
        
        for &(x, y, z, _) in &blocks {
            if x < min_x { min_x = x; }
            if y < min_y { min_y = y; }
            if z < min_z { min_z = z; }
        }
        
        let mut local_blocks = Vec::new();
        for (x, y, z, b_id) in blocks {
            local_blocks.push((x - min_x, y - min_y, z - min_z, b_id));
            
            let chunk_x = x.div_euclid(16);
            let chunk_y = y.div_euclid(16);
            let chunk_z = z.div_euclid(16);
            if let Some(chunk_data) = self.chunk_cache.get_mut(&(chunk_x, chunk_y, chunk_z)) {
                let local_x = x.rem_euclid(16);
                let local_y = y.rem_euclid(16);
                let local_z = z.rem_euclid(16);
                let block_index = (local_z * 256) + (local_y * 16) + local_x;
                chunk_data[block_index as usize] = (chunk_data[block_index as usize] & 0x0FFFFF00) | 0;
                self.mark_chunk_persistent((chunk_x, chunk_y, chunk_z));
                self.invalidate_mesh_cache_for_block(chunk_x, chunk_y, chunk_z, local_x, local_y, local_z);
            }
            if crate::blocks::is_mechanical_block(b_id) {
                self.sync_mechanical_node_at(x, y, z);
            } else {
                self.mark_mechanical_sources_near(crate::automation::mechanical::BlockPos::new(
                    x, y, z,
                ));
            }
            
            self.light_sources.remove(&(x, y, z));
            self.remove_torchlight(x, y, z);
            self.remove_sunlight(x, y, z);
            self.queue_surrounding_blocks(x, y, z);
        }
        
        self.mesh_dirty = true;
        
        self.collapses.push(CollapseGroup {
            base_x: min_x,
            base_y: min_y,
            base_z: min_z as f32,
            velocity_z: 0.0,
            blocks: local_blocks,
        });
    }

    /// Kapıyı aç/kapa (iki yarısı birden, v0.2.2). Çarpışma anında değişir;
    /// görsel panel kısa bir menteşe animasyonuyla döner (build_door_anim_mesh).
    pub(crate) fn toggle_door(&mut self, x: i32, y: i32, z: i32) {
        let id = self.get_block_at(x, y, z);
        if !crate::blocks::is_door(id) { return; }
        let bz = if crate::blocks::door_is_top(id) { z - 1 } else { z };
        let alt_id = if crate::blocks::door_is_top(id) { id - 1 } else { id };
        let o = self.get_orient(x, y, bz);
        let no = o ^ 0b0100; // açık bitini çevir
        let opening = (no >> 2) & 1 == 1;
        self.set_orient(x, y, bz, no);
        self.set_orient(x, y, bz + 1, no);

        // Animasyonu başlat: statik mesh'te kapı gizlenir, panel dinamik döner
        self.door_anim_pos = Some((x, y, bz));
        self.door_anim_t = if opening { 0.0 } else { 1.0 };
        self.door_anim_opening = opening;
        for zz in bz..=bz + 1 {
            self.invalidate_mesh_cache_for_block(
                x.div_euclid(16), y.div_euclid(16), zz.div_euclid(16),
                x.rem_euclid(16), y.rem_euclid(16), zz.rem_euclid(16),
            );
        }
        self.mesh_dirty = true;
        if let Some(audio) = &self.audio_engine {
            audio.play_sound("sounds/place.ogg");
        }
        // Co-op: yeni yönü yay (yön, id'nin üst 4 bitinde taşınır)
        self.player_block_edit(x, y, bz, alt_id | (no << 28));
        self.player_block_edit(x, y, bz + 1, (alt_id + 1) | (no << 28));
    }

    /// Animasyondaki kapının panellerini (alt + üst) menteşe etrafında dönmüş
    /// halde her kare dinamik mesh'e çevirir (çift taraflı ince panel).
    pub(crate) fn build_door_anim_mesh(&self) -> (Vec<Vertex>, Vec<u32>) {
        let mut verts: Vec<Vertex> = Vec::new();
        let mut inds: Vec<u32> = Vec::new();
        let (x, y, bz) = match self.door_anim_pos { Some(p) => p, None => return (verts, inds) };
        let alt = self.get_block_at(x, y, bz);
        if !crate::blocks::is_door(alt) { return (verts, inds); }

        let orient = self.get_orient(x, y, bz);
        let ((px, py), (cdx, cdy), (odx, ody)) = crate::blocks::door_hinge(orient);
        let ang = self.door_anim_t * std::f32::consts::FRAC_PI_2;
        let (s, c) = ang.sin_cos();
        // Panel doğrultusu kapalı yönden açık yöne döner
        let dx = cdx * c + odx * s;
        let dy = cdy * c + ody * s;
        let x0 = x as f32 + px;
        let y0 = y as f32 + py;
        let x1 = x0 + dx;
        let y1 = y0 + dy;

        let sun = (self.get_sunlight(x, y, bz) as f32).max(3.0);
        let torch = self.get_torchlight(x, y, bz) as f32;
        let light = sun * 0.85 + torch * 16.0;

        for half in 0..2u32 {
            let id = alt + half;
            let tex = crate::blocks::def(id).faces[0] as f32;
            let base_u = tex * 100.0;
            let z0 = (bz + half as i32) as f32;
            let z1 = z0 + 1.0;
            let sidx = verts.len() as u32;
            verts.push(Vertex { pos: [x0, y0, z1], tex_coord: [base_u, 0.0], light });
            verts.push(Vertex { pos: [x1, y1, z1], tex_coord: [base_u + 1.0, 0.0], light });
            verts.push(Vertex { pos: [x1, y1, z0], tex_coord: [base_u + 1.0, 1.0], light });
            verts.push(Vertex { pos: [x0, y0, z0], tex_coord: [base_u, 1.0], light });
            // Çift taraflı (kapı her yönden görünür)
            inds.extend_from_slice(&[sidx, sidx + 1, sidx + 2, sidx + 2, sidx + 3, sidx]);
            inds.extend_from_slice(&[sidx, sidx + 3, sidx + 2, sidx + 2, sidx + 1, sidx]);
        }
        (verts, inds)
    }

    /// Düşmekte olan blokları (self.collapses) her kare için CPU-side bir mesh'e çevirir.
    /// base_z kesirli olduğundan bloklar yere doğru yumuşakça kayar görünür (artık "ışınlanmaz").
    pub(crate) fn build_collapse_mesh(&self) -> (Vec<Vertex>, Vec<u32>) {
        let mut vertices: Vec<Vertex> = Vec::new();
        let mut indices: Vec<u32> = Vec::new();
        let mut scratch_transparent: Vec<u32> = Vec::new(); // collapse blokları opaktır; bu liste yok sayılır

        for collapse in &self.collapses {
            for &(dx, dy, dz, b_id) in &collapse.blocks {
                if b_id == 0 { continue; }

                let wx = (collapse.base_x + dx) as f32;
                let wy = (collapse.base_y + dy) as f32;
                let wz = collapse.base_z + dz as f32; // kesirli yükseklik = yumuşak düşüş

                // Bloğun içinden geçtiği hücrenin ışığını örnekle ki çevreyle uyumlu aydınlansın
                let sample_z = wz.floor() as i32;
                let sun = self.get_sunlight(collapse.base_x + dx, collapse.base_y + dy, sample_z) as f32;
                let torch = self.get_torchlight(collapse.base_x + dx, collapse.base_y + dy, sample_z) as f32;
                let face_light = (sun.max(1.0), torch);

                // Tek başına düşen küp; 6 yüzü de çiz (komşu eleme yok)
                for face_id in 0..6u8 {
                    worker_add_face(
                        &mut vertices, &mut indices, &mut scratch_transparent,
                        b_id, wx, wy, wz, 1.0, face_id,
                        0.0, 0.0, 0.0,
                        false, face_light, 0,
                    );
                }
            }
        }

        (vertices, indices)
    }

    /// Açılmakta/kapanmakta olan sandığın arkaya menteşeli dönen kapağını + iç yüzünü
    /// her kare için mesh'e çevirir. chest_anim_t: 0 kapalı .. 1 tam açık.
    pub(crate) fn build_chest_anim_mesh(&self) -> (Vec<Vertex>, Vec<u32>) {
        let mut verts: Vec<Vertex> = Vec::new();
        let mut indices: Vec<u32> = Vec::new();

        let (cx, cy, cz) = match self.chest_anim_pos { Some(p) => p, None => return (verts, indices) };
        let t = self.chest_anim_t;
        if t <= 0.0 { return (verts, indices); }

        // Sandığın ışığını örnekle (üstündeki hücreden)
        let sun = (self.get_sunlight(cx, cy, cz + 1) as f32).max(4.0);
        let torch = self.get_torchlight(cx, cy, cz + 1) as f32;
        let light_of = |shade: f32| -> f32 { (sun * shade).min(15.0) + torch * 16.0 };

        let ox = cx as f32; let oy = cy as f32; let oz = cz as f32;

        // quad: v0 = üst köşe doku V'si, v1 = alt köşe doku V'si
        let quad = |verts: &mut Vec<Vertex>, indices: &mut Vec<u32>, p: [[f32; 3]; 4], tex: u16, v0: f32, v1: f32, light: f32| {
            let base_u = tex as f32 * 100.0;
            let s = verts.len() as u32;
            verts.push(Vertex { pos: p[0], tex_coord: [base_u, v0], light });
            verts.push(Vertex { pos: p[1], tex_coord: [base_u + 1.0, v0], light });
            verts.push(Vertex { pos: p[2], tex_coord: [base_u + 1.0, v1], light });
            verts.push(Vertex { pos: p[3], tex_coord: [base_u, v1], light });
            indices.extend_from_slice(&[s, s + 1, s + 2, s + 2, s + 3, s]);
        };

        // Kapak, gövdenin üst-arka kenarından (yerel y=0, z=0.69) menteşeli döner.
        // (Menteşe gövde tepesinde olmalı, yoksa kapak havada asılı kalır.)
        // Menteşe dönüşünden sonra sandığın yerleştirme yönü uygulanır (rot_xy) —
        // böylece kapak, oyuncuya dönük ön yüzün karşısından açılır.
        let orient = self.get_orient(cx, cy, cz) & 3; // bit 3 ganimet bayrağı olabilir
        let hinge_z = 0.69;
        let theta = t * 1.83; // ~105 derece
        let (sin, cos) = theta.sin_cos();
        let rot = |x: f32, y: f32, z: f32| -> [f32; 3] {
            let dz = z - hinge_z;
            let ny = y * cos - dz * sin;
            let nz = y * sin + dz * cos;
            let (wx, wy) = crate::world::mesh::rot_xy(x, ny, orient);
            [ox + wx, oy + wy, oz + hinge_z + nz]
        };

        // Kapak, sandık dokusunun ÜST %31'ini kullanır (gövde alt %69'u). Yan yüzlerde V 0..0.31.
        let split = 0.31;
        let zb = 0.69; let zt = 1.0;
        let c000 = rot(0.0, 0.0, zb); let c100 = rot(1.0, 0.0, zb);
        let c110 = rot(1.0, 1.0, zb); let c010 = rot(0.0, 1.0, zb);
        let c001 = rot(0.0, 0.0, zt); let c101 = rot(1.0, 0.0, zt);
        let c111 = rot(1.0, 1.0, zt); let c011 = rot(0.0, 1.0, zt);

        // Üst/alt yatay yüzler tam V; yan yüzler dokunun üst %31'i (kapak bandı).
        quad(&mut verts, &mut indices, [c001, c101, c111, c011], 58, 0.0, 1.0, light_of(1.0)); // üst (ahşap)
        quad(&mut verts, &mut indices, [c010, c110, c100, c000], 85, 0.0, 1.0, light_of(0.6)); // alt (iç yüz)
        quad(&mut verts, &mut indices, [c011, c111, c110, c010], 56, 0.0, split, light_of(0.85)); // ön (+Y)
        quad(&mut verts, &mut indices, [c101, c001, c000, c100], 57, 0.0, split, light_of(0.85)); // arka (-Y)
        quad(&mut verts, &mut indices, [c111, c101, c100, c110], 57, 0.0, split, light_of(0.7)); // +X
        quad(&mut verts, &mut indices, [c001, c011, c010, c000], 57, 0.0, split, light_of(0.7)); // -X

        (verts, indices)
    }

    /// Yere düşmüş eşyaları kamera-dönük (billboard) küçük kareler olarak çizer.
    pub(crate) fn build_dropped_items_mesh(&self, cam_right: Vector3<f32>, cam_up: Vector3<f32>) -> (Vec<Vertex>, Vec<u32>) {
        let mut verts: Vec<Vertex> = Vec::new();
        let mut indices: Vec<u32> = Vec::new();
        if self.dropped_items.is_empty() { return (verts, indices); }

        let half = 0.18;
        for it in &self.dropped_items {
            let tex = crate::blocks::def(it.block_id).faces[0] as f32;
            let base_u = tex * 100.0;
            let bob = (it.age * 3.0).sin() * 0.06; // hafif yukarı-aşağı salınım
            let cx = it.x;
            let cy = it.y;
            let cz = it.z + 0.2 + bob;

            let fx = it.x.floor() as i32;
            let fy = it.y.floor() as i32;
            let fz = cz.floor() as i32;
            let sun = (self.get_sunlight(fx, fy, fz) as f32).max(4.0);
            let torch = self.get_torchlight(fx, fy, fz) as f32;
            let light = sun + torch * 16.0;

            let r = cam_right;
            let u = cam_up;
            let pt = |sx: f32, sy: f32| -> [f32; 3] {
                [cx + r.x * sx + u.x * sy, cy + r.y * sx + u.y * sy, cz + r.z * sx + u.z * sy]
            };
            let s = verts.len() as u32;
            verts.push(Vertex { pos: pt(-half, half), tex_coord: [base_u, 0.0], light });
            verts.push(Vertex { pos: pt(half, half), tex_coord: [base_u + 1.0, 0.0], light });
            verts.push(Vertex { pos: pt(half, -half), tex_coord: [base_u + 1.0, 1.0], light });
            verts.push(Vertex { pos: pt(-half, -half), tex_coord: [base_u, 1.0], light });
            // Çift taraflı (BACK cull'a takılmasın)
            indices.extend_from_slice(&[s, s + 1, s + 2, s + 2, s + 3, s]);
            indices.extend_from_slice(&[s, s + 3, s + 2, s + 2, s + 1, s]);
        }

        (verts, indices)
    }

    // ========================================================================
    //  VARLIK (ENTITY) SİSTEMİ — v0.2.0 "Entities"
    // ========================================================================

    /// Her kare çağrılır: doğurma + tüm varlıkların durum makinesini ilerletir
    /// ve oyuncuya uygulanan etkileri (hasar / geri itme) toplayıp uygular.
    pub fn evaluate_and_propagate_support(&mut self, start_x: i32, start_y: i32, start_z: i32) {
        let block_id = self.get_block_at(start_x, start_y, start_z);
        if block_id == 0 || block_id == 6 || block_id == 8 { return; }

        let mut max_support = 0;
        
        if start_z <= 0 {
            max_support = 15;
        } else {
            let below_id = self.get_block_at(start_x, start_y, start_z - 1);
            if below_id != 0 && below_id != 6 && below_id != 8 {
                let below_sup = self.get_support(start_x, start_y, start_z - 1);
                if below_sup > 0 {
                    max_support = 15;
                }
            }

            if max_support < 15 {
                let dirs = [(1,0,0), (-1,0,0), (0,1,0), (0,-1,0)];
                for &(dx, dy, dz) in &dirs {
                    let nx = start_x + dx;
                    let ny = start_y + dy;
                    let nz = start_z + dz;
                    let n_id = self.get_block_at(nx, ny, nz);
                    if n_id != 0 && n_id != 6 && n_id != 8 {
                        let n_sup = self.get_support(nx, ny, nz);
                        let drop = Self::get_block_support_drop(n_id);
                        if n_sup > drop {
                            let sup = n_sup - drop;
                            if sup > max_support {
                                max_support = sup;
                            }
                        }
                    }
                }
            }
        }
        
        if block_id == 5 || block_id == 10 { // Sand, Gravel
            if max_support < 15 {
                max_support = 0;
            }
        }
        
        if max_support == 0 {
            self.trigger_collapse(start_x, start_y, start_z, block_id);
        } else {
            self.propagate_support(start_x, start_y, start_z, max_support);
        }
    }

    pub fn propagate_support(&mut self, start_x: i32, start_y: i32, start_z: i32, initial_sup: u8) {
        let mut queue = std::collections::VecDeque::new();
        self.set_support(start_x, start_y, start_z, initial_sup);
        queue.push_back((start_x, start_y, start_z, initial_sup));
        
        let all_dirs = [(1,0,0), (-1,0,0), (0,1,0), (0,-1,0), (0,0,1), (0,0,-1)];
        
        while let Some((x, y, z, sup)) = queue.pop_front() {
            for &(dx, dy, dz) in &all_dirs {
                let nx = x + dx;
                let ny = y + dy;
                let nz = z + dz;
                
                let block_id = self.get_block_from_cache(nx.div_euclid(16), ny.div_euclid(16), nz.div_euclid(16), nx.rem_euclid(16), ny.rem_euclid(16), nz.rem_euclid(16));
                
                if block_id != 0 && block_id != 6 && block_id != 8 {
                    let mut drop = Self::get_block_support_drop(block_id);
                    if dz == 1 {
                        drop = 0;
                    }
                    
                    if sup > drop {
                        let new_sup = sup - drop;
                        let current_sup = self.get_support(nx, ny, nz);
                        
                        // Check if block is sand and cannot handle horizontal support
                        let is_sand = block_id == 5 || block_id == 10;
                        let valid = !is_sand || (dz == 1);
                        
                        if valid && new_sup > current_sup {
                            self.set_support(nx, ny, nz, new_sup);
                            queue.push_back((nx, ny, nz, new_sup));
                        }
                    }
                }
            }
        }
    }

    pub fn remove_support(&mut self, start_x: i32, start_y: i32, start_z: i32) {
        let mut queue = std::collections::VecDeque::new();
        let mut refill_queue = std::collections::VecDeque::new();
        let mut check_collapse_queue = std::collections::VecDeque::new();
        
        let val = self.get_support(start_x, start_y, start_z);
        queue.push_back((start_x, start_y, start_z, val));
        self.set_support(start_x, start_y, start_z, 0);
        
        let dirs = [(1,0,0), (-1,0,0), (0,1,0), (0,-1,0), (0,0,1), (0,0,-1)];
        
        while let Some((x, y, z, sup)) = queue.pop_front() {
            if x != start_x || y != start_y || z != start_z {
                check_collapse_queue.push_back((x, y, z));
            }
            
            for &(dx, dy, dz) in &dirs {
                let nx = x + dx;
                let ny = y + dy;
                let nz = z + dz;
                let neighbor_sup = self.get_support(nx, ny, nz);
                
                if neighbor_sup != 0 {
                    let block_id = self.get_block_from_cache(nx.div_euclid(16), ny.div_euclid(16), nz.div_euclid(16), nx.rem_euclid(16), ny.rem_euclid(16), nz.rem_euclid(16));
                    
                    let mut drop = Self::get_block_support_drop(block_id);
                    if dz == 1 { drop = 0; }
                    
                    if neighbor_sup < sup || (drop == 0 && neighbor_sup == sup) {
                        self.set_support(nx, ny, nz, 0);
                        queue.push_back((nx, ny, nz, neighbor_sup));
                    } else if neighbor_sup >= sup {
                        refill_queue.push_back((nx, ny, nz, neighbor_sup));
                    }
                }
            }
        }
        
        while let Some((x, y, z, sup)) = refill_queue.pop_front() {
            self.propagate_support(x, y, z, sup);
        }
        
        let mut falling = Vec::new();
        let mut to_break = Vec::new();
        for (x, y, z) in check_collapse_queue {
            if self.get_support(x, y, z) == 0 {
                let b_id = self.get_block_at(x, y, z);
                if b_id != 0 && b_id != 6 && b_id != 8 {
                    if matches!(crate::blocks::def(b_id).render, crate::blocks::RenderType::Cross { .. }) {
                        // Bitkiler (çimen, mantar, çalı...) desteksiz kalınca düşmez, KIRILIR
                        to_break.push((x, y, z));
                    } else if z > 0 {
                        falling.push((x, y, z, b_id));
                    } else {
                        self.propagate_support(x, y, z, 15);
                    }
                }
            }
        }

        for (x, y, z) in to_break {
            self.set_block_at(x, y, z, 0);
            self.set_support(x, y, z, 0);
            self.queue_surrounding_blocks(x, y, z);
        }

        if !falling.is_empty() {
            self.spawn_collapse_group(falling);
        }
    }
    /// Ganimet sandığı içeriği (v0.2.4): konuma göre deterministik.
    /// Derinlik havuzu seçer: yeraltı (maden/şehir) madenci ganimeti,
    /// yüzey (ev/kule/tapınak) kaşif ganimeti taşır.
    pub(crate) fn generate_loot(&self, x: i32, y: i32, z: i32) -> Vec<Option<crate::inventory::ItemStack>> {
        use crate::inventory::ItemStack;
        let mut h = crate::world::terrain::feature_hash(self.world_seed, x, y, z, 0x1007);
        let mut next = || -> u32 {
            h = h.wrapping_mul(0x9E37_79B1).wrapping_add(0x68E3);
            h >> 7
        };
        let underground = z < 55;
        // (id, min, max) — yeraltı: madenci ganimeti; yüzey: kaşif ganimeti
        let pool: &[(u32, u32, u32)] = if underground {
            &[
                (55, 3, 8),  // kömür
                (57, 1, 3),  // ham demir
                (56, 2, 4),  // ham bakır
                (58, 1, 2),  // obsidyen parçası
                (21, 2, 5),  // kırık taş
                (45, 2, 5),  // çubuk
                (9, 1, 1),   // ışık taşı
                (49, 1, 3),  // keskin çakmak taşı
                (60, 1, 2),  // işlenmiş demir
            ]
        } else {
            &[
                (42, 1, 3),  // elma
                (99, 1, 2),  // ekmek
                (96, 2, 4),  // buğday tohumu
                (97, 1, 3),  // patates
                (98, 1, 3),  // domates
                (43, 1, 3),  // çakmak taşı
                (55, 1, 4),  // kömür
                (59, 1, 2),  // işlenmiş bakır
                (145, 1, 1), // dürbün (nadir)
                (146, 1, 1), // harita (nadir)
            ]
        };
        let mut items = vec![None; 24];
        let n = 3 + (next() % 4) as usize; // 3-6 dolu slot
        for _ in 0..n {
            let (id, lo, hi) = pool[(next() as usize) % pool.len()];
            // Dürbün/harita gerçekten nadir olsun
            if (id == 145 || id == 146) && next() % 100 >= 30 {
                continue;
            }
            let slot = (next() as usize) % 24;
            let count = lo + next() % (hi - lo + 1);
            items[slot] = Some(ItemStack { block_id: id, count, data: 0 });
        }
        items
    }

    /// Yüklü chunk'larda (x, y) sütununu yukarıdan aşağı tarayıp üzerinde
    /// durulabilecek EN YÜKSEK bloğun üstüne denk gelen kamera yüksekliğini döndürür.
    /// Yaprak da zemin sayılır: doğma noktası bir ağaca denk gelirse oyuncu
    /// tepesinde başlar, kanopinin içinde sıkışmaz. Bitki/su/yerde duran ince
    /// eşyalar geçilir. Sütunda durulabilir blok yoksa (chunk yüklü değilse)
    /// fallback döner.
    pub(crate) fn settle_spawn_z(&self, x: i32, y: i32, fallback: f32) -> f32 {
        for wz in (-128..384).rev() {
            let b = self.get_block_at(x, y, wz);
            if b == 0 || b == 6 || (b >= 100 && b <= 106) { continue; } // hava / su
            if matches!(crate::blocks::def(b).render, crate::blocks::RenderType::Cross { .. }) { continue; } // bitkiler
            if b == 42 || b == 44 || (b >= 45 && b <= 52) || b == 113 || b == 114 { continue; } // ince eşyalar
            // Blok üstü wz+1; ayaklar 0.3 blok yukarıdan yumuşakça iner
            // (kamera = ayak + 1.7)
            return (wz + 1) as f32 + 2.0;
        }
        fallback
    }

    pub fn get_block_at(&self, world_x: i32, world_y: i32, world_z: i32) -> u32 {
        let chunk_x = world_x.div_euclid(16);
        let chunk_y = world_y.div_euclid(16);
        let chunk_z = world_z.div_euclid(16);

        let local_x = world_x.rem_euclid(16);
        let local_y = world_y.rem_euclid(16);
        let local_z = world_z.rem_euclid(16);

        if let Some(data) = self.chunk_cache.get(&(chunk_x, chunk_y, chunk_z)) {
            let block_index = (local_z * 256) + (local_y * 16) + local_x;
            (data[block_index as usize] & 0xFF) as u32
        } else {
            0
        }
    }

    pub fn set_sunlight(&mut self, world_x: i32, world_y: i32, world_z: i32, light: u8) {
        let chunk_x = world_x.div_euclid(16);
        let chunk_y = world_y.div_euclid(16);
        let chunk_z = world_z.div_euclid(16);
        let local_x = world_x.rem_euclid(16);
        let local_y = world_y.rem_euclid(16);
        let local_z = world_z.rem_euclid(16);

        if let Some(chunk_data) = self.chunk_cache.get_mut(&(chunk_x, chunk_y, chunk_z)) {
            let block_index = (local_z * 256) + (local_y * 16) + local_x;
            chunk_data[block_index as usize] = (chunk_data[block_index as usize] & 0xFFFFF0FF) | ((light as u32 & 0xF) << 8);
        }
    }

    pub fn set_block_at(&mut self, world_x: i32, world_y: i32, world_z: i32, block_id: u32) {
        let chunk_x = world_x.div_euclid(16);
        let chunk_y = world_y.div_euclid(16);
        let chunk_z = world_z.div_euclid(16);

        let local_x = world_x.rem_euclid(16);
        let local_y = world_y.rem_euclid(16);
        let local_z = world_z.rem_euclid(16);

        let mut mechanical_changed = false;
        if let Some(chunk_data) = self.chunk_cache.get_mut(&(chunk_x, chunk_y, chunk_z)) {
            let block_index = (local_z * 256) + (local_y * 16) + local_x;
            let old_block_id = chunk_data[block_index as usize] & 0xFF;
            mechanical_changed = crate::blocks::is_mechanical_block(old_block_id)
                || crate::blocks::is_mechanical_block(block_id);
            
            // Mevcut veriyi temizle (sadece ID kısmını 0-255) ve yeni ID'yi ekle
            chunk_data[block_index as usize] = (chunk_data[block_index as usize] & 0x0FFFFF00) | (block_id as u32 & 0xFF);
            self.mark_chunk_persistent((chunk_x, chunk_y, chunk_z));
            
            // Mesh'in yeniden örülmesi için işarete al
            self.invalidate_mesh_cache_for_block(
                chunk_x, chunk_y, chunk_z,
                local_x, local_y, local_z
            );
            self.mesh_dirty = true;
        }
        if mechanical_changed {
            self.sync_mechanical_node_at(world_x, world_y, world_z);
        } else {
            self.mark_mechanical_sources_near(crate::automation::mechanical::BlockPos::new(
                world_x, world_y, world_z,
            ));
        }
    }

    pub fn propagate_torchlight(&mut self, start_x: i32, start_y: i32, start_z: i32, initial_light: u8) {
        let mut queue = std::collections::VecDeque::new();
        self.set_torchlight(start_x, start_y, start_z, initial_light);
        queue.push_back((start_x, start_y, start_z, initial_light));
        
        let dirs = [(1,0,0), (-1,0,0), (0,1,0), (0,-1,0), (0,0,1), (0,0,-1)];
        
        while let Some((x, y, z, light)) = queue.pop_front() {
            if light <= 1 { continue; }
            for &(dx, dy, dz) in &dirs {
                let nx = x + dx;
                let ny = y + dy;
                let nz = z + dz;

                // YÜKLÜ OLMAYAN chunk'a yayılma: set_* kalıcı olmadığı için BFS
                // orada sonlanmaz ve kuyruk katlanarak büyür (bellek patlaması).
                if !self.chunk_cache.contains_key(&(nx.div_euclid(16), ny.div_euclid(16), nz.div_euclid(16))) {
                    continue;
                }

                let block_id = self.get_block_from_cache(nx.div_euclid(16), ny.div_euclid(16), nz.div_euclid(16), nx.rem_euclid(16), ny.rem_euclid(16), nz.rem_euclid(16));
                let is_transparent = crate::blocks::light_transparent(block_id);

                if is_transparent {
                    let mut drop = 1;
                    if block_id == 6 { drop = 2; } // Su

                    if light > drop {
                        let new_light = light - drop;
                        let current_light = self.get_torchlight(nx, ny, nz);
                        if new_light > current_light {
                            self.set_torchlight(nx, ny, nz, new_light);
                            queue.push_back((nx, ny, nz, new_light));
                            
                            self.invalidate_mesh_cache_for_block(
                                nx.div_euclid(16), ny.div_euclid(16), nz.div_euclid(16),
                                nx.rem_euclid(16), ny.rem_euclid(16), nz.rem_euclid(16)
                            );
                            self.mesh_dirty = true;
                        }
                    }
                }
            }
        }
    }

    pub fn remove_torchlight(&mut self, start_x: i32, start_y: i32, start_z: i32) {
        let mut queue = std::collections::VecDeque::new();
        let mut refill_queue = std::collections::VecDeque::new();
        
        let val = self.get_torchlight(start_x, start_y, start_z);
        queue.push_back((start_x, start_y, start_z, val));
        self.set_torchlight(start_x, start_y, start_z, 0);
        
        let dirs = [(1,0,0), (-1,0,0), (0,1,0), (0,-1,0), (0,0,1), (0,0,-1)];
        
        while let Some((x, y, z, light)) = queue.pop_front() {
            for &(dx, dy, dz) in &dirs {
                let nx = x + dx;
                let ny = y + dy;
                let nz = z + dz;
                let neighbor_light = self.get_torchlight(nx, ny, nz);
                
                if neighbor_light != 0 && neighbor_light < light {
                    self.set_torchlight(nx, ny, nz, 0);
                    queue.push_back((nx, ny, nz, neighbor_light));
                    self.invalidate_mesh_cache_for_block(
                        nx.div_euclid(16), ny.div_euclid(16), nz.div_euclid(16),
                        nx.rem_euclid(16), ny.rem_euclid(16), nz.rem_euclid(16)
                    );
                    self.mesh_dirty = true;
                } else if neighbor_light >= light {
                    refill_queue.push_back((nx, ny, nz, neighbor_light));
                }
            }
        }
        
        while let Some((x, y, z, light)) = refill_queue.pop_front() {
            self.propagate_torchlight(x, y, z, light);
        }
    }

    pub fn propagate_heat(&mut self, start_x: i32, start_y: i32, start_z: i32, initial_heat: u8) {
        let mut queue = std::collections::VecDeque::new();
        self.set_heat(start_x, start_y, start_z, initial_heat);
        queue.push_back((start_x, start_y, start_z, initial_heat));
        
        let dirs = [(1,0,0), (-1,0,0), (0,1,0), (0,-1,0), (0,0,1), (0,0,-1)];
        
        while let Some((x, y, z, current_heat)) = queue.pop_front() {
            if current_heat == 128 { continue; } // Nötr ısı yayılmaz

            for &(dx, dy, dz) in &dirs {
                let nx = x + dx;
                let ny = y + dy;
                let nz = z + dz;

                // Yüklü olmayan chunk'a yayılma (BFS orada sonlanamaz — bellek patlar)
                if !self.chunk_cache.contains_key(&(nx.div_euclid(16), ny.div_euclid(16), nz.div_euclid(16))) {
                    continue;
                }

                let block_id = self.get_block_from_cache(nx.div_euclid(16), ny.div_euclid(16), nz.div_euclid(16), nx.rem_euclid(16), ny.rem_euclid(16), nz.rem_euclid(16));

                let is_transparent = crate::blocks::light_transparent(block_id);

                if is_transparent {
                    let mut drop = 4; // Isı çabuk kaybolur (blok başına 4 derece)
                    if block_id == 6 { drop = 20; } // Su ısıyı çok hızlı keser
                    
                    if current_heat > 128 { // Sıcaklık
                        if current_heat > 128 + drop {
                            let new_heat = current_heat - drop;
                            let existing_heat = self.get_heat(nx, ny, nz);
                            if new_heat > existing_heat {
                                self.set_heat(nx, ny, nz, new_heat);
                                queue.push_back((nx, ny, nz, new_heat));
                            }
                        }
                    } else if current_heat < 128 { // Soğukluk
                        if current_heat + drop < 128 {
                            let new_heat = current_heat + drop;
                            let existing_heat = self.get_heat(nx, ny, nz);
                            if new_heat < existing_heat {
                                self.set_heat(nx, ny, nz, new_heat);
                                queue.push_back((nx, ny, nz, new_heat));
                            }
                        }
                    }
                }
            }
        }
    }

    pub fn propagate_sunlight(&mut self, start_x: i32, start_y: i32, start_z: i32, initial_light: u8) {
        let mut queue = std::collections::VecDeque::new();
        self.set_sunlight(start_x, start_y, start_z, initial_light);
        queue.push_back((start_x, start_y, start_z, initial_light));
        
        let dirs = [(1,0,0), (-1,0,0), (0,1,0), (0,-1,0), (0,0,1), (0,0,-1)];
        
        while let Some((x, y, z, light)) = queue.pop_front() {
            for &(dx, dy, dz) in &dirs {
                let nx = x + dx;
                let ny = y + dy;
                let nz = z + dz;

                // Yüklü olmayan chunk'a yayılma (BFS orada sonlanamaz — bellek patlar)
                if !self.chunk_cache.contains_key(&(nx.div_euclid(16), ny.div_euclid(16), nz.div_euclid(16))) {
                    continue;
                }

                let block_id = self.get_block_from_cache(nx.div_euclid(16), ny.div_euclid(16), nz.div_euclid(16), nx.rem_euclid(16), ny.rem_euclid(16), nz.rem_euclid(16));
                let is_transparent = crate::blocks::light_transparent(block_id);

                if is_transparent {
                    let mut drop = 1;
                    if block_id == 6 { drop = 2; } // Su
                    // Sunlight going straight down stays at 15
                    if dz == -1 && light == 15 && block_id == 0 {
                        drop = 0;
                    }
                    
                    if light > drop {
                        let new_light = light - drop;
                        let current_light = self.get_sunlight(nx, ny, nz);
                        if new_light > current_light {
                            self.set_sunlight(nx, ny, nz, new_light);
                            queue.push_back((nx, ny, nz, new_light));
                            
                            self.invalidate_mesh_cache_for_block(
                                nx.div_euclid(16), ny.div_euclid(16), nz.div_euclid(16),
                                nx.rem_euclid(16), ny.rem_euclid(16), nz.rem_euclid(16)
                            );
                            self.mesh_dirty = true;
                        }
                    }
                }
            }
        }
    }

    pub fn remove_sunlight(&mut self, start_x: i32, start_y: i32, start_z: i32) {
        let mut queue = std::collections::VecDeque::new();
        let mut refill_queue = std::collections::VecDeque::new();
        
        let val = self.get_sunlight(start_x, start_y, start_z);
        queue.push_back((start_x, start_y, start_z, val));
        self.set_sunlight(start_x, start_y, start_z, 0);
        
        let dirs = [(1,0,0), (-1,0,0), (0,1,0), (0,-1,0), (0,0,1), (0,0,-1)];
        
        while let Some((x, y, z, light)) = queue.pop_front() {
            for &(dx, dy, dz) in &dirs {
                let nx = x + dx;
                let ny = y + dy;
                let nz = z + dz;
                let neighbor_light = self.get_sunlight(nx, ny, nz);
                
                let mut drop = 1;
                if dz == -1 && light == 15 { drop = 0; } // Downward sunlight logic for removal? Actually, removal is standard BFS.
                
                if neighbor_light != 0 && (neighbor_light < light || (drop == 0 && neighbor_light == 15)) {
                    self.set_sunlight(nx, ny, nz, 0);
                    queue.push_back((nx, ny, nz, neighbor_light));
                    
                    self.invalidate_mesh_cache_for_block(
                        nx.div_euclid(16), ny.div_euclid(16), nz.div_euclid(16),
                        nx.rem_euclid(16), ny.rem_euclid(16), nz.rem_euclid(16)
                    );
                    self.mesh_dirty = true;
                } else if neighbor_light >= light {
                    refill_queue.push_back((nx, ny, nz, neighbor_light));
                }
            }
        }
        
        while let Some((x, y, z, light)) = refill_queue.pop_front() {
            self.propagate_sunlight(x, y, z, light);
        }
    }

    pub(crate) fn get_block_global(&self, x: i32, y: i32, z: i32) -> u32 {
        let chunk_x = (x as f32 / 16.0).floor() as i32;
        let chunk_y = (y as f32 / 16.0).floor() as i32;
        let chunk_z = (z as f32 / 16.0).floor() as i32;
        let local_x = x.rem_euclid(16);
        let local_y = y.rem_euclid(16);
        let local_z = z.rem_euclid(16);
        self.get_block_type(chunk_x, chunk_y, chunk_z, local_x, local_y, local_z)
    }

    pub(crate) fn get_water_level(block_type: u32) -> i32 {
        if block_type == 6 {
            7
        } else if block_type >= 100 && block_type <= 106 {
            (block_type - 100) as i32
        } else {
            -1
        }
    }

    pub(crate) fn set_block(&mut self, x: i32, y: i32, z: i32, block_type: u32) {
        let chunk_x = (x as f32 / 16.0).floor() as i32;
        let chunk_y = (y as f32 / 16.0).floor() as i32;
        let chunk_z = (z as f32 / 16.0).floor() as i32;
        let local_x = x.rem_euclid(16);
        let local_y = y.rem_euclid(16);
        let local_z = z.rem_euclid(16);

        let mut mechanical_changed = false;
        if let Some(chunk_data) = self.chunk_cache.get_mut(&(chunk_x, chunk_y, chunk_z)) {
            let block_index = (local_z * 256) + (local_y * 16) + local_x;
            let old_block_type = chunk_data[block_index as usize] & 0xFF;
            mechanical_changed = crate::blocks::is_mechanical_block(old_block_type)
                || crate::blocks::is_mechanical_block(block_type);
            
            chunk_data[block_index as usize] = (chunk_data[block_index as usize] & 0x0FFFFF00) | (block_type as u32 & 0xFF);
            self.mark_chunk_persistent((chunk_x, chunk_y, chunk_z));

            if block_type == 9 {
                self.light_sources.insert((x, y, z));
            } else {
                self.light_sources.remove(&(x, y, z));
            }

            self.invalidate_mesh_cache_for_block(
                chunk_x, chunk_y, chunk_z, local_x, local_y, local_z,
            );
            self.mesh_dirty = true;
            self.queue_surrounding_blocks(x, y, z);
            self.queue_block_update(x, y, z); // Kendimizi de tekrar kuyruğa alalım
        }
        if mechanical_changed {
            self.sync_mechanical_node_at(x, y, z);
        } else {
            self.mark_mechanical_sources_near(crate::automation::mechanical::BlockPos::new(
                x, y, z,
            ));
        }
    }

    pub(crate) fn queue_block_update(&mut self, x: i32, y: i32, z: i32) {
        if !self.block_update_queue.contains(&(x, y, z)) {
            self.block_update_queue.push_back((x, y, z));
        }
    }

    pub(crate) fn queue_surrounding_blocks(&mut self, x: i32, y: i32, z: i32) {
        self.queue_block_update(x, y, z);
        self.queue_block_update(x + 1, y, z);
        self.queue_block_update(x - 1, y, z);
        self.queue_block_update(x, y + 1, z);
        self.queue_block_update(x, y - 1, z);
        self.queue_block_update(x, y, z + 1);
        self.queue_block_update(x, y, z - 1);
    }

    pub(crate) fn process_block_ticks(&mut self) {
        let now = Instant::now();
        if let Some(last) = self.last_tick_time {
            if now.duration_since(last).as_millis() < 150 {
                return; // 150ms gecikme (suyu yavaslatmak icin)
            }
        }
        self.last_tick_time = Some(now);

        // Maksimum 100 bloğu işle
        let mut process_count = 0;
        while let Some((x, y, z)) = self.block_update_queue.pop_front() {
            process_count += 1;
            if process_count > 100 {
                // Kalanını bir sonraki tick'e bırak
                self.block_update_queue.push_front((x, y, z));
                break;
            }

            // Bloğu Oku
            let block_type = self.get_block_global(x, y, z);

            // Su Yayılma ve Kuruma Mantığı
            let is_water = block_type == 6 || (block_type >= 100 && block_type <= 106);

            if is_water {
                let mut current_level = Self::get_water_level(block_type);

                // 1. Akarsu (100-106) isek Seviyemizi Kontrol Et (Kuruma Mekaniği)
                if block_type != 6 {
                    let mut max_neighbor_level = -1;

                    // Üstümüzdeki blok su ise, seviyemiz her zaman 6'dır (Akan şelale)
                    let above_type = self.get_block_global(x, y, z + 1);
                    if Self::get_water_level(above_type) >= 0 {
                        max_neighbor_level = 7;
                    } else {
                        // Yanlara bak
                        let n_types = [
                            self.get_block_global(x + 1, y, z),
                            self.get_block_global(x - 1, y, z),
                            self.get_block_global(x, y + 1, z),
                            self.get_block_global(x, y - 1, z),
                        ];
                        for &nt in &n_types {
                            let nl = Self::get_water_level(nt);
                            if nl > max_neighbor_level {
                                max_neighbor_level = nl;
                            }
                        }
                    }

                    let expected_level = max_neighbor_level - 1;
                    if expected_level < 0 {
                        // Kuruduk! Havaya dönüş
                        self.set_block(x, y, z, 0);
                        continue; // Bu blok kuruduğu için yayılma kontrolü yapmıyoruz
                    } else if expected_level != current_level {
                        // Seviyemiz değişti (Kaynağa uzaklaştık/yakınlaştık)
                        let new_type = 100 + expected_level as u32;
                        self.set_block(x, y, z, new_type);
                        current_level = expected_level; // Yeni gücümüz
                    }
                }

                // 2. Yayılma (Aşağı veya Yanlara)
                if current_level >= 0 {
                    let below_type = self.get_block_global(x, y, z - 1);
                    if below_type == 0
                        || (Self::get_water_level(below_type) >= 0
                            && Self::get_water_level(below_type) < 6)
                    {
                        // Altı boşsa doğrudan aşağı ak (Şelale, gücü hep 6)
                        self.set_block(x, y, z - 1, 106);
                    } else if below_type != 0 && Self::get_water_level(below_type) < 0 {
                        // Altı KATI (Su değil, Hava değil). Yanlara yayıl.
                        if current_level > 0 {
                            let spread_level = current_level - 1;
                            let neighbors =
                                [(x + 1, y, z), (x - 1, y, z), (x, y + 1, z), (x, y - 1, z)];
                            for (nx, ny, nz) in neighbors {
                                let nt = self.get_block_global(nx, ny, nz);
                                if nt == 0
                                    || (Self::get_water_level(nt) >= 0
                                        && Self::get_water_level(nt) < spread_level)
                                {
                                    self.set_block(nx, ny, nz, 100 + spread_level as u32);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::VoxelEngineApp;

    #[test]
    fn modified_chunk_survives_unload_and_restore() {
        let mut app = VoxelEngineApp::default();
        let clean_coords = (3, -1, 3);
        app.chunk_cache.insert(clean_coords, [0u32; 4096]);
        app.unload_chunk_data(clean_coords);
        assert!(!app.unloaded_chunk_cache.contains_key(&clean_coords));

        let coords = (2, -1, 3);
        app.chunk_cache.insert(coords, [0u32; 4096]);

        app.set_block_at(33, -15, 50, 37);
        assert!(app.persistent_chunks.contains(&coords));

        app.unload_chunk_data(coords);
        assert!(!app.chunk_cache.contains_key(&coords));
        assert_eq!(
            app.unloaded_chunk_cache.get(&coords).unwrap()[(2 * 256) + (1 * 16) + 1] & 0xFF,
            37
        );

        assert!(app.restore_unloaded_chunk(coords));
        assert!(!app.unloaded_chunk_cache.contains_key(&coords));
        assert_eq!(app.get_block_at(33, -15, 50), 37);
    }

    #[test]
    fn stale_chunk_worker_token_cannot_claim_newer_job() {
        let mut app = VoxelEngineApp::default();
        let coords = (4, 5, 6);
        app.generating_chunks.insert(coords);
        app.chunk_job_tokens.insert(coords, 9);

        assert!(!app.claim_chunk_job(coords, 8));
        assert!(app.generating_chunks.contains(&coords));
        assert_eq!(app.chunk_job_tokens.get(&coords), Some(&9));

        assert!(app.claim_chunk_job(coords, 9));
        assert!(!app.generating_chunks.contains(&coords));
        assert!(!app.chunk_job_tokens.contains_key(&coords));
        assert!(!app.claim_chunk_job(coords, 9));
    }

    /// Doğma sütununda ağaç varsa oyuncu KANOPİNİN İÇİNE değil, en üstteki
    /// yaprağın ÜSTÜNE inmeli; bitkiler zemin sayılmamalı; yüklü olmayan
    /// sütunda fallback dönmeli.
    #[test]
    fn settle_spawn_lands_on_treetop() {
        let mut app = VoxelEngineApp::default();
        let mut data = [0u32; 4096];
        let idx = |lz: i32| ((lz * 256) + (4 * 16) + 3) as usize;
        for lz in 0..=5 { data[idx(lz)] = 2; }  // taş zemin
        for lz in 6..=8 { data[idx(lz)] = 7; }  // meşe yaprağı (ağaç tepesi z=8)
        data[idx(9)] = 26;                       // uzun çimen (durulamaz, geçilmeli)
        app.chunk_cache.insert((0, 0, 0), data);

        // En üst durulabilir blok yaprak (z=8) → kamera (8+1) + 2.0 = 11.0
        assert_eq!(app.settle_spawn_z(3, 4, 100.0), 11.0);
        // Yüklü olmayan sütun → fallback
        assert_eq!(app.settle_spawn_z(100, 100, 42.0), 42.0);
    }

    /// Tam demir takım fiziksel hasarı %50 azaltmalı ve her darbede aşınmalı.
    #[test]
    fn armor_reduces_damage_and_wears() {
        use crate::inventory::ItemStack;
        let mut app = VoxelEngineApp::default();
        for (i, id) in [85u32, 86, 87, 88].into_iter().enumerate() {
            app.inventory.armor[i] = Some(ItemStack { block_id: id, count: 1, data: 0 });
        }
        let reduced = app.absorb_damage_with_armor(10.0);
        assert!((reduced - 5.0).abs() < 1e-4, "tam demir takım %50 azaltmalı (çıkan: {reduced})");
        // Aşınma: her parça 1 puan yedi (data 0 = tam → max-1)
        let kask = app.inventory.armor[0].unwrap();
        assert_eq!(kask.data, crate::blocks::max_durability(85) - 1);
        // Zırhsız: hasar aynen geçer
        let mut naked = VoxelEngineApp::default();
        assert_eq!(naked.absorb_damage_with_armor(10.0), 10.0);
    }
}

#[cfg(test)]
mod loot_tests {
    use super::VoxelEngineApp;

    /// Ganimet deterministik dolmalı; yeraltı/yüzey havuzları geçerli eşya vermeli.
    #[test]
    fn loot_deterministic_and_filled() {
        let mut app = VoxelEngineApp::default();
        app.world_seed = 777;
        let a = app.generate_loot(10, 20, 30); // yeraltı (z<55)
        let b = app.generate_loot(10, 20, 30);
        let sig = |v: &Vec<Option<crate::inventory::ItemStack>>| -> Vec<(usize, u32, u32)> {
            v.iter().enumerate().filter_map(|(i, s)| s.map(|it| (i, it.block_id, it.count))).collect()
        };
        assert_eq!(sig(&a), sig(&b), "aynı konum aynı ganimeti vermeli");
        assert!(!sig(&a).is_empty(), "sandık boş kalmamalı");
        for (_, id, count) in sig(&a) {
            assert!(count >= 1 && crate::blocks::def(id).name != "Hava");
        }
        // Yüzey sandığı da dolu ve geçerli
        let s = app.generate_loot(10, 20, 80);
        assert!(!sig(&s).is_empty());
    }
}
