// ============================================================================
//  Kayıt/yükleme (dünya, oyuncu, metadata) + spawn — app/mod.rs'ten ayrıldı.
// ============================================================================
use super::VoxelEngineApp;
use std::collections::HashSet;
use std::fs::File;
use std::io::{Read, Write};
use crate::inventory::ItemStack;
use crate::physics::DroppedItem;
use crate::game_state::{GameMode, WorldMetadata};

fn commit_temp_file(
    path: &std::path::Path,
    temp_path: &std::path::Path,
) -> std::io::Result<()> {
    let backup_path = std::path::PathBuf::from(format!("{}.bak", path.display()));
    if path.exists() {
        let _ = std::fs::remove_file(&backup_path);
        std::fs::rename(path, &backup_path)?;
    }
    if let Err(error) = std::fs::rename(&temp_path, path) {
        if backup_path.exists() {
            let _ = std::fs::rename(&backup_path, path);
        }
        let _ = std::fs::remove_file(&temp_path);
        return Err(error);
    }
    let _ = std::fs::remove_file(backup_path);
    Ok(())
}

impl VoxelEngineApp {
    pub(crate) fn save_world(&self) {
        if self.world_name.is_empty() { return; }
        std::fs::create_dir_all("worlds").unwrap_or(());
        let file_path = format!("worlds/{}.bin", self.world_name);
        let temp_path = format!("{file_path}.tmp");
        println!("💾 Dünya diske kaydediliyor: {}", file_path);
        if let Ok(mut file) = File::create(&temp_path) {
            let mut written =
                HashSet::with_capacity(self.chunk_cache.len() + self.unloaded_chunk_cache.len());
            for (&(cx, cy, cz), data) in &self.chunk_cache {
                if !self.persistent_chunks.contains(&(cx, cy, cz)) {
                    continue;
                }
                written.insert((cx, cy, cz));
                // cz eklendi
                // Koordinatları 4'er bayta çevir (Little Endian)
                file.write_all(&cx.to_le_bytes()).unwrap();
                file.write_all(&cy.to_le_bytes()).unwrap();
                file.write_all(&cz.to_le_bytes()).unwrap();

                // 4096 adet u32'yi (16384 Bayt) doğrudan RAM'den diske dök
                let data_bytes: &[u8] = unsafe {
                    std::slice::from_raw_parts(data.as_ptr() as *const u8, data.len() * 4)
                };
                file.write_all(data_bytes).unwrap();
            }
            for (&(cx, cy, cz), data) in &self.unloaded_chunk_cache {
                // Normal akışta iki cache ayrık olsa da, geç yüklenen bir worker
                // sonucu aynı koordinatı eklerse aktif veri tek ve yetkili kopyadır.
                if !written.insert((cx, cy, cz)) {
                    continue;
                }
                file.write_all(&cx.to_le_bytes()).unwrap();
                file.write_all(&cy.to_le_bytes()).unwrap();
                file.write_all(&cz.to_le_bytes()).unwrap();
                let data_bytes: &[u8] = unsafe {
                    std::slice::from_raw_parts(data.as_ptr() as *const u8, data.len() * 4)
                };
                file.write_all(data_bytes).unwrap();
            }
            println!(
                "✅ Dünya başarıyla kaydedildi! (Kaydedilen Chunk: {})",
                written.len()
            );
            let commit_result = file.flush().and_then(|_| file.sync_all());
            drop(file);
            let commit_result = commit_result.and_then(|_| {
                commit_temp_file(
                    std::path::Path::new(&file_path),
                    std::path::Path::new(&temp_path),
                )
            });
            if let Err(error) = commit_result {
                eprintln!("Dünya kaydedilemedi; önceki kayıt korundu: {error}");
            }
        } else {
            println!("❌ Dosya oluşturulamadı!");
        }
        self.save_player_data();
    }

    // DÜNYAYI YÜKLE
    pub(crate) fn load_world(&mut self) {
        if self.world_name.is_empty() { return; }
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
        // Varlıkları sıfırla (yeni dünya/seed'de eski varlıklar taşınmasın)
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
        
        let file_path = format!("worlds/{}.bin", self.world_name);
        let backup_path = format!("{file_path}.bak");
        let load_path = if std::path::Path::new(&file_path).exists() {
            &file_path
        } else {
            &backup_path
        };
        if let Ok(mut file) = File::open(load_path) {
            println!("📂 Kayıtlı dünya bulundu, yüklendi: {}", file_path);
            let mut buffer = Vec::new();
            file.read_to_end(&mut buffer).unwrap();

            let chunk_size = 4 + 4 + 4 + 16384; // X + Y + Z Veri + 4096*4 Bayt u32
            let mut offset = 0;

            while offset + chunk_size <= buffer.len() {
                let cx = i32::from_le_bytes(buffer[offset..offset + 4].try_into().unwrap());
                let cy = i32::from_le_bytes(buffer[offset + 4..offset + 8].try_into().unwrap());
                let cz = i32::from_le_bytes(buffer[offset + 8..offset + 12].try_into().unwrap());

                let mut data = [0u32; 4096];
                let data_bytes = &buffer[offset + 12..offset + chunk_size];

                // Diskteki baytları doğrudan u32 dizimize (RAM'e) yapıştırıyoruz
                unsafe {
                    std::ptr::copy_nonoverlapping(
                        data_bytes.as_ptr(),
                        data.as_mut_ptr() as *mut u8,
                        16384,
                    );
                }

                // Eski dünyalar için Support ve Heat yaması
                for i in 0..4096 {
                    let b_type = data[i] & 0xFF;
                    let support = (data[i] >> 24) & 0xF;
                    let heat = (data[i] >> 16) & 0xFF;
                    
                    if b_type != 0 && support == 0 {
                        data[i] |= 15 << 24;
                    }
                    
                    if heat == 0 {
                        data[i] |= 128 << 16;
                    }
                }

                let coords = (cx, cy, cz);
                self.chunk_cache.insert(coords, data);
                // Eski .bin biçiminden gelen her chunk unload sırasında korunmalıdır.
                self.persistent_chunks.insert(coords);
                self.activate_mechanical_chunk(coords);
                offset += chunk_size;
            }
            println!("✅ {} Chunk başarıyla belleğe yüklendi!", self.chunk_cache.len());
        } else {
            println!("🌱 Kayıtlı dünya yok, sıfırdan oluşturulacak.");
        }
        // Işık: her chunk örülürken yeni ışık motoru hesaplar (app/lighting.rs)
        self.load_player_data();
    }

