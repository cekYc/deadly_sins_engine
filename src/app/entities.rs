// ============================================================================
//  Varlık (Entity) yönetimi + kutu-model render — app/mod.rs'ten ayrıldı.
// ============================================================================
use super::VoxelEngineApp;
use super::notify::NoticeKind;
use crate::entities::{Entity, EntityType, EntityHit};
use crate::game_state::GameMode;
use crate::vulkan::types::Vertex;
use cgmath::Vector3;

impl VoxelEngineApp {
    pub(crate) fn update_entities(&mut self, dt: f32) {
        // Tüm oyuncuların göz konumları (host + uzak). Yaratıklar EN YAKIN oyuncuyu
        // hedefler; doğurma da oyuncular arasında dağıtılır → co-op'ta herkesin
        // çevresinde can olur, sadece host'un değil.
        let mut players: Vec<(u32, [f32; 3])> = Vec::with_capacity(1 + self.remote_players.len());
        if let Some(p) = self.camera_pos {
            players.push((self.my_net_id, [p.x, p.y, p.z]));
        }
        for (id, rp) in &self.remote_players {
            players.push((*id, [rp.x, rp.y, rp.z]));
        }
        if players.is_empty() {
            return;
        }

        // --- Doğurma (spawn): oyuncular arasında sırayla bir anchor seç ---
        self.entity_spawn_timer -= dt;
        if self.entity_spawn_timer <= 0.0 {
            self.entity_spawn_timer = 5.0;
            let idx = (self.next_entity_id as usize) % players.len();
            self.try_spawn_entity(players[idx].1);
        }

        // --- Arındırma: Işık Taşı çevresindeki kirliliği yavaşça geri al ---
        self.cleanse_timer -= dt;
        if self.cleanse_timer <= 0.0 {
            self.cleanse_timer = 1.5;
            self.cleanse_corruption();
        }

        // Her oyuncunun ayakları su içinde mi? (Abyssal Snare çekimi için, hedef bazlı)
        let players_water: Vec<bool> = players
            .iter()
            .map(|(_, pos)| {
                let fx = pos[0].floor() as i32;
                let fy = pos[1].floor() as i32;
                let fz = (pos[2] - 1.6).floor() as i32; // ayak hizası
                let b = self.get_block_global(fx, fy, fz);
                b == 6 || (b >= 100 && b <= 106)
            })
            .collect();

        // entities'i geçici olarak dışarı alıyoruz: is_solid kapanışı self'i ödünç
        // alırken varlıkları aynı anda &mut gezebilmek için (borrow checker).
        let mut ents = std::mem::take(&mut self.entities);
        let mut hits: Vec<(u32, EntityHit)> = Vec::new(); // (hedef oyuncu id, vuruş)
        let mut corrupt_at: Vec<(i32, i32, i32)> = Vec::new();

        for e in ents.iter_mut() {
            // Chunk'ı yüklü değilse varlığı DONDUR (v0.2.3): fizik işlemez,
            // yaşlanmaz — uzaktaki çiftlik hayvanları boşluğa düşüp kaybolmaz.
            let ecx = (e.x / 16.0).floor() as i32;
            let ecy = (e.y / 16.0).floor() as i32;
            let ecz = (e.z / 16.0).floor() as i32;
            if !self.chunk_cache.contains_key(&(ecx, ecy, ecz)) {
                continue;
            }
            e.age += dt; // doğal ömür sayacı (aşağıdaki retain'de kullanılır)
            // EN YAKIN oyuncuyu hedef seç
            let mut best_i = 0usize;
            let mut best_d2 = f32::MAX;
            for (i, (_, pos)) in players.iter().enumerate() {
                let dx = pos[0] - e.x;
                let dy = pos[1] - e.y;
                let dz = pos[2] - e.z;
                let d2 = dx * dx + dy * dy + dz * dz;
                if d2 < best_d2 {
                    best_d2 = d2;
                    best_i = i;
                }
            }
            let target = players[best_i].1;
            let target_id = players[best_i].0;
            let target_in_water = players_water[best_i];

            // Oyuncu çarpışmasıyla aynı geçilebilirlik kuralı: hava/su/bitki/eşya geçilir.
            let is_solid = |bx: i32, by: i32, bz: i32| -> bool {
                let b = self.get_block_global(bx, by, bz);
                let water = b == 6 || (b >= 100 && b <= 106);
                let plant = matches!(crate::blocks::def(b).render, crate::blocks::RenderType::Cross { .. });
                let item = (b >= 42 && b <= 52) || b == 113 || b == 114;
                b != 0 && !water && !plant && !item
            };
            if let Some(hit) = e.update(dt, target, target_in_water, &is_solid) {
                hits.push((target_id, hit));
            }
            if e.wants_corrupt {
                e.wants_corrupt = false;
                corrupt_at.push((e.x.floor() as i32, e.y.floor() as i32, e.z.floor() as i32));
            }
        }

        // Ölen Cursed Taint'ler için ganimet konumlarını topla (retain'den önce)
        let mut loot_at: Vec<(i32, i32, i32)> = Vec::new();
        for e in ents.iter() {
            if e.is_dead() && e.entity_type == EntityType::CursedTaint {
                loot_at.push((e.x.floor() as i32, e.y.floor() as i32, e.z.floor() as i32));
            }
        }

        // Ölen çiftlik hayvanlarının et/materyal dropları (v0.2.3) — yavrular düşürmez
        let mut animal_drops: Vec<(i32, i32, i32, u32, u32)> = Vec::new();
        for e in ents.iter() {
            if !e.is_dead() || !crate::entities::is_passive(e.entity_type) || e.is_baby {
                continue;
            }
            let (x, y, z) = (e.x.floor() as i32, e.y.floor() as i32, e.z.floor() as i32);
            let extra = e.rng % 2; // 0-1 ekstra
            match e.entity_type {
                EntityType::Chicken => {
                    animal_drops.push((x, y, z, 129, 1));
                    animal_drops.push((x, y, z, crate::blocks::BONE_ID, 1));
                }
                EntityType::Pig => {
                    animal_drops.push((x, y, z, 131, 1 + extra));
                    animal_drops.push((x, y, z, crate::blocks::BONE_ID, 1));
                }
                EntityType::Cow => {
                    animal_drops.push((x, y, z, 133, 1 + extra));
                    animal_drops.push((x, y, z, 107, 1)); // deri
                    animal_drops.push((x, y, z, crate::blocks::BONE_ID, 1));
                }
                EntityType::Sheep => {
                    animal_drops.push((x, y, z, 135, 1));
                    animal_drops.push((x, y, z, crate::blocks::BONE_ID, 1));
                    if !e.sheared {
                        animal_drops.push((x, y, z, 94, 1)); // yün
                    }
                }
                _ => {}
            }
        }

        // Ölüleri VE TÜM oyunculardan çok uzaklaşanları çıkar (cap dolup spawn kurumasın;
        // uzakta kaybolan/çukura düşen varlıklar slot işgal etmesin). Co-op: herhangi
        // bir oyuncuya yakınsa kalsın (host'tan uzakta ama bir joiner'ın yanındaki yaratık
        // silinmesin).
        let despawn_r2 = 72.0_f32 * 72.0;
        // Doğal ömür: öldürülmeyen Echo/Taint'ler zamanla birikmesin. Ömrü dolan
        // varlık, bir oyuncunun DİBİNDE değilse (göz önünde buharlaşmasın /
        // çatışma bölünmesin) sessizce doğaya karışır; yerine spawner yenisini getirir.
        let linger_r2 = 20.0_f32 * 20.0;
        ents.retain(|e| {
            if e.is_dead() { return false; }
            // Çiftlik hayvanları KALICIDIR: uzaklık/ömürle silinmez (v0.2.3)
            if crate::entities::is_passive(e.entity_type) { return true; }
            let min_d2 = players.iter().map(|(_, pos)| {
                let dx = e.x - pos[0];
                let dy = e.y - pos[1];
                let dz = e.z - pos[2];
                dx * dx + dy * dy + dz * dz
            }).fold(f32::MAX, f32::min);
            if min_d2 > despawn_r2 { return false; } // tüm oyunculardan çok uzak
            if e.age > crate::entities::lifetime(e.entity_type) && min_d2 > linger_r2 {
                return false; // ömrü doldu ve kimse yakınında değil
            }
            true
        });
        self.entities = ents;

        // --- ÜREME (v0.2.3): aynı türden, aşık iki YETİŞKİN 8 blok içindeyse yavru ---
        let mut babies: Vec<(EntityType, f32, f32, f32)> = Vec::new();
        for i in 0..self.entities.len() {
            if self.entities[i].love_timer <= 0.0 || self.entities[i].is_baby { continue; }
            for j in (i + 1)..self.entities.len() {
                if self.entities[j].entity_type != self.entities[i].entity_type { continue; }
                if self.entities[j].love_timer <= 0.0 || self.entities[j].is_baby { continue; }
                let dx = self.entities[i].x - self.entities[j].x;
                let dy = self.entities[i].y - self.entities[j].y;
                let dz = self.entities[i].z - self.entities[j].z;
                if dx * dx + dy * dy + dz * dz <= 64.0 {
                    let t = self.entities[i].entity_type;
                    babies.push((
                        t,
                        (self.entities[i].x + self.entities[j].x) * 0.5,
                        (self.entities[i].y + self.entities[j].y) * 0.5,
                        self.entities[i].z.max(self.entities[j].z),
                    ));
                    self.entities[i].love_timer = 0.0;
                    self.entities[j].love_timer = 0.0;
                    self.entities[i].breed_cd = 120.0;
                    self.entities[j].breed_cd = 120.0;
                    break;
                }
            }
        }
        for (t, x, y, z) in babies {
            if self.entities.len() >= 64 { break; } // sert güvenlik tavanı
            let id = self.next_entity_id;
            self.next_entity_id += 1;
            let mut baby = Entity::new(id, t, x, y, z);
            baby.is_baby = true;
            baby.baby_timer = crate::entities::BABY_GROW_TIME;
            self.notify(NoticeKind::Success, format!("Yavru {} doğdu!", crate::entities::display_name(t).to_lowercase()));
            self.entities.push(baby);
        }

        // --- Etkileri hedef oyuncuya uygula ---
        // Hedef host'un kendisiyse yerel uygula; uzak bir oyuncuysa ona EntityHitPlayer
        // yolla (yalnızca o client kendi id'sini görünce hasarı+geri itmeyi uygular).
        for (target_id, hit) in hits {
            if target_id == self.my_net_id {
                self.apply_local_entity_hit(hit.damage, hit.knockback);
            } else if let Some(net) = &self.net {
                net.send_all(&crate::net::NetMessage::EntityHitPlayer {
                    target_id,
                    damage: hit.damage,
                    knockback: hit.knockback,
                });
            }
        }

        // --- Cursed Taint: çevreyi kirlet (dünya yazımı + remesh) ---
        for (cx, cy, cz) in corrupt_at {
            self.corrupt_around(cx, cy, cz, 3);
        }

        // --- Cursed Taint ölünce değerli ganimet düşür (v0.1.9 item entity) ---
        // Co-op'ta host-yetkili ağ eşyası (herkes görür/toplayabilir); tek oyuncuda yerel.
        let coop = self.net.is_some();
        for (cx, cy, cz) in loot_at {
            if coop {
                self.spawn_drop_networked(cx, cy, cz, 9, 2); // Işık Taşı ×2
            } else {
                self.spawn_drop(cx, cy, cz, 9, 2);
            }
        }

        // --- Çiftlik hayvanı dropları (v0.2.3): çiğ et + deri/yün ---
        for (dx_, dy_, dz_, item, count) in animal_drops {
            if coop {
                self.spawn_drop_networked(dx_, dy_, dz_, item, count);
            } else {
                self.spawn_drop(dx_, dy_, dz_, item, count);
            }
        }
    }