    pub(crate) fn save_metadata(&mut self) {
        if self.world_name.is_empty() { return; }
        
        if self.world_seed == 0 {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or(std::time::Duration::ZERO)
                .as_nanos();
            // Ardışık oluşturulan dünyaların zaman damgaları birbirine yakındır;
            // avalanche karıştırıcı (splitmix64 finalizeri) sayesinde 1 birimlik
            // fark bile bambaşka bir seed üretir → "yeni dünya eskisine benziyor" olmaz.
            let mut s = (nanos as u64) ^ ((nanos >> 64) as u64);
            s ^= s >> 33;
            s = s.wrapping_mul(0xFF51_AFD7_ED55_8CCD);
            s ^= s >> 33;
            s = s.wrapping_mul(0xC4CE_B9FE_1A85_EC53);
            s ^= s >> 33;
            self.world_seed = (s as u32) ^ ((s >> 32) as u32);
            if self.world_seed == 0 { self.world_seed = 0x9E37_79B9; } // 0 = "yeni üret" işareti
        }
        
        std::fs::create_dir_all("worlds").unwrap_or(());
        let file_path = format!("worlds/{}.meta", self.world_name);
        if let Ok(mut file) = std::fs::File::create(&file_path) {
            let mode_str = match self.game_mode {
                GameMode::Creative => "Creative",
                GameMode::Survival => "Survival",
            };
            writeln!(file, "name={}", self.world_name).unwrap();
            writeln!(file, "mode={}", mode_str).unwrap();
            let timestamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or(std::time::Duration::ZERO).as_secs();
            writeln!(file, "created_at={}", timestamp).unwrap();
            writeln!(file, "seed={}", self.world_seed).unwrap();
        }
    }

    pub(crate) fn save_player_data(&self) {
        if self.world_name.is_empty() { return; }
        std::fs::create_dir_all("worlds").unwrap_or(());
        let file_path = format!("worlds/{}.player", self.world_name);
        let temp_path = format!("{file_path}.tmp");
        // Envanter açıkken kaydedilirse imleçteki ve üretim matındaki eşyalar da
        // çantaya dönmüş haliyle yazılır (kayıtta eşya kaybolmasın).
        let (inventory, overflow) = {
            let mut inv = self.inventory;
            let overflow = inv.return_crafting_to_inventory();
            (inv, overflow)
        };
        if let Ok(mut file) = std::fs::File::create(&temp_path) {
            let p = self.camera_pos.unwrap_or(cgmath::Point3::new(0.0, 100.0, 0.0));
            writeln!(file, "pos={},{},{}", p.x, p.y, p.z).unwrap();
            writeln!(file, "rot={},{}", self.yaw, self.pitch).unwrap();
            writeln!(file, "stats={},{},{},{}", self.player_state.health, self.player_state.hunger, self.player_state.oxygen, self.player_state.body_temperature).unwrap();
            writeln!(file, "time={}", self.day_time).unwrap();
            writeln!(file, "day={}", self.day_count).unwrap();
            for (i, slot) in inventory.slots.iter().enumerate() {
                if let Some(item) = slot {
                    writeln!(file, "inv_{}={},{},{}", i, item.block_id, item.count, item.data).unwrap();
                } else {
                    writeln!(file, "inv_{}=0,0,0", i).unwrap();
                }
            }
            // Ana envanter (30 slot)
            for (i, slot) in inventory.main.iter().enumerate() {
                if let Some(item) = slot {
                    writeln!(file, "main_{}={},{},{}", i, item.block_id, item.count, item.data).unwrap();
                } else {
                    writeln!(file, "main_{}=0,0,0", i).unwrap();
                }
            }
            // Giyili zırh (4 slot)
            for (i, slot) in inventory.armor.iter().enumerate() {
                if let Some(item) = slot {
                    writeln!(file, "armor_{}={},{},{}", i, item.block_id, item.count, item.data).unwrap();
                } else {
                    writeln!(file, "armor_{}=0,0,0", i).unwrap();
                }
            }
            // Sandıklar: chest=x,y,z, ardından 24 slot için id,count,data üçlüleri
            for (&(cx, cy, cz), items) in self.chest_inventories.iter() {
                let mut line = format!("chest={},{},{}", cx, cy, cz);
                for slot in items.iter() {
                    match slot {
                        Some(item) => line.push_str(&format!(",{},{},{}", item.block_id, item.count, item.data)),
                        None => line.push_str(",0,0,0"),
                    }
                }
                writeln!(file, "{}", line).unwrap();
            }
            // Yere düşmüş eşyalar: drop=x,y,z,block_id,count,data
            for it in self.dropped_items.iter() {
                writeln!(file, "drop={},{},{},{},{},{}", it.x, it.y, it.z, it.block_id, it.count, it.data).unwrap();
            }
            // Envanter doluyken imleçte/matta kalıp çantaya sığmayanlar oyuncunun yanına düşer
            for it in overflow.iter() {
                writeln!(file, "drop={},{},{},{},{},{}", p.x, p.y, p.z - 1.0, it.block_id, it.count, it.data).unwrap();
            }
            // Keşfedilmiş harita chunk'ları: exp2=cx,cy,renk. (Eski "exp=" satırları
            // önceki dünya üreticisinin arazisine aitti; yüklenmez, harita yeniden keşfedilir.)
            for (&(cx, cy), &color) in self.explored.iter() {
                writeln!(file, "exp2={},{},{}", cx, cy, color).unwrap();
            }
            // Çiftlik hayvanları (v0.2.3): tür,x,y,z,can,yavru,yavru_süresi,kırkık
            // (düşman varlıklar kaydedilmez — her oturumda yeniden doğarlar)
            for e in self.entities.iter().filter(|e| crate::entities::is_passive(e.entity_type)) {
                writeln!(
                    file,
                    "animal={},{},{},{},{},{},{},{}",
                    crate::entities::kind_id(e.entity_type),
                    e.x, e.y, e.z, e.health,
                    e.is_baby as u8, e.baby_timer, e.sheared as u8
                ).unwrap();
            }
            // Fırınlar: konum + 3 slot (id,cnt,data) + sıcaklık/tutuşma/yanma/pişme durumu
            for (&(x, y, z), st) in self.furnaces.iter() {
                let p = |it: Option<ItemStack>| match it {
                    Some(i) => (i.block_id, i.count, i.data),
                    None => (0, 0, 0),
                };
                let (i0, i1, i2) = p(st.input);
                let (f0, f1, f2) = p(st.fuel);
                let (o0, o1, o2) = p(st.output);
                writeln!(
                    file,
                    "furnace={},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{}",
                    x, y, z, i0, i1, i2, f0, f1, f2, o0, o1, o2,
                    st.temp, st.ignition, st.burn_left, st.burn_temp, st.cook, st.overheat
                ).unwrap();
            }
            for (&pos, state) in &self.mechanical_machines {
                let slot = |item: Option<ItemStack>| match item {
                    Some(item) => (item.block_id, item.count, item.data),
                    None => (0, 0, 0),
                };
                let (input_id, input_count, input_data) = slot(state.input);
                let (output_id, output_count, output_data) = slot(state.output);
                writeln!(
                    file,
                    "machine={},{},{},{},{},{},{},{},{},{},{},{}",
                    pos.x,
                    pos.y,
                    pos.z,
                    state.kind.block_id(),
                    input_id,
                    input_count,
                    input_data,
                    output_id,
                    output_count,
                    output_data,
                    state.progress.clamp(0.0, 1.0),
                    state.active_input_id,
                )
                .unwrap();
            }
            for (&pos, state) in &self.pump_states {
                writeln!(
                    file,
                    "pump={},{},{},{}",
                    pos.x,
                    pos.y,
                    pos.z,
                    state.progress.clamp(0.0, 1.0),
                )
                .unwrap();
            }
            let commit_result = file.flush().and_then(|_| file.sync_all());
            drop(file);
            let commit_result = commit_result.and_then(|_| {
                commit_temp_file(
                    std::path::Path::new(&file_path),
                    std::path::Path::new(&temp_path),
                )
            });
            if let Err(error) = commit_result {
                eprintln!("Oyuncu/makine verisi kaydedilemedi; önceki kayıt korundu: {error}");
            }
        } else {
            eprintln!("Oyuncu/makine geçici kayıt dosyası oluşturulamadı: {temp_path}");
        }
    }