    /// Sağ tıkta bakılan yakın hayvanla etkileşim (v0.2.3): makasla koyun kırkma
    /// ya da uygun yemle besleme (üreme modu). Etkileşim olduysa true — blok akışı atlanır.
    pub(crate) fn try_interact_entity(&mut self) -> bool {
        let (cam_pos, cam_front) = match (self.camera_pos, self.camera_front) {
            (Some(p), Some(f)) => (p, f),
            _ => return false,
        };
        let sel = self.inventory.get_selected_block_id();
        // Hızlı eleme: yalnızca makas ya da yem tutarken hayvana bakılır
        if sel != 65 && !matches!(sel, 95 | 96 | 97) {
            return false;
        }
        let fl = (cam_front.x * cam_front.x + cam_front.y * cam_front.y + cam_front.z * cam_front.z)
            .sqrt()
            .max(1e-6);
        let reach = 4.0;
        let mut best: Option<(usize, f32)> = None;
        for (i, e) in self.entities.iter().enumerate() {
            if !crate::entities::is_passive(e.entity_type) { continue; }
            let dx = e.x - cam_pos.x;
            let dy = e.y - cam_pos.y;
            let dz = (e.z + 0.5) - cam_pos.z;
            let dist = (dx * dx + dy * dy + dz * dz).sqrt();
            if dist > reach || dist < 1e-4 { continue; }
            let dot = (dx * cam_front.x + dy * cam_front.y + dz * cam_front.z) / (dist * fl);
            if dot < 0.85 { continue; }
            if best.map_or(true, |(_, bd)| dist < bd) {
                best = Some((i, dist));
            }
        }
        let Some((i, _)) = best else { return false };
        let t = self.entities[i].entity_type;

        // Makasla koyun kırkma: yün düşer, bir süre sonra geri uzar
        if sel == 65 {
            if t == EntityType::Sheep && !self.entities[i].sheared && !self.entities[i].is_baby {
                let (x, y, z) = (
                    self.entities[i].x.floor() as i32,
                    self.entities[i].y.floor() as i32,
                    self.entities[i].z.floor() as i32,
                );
                let n = 1 + (self.entities[i].rng % 2);
                self.entities[i].sheared = true;
                self.entities[i].wool_timer = crate::entities::WOOL_REGROW_TIME;
                if self.net.is_some() {
                    self.spawn_drop_networked(x, y, z, 94, n);
                } else {
                    self.spawn_drop(x, y, z, 94, n);
                }
                if self.game_mode != GameMode::Creative {
                    self.inventory.wear_selected();
                }
                if let Some(audio) = &self.audio_engine {
                    audio.play_sound("sounds/break.ogg");
                }
                self.notify(NoticeKind::Success, format!("Koyun kırkıldı (+{n} yün)"));
                return true;
            }
            return false; // makasla başka hayvana bakılıyorsa blok akışına düşsün
        }

        // Besleme: türün istediği yem — üreme moduna sokar, yavruyu hızlı büyütür
        if crate::entities::breed_food(t) == Some(sel) {
            let e = &mut self.entities[i];
            if e.is_baby {
                e.baby_timer = (e.baby_timer - 20.0).max(0.0);
                if self.game_mode != GameMode::Creative {
                    self.inventory.consume_selected();
                }
                self.notify(NoticeKind::Info, "Yavru beslendi, daha hızlı büyüyecek");
                return true;
            }
            if e.love_timer <= 0.0 && e.breed_cd <= 0.0 {
                e.love_timer = 30.0;
                if self.game_mode != GameMode::Creative {
                    self.inventory.consume_selected();
                }
                if let Some(audio) = &self.audio_engine {
                    audio.play_sound("sounds/eat.ogg");
                }
                self.notify(NoticeKind::Success, format!("{} üreme modunda: yakında aynı türden bir eş arıyor", crate::entities::display_name(t)));
            } else {
                self.notify(NoticeKind::Warning, format!("{} şu an yem istemiyor", crate::entities::display_name(t)));
            }
            return true;
        }
        false
    }