    // Orijine yakın, kuru, ılıman bir biyomda ve mümkün olduğunca düz bir doğma
    // noktası bul. Yakında uygun yer yoksa arama alanı genişler.
    pub(crate) fn find_spawn(&self) -> cgmath::Point3<f32> {
        use crate::world::worldgen::Biome;
        let height = crate::world::terrain::make_height_fn(self.world_seed);
        let seed = self.world_seed;
        // Ağaç tepeleri gövdeden TREE_REACH bloğa kadar yayılabildiği için doğma
        // noktasının yakınında gerçek bir ağaç olmamalı (yoksa yaprakların içinde
        // doğup sıkışıyoruz).
        let tree_near = |x: i32, y: i32| -> bool {
            use crate::world::flora::{tree_candidate, tree_choice, TREE_CELL, TREE_REACH};
            let r = TREE_REACH;
            for cy in (y - r).div_euclid(TREE_CELL)..=(y + r).div_euclid(TREE_CELL) {
                for cx in (x - r).div_euclid(TREE_CELL)..=(x + r).div_euclid(TREE_CELL) {
                    let (gx, gy, roll) = tree_candidate(seed, cx, cy);
                    if (gx - x).abs() <= r && (gy - y).abs() <= r {
                        let biome = crate::world::terrain::biome_at(seed, gx, gy);
                        if tree_choice(seed, biome, gx, gy, roll, 0).is_some() {
                            return true;
                        }
                    }
                }
            }
            false
        };
        // Başlangıç için uygun biyomlar: ağaç (odun) bulunan, donma/ısı tehlikesi olmayan
        let good_biome = |b: Biome| {
            matches!(b, Biome::Plains | Biome::Forest | Biome::BirchForest | Biome::Savanna | Biome::Taiga)
        };
        for (radius, step) in [(48, 2), (160, 4), (480, 8), (1200, 16)] {
            let mut best: Option<(i64, i32, i32, i32)> = None;
            let mut y = -radius;
            while y <= radius {
                let mut x = -radius;
                while x <= radius {
                    if good_biome(crate::world::terrain::biome_at(seed, x, y)) {
                        let h = height(x, y);
                        if (66..=100).contains(&h) && !tree_near(x, y) {
                            // ne kadar düz (komşularla yükseklik farkı az) + orijine yakınlık
                            let flat = (h - height(x + 2, y)).abs()
                                + (h - height(x - 2, y)).abs()
                                + (h - height(x, y + 2)).abs()
                                + (h - height(x, y - 2)).abs();
                            let score = (flat as i64) * 8 + (x.abs() + y.abs()) as i64;
                            if best.is_none_or(|b| score < b.0) {
                                best = Some((score, x, y, h));
                            }
                        }
                    }
                    x += step;
                }
                y += step;
            }
            if let Some((_, x, y, h)) = best {
                return cgmath::Point3::new(x as f32 + 0.5, y as f32 + 0.5, h as f32 + 4.0);
            }
        }
        let h = height(0, 0);
        cgmath::Point3::new(0.5, 0.5, h.max(64) as f32 + 4.0)
    }

    // Yaratıcılık modunda envantere geniş bir blok paleti koyar (40 slot dolu).
    pub(crate) fn fill_creative_inventory(&mut self) {
        let hotbar: [u32; 10] = [1, 3, 2, 21, 110, 4, 5, 8, 9, 39];
        let main: [u32; 30] = [
            33, 34, 111, 112, 7, 40, 41, 166, 167, 168,
            13, 14, 15, 16, 17, 18, 19, 152, 153, 154,
            155, 156, 163, 164, 165, 147, 148, 149, 150, 151,
        ];
        for (i, &id) in hotbar.iter().enumerate() {
            self.inventory.slots[i] = Some(ItemStack { block_id: id, count: 1, data: 0 });
        }
        for (i, &id) in main.iter().enumerate() {
            self.inventory.main[i] = Some(ItemStack { block_id: id, count: 1, data: 0 });
        }
    }

    pub(crate) fn load_player_data(&mut self) {
        if self.world_name.is_empty() { return; }
        let file_path = format!("worlds/{}.player", self.world_name);
        let backup_path = format!("{file_path}.bak");
        let load_path = if std::path::Path::new(&file_path).exists() {
            &file_path
        } else {
            &backup_path
        };

        // Varsayılan değerler (yeni dünyada düzgün spawn noktası bul)
        self.camera_pos = Some(self.find_spawn());
        self.prev_camera_pos = self.camera_pos;
        self.yaw = 0.0;
        self.pitch = 0.0;
        self.player_state.health = 20.0;
        self.player_state.hunger = 100.0;
        self.player_state.oxygen = 20.0;
        self.player_state.body_temperature = 37.0;
        // Gün saati/sayısı dünyaya aittir: kayıttan gelmezse öğlen + 1. gün başla
        // (önceki dünyanın saati/mevsimi bu dünyaya taşınmasın)
        self.day_time = 0.25;
        self.day_count = 0;
        // Tüm envanteri ve sandıkları sıfırla (dünyalar arası karışmasın)
        self.inventory.slots = [None; 10];
        self.inventory.main = [None; 30];
        self.inventory.crafting_mat = [None; 5];
        self.inventory.armor = [None; 4];
        self.inventory.dragged_item = None;
        self.chest_inventories.clear();
        self.furnaces.clear();
        self.open_furnace_pos = None;
        for state in self.mechanical_machines.values_mut() {
            *state = crate::automation::machines::MachineState::new(state.kind);
        }
        for state in self.pump_states.values_mut() {
            *state = crate::app::fluid_automation::PumpState::default();
        }
        self.open_machine_pos = None;
        self.explored.clear();
        self.explore_timer = 0.0;

        if let Ok(content) = std::fs::read_to_string(load_path) {
            self.is_new_world = false;
            for line in content.lines() {
                if let Some(rest) = line.strip_prefix("pos=") {
                    let parts: Vec<&str> = rest.split(',').collect();
                    if parts.len() == 3 {
                        if let (Ok(x), Ok(y), Ok(z)) = (parts[0].parse(), parts[1].parse(), parts[2].parse()) {
                            self.camera_pos = Some(cgmath::Point3::new(x, y, z));
                            self.prev_camera_pos = self.camera_pos;
                        }
                    }
                } else if let Some(rest) = line.strip_prefix("rot=") {
                    let parts: Vec<&str> = rest.split(',').collect();
                    if parts.len() == 2 {
                        if let (Ok(y), Ok(p)) = (parts[0].parse(), parts[1].parse()) {
                            self.yaw = y;
                            self.pitch = p;
                        }
                    }
                } else if let Some(rest) = line.strip_prefix("time=") {
                    if let Ok(t) = rest.parse::<f32>() {
                        self.day_time = t.rem_euclid(1.0);
                    }
                } else if let Some(rest) = line.strip_prefix("day=") {
                    self.day_count = rest.parse().unwrap_or(0);
                } else if let Some(rest) = line.strip_prefix("stats=") {
                    let parts: Vec<&str> = rest.split(',').collect();
                    if parts.len() == 4 {
                        if let (Ok(h), Ok(hu), Ok(o), Ok(t)) = (parts[0].parse(), parts[1].parse(), parts[2].parse(), parts[3].parse()) {
                            self.player_state.health = h;
                            self.player_state.hunger = hu;
                            self.player_state.oxygen = o;
                            self.player_state.body_temperature = t;
                        }
                    }
                } else if line.starts_with("inv_") {
                    let parts: Vec<&str> = line[4..].split('=').collect();
                    if parts.len() == 2 {
                        if let Ok(idx) = parts[0].parse::<usize>() {
                            let item_parts: Vec<&str> = parts[1].split(',').collect();
                            if item_parts.len() >= 2 && idx < 10 {
                                if let (Ok(id), Ok(count)) = (item_parts[0].parse::<u32>(), item_parts[1].parse::<u32>()) {
                                    let data = if item_parts.len() >= 3 { item_parts[2].parse::<u32>().unwrap_or(0) } else { 0 };
                                    if id > 0 && count > 0 {
                                        self.inventory.slots[idx] = Some(ItemStack { block_id: id, count, data });
                                    }
                                }
                            }
                        }
                    }
                } else if line.starts_with("main_") {
                    let parts: Vec<&str> = line[5..].split('=').collect();
                    if parts.len() == 2 {
                        if let Ok(idx) = parts[0].parse::<usize>() {
                            let item_parts: Vec<&str> = parts[1].split(',').collect();
                            if item_parts.len() >= 2 && idx < 30 {
                                if let (Ok(id), Ok(count)) = (item_parts[0].parse::<u32>(), item_parts[1].parse::<u32>()) {
                                    let data = if item_parts.len() >= 3 { item_parts[2].parse::<u32>().unwrap_or(0) } else { 0 };
                                    if id > 0 && count > 0 {
                                        self.inventory.main[idx] = Some(ItemStack { block_id: id, count, data });
                                    }
                                }
                            }
                        }
                    }
                } else if line.starts_with("armor_") {
                    let parts: Vec<&str> = line[6..].split('=').collect();
                    if parts.len() == 2 {
                        if let Ok(idx) = parts[0].parse::<usize>() {
                            let item_parts: Vec<&str> = parts[1].split(',').collect();
                            if item_parts.len() >= 2 && idx < 4 {
                                if let (Ok(id), Ok(count)) = (item_parts[0].parse::<u32>(), item_parts[1].parse::<u32>()) {
                                    let data = if item_parts.len() >= 3 { item_parts[2].parse::<u32>().unwrap_or(0) } else { 0 };
                                    if id > 0 && count > 0 {
                                        self.inventory.armor[idx] = Some(ItemStack { block_id: id, count, data });
                                    }
                                }
                            }
                        }
                    }
                } else if let Some(rest) = line.strip_prefix("chest=") {
                    let nums: Vec<&str> = rest.split(',').collect();
                    if nums.len() >= 3 {
                        if let (Ok(cx), Ok(cy), Ok(cz)) = (nums[0].parse::<i32>(), nums[1].parse::<i32>(), nums[2].parse::<i32>()) {
                            let mut items: Vec<Option<ItemStack>> = vec![None; 24];
                            // Yeni format: 24 üçlü (72 sayı); eski: 24 çift (48 sayı)
                            let stride = if nums.len() - 3 >= 72 { 3 } else { 2 };
                            let mut si = 0usize;
                            let mut k = 3usize;
                            while k + stride - 1 < nums.len() && si < 24 {
                                let id = nums[k].parse::<u32>().unwrap_or(0);
                                let cnt = nums[k + 1].parse::<u32>().unwrap_or(0);
                                let data = if stride == 3 { nums[k + 2].parse::<u32>().unwrap_or(0) } else { 0 };
                                if id > 0 && cnt > 0 {
                                    items[si] = Some(ItemStack { block_id: id, count: cnt, data });
                                }
                                si += 1;
                                k += stride;
                            }
                            self.chest_inventories.insert((cx, cy, cz), items);
                        }
                    }
                } else if let Some(rest) = line.strip_prefix("exp2=") {
                    let n: Vec<&str> = rest.split(',').collect();
                    if n.len() >= 3 {
                        if let (Ok(cx), Ok(cy), Ok(c)) = (n[0].parse::<i32>(), n[1].parse::<i32>(), n[2].parse::<u8>()) {
                            self.explored.insert((cx, cy), c);
                        }
                    }
                } else if let Some(rest) = line.strip_prefix("animal=") {
                    let n: Vec<&str> = rest.split(',').collect();
                    if n.len() >= 8 {
                        if let (Ok(k), Ok(x), Ok(y), Ok(z)) = (
                            n[0].parse::<u8>(), n[1].parse::<f32>(),
                            n[2].parse::<f32>(), n[3].parse::<f32>(),
                        ) {
                            let t = crate::entities::kind_from_id(k);
                            if crate::entities::is_passive(t) {
                                let id = self.next_entity_id;
                                self.next_entity_id += 1;
                                let mut e = crate::entities::Entity::new(id, t, x, y, z);
                                e.health = n[4].parse().unwrap_or(8.0);
                                e.is_baby = n[5].parse::<u8>().unwrap_or(0) == 1;
                                e.baby_timer = n[6].parse().unwrap_or(0.0);
                                e.sheared = n[7].parse::<u8>().unwrap_or(0) == 1;
                                self.entities.push(e);
                            }
                        }
                    }
                } else if let Some(rest) = line.strip_prefix("furnace=") {
                    let n: Vec<&str> = rest.split(',').collect();
                    if n.len() >= 18 {
                        if let (Ok(x), Ok(y), Ok(z)) = (n[0].parse::<i32>(), n[1].parse::<i32>(), n[2].parse::<i32>()) {
                            let slot = |a: &str, b: &str, c: &str| -> Option<ItemStack> {
                                let id = a.parse::<u32>().unwrap_or(0);
                                let cnt = b.parse::<u32>().unwrap_or(0);
                                let data = c.parse::<u32>().unwrap_or(0);
                                if id > 0 && cnt > 0 { Some(ItemStack { block_id: id, count: cnt, data }) } else { None }
                            };
                            let st = crate::app::furnace::FurnaceState {
                                input: slot(n[3], n[4], n[5]),
                                fuel: slot(n[6], n[7], n[8]),
                                output: slot(n[9], n[10], n[11]),
                                temp: n[12].parse().unwrap_or(20.0),
                                ignition: n[13].parse().unwrap_or(0.0),
                                burn_left: n[14].parse().unwrap_or(0.0),
                                burn_temp: n[15].parse().unwrap_or(0.0),
                                cook: n[16].parse().unwrap_or(0.0),
                                overheat: n[17].parse().unwrap_or(0.0),
                            };
                            self.furnaces.insert((x, y, z), st);
                        }
                    }
                } else if let Some(rest) = line.strip_prefix("machine=") {
                    let n: Vec<&str> = rest.split(',').collect();
                    if n.len() >= 12 {
                        if let (Ok(x), Ok(y), Ok(z), Ok(block_id)) = (
                            n[0].parse::<i32>(),
                            n[1].parse::<i32>(),
                            n[2].parse::<i32>(),
                            n[3].parse::<u32>(),
                        ) {
                            let pos = crate::automation::mechanical::BlockPos::new(x, y, z);
                            if self.get_block_at(x, y, z) == block_id {
                                if let Some(kind) =
                                    crate::automation::machines::MachineKind::from_block_id(block_id)
                                {
                                    let slot = |id: &str, count: &str, data: &str| {
                                        let id = id.parse::<u32>().unwrap_or(0);
                                        let count = count.parse::<u32>().unwrap_or(0).min(128);
                                        let data = data.parse::<u32>().unwrap_or(0);
                                        (id > 0 && count > 0).then_some(ItemStack {
                                            block_id: id,
                                            count,
                                            data,
                                        })
                                    };
                                    let mut state =
                                        crate::automation::machines::MachineState::new(kind);
                                    state.input = slot(n[4], n[5], n[6]);
                                    state.output = slot(n[7], n[8], n[9]);
                                    state.progress = n[10]
                                        .parse::<f32>()
                                        .ok()
                                        .filter(|progress| progress.is_finite())
                                        .unwrap_or(0.0)
                                        .clamp(0.0, 1.0);
                                    state.active_input_id =
                                        n[11].parse::<u32>().unwrap_or(0);
                                    self.mechanical_machines.insert(pos, state);
                                }
                            }
                        }
                    }
                } else if let Some(rest) = line.strip_prefix("pump=") {
                    let n: Vec<&str> = rest.split(',').collect();
                    if n.len() >= 4 {
                        if let (Ok(x), Ok(y), Ok(z)) = (
                            n[0].parse::<i32>(),
                            n[1].parse::<i32>(),
                            n[2].parse::<i32>(),
                        ) {
                            if self.get_block_at(x, y, z) == crate::blocks::MECHANICAL_PUMP_ID {
                                let pos =
                                    crate::automation::mechanical::BlockPos::new(x, y, z);
                                let mut state =
                                    crate::app::fluid_automation::PumpState::default();
                                state.progress = n[3]
                                    .parse::<f32>()
                                    .ok()
                                    .filter(|progress| progress.is_finite())
                                    .unwrap_or(0.0)
                                    .clamp(0.0, 1.0);
                                self.pump_states.insert(pos, state);
                            }
                        }
                    }
                } else if let Some(rest) = line.strip_prefix("drop=") {
                    let n: Vec<&str> = rest.split(',').collect();
                    if n.len() >= 5 {
                        if let (Ok(x), Ok(y), Ok(z), Ok(id), Ok(c)) =
                            (n[0].parse::<f32>(), n[1].parse::<f32>(), n[2].parse::<f32>(), n[3].parse::<u32>(), n[4].parse::<u32>())
                        {
                            let data = if n.len() >= 6 { n[5].parse::<u32>().unwrap_or(0) } else { 0 };
                            if id > 0 && c > 0 {
                                self.dropped_items.push(DroppedItem { id: 0, x, y, z, vx: 0.0, vy: 0.0, vz: 0.0, block_id: id, count: c, data, age: 0.0 });
                            }
                        }
                    }
                }
            }
        } else {
            // Hiç player verisi yoksa varsayılan envanter (tamamen boş)
            self.is_new_world = true;
        }

        // Kayıtlı bakış yönü hemen uygulansın (ilk fare hareketini beklemesin)
        self.sync_camera_front();

        // Yaratıcılık modunda envanter boşsa başlangıç paleti ver; oyuncunun kendi
        // düzeni korunur (eşyaların tamamı yaratıcı envanterin kataloğunda).
        if self.game_mode == GameMode::Creative
            && self.inventory.slots.iter().chain(self.inventory.main.iter()).all(|s| s.is_none())
        {
            self.fill_creative_inventory();
        }
    }