    /// Fiziksel hasarı giyili zırha göre azaltır ve zırhı aşındırır (v0.2.2).
    /// Kırılan zırh parçası yok olur. Azaltılmış hasarı döndürür.
    pub(crate) fn absorb_damage_with_armor(&mut self, damage: f32) -> f32 {
        if damage <= 0.0 { return damage; }
        let creative = self.game_mode == GameMode::Creative;
        let mut reduction = 0.0f32;
        for slot in self.inventory.armor.iter_mut() {
            if let Some(item) = slot.as_mut() {
                reduction += crate::blocks::armor_reduction(item.block_id);
                if !creative {
                    // her darbe zırhı 1 puan aşındırır
                    let max = crate::blocks::max_durability(item.block_id);
                    if max > 0 {
                        let left = if item.data == 0 { max } else { item.data };
                        if left <= 1 {
                            *slot = None; // parça paramparça oldu
                        } else {
                            item.data = left - 1;
                        }
                    }
                }
            }
        }
        damage * (1.0 - reduction.min(0.8)) // en fazla %80 azaltma
    }

    /// Bir yaratığın bu tick'teki vuruşunu YEREL oyuncuya uygular (host kendi vuruşu için,
    /// client de host'tan gelen EntityHitPlayer için aynı yolu kullanır).
    pub(crate) fn apply_local_entity_hit(&mut self, damage: f32, knockback: [f32; 3]) {
        if damage > 0.0 && self.game_mode != GameMode::Creative {
            let reduced = self.absorb_damage_with_armor(damage);
            if self.player_state.take_damage(reduced) {
                self.last_damage = super::death::DamageCause::Attack;
            }
        }
        // Yatay itme input tarafından ezilmesin diye knockback_velocity'ye gider.
        self.knockback_velocity.x += knockback[0];
        self.knockback_velocity.y += knockback[1];
        let kz = knockback[2];
        if kz < 0.0 {
            // Aşağı çekim (Snare): nazik sabit batış hızı; asla slam yok → ölümcül değil.
            // Sadece oyuncunun yukarı çıkışını keser, kalanı oksijen mekaniğine bırakır.
            if self.player_velocity.z > kz {
                self.player_velocity.z = kz;
            }
        } else {
            self.player_velocity.z += kz; // yukarı pop (Echo)
        }
    }