    pub(crate) fn load_worlds_list(&mut self) {
        self.worlds_list.clear();
        std::fs::create_dir_all("worlds").unwrap_or(());
        if let Ok(entries) = std::fs::read_dir("worlds") {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().unwrap_or_default() == "meta" {
                    if let Ok(content) = std::fs::read_to_string(&path) {
                        let mut name = String::new();
                        let mut mode = GameMode::Survival;
                        let mut created_at = 0;
                        let mut seed = 0;
                        for line in content.lines() {
                            if let Some(rest) = line.strip_prefix("name=") {
                                name = rest.to_string();
                            } else if let Some(rest) = line.strip_prefix("mode=") {
                                if rest == "Creative" {
                                    mode = GameMode::Creative;
                                }
                            } else if let Some(rest) = line.strip_prefix("created_at=") {
                                created_at = rest.parse().unwrap_or(0);
                            } else if let Some(rest) = line.strip_prefix("seed=") {
                                seed = rest.parse().unwrap_or(0);
                            }
                        }
                        if !name.is_empty() {
                            self.worlds_list.push(WorldMetadata { name, mode, created_at, seed });
                        }
                    }
                }
            }
        }
        self.worlds_list.sort_by(|a, b| b.created_at.cmp(&a.created_at));
        self.menu_selection = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::automation::machines::{MachineKind, MachineState};
    use crate::automation::mechanical::BlockPos;
    use crate::blocks::{MECHANICAL_CRUSHER_ID, MECHANICAL_PUMP_ID};

    #[test]
    fn spawn_is_on_dry_land_in_a_starting_biome() {
        use crate::world::worldgen::Biome;
        for seed in [12345u32, 424242, 7, 99, 2024] {
            let mut app = VoxelEngineApp::default();
            app.world_seed = seed;
            let p = app.find_spawn();
            let b = crate::world::terrain::biome_at(seed, p.x.floor() as i32, p.y.floor() as i32);
            assert!(
                matches!(b, Biome::Plains | Biome::Forest | Biome::BirchForest | Biome::Savanna | Biome::Taiga),
                "tohum {seed}: doğma biyomu {}",
                b.name()
            );
            assert!(p.z >= 70.0, "tohum {seed}: doğma noktası kuru karada olmalı (z={})", p.z);
        }
    }

    #[test]
    fn a_player_buried_by_new_terrain_is_lifted_to_the_surface() {
        let mut app = VoxelEngineApp::default();
        let mut chunk = [0u32; 4096];
        for z in 0..10 {
            for i in 0..256 {
                chunk[z * 256 + i] = 2;
            }
        }
        app.chunk_cache.insert((0, 0, 4), chunk);
        // Kamera taşın içinde (ayaklar z=66)
        app.camera_pos = Some(cgmath::Point3::new(5.5, 5.5, 67.6));
        assert!(app.unstick_player());
        let z = app.camera_pos.unwrap().z;
        assert!((z - (74.0 + 1.7)).abs() < 1e-4, "taşın üstüne (z=74) çıkmalı: {z}");
        // Açık havadaki oyuncuya dokunulmaz
        assert!(!app.unstick_player());
    }