    /// `anchor` (bir oyuncunun göz konumu) çevresinde belirli uzaklıkta rastgele bir
    /// noktada uygun bir varlık doğurur: derin suda Abyssal Snare, karada çoğunlukla
    /// Echo (ara sıra Cursed Taint). Yüklü olmayan chunk'larda tüm bloklar 0 döndüğü
    /// için zemin bulunamaz → doğmaz.
    fn try_spawn_entity(&mut self, anchor: [f32; 3]) {
        // Ayrı tavanlar (v0.2.3): düşmanlar 12, yabani çiftlik hayvanları 10
        let hostile_count = self.entities.iter()
            .filter(|e| !crate::entities::is_passive(e.entity_type))
            .count();
        let passive_count = self.entities.iter()
            .filter(|e| crate::entities::is_passive(e.entity_type))
            .count();
        if hostile_count >= 12 && passive_count >= 10 { return; }

        // Taint sayısını sınırla: gezindikleri için fazlası tüm dünyayı kirletir
        let taint_count = self.entities.iter()
            .filter(|e| e.entity_type == EntityType::CursedTaint)
            .count();

        let p = cgmath::Point3::new(anchor[0], anchor[1], anchor[2]);

        // Zaman tabanlı basit xorshift tohumu (rand bağımlılığı yok)
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos())
            .unwrap_or(0);
        let mut seed = (nanos ^ self.next_entity_id.wrapping_mul(2654435761)) | 1;
        let mut rnd = || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            (seed >> 8) as f32 / 16_777_216.0
        };

        // 4 deneme: oyuncudan 14..30 birim uzakta uygun bir nokta ara
        for _ in 0..4 {
            let ang = rnd() * std::f32::consts::TAU;
            let dist = 14.0 + rnd() * 16.0;
            let wx = (p.x + ang.cos() * dist).floor() as i32;
            let wy = (p.y + ang.sin() * dist).floor() as i32;

            let top = (p.z + 8.0) as i32;
            let bottom = (p.z - 28.0) as i32;

            // Tepeden ilk "yüzey" bloğunu bul (bitki/eşya atlanır)
            let mut surf_z = None;
            for z in (bottom..=top).rev() {
                let b = self.get_block_global(wx, wy, z);
                if b == 0 { continue; }
                let plant = b >= 26 && b <= 32;
                let item = (b >= 42 && b <= 52) || b == 113 || b == 114;
                if plant || item { continue; }
                surf_z = Some(z);
                break;
            }
            let sz = match surf_z { Some(z) => z, None => continue };
            let sb = self.get_block_global(wx, wy, sz);
            let surf_water = sb == 6 || (sb >= 100 && sb <= 106);

            if surf_water {
                if hostile_count >= 12 { continue; }
                // Derin su mu? Yüzeyden aşağı inip su tabanını ve derinliği bul.
                let mut depth = 0;
                let mut floor_z = None;
                let mut z = sz;
                while z > bottom {
                    let bb = self.get_block_global(wx, wy, z);
                    let w = bb == 6 || (bb >= 100 && bb <= 106);
                    if w {
                        depth += 1;
                        z -= 1;
                    } else if bb != 0 {
                        floor_z = Some(z);
                        break;
                    } else {
                        break; // su altında hava cebi → geçersiz
                    }
                }
                if let (Some(fz), true) = (floor_z, depth >= 3) {
                    let id = self.next_entity_id;
                    self.next_entity_id += 1;
                    self.entities.push(Entity::new(
                        id, EntityType::AbyssalSnare,
                        wx as f32 + 0.5, wy as f32 + 0.5, (fz + 1) as f32,
                    ));
                    return;
                }
            } else {
                // Kara: yüzeyin üstünde 2 blok hava olmalı
                let above1 = self.get_block_global(wx, wy, sz + 1);
                let above2 = self.get_block_global(wx, wy, sz + 2);
                if above1 == 0 && above2 == 0 {
                    let ground = self.get_block_global(wx, wy, sz);
                    // ÇİMENLİ açık alan: yabani çiftlik hayvanı (v0.2.3)
                    if ground == 1 && passive_count < 10 && rnd() < 0.5 {
                        let r = rnd();
                        let t = if r < 0.3 {
                            EntityType::Chicken
                        } else if r < 0.55 {
                            EntityType::Sheep
                        } else if r < 0.8 {
                            EntityType::Cow
                        } else {
                            EntityType::Pig
                        };
                        let id = self.next_entity_id;
                        self.next_entity_id += 1;
                        self.entities.push(Entity::new(
                            id, t,
                            wx as f32 + 0.5, wy as f32 + 0.5, (sz + 1) as f32,
                        ));
                        return;
                    }
                    if hostile_count >= 12 { continue; }
                    let id = self.next_entity_id;
                    self.next_entity_id += 1;
                    if rnd() < 0.18 && taint_count < 2 {
                        // Cursed Taint: zeminin ~3 blok üstünde havada süzülür
                        self.entities.push(Entity::new(
                            id, EntityType::CursedTaint,
                            wx as f32 + 0.5, wy as f32 + 0.5, (sz + 3) as f32,
                        ));
                    } else {
                        self.entities.push(Entity::new(
                            id, EntityType::Echo,
                            wx as f32 + 0.5, wy as f32 + 0.5, (sz + 1) as f32,
                        ));
                    }
                    return;
                }
            }
        }
    }

    /// Cursed Taint çevresindeki çim/toprak bloklarını kirletir (id 54). Taint havada
    /// süzüldüğü için önce altındaki zemini bulur, küreyi orada merkezler.
    fn corrupt_around(&mut self, cx: i32, cy: i32, cz_top: i32, r: i32) {
        const CORRUPT_ID: u32 = 54;

        // Altındaki ilk katı bloğu (zemin yüzeyi) bul
        let mut gz = cz_top;
        let mut found = false;
        for _ in 0..10 {
            let b = self.get_block_global(cx, cy, gz);
            let water = b == 6 || (b >= 100 && b <= 106);
            if b != 0 && !water { found = true; break; }
            gz -= 1;
        }
        if !found { return; }

        let r2 = r * r;
        for dz in -r..=r {
            for dy in -r..=r {
                for dx in -r..=r {
                    if dx * dx + dy * dy + dz * dz > r2 { continue; }
                    let (x, y, z) = (cx + dx, cy + dy, gz + dz);
                    let b = self.get_block_global(x, y, z);
                    // Doğal yüzey/zemin blokları: çim, taş, toprak, kum, çakıl, kil,
                    // çamur, kireçtaşı, kar (cevher/su/buz/yapı/bitki dönüşmez)
                    if matches!(b, 1 | 2 | 3 | 5 | 10 | 11 | 12 | 13 | 14) {
                        self.set_block(x, y, z, CORRUPT_ID);
                        self.player_block_edit(x, y, z, CORRUPT_ID); // co-op: client'lar da görsün
                    }
                }
            }
        }
    }

    /// Işık Taşı (id 9) çevresindeki Lanetli Toprak'ı (54) yavaşça geri alır:
    /// üstü açıksa çime, değilse toprağa döner. Lanete karşı "ışıkla arındırma".
    /// Sadece oyuncuya yakın ışık kaynakları işlenir (performans).
    fn cleanse_corruption(&mut self) {
        if self.light_sources.is_empty() { return; }
        let cam = self.camera_pos;
        let sources: Vec<(i32, i32, i32)> = self.light_sources.iter().copied().collect();

        let r: i32 = 4;
        let r2 = r * r;
        let mut budget = 48; // pass başına en fazla blok (performans kıskacı)

        for (sx, sy, sz) in sources {
            if budget == 0 { break; }
            // Uzak ışık kaynaklarını atla
            if let Some(cp) = cam {
                let dx = sx as f32 - cp.x;
                let dy = sy as f32 - cp.y;
                let dz = sz as f32 - cp.z;
                if dx * dx + dy * dy + dz * dz > 64.0 * 64.0 { continue; }
            }
            for dz in -r..=r {
                for dy in -r..=r {
                    for dx in -r..=r {
                        if budget == 0 { break; }
                        if dx * dx + dy * dy + dz * dz > r2 { continue; }
                        let (x, y, z) = (sx + dx, sy + dy, sz + dz);
                        if self.get_block_global(x, y, z) == 54 {
                            let above = self.get_block_global(x, y, z + 1);
                            let new_id = if above == 0 { 1 } else { 3 }; // açıksa çim, değilse toprak
                            self.set_block(x, y, z, new_id);
                            self.player_block_edit(x, y, z, new_id); // co-op: client'lar da görsün
                            budget -= 1;
                        }
                    }
                }
            }
        }
    }

    /// Oyuncu sol tıkladığında bakış konisindeki yakın bir varlığa vurur.
    pub(crate) fn try_attack_entity(&mut self) {
        let (cam_pos, cam_front) = match (self.camera_pos, self.camera_front) {
            (Some(p), Some(f)) => (p, f),
            _ => return,
        };
        let fl = (cam_front.x * cam_front.x + cam_front.y * cam_front.y + cam_front.z * cam_front.z)
            .sqrt()
            .max(1e-6);

        // Hiyerarşik hasar: çakmak taşı → bakır → demir → obsidyen (blocks.rs tablosu).
        // Çıplak el zayıftır — yaratık öldürmek için silah gerekir.
        let dmg = crate::blocks::attack_damage(self.inventory.get_selected_block_id());

        let reach = 4.5;
        let mut best: Option<(usize, f32)> = None;
        for (i, e) in self.entities.iter().enumerate() {
            let dx = e.x - cam_pos.x;
            let dy = e.y - cam_pos.y;
            let dz = (e.z + 0.5) - cam_pos.z;
            let dist = (dx * dx + dy * dy + dz * dz).sqrt();
            if dist > reach || dist < 1e-4 { continue; }
            let dot = (dx * cam_front.x + dy * cam_front.y + dz * cam_front.z) / (dist * fl);
            if dot < 0.9 { continue; } // ~25° bakış konisi
            if best.map_or(true, |(_, bd)| dist < bd) {
                best = Some((i, dist));
            }
        }

        // PvP: en yakın uzak oyuncuyu da koni içinde ara
        let mut best_player: Option<(u32, f32, f32, f32)> = None; // (id, dist, dirx, diry)
        for (id, rp) in &self.remote_players {
            let dx = rp.x - cam_pos.x;
            let dy = rp.y - cam_pos.y;
            let dz = (rp.z - 0.9) - cam_pos.z; // gövde ortası
            let dist = (dx * dx + dy * dy + dz * dz).sqrt();
            if dist > reach || dist < 1e-4 { continue; }
            let dot = (dx * cam_front.x + dy * cam_front.y + dz * cam_front.z) / (dist * fl);
            if dot < 0.9 { continue; } // ~25° bakış konisi
            if best_player.map_or(true, |(_, bd, _, _)| dist < bd) {
                let hl = (dx * dx + dy * dy).sqrt().max(1e-4);
                best_player = Some((*id, dist, dx / hl, dy / hl));
            }
        }

        // İki hedef de koni içindeyse yakını seç. Oyuncu kazanırsa PvP vuruşu yolla.
        let entity_dist = best.map(|(_, d)| d).unwrap_or(f32::MAX);
        if let Some((id, pdist, dirx, diry)) = best_player {
            if pdist <= entity_dist {
                let knockback = [dirx * 7.0, diry * 7.0, 4.0];
                if let Some(net) = &self.net {
                    net.send_all(&crate::net::NetMessage::PlayerHit { target_id: id, damage: dmg, knockback });
                }
                if let Some(audio) = &self.audio_engine {
                    audio.play_sound("sounds/break.ogg");
                }
                // Silah vuruşta aşınır (creative hariç)
                if self.game_mode != GameMode::Creative {
                    self.inventory.wear_selected();
                }
                return;
            }
        }

        if let Some((i, _)) = best {
            // Co-op client: hasarı doğrudan uygulama — host-yetkili, host'a istek yolla
            let is_client = self.net.as_ref().map_or(false, |n| !n.is_host);
            if is_client {
                let id = self.entities[i].id;
                if let Some(net) = &self.net {
                    net.send_all(&crate::net::NetMessage::AttackEntity { id, dmg });
                }
            } else {
                let e = &mut self.entities[i];
                e.health -= dmg;
                e.on_damage();
            }
            if let Some(audio) = &self.audio_engine {
                audio.play_sound("sounds/break.ogg");
            }
            // Silah vuruşta aşınır (creative hariç)
            if self.game_mode != GameMode::Creative {
                self.inventory.wear_selected();
            }
        }
    }

    /// Model-pipeline varlıklarının (Echo/Snare/Taint) mesh'ini üretir. Skin'li kutu
    /// modeller; model dinamik buffer'ına yüklenir.
    pub(crate) fn build_entity_models_mesh(&self) -> (Vec<Vertex>, Vec<u32>) {
        let mut verts: Vec<Vertex> = Vec::new();
        let mut indices: Vec<u32> = Vec::new();
        for e in &self.entities {
            match e.entity_type {
                EntityType::Echo => {
                    let speed = (e.vx * e.vx + e.vy * e.vy).sqrt();
                    // Bakış yönü: hareket yönü (durunca 0)
                    let yaw = if speed > 0.1 { e.vy.atan2(e.vx) } else { 0.0 };
                    // Salınım genliği hıza göre (dash → daha geniş bacak salınımı)
                    let amp = (speed * 0.09).clamp(0.0, 0.6);
                    // Adım sektirme (hafif yukarı-aşağı)
                    let bob = (e.move_phase * 2.0).sin().abs() * 0.035 * (amp / 0.6);
                    let pos = [e.x, e.y, e.z + bob];

                    let fx = e.x.floor() as i32;
                    let fy = e.y.floor() as i32;
                    let fz = (e.z + 0.6).floor() as i32;
                    let sun = (self.get_sunlight(fx, fy, fz) as f32).max(5.0);
                    let torch = self.get_torchlight(fx, fy, fz) as f32;
                    let light = sun + torch * 16.0;
                    Self::push_model(
                        &crate::models::ECHO_MODEL,
                        pos,
                        yaw,
                        e.move_phase,
                        amp,
                        0.0,
                        0.0,
                        light,
                        false,
                        1.0,
                        &mut verts,
                        &mut indices,
                    );
                }
                // Çiftlik hayvanları (v0.2.3): gezinme yönüne döner, bacaklar
                // hıza göre salınır; yavrular yarı boy çizilir.
                EntityType::Chicken | EntityType::Pig | EntityType::Cow | EntityType::Sheep => {
                    let speed = (e.vx * e.vx + e.vy * e.vy).sqrt();
                    let yaw = if speed > 0.1 { e.vy.atan2(e.vx) } else { e.anim.sin() * 0.15 };
                    let amp = (speed * 0.16).clamp(0.0, 0.55);
                    let scale = if e.is_baby { 0.55 } else { 1.0 };
                    let model = match e.entity_type {
                        EntityType::Chicken => &crate::models::CHICKEN_MODEL,
                        EntityType::Pig => &crate::models::PIG_MODEL,
                        EntityType::Cow => &crate::models::COW_MODEL,
                        _ => &crate::models::SHEEP_MODEL,
                    };
                    // Üreme modunda kafa hafif yukarı (kalp yerine sevimli işaret)
                    let head_pitch = if e.love_timer > 0.0 { -0.35 } else { 0.0 };
                    let fx = e.x.floor() as i32;
                    let fy = e.y.floor() as i32;
                    let fz = (e.z + 0.5).floor() as i32;
                    let sun = (self.get_sunlight(fx, fy, fz) as f32).max(5.0);
                    let torch = self.get_torchlight(fx, fy, fz) as f32;
                    let light = sun + torch * 16.0;
                    Self::push_model(
                        model,
                        [e.x, e.y, e.z],
                        yaw,
                        e.move_phase,
                        amp,
                        0.0,
                        head_pitch,
                        light,
                        false,
                        scale,
                        &mut verts,
                        &mut indices,
                    );
                }
                EntityType::AbyssalSnare => {
                    // Statik ama çenesini oyuncuya çevirir (tehditkâr)
                    let yaw = if let Some(p) = self.camera_pos {
                        (p.y - e.y).atan2(p.x - e.x)
                    } else {
                        0.0
                    };
                    let fx = e.x.floor() as i32;
                    let fy = e.y.floor() as i32;
                    let fz = (e.z + 0.2).floor() as i32;
                    let sun = (self.get_sunlight(fx, fy, fz) as f32).max(4.0);
                    let torch = self.get_torchlight(fx, fy, fz) as f32;
                    let light = sun + torch * 16.0;
                    Self::push_model(
                        &crate::models::SNARE_MODEL,
                        [e.x, e.y, e.z],
                        yaw, 0.0, 0.0, 0.0, 0.0, light, false, 1.0,
                        &mut verts, &mut indices,
                    );
                }
                EntityType::CursedTaint => {
                    let yaw = e.anim * 0.6; // yavaş dönüş
                    let bob = (e.anim * 2.0).sin() * 0.12;
                    let fx = e.x.floor() as i32;
                    let fy = e.y.floor() as i32;
                    let fz = (e.z + 0.6).floor() as i32;
                    let sun = (self.get_sunlight(fx, fy, fz) as f32).max(8.0);
                    let torch = self.get_torchlight(fx, fy, fz) as f32;
                    let light = sun + torch * 16.0;
                    Self::push_model(
                        &crate::models::TAINT_MODEL,
                        [e.x, e.y, e.z + bob],
                        yaw, 0.0, 0.0, 0.0, 0.0, light, false, 1.0,
                        &mut verts, &mut indices,
                    );
                }
            }
        }

        // --- Uzak oyuncular (co-op): PLAYER_MODEL ile avatar çiz ---
        for rp in self.remote_players.values() {
            let crouch = if rp.sneak { 0.25 } else { 0.0 }; // çömelme: avatar alçalır
            let foot = [rp.x, rp.y, rp.z - crate::models::PLAYER_EYE_HEIGHT - crouch];
            let fx = foot[0].floor() as i32;
            let fy = foot[1].floor() as i32;
            let fz = (foot[2] + 1.0) as i32;
            let sun = (self.get_sunlight(fx, fy, fz) as f32).max(5.0);
            let torch = self.get_torchlight(fx, fy, fz) as f32;
            let light = sun + torch * 16.0;
            Self::push_model(
                &crate::models::PLAYER_MODEL,
                foot,
                rp.yaw,
                rp.move_phase, rp.amp, rp.arm_swing, -rp.pitch.to_radians(), light, false, 1.0,
                &mut verts, &mut indices,
            );
        }

        (verts, indices)
    }

    /// Gövde yaw'ını her karede günceller: hareket/aksiyonda bakışa/harekete döner,
    /// boşta sabit kalır (dönünce omuz görünür); ama her zaman canlı bakıştan en fazla
    /// `max` sapacak şekilde SERT kelepçelenir → 180° sarması (flick) ve tick titremesi olmaz.
    pub(crate) fn update_body_yaw(&mut self, dt: f32) {
        use std::f32::consts::{PI, TAU};
        let look = self.yaw.to_radians();
        let acting = self.is_left_clicking || self.arm_swing > 0.0;
        let speed = (self.player_velocity.x * self.player_velocity.x
            + self.player_velocity.y * self.player_velocity.y)
            .sqrt();
        if acting {
            let mut a = look - self.body_yaw;
            while a > PI { a -= TAU; }
            while a < -PI { a += TAU; }
            self.body_yaw += a * (dt * 14.0).min(1.0);
        } else if speed > 1.0 {
            let mv = self.player_velocity.y.atan2(self.player_velocity.x);
            let mut a = mv - self.body_yaw;
            while a > PI { a -= TAU; }
            while a < -PI { a += TAU; }
            self.body_yaw += a * (dt * 10.0).min(1.0);
        }
        // Boşta aktif çekim yok (gövde sabit → dönünce omuz görünür).
        // SERT kelepçe: gövde canlı bakıştan en fazla `max` sapabilir.
        let mut d = look - self.body_yaw;
        while d > PI { d -= TAU; }
        while d < -PI { d += TAU; }
        let max = 1.0_f32; // ~57° — omuzları görmeye yeter, ama asla 180°'ye varmaz
        if d > max { self.body_yaw = look - max; }
        else if d < -max { self.body_yaw = look + max; }
    }

    /// Oyuncu kutu-modelini (kamera moduna göre) model mesh'ine ekler.
    pub(crate) fn append_player_model(
        &self,
        eye: cgmath::Point3<f32>,
        hide_head: bool,
        verts: &mut Vec<Vertex>,
        indices: &mut Vec<u32>,
    ) {
        // body_yaw zaten update_body_yaw'da her kare güncellenip kelepçeleniyor.
        let yaw = self.body_yaw;
        // 1. şahıs gövde: kamerayı gövdenin önüne al ki aşağı bakınca üst gövde
        // suratı kaplamasın, ön gövde → bacak → ayak görünsün. (tunable: 0.3)
        let back = if hide_head { 0.3 } else { 0.0 };
        let (s, c) = yaw.sin_cos();
        let crouch = if self.is_sneaking { 0.25 } else { 0.0 }; // çömelme: model alçalır
        let foot = [
            eye.x - c * back,
            eye.y - s * back,
            eye.z - crate::models::PLAYER_EYE_HEIGHT - crouch,
        ];
        let speed = (self.player_velocity.x * self.player_velocity.x
            + self.player_velocity.y * self.player_velocity.y)
            .sqrt();
        let amp = (speed * 0.13).clamp(0.0, 0.7);
        let fx = foot[0].floor() as i32;
        let fy = foot[1].floor() as i32;
        let fz = (foot[2] + 1.0) as i32;
        let sun = (self.get_sunlight(fx, fy, fz) as f32).max(5.0);
        let torch = self.get_torchlight(fx, fy, fz) as f32;
        let light = sun + torch * 16.0;
        Self::push_model(
            &crate::models::PLAYER_MODEL,
            foot,
            yaw,
            self.player_move_phase,
            amp,
            self.arm_swing,
            -self.pitch.to_radians(), // 3. şahışta kafa bakış yönüne eğilsin
            light,
            hide_head,
            1.0,
            verts,
            indices,
        );
    }

    /// 3. şahıs kamerası için göz noktasından geriye güvenli mesafe (duvara girmesin).
    pub(crate) fn third_person_dist(&self, eye: cgmath::Point3<f32>, front: Vector3<f32>) -> f32 {
        let max_d = 3.5_f32;
        let steps = 28;
        for i in 1..=steps {
            let d = max_d * i as f32 / steps as f32;
            let x = (eye.x - front.x * d).floor() as i32;
            let y = (eye.y - front.y * d).floor() as i32;
            let z = (eye.z - front.z * d).floor() as i32;
            let b = self.get_block_global(x, y, z);
            let solid = b != 0 && b != 6 && !(b >= 100 && b <= 106) && !(b >= 26 && b <= 32);
            if solid {
                return (d - 0.25).max(0.0);
            }
        }
        max_d
    }

    /// Bir ModelDef'i verilen dünya konumunda, yaw açısıyla (Z ekseni) döndürüp
    /// yüz-başı UV ile verts/indices'e yazar. Çift taraflı (sarma yönü serbest).
    fn push_model(
        model: &crate::models::ModelDef,
        pos: [f32; 3],
        yaw: f32,
        phase: f32,
        amp: f32,
        arm_swing: f32,
        head_pitch: f32, // kafa yukarı/aşağı eğimi (radyan; yalnızca Head parçası)
        light: f32,
        skip_head: bool,
        scale: f32, // model ölçeği (yavru hayvanlar 0.55; ayak hizası sabit kalır)
        verts: &mut Vec<Vertex>,
        indices: &mut Vec<u32>,
    ) {
        use crate::models::BodyPart;
        // Yüz başına 4 köşe (kutunun köşe bit indeksleri: bit0=x, bit1=y, bit2=z)
        const FACE_CORNERS: [[usize; 4]; 6] = [
            [1, 5, 7, 3], // +X
            [0, 2, 6, 4], // -X
            [2, 3, 7, 6], // +Y
            [0, 4, 5, 1], // -Y
            [4, 6, 7, 5], // +Z (üst)
            [0, 1, 3, 2], // -Z (alt)
        ];
        let (s_yaw, c_yaw) = yaw.sin_cos();
        let swing = phase.sin() * amp;
        for part in &model.parts {
            if skip_head && part.part == BodyPart::Head {
                continue; // 1. şahıs gövde: kafa kamerayı kapatmasın
            }
            let o = part.offset;
            let sz = part.size;
            // Parça salınım açısı (bacak/kol zıt fazda)
            let mut angle = match part.part {
                BodyPart::LegL | BodyPart::ArmR => swing,
                BodyPart::LegR | BodyPart::ArmL => -swing,
                _ => 0.0,
            };
            // Sağ kol (ana el): kır/atak/koy vuruş chop'u (öne savrulur, geri döner)
            if part.part == BodyPart::ArmR && arm_swing > 0.0 {
                angle -= (arm_swing * std::f32::consts::PI).sin() * 1.5;
            }
            // Kafa: yukarı/aşağı bakış eğimi (pitch) — pivot boyundan döner
            if part.part == BodyPart::Head {
                angle += head_pitch;
            }
            let (s_sw, c_sw) = angle.sin_cos();
            let pv = part.pivot;
            // 8 köşeyi dünya-uzayına dönüştür: önce parça salınımı (pivot etrafında Y ekseni,
            // X-Z düzlemi), sonra yaw (Z ekseni), sonra konum.
            let mut corners = [[0.0f32; 3]; 8];
            for i in 0..8 {
                let lx0 = o[0] + if i & 1 != 0 { sz[0] } else { 0.0 };
                let ly = o[1] + if i & 2 != 0 { sz[1] } else { 0.0 };
                let lz0 = o[2] + if i & 4 != 0 { sz[2] } else { 0.0 };
                // Salınım: pivot etrafında X-Z düzleminde döndür
                let dx = lx0 - pv[0];
                let dz = lz0 - pv[2];
                let lx = pv[0] + dx * c_sw + dz * s_sw;
                let lz = pv[2] - dx * s_sw + dz * c_sw;
                // Yaw: Z ekseni
                let rx = lx * c_yaw - ly * s_yaw;
                let ry = lx * s_yaw + ly * c_yaw;
                corners[i] = [pos[0] + rx * scale, pos[1] + ry * scale, pos[2] + lz * scale];
            }
            for f in 0..6 {
                let uv = part.faces[f]; // [u0,v0,u1,v1]
                let c = FACE_CORNERS[f];
                let s = verts.len() as u32;
                verts.push(Vertex { pos: corners[c[0]], tex_coord: [uv[0], uv[3]], light });
                verts.push(Vertex { pos: corners[c[1]], tex_coord: [uv[2], uv[3]], light });
                verts.push(Vertex { pos: corners[c[2]], tex_coord: [uv[2], uv[1]], light });
                verts.push(Vertex { pos: corners[c[3]], tex_coord: [uv[0], uv[1]], light });
                indices.extend_from_slice(&[s, s + 1, s + 2, s + 2, s + 3, s]);
                indices.extend_from_slice(&[s, s + 3, s + 2, s + 2, s + 1, s]); // çift taraflı
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entities::{Entity, EntityType};

    /// Ömrü dolan varlık, oyuncu uzaktaysa doğaya karışmalı; oyuncunun
    /// dibindeyse (göz önünde) kalmalı — birikme yerine döngü.
    #[test]
    fn aged_entities_despawn_when_player_away() {
        let mut app = VoxelEngineApp::default();
        app.camera_pos = Some(cgmath::Point3::new(0.0, 0.0, 80.0));
        // Zemin olmadan update çalışsın diye boş chunk yeterli (varlıklar düşer ama silinmez)
        app.chunk_cache.insert((0, 0, 5), [0u32; 4096]);

        // Ömrü dolmuş, oyuncudan 40 blok uzakta bir Echo → silinmeli
        let mut old_far = Entity::new(1, EntityType::Echo, 40.0, 0.0, 80.0);
        old_far.age = crate::entities::lifetime(EntityType::Echo) + 1.0;
        // Ömrü dolmuş ama oyuncunun dibinde (5 blok) → kalmalı
        let mut old_near = Entity::new(2, EntityType::Echo, 5.0, 0.0, 80.0);
        old_near.age = crate::entities::lifetime(EntityType::Echo) + 1.0;
        // Genç ve 40 blok uzakta → kalmalı
        let young = Entity::new(3, EntityType::CursedTaint, 0.0, 40.0, 80.0);

        app.entities = vec![old_far, old_near, young];
        app.update_entities(0.016);

        let ids: Vec<u32> = app.entities.iter().map(|e| e.id).collect();
        assert!(!ids.contains(&1), "ömrü dolan uzak Echo silinmeliydi");
        assert!(ids.contains(&2), "oyuncunun dibindeki varlık göz önünde buharlaşmamalı");
        assert!(ids.contains(&3), "genç varlık yaşamalı");
    }
}

#[cfg(test)]
mod farm_tests {
    use super::*;
    use crate::entities::{Entity, EntityType};

    /// Aşık iki yetişkin inek yakınsa yavru doğar; yavru zamanla büyür.
    #[test]
    fn breeding_spawns_growing_baby() {
        let mut app = VoxelEngineApp::default();
        app.camera_pos = Some(cgmath::Point3::new(0.0, 0.0, 3.0));
        // Zemin: 3×3 chunk taş platform (gezinen hayvanlar sınırdan düşmesin)
        let mut data = [0u32; 4096];
        for i in 0..256 { data[i] = 2; }
        for cy in -1..=1 {
            for cx in -1..=1 {
                app.chunk_cache.insert((cx, cy, 0), data);
            }
        }

        let mut a = Entity::new(1, EntityType::Cow, 2.0, 2.0, 1.0);
        let mut b = Entity::new(2, EntityType::Cow, 4.0, 2.0, 1.0);
        a.love_timer = 30.0;
        b.love_timer = 30.0;
        app.entities = vec![a, b];
        app.update_entities(0.016);

        assert_eq!(app.entities.len(), 3, "yavru doğmalıydı");
        let baby = app.entities.iter().find(|e| e.is_baby).expect("yavru bulunmalı");
        assert_eq!(baby.entity_type, EntityType::Cow);
        assert!(baby.baby_timer > 0.0);
        // Ebeveynler artık aşık değil, bekleme süresinde
        assert!(app.entities.iter().filter(|e| !e.is_baby).all(|e| e.love_timer <= 0.0 && e.breed_cd > 0.0));

        // Yavru büyür: kalan süreyi kısalt ve birkaç saniye ilerlet
        for e in app.entities.iter_mut().filter(|e| e.is_baby) {
            e.baby_timer = 1.0;
        }
        for _ in 0..150 {
            app.update_entities(0.016);
        }
        assert!(app.entities.iter().all(|e| !e.is_baby), "yavru büyümüş olmalı");
    }

    /// Pasif hayvanlar uzaklık/ömürle silinmez (çiftlik kalıcı).
    #[test]
    fn passive_animals_persist_far_away() {
        let mut app = VoxelEngineApp::default();
        app.camera_pos = Some(cgmath::Point3::new(0.0, 0.0, 3.0));
        app.chunk_cache.insert((0, 0, 0), [0u32; 4096]);
        // 100 blok uzakta (chunk yüklü değil → donuk) yaşlı bir koyun
        let mut sheep = Entity::new(1, EntityType::Sheep, 100.0, 100.0, 50.0);
        sheep.age = 10_000.0;
        app.entities = vec![sheep];
        app.update_entities(0.016);
        assert_eq!(app.entities.len(), 1, "çiftlik hayvanı uzakta da kalıcı olmalı");
    }
}