    #[test]
    fn automation_progress_survives_player_sidecar_roundtrip() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let world_name = format!("codex_machine_roundtrip_{unique}");
        let path = std::path::PathBuf::from(format!("worlds/{world_name}.player"));
        let pos = BlockPos::new(1, 2, 3);
        let pump_pos = BlockPos::new(4, 2, 3);
        let mut app = VoxelEngineApp::default();
        app.world_name = world_name.clone();
        app.chunk_cache.insert((0, 0, 0), [0; 4096]);
        app.set_block_at(pos.x, pos.y, pos.z, MECHANICAL_CRUSHER_ID);
        let mut state = MachineState::new(MachineKind::Crusher);
        state.input = Some(ItemStack {
            block_id: 56,
            count: 2,
            data: 0,
        });
        state.output = Some(ItemStack {
            block_id: crate::blocks::CRUSHED_COPPER_ORE_ID,
            count: 1,
            data: 0,
        });
        state.progress = 0.42;
        state.active_input_id = 56;
        app.mechanical_machines.insert(pos, state);
        app.set_block_at(pump_pos.x, pump_pos.y, pump_pos.z, MECHANICAL_PUMP_ID);
        app.pump_states.get_mut(&pump_pos).unwrap().progress = 0.37;
        app.save_player_data();

        let mut loaded = VoxelEngineApp::default();
        loaded.world_name = world_name;
        loaded.chunk_cache.insert((0, 0, 0), [0; 4096]);
        loaded.set_block_at(pos.x, pos.y, pos.z, MECHANICAL_CRUSHER_ID);
        loaded.set_block_at(
            pump_pos.x,
            pump_pos.y,
            pump_pos.z,
            MECHANICAL_PUMP_ID,
        );
        loaded.load_player_data();
        let restored = loaded.mechanical_machines.get(&pos).unwrap();
        assert_eq!(restored.input.unwrap().count, 2);
        assert_eq!(
            restored.output.unwrap().block_id,
            crate::blocks::CRUSHED_COPPER_ORE_ID
        );
        assert!((restored.progress - 0.42).abs() < 0.000_1);
        assert_eq!(restored.active_input_id, 56);
        assert!((loaded.pump_states[&pump_pos].progress - 0.37).abs() < 0.000_1);

        app.world_name.clear();
        loaded.world_name.clear();
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn v023_chunk_without_automation_fields_loads_with_safe_defaults() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let world_name = format!("codex_v023_compat_{unique}");
        std::fs::create_dir_all("worlds").unwrap();
        let path = std::path::PathBuf::from(format!("worlds/{world_name}.bin"));
        let mut file = File::create(&path).unwrap();
        file.write_all(&0_i32.to_le_bytes()).unwrap();
        file.write_all(&0_i32.to_le_bytes()).unwrap();
        file.write_all(&0_i32.to_le_bytes()).unwrap();
        let target_index = 3 * 256 + 2 * 16 + 1;
        for index in 0..4096 {
            let word = if index == target_index { 1_u32 } else { 0_u32 };
            file.write_all(&word.to_le_bytes()).unwrap();
        }
        file.flush().unwrap();
        drop(file);

        let mut loaded = VoxelEngineApp::default();
        loaded.world_name = world_name;
        loaded.load_world();

        let word = loaded.chunk_cache[&(0, 0, 0)][target_index];
        assert_eq!(word & 0xFF, 1);
        assert_eq!((word >> 24) & 0xF, 15);
        assert_eq!((word >> 16) & 0xFF, 128);
        assert!(loaded.mechanical_machines.is_empty());
        assert!(loaded.pump_states.is_empty());

        loaded.world_name.clear();
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn malformed_automation_sidecar_uses_defaults_without_panicking() {
        let unique = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let world_name = format!("codex_malformed_automation_{unique}");
        std::fs::create_dir_all("worlds").unwrap();
        let path = std::path::PathBuf::from(format!("worlds/{world_name}.player"));
        std::fs::write(
            &path,
            concat!(
                "machine=1,2,3,155,56,broken,0,0,0,0,NaN,bad\n",
                "machine=truncated\n",
                "pump=4,2,3,inf\n",
                "pump=truncated\n",
            ),
        )
        .unwrap();

        let machine_pos = BlockPos::new(1, 2, 3);
        let pump_pos = BlockPos::new(4, 2, 3);
        let mut loaded = VoxelEngineApp::default();
        loaded.world_name = world_name;
        loaded.chunk_cache.insert((0, 0, 0), [0; 4096]);
        loaded.set_block_at(
            machine_pos.x,
            machine_pos.y,
            machine_pos.z,
            MECHANICAL_CRUSHER_ID,
        );
        loaded.set_block_at(
            pump_pos.x,
            pump_pos.y,
            pump_pos.z,
            MECHANICAL_PUMP_ID,
        );
        loaded.load_player_data();

        let machine = loaded.mechanical_machines[&machine_pos];
        assert!(machine.input.is_none());
        assert!(machine.output.is_none());
        assert_eq!(machine.progress, 0.0);
        assert_eq!(machine.active_input_id, 0);
        assert_eq!(loaded.pump_states[&pump_pos].progress, 0.0);

        loaded.world_name.clear();
        let _ = std::fs::remove_file(path);
    }
}
