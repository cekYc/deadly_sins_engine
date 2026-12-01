// ============================================================================
//  Oyuncu fiziği: AABB çarpışma + update_physics — app/mod.rs'ten ayrıldı.
// ============================================================================
use super::VoxelEngineApp;
use cgmath::{Point3, Vector3};
use cgmath::InnerSpace;
use winit::keyboard::KeyCode;
use crate::game_state::GameMode;
use crate::physics::DroppedItem;

fn conveyor_velocity(orient: u32, rpm: f32, direction: i8) -> Option<(f32, f32)> {
    if !rpm.is_finite() || rpm <= 0.01 || direction == 0 {
        return None;
    }
    let (dx, dy, _) = crate::blocks::facing_offset(orient);
    let speed = (rpm / 12.0).clamp(0.25, 3.0) * f32::from(direction.signum());
    Some((dx as f32 * speed, dy as f32 * speed))
}

impl VoxelEngineApp {
    /// Yere düşen eşyalar için hücre geçilebilirliği (merkezi kural blocks.rs'te).
    pub(crate) fn item_cell_passable(&self, x: i32, y: i32, z: i32) -> bool {
        let b = self.get_block_at(x, y, z);
        crate::blocks::item_passable(b, self.get_orient(x, y, z))
    }

    pub(crate) fn check_collision(&self, pos: Point3<f32>, width: f32, height: f32) -> bool {
        let min_x = (pos.x - width / 2.0).floor() as i32;
        let max_x = (pos.x + width / 2.0).floor() as i32;
        let min_y = (pos.y - width / 2.0).floor() as i32;
        let max_y = (pos.y + width / 2.0).floor() as i32;
        let min_z = (pos.z - height).floor() as i32;
        let max_z = (pos.z + 0.2).floor() as i32;

        for x in min_x..=max_x {
            for y in min_y..=max_y {
                for z in min_z..=max_z {
                    let chunk_x = (x as f32 / 16.0).floor() as i32;
                    let chunk_y = (y as f32 / 16.0).floor() as i32;
                    let chunk_z = (z as f32 / 16.0).floor() as i32;
                    let local_x = x.rem_euclid(16);
                    let local_y = y.rem_euclid(16);
                    let local_z = z.rem_euclid(16);

                    let block_type =
                        self.get_block_type(chunk_x, chunk_y, chunk_z, local_x, local_y, local_z);
                    // 0: Hava, Su ve Bitkiler is passable (ekinler dahil — Cross render)
                    let is_water = block_type == 6 || (block_type >= 100 && block_type <= 106);
                    let is_plant = matches!(crate::blocks::def(block_type).render, crate::blocks::RenderType::Cross { .. });
                    let is_item = (block_type >= 42 && block_type <= 52) || block_type == 113 || block_type == 114;
                    if block_type != 0 && !is_water && !is_plant && !is_item {
                        let mut b_min_x = x as f32;
                        let mut b_max_x = (x as f32) + 1.0;
                        let mut b_min_y = y as f32;
                        let mut b_max_y = (y as f32) + 1.0;
                        let mut b_min_z = z as f32;
                        let mut b_max_z = (z as f32) + 1.0;

                        if crate::blocks::is_door(block_type) {
                            // Kapı: açıksa tamamen geçilebilir, kapalıysa ince panel
                            let o = self.get_orient(x, y, z);
                            if (o >> 2) & 1 == 1 {
                                continue; // açık kapı — boş kısımdan sorunsuz geç
                            }
                            let (px0, py0, px1, py1) = crate::blocks::door_panel_bounds(o);
                            b_min_x = x as f32 + px0;
                            b_max_x = x as f32 + px1;
                            b_min_y = y as f32 + py0;
                            b_max_y = y as f32 + py1;
                        } else if block_type >= 115 && block_type <= 117 {
                            // Yarım basamak: yöne göre alt (varsayılan) / üst yarım
                            if self.get_orient(x, y, z) == 1 { b_min_z += 0.5; } else { b_max_z -= 0.5; }
                        } else if block_type >= 118 && block_type <= 120 {
                            // Dikey kalas: dolu yarım (0:-Y, 1:+Y, 2:-X, 3:+X)
                            match self.get_orient(x, y, z) {
                                1 => b_min_y += 0.5,
                                2 => b_max_x -= 0.5,
                                3 => b_min_x += 0.5,
                                _ => b_max_y -= 0.5,
                            }
                        }

                        let p_min_x = pos.x - width / 2.0;
                        let p_max_x = pos.x + width / 2.0;
                        let p_min_y = pos.y - width / 2.0;
                        let p_max_y = pos.y + width / 2.0;
                        let p_min_z = pos.z - height;
                        let p_max_z = pos.z + 0.2;

                        if p_min_x < b_max_x && b_min_x < p_max_x &&
                           p_min_y < b_max_y && b_min_y < p_max_y &&
                           p_min_z < b_max_z && b_min_z < p_max_z {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }
    

    pub(crate) fn update_physics(&mut self, delta_time: f32) {
        if self.game_mode == GameMode::Creative {
            self.player_state.health = 20.0;
            self.player_state.hunger = 100.0;
            self.player_state.oxygen = 20.0;
        }

        if self.player_state.is_dead() {
            println!("💀 Oyuncu öldü! Yeniden doğuluyor...");
            // Eşyaları öldüğün yere düşür, sonra envanteri boşalt
            if let Some(death_pos) = self.camera_pos {
                let mut to_drop: Vec<(u32, u32, u32)> = Vec::new();
                for slot in self.inventory.slots.iter().chain(self.inventory.main.iter()) {
                    if let Some(item) = slot {
                        to_drop.push((item.block_id, item.count, item.data));
                    }
                }
                // Giyili zırh da düşer
                for slot in self.inventory.armor.iter() {
                    if let Some(item) = slot {
                        to_drop.push((item.block_id, item.count, item.data));
                    }
                }
                for (i, (bid, cnt, data)) in to_drop.into_iter().enumerate() {
                    let ang = i as f32 * 1.3;
                    self.dropped_items.push(DroppedItem {
                        id: 0,
                        x: death_pos.x + ang.cos() * 0.5,
                        y: death_pos.y + ang.sin() * 0.5,
                        z: death_pos.z - 0.5,
                        vx: ang.cos() * 1.5,
                        vy: ang.sin() * 1.5,
                        vz: 2.0,
                        block_id: bid,
                        count: cnt,
                        data,
                        age: 0.0,
                    });
                }
                self.inventory.slots = [None; 10];
                self.inventory.main = [None; 30];
                self.inventory.armor = [None; 4];
            }
            self.player_state.health = 20.0;
            self.player_state.hunger = 100.0;
            self.player_state.oxygen = 20.0;
            self.player_state.body_temperature = 37.0;
            // Sütun yüklüyse gerçek zemine otur (ağaç tepesi dahil) —
            // yaprak/kanopi içinde yeniden doğmayı engeller
            let mut sp = self.find_spawn();
            sp.z = self.settle_spawn_z(sp.x.floor() as i32, sp.y.floor() as i32, sp.z);
            self.camera_pos = Some(sp);
            self.yaw = 0.0;
            self.pitch = 0.0;
            self.sync_camera_front();
        }

        if self.player_state.damage_cooldown > 0.0 {
            self.player_state.damage_cooldown -= delta_time;
        }

        self.prev_camera_pos = self.camera_pos;
        let mut cam_pos = self.camera_pos.unwrap();
        let cam_front = self.camera_front.unwrap();
        let cam_up = self.camera_up.unwrap();

        // 1. Girdi Hesaplama (Klavyeden gelen yönleri düz bir zeminde hesaplıyoruz)
        let mut input_dir = Vector3::new(0.0, 0.0, 0.0);

        // Yere bakarken yavaşlamamak için Z eksenini sıfırlayıp vektörü düzeltiyoruz
        let mut flat_front = cam_front;
        flat_front.z = 0.0;
        if flat_front.magnitude2() > 0.0 {
            flat_front = flat_front.normalize();
        }
        let right = flat_front.cross(Vector3::new(0.0, 0.0, 1.0)).normalize();

        if self.keys_down.contains(&KeyCode::KeyW) {
            input_dir += flat_front;
        }
        if self.keys_down.contains(&KeyCode::KeyS) {
            input_dir -= flat_front;
        }
        if self.keys_down.contains(&KeyCode::KeyA) {
            input_dir -= right;
        }
        if self.keys_down.contains(&KeyCode::KeyD) {
            input_dir += right;
        }

        if input_dir.magnitude2() > 0.0 {
            input_dir = input_dir.normalize();
        }

        let is_sneaking = self.keys_down.contains(&KeyCode::ControlLeft);
        let mut is_sprinting = self.keys_down.contains(&KeyCode::ShiftLeft);
        if self.player_state.hunger < 30.0 {
            is_sprinting = false; // Açken koşulamaz!
        }

        let mut current_speed = self.movement_speed;
        if is_sprinting {
            current_speed = 10.0;
        } else if is_sneaking {
            current_speed = 2.5;
        }

        // Ayak sesleri (Footsteps)
        if self.is_grounded && input_dir.magnitude2() > 0.0 && !self.is_noclip {
            self.step_timer += current_speed * delta_time;
            if self.step_timer > 3.5 { // Her 3.5 birimlik adımda bir ses çal
                self.step_timer = 0.0;
                if let Some(audio) = &self.audio_engine {
                    audio.play_sound("sounds/step.ogg");
                }
            }
        } else {
            self.step_timer = 0.0;
        }

        // 2. İvme Uygulama (Hızı belirle)
        self.player_velocity.x = input_dir.x * current_speed;
        self.player_velocity.y = input_dir.y * current_speed;

        // Varlık geri itmesi: input hızın üstüne eklenir (yoksa her tick eziliyordu),
        // sonra hızla sönümlenir → kısa ama hissedilir bir savrulma.
        self.player_velocity.x += self.knockback_velocity.x;
        self.player_velocity.y += self.knockback_velocity.y;
        let kb_decay = (1.0 - delta_time * 8.0).max(0.0);
        self.knockback_velocity.x *= kb_decay;
        self.knockback_velocity.y *= kb_decay;
        if self.knockback_velocity.x.abs() < 0.05 { self.knockback_velocity.x = 0.0; }
        if self.knockback_velocity.y.abs() < 0.05 { self.knockback_velocity.y = 0.0; }

        // Oyuncu yürüyüş animasyon fazı (3. şahıs / 1. şahıs gövde modelleri için)
        let pspeed = (self.player_velocity.x * self.player_velocity.x
            + self.player_velocity.y * self.player_velocity.y).sqrt();
        self.player_move_phase += pspeed * delta_time * 1.8;

        // Not: gövde yaw'ı (body_yaw) artık her RENDER karesinde güncelleniyor
        // (update_body_yaw) — fizik tick'i yerine, böylece hem titreme hem 180° flick olmaz.

        // Kol vuruş animasyonu: söner; sol tık basılıyken sürekli yeniden tetiklenir (madencilik/atak)
        if self.arm_swing > 0.0 {
            self.arm_swing -= delta_time * 3.2;
            if self.arm_swing < 0.0 { self.arm_swing = 0.0; }
        }
        if self.is_left_clicking && self.arm_swing <= 0.0 {
            self.arm_swing = 1.0;
        }

        // 3. Su ve Yerçekimi Uygulama
        let p_cx = (cam_pos.x / 16.0).floor() as i32;
        let p_cy = (cam_pos.y / 16.0).floor() as i32;
        let p_cz = ((cam_pos.z - 1.6) / 16.0).floor() as i32;
        let l_x = (cam_pos.x.floor() as i32).rem_euclid(16);
        let l_y = (cam_pos.y.floor() as i32).rem_euclid(16);
        let l_z = ((cam_pos.z - 1.6).floor() as i32).rem_euclid(16);
        let block_type = self.get_block_type(p_cx, p_cy, p_cz, l_x, l_y, l_z);
        let in_water = block_type == 6 || (block_type >= 100 && block_type <= 106);

        // Kafa (göz hizası) su altında mı? Oksijen YALNIZCA bu durumda azalır (sığ suda azalmaz).
        let h_cx = (cam_pos.x / 16.0).floor() as i32;
        let h_cy = (cam_pos.y / 16.0).floor() as i32;
        let h_cz = (cam_pos.z / 16.0).floor() as i32;
        let hl_x = (cam_pos.x.floor() as i32).rem_euclid(16);
        let hl_y = (cam_pos.y.floor() as i32).rem_euclid(16);
        let hl_z = (cam_pos.z.floor() as i32).rem_euclid(16);
        let head_block = self.get_block_type(h_cx, h_cy, h_cz, hl_x, hl_y, hl_z);
        let head_in_water = head_block == 6 || (head_block >= 100 && head_block <= 106);

        // LAV TEMASI (v0.2.4): lavın üstünde/dibinde durmak yakar
        // (take_damage'in kendi 1 sn'lik bekleme süresi vardır)
        {
            let fx = cam_pos.x.floor() as i32;
            let fy = cam_pos.y.floor() as i32;
            let feet = (cam_pos.z - 1.75).floor() as i32;
            if self.get_block_at(fx, fy, feet) == 138 || self.get_block_at(fx, fy, feet + 1) == 138 {
                if self.game_mode != GameMode::Creative {
                    self.player_state.take_damage(3.0);
                }
            }
        }

        if head_in_water {
            self.player_state.oxygen -= delta_time * 2.0; // ~10 sn'de boğulur
            if self.player_state.oxygen <= 0.0 {
                self.player_state.oxygen = 0.0;
                if self.player_state.damage_cooldown <= 0.0 {
                    self.player_state.take_damage(1.0);
                    self.player_state.damage_cooldown = 1.0;
                }
            }
        } else if self.player_state.oxygen < self.player_state.max_oxygen {
            self.player_state.oxygen += delta_time * 10.0; // hızlı yenilenme
            if self.player_state.oxygen > self.player_state.max_oxygen {
                self.player_state.oxygen = self.player_state.max_oxygen;
            }
        }

        if in_water {
            if !self.was_underwater {
                if let Some(audio) = &self.audio_engine {
                    audio.play_sound("sounds/splash.ogg");
                }
                self.was_underwater = true;
            }

            // Suda hareket yavaşlar
            self.player_velocity.x *= 0.6;
            self.player_velocity.y *= 0.6;
            self.player_velocity.z *= 0.85;

            if self.keys_down.contains(&KeyCode::Space) {
                self.player_velocity.z += 35.0 * delta_time;
                if self.player_velocity.z > 4.5 { self.player_velocity.z = 4.5; } // sudan fırlamayı engelle
            } else {
                self.player_velocity.z -= 20.0 * delta_time;
                if self.player_velocity.z < -5.0 { self.player_velocity.z = -5.0; }
            }
        } else {
            if self.was_underwater {
                if let Some(audio) = &self.audio_engine {
                    audio.play_sound("sounds/splash.ogg");
                }
                self.was_underwater = false;
            }

            let feet_chunk_x = (cam_pos.x / 16.0).floor() as i32;
            let feet_chunk_y = (cam_pos.y / 16.0).floor() as i32;
            let feet_chunk_z = ((cam_pos.z - 2.0) / 16.0).floor() as i32;
            let in_world_bounds = feet_chunk_z >= -8 && feet_chunk_z <= 23;

            if in_world_bounds {
                if self
                    .chunk_cache
                    .contains_key(&(feet_chunk_x, feet_chunk_y, feet_chunk_z))
                {
                    self.player_velocity.z -= 25.0 * delta_time;
                } else {
                    self.player_velocity.z = 0.0;
                }
            } else {
                self.player_velocity.z -= 25.0 * delta_time;
            }
        }

        // Dünya sınırı güvenlik ağı: En alt noktanın altına düşmeyi engelle
        if cam_pos.z < -128.0 {
            cam_pos.z = -128.0;
            self.player_velocity.z = 0.0;
            self.is_grounded = true;
        }

        // 4. Zıplama (Sadece yerdeyse, suda değilse ve boşluğa basıldıysa)
        if self.keys_down.contains(&KeyCode::Space) && self.is_grounded && !in_water {
            self.player_velocity.z = 8.5; // Zıplama gücü
            self.is_grounded = false;
        }

        // Fiziksel Karakter Boyutları (0.6 genişlik, 1.6 boy)
        let p_width = 0.8;
        let p_height = 1.6;

        // YENİ: Noclip Modu Kontrolü
        if self.is_noclip {
            // Serbest uçuş kamerası (Gravity yok, collision yok)
            let speed = self.movement_speed * delta_time * 2.0; // Uçuşta daha hızlı
            use cgmath::InnerSpace;
            let cam_right = cam_front.cross(cam_up).normalize();
            if self.keys_down.contains(&KeyCode::KeyW) {
                cam_pos += cam_front * speed;
            }
            if self.keys_down.contains(&KeyCode::KeyS) {
                cam_pos -= cam_front * speed;
            }
            if self.keys_down.contains(&KeyCode::KeyA) {
                cam_pos -= cam_right * speed;
            }
            if self.keys_down.contains(&KeyCode::KeyD) {
                cam_pos += cam_right * speed;
            }
            if self.keys_down.contains(&KeyCode::Space) {
                cam_pos += cam_up * speed;
            }
            if self.keys_down.contains(&KeyCode::ShiftLeft) {
                cam_pos -= cam_up * speed;
            }
            self.player_velocity = Vector3::new(0.0, 0.0, 0.0);
        } else {
            // 5. X Ekseninde Çarpışma Testi
            let next_x = Point3::new(
                cam_pos.x + self.player_velocity.x * delta_time,
                cam_pos.y,
                cam_pos.z,
            );
            let mut can_move_x = !self.check_collision(next_x, p_width, p_height);
            if !can_move_x && self.is_grounded {
                let mut step_x = next_x;
                step_x.z += 0.55;
                if !self.check_collision(step_x, p_width, p_height) {
                    cam_pos.z += 0.55;
                    can_move_x = true;
                }
            }
            if can_move_x && is_sneaking && self.is_grounded && !in_water {
                let check_z = (cam_pos.z - p_height - 0.1).floor() as i32;
                let mut any_solid = false;
                let min_x = next_x.x - p_width / 2.0;
                let max_x = next_x.x + p_width / 2.0;
                let min_y = next_x.y - p_width / 2.0;
                let max_y = next_x.y + p_width / 2.0;
                
                for &bx in &[min_x.floor() as i32, max_x.floor() as i32] {
                    for &by in &[min_y.floor() as i32, max_y.floor() as i32] {
                        let bt = self.get_block_global(bx, by, check_z);
                        if bt != 0 && bt != 6 && !(bt >= 100 && bt <= 106) {
                            any_solid = true;
                        }
                    }
                }
                
                if !any_solid {
                    can_move_x = false;
                }
            }
            if can_move_x {
                cam_pos.x = next_x.x;
            } else {
                self.player_velocity.x = 0.0;
            }

            // 6. Y Ekseninde Çarpışma Testi
            let next_y = Point3::new(
                cam_pos.x,
                cam_pos.y + self.player_velocity.y * delta_time,
                cam_pos.z,
            );
            let mut can_move_y = !self.check_collision(next_y, p_width, p_height);
            if !can_move_y && self.is_grounded {
                let mut step_y = next_y;
                step_y.z += 0.55;
                if !self.check_collision(step_y, p_width, p_height) {
                    cam_pos.z += 0.55;
                    can_move_y = true;
                }
            }
            if can_move_y && is_sneaking && self.is_grounded && !in_water {
                let check_z = (cam_pos.z - p_height - 0.1).floor() as i32;
                let mut any_solid = false;
                let min_x = next_y.x - p_width / 2.0;
                let max_x = next_y.x + p_width / 2.0;
                let min_y = next_y.y - p_width / 2.0;
                let max_y = next_y.y + p_width / 2.0;
                
                for &bx in &[min_x.floor() as i32, max_x.floor() as i32] {
                    for &by in &[min_y.floor() as i32, max_y.floor() as i32] {
                        let bt = self.get_block_global(bx, by, check_z);
                        if bt != 0 && bt != 6 && !(bt >= 100 && bt <= 106) {
                            any_solid = true;
                        }
                    }
                }
                
                if !any_solid {
                    can_move_y = false;
                }
            }
            if can_move_y {
                cam_pos.y = next_y.y;
            } else {
                self.player_velocity.y = 0.0;
            }

            // 7. Z Ekseninde Çarpışma Testi (Yerçekimi / Tavan)
            self.is_grounded = false; // Her karede yere değmediğimizi varsayıyoruz
            let next_z = Point3::new(
                cam_pos.x,
                cam_pos.y,
                cam_pos.z + self.player_velocity.z * delta_time,
            );
            if !self.check_collision(next_z, p_width, p_height) {
                cam_pos.z = next_z.z; // Düşmeye / Yükselmeye devam et
            } else {
                if self.player_velocity.z < 0.0 {
                    // Eğer aşağı düşerken çarptıysak, yere ayak basmışız demektir!
                    self.is_grounded = true;
                    // Düşme Hasarı (Fall Damage) — giyili zırh darbeyi emer
                    if self.player_velocity.z < -22.0 {
                        let damage = ((self.player_velocity.z.abs() - 22.0) * 0.8) as f32;
                        let reduced = self.absorb_damage_with_armor(damage);
                        self.player_state.take_damage(reduced);
                    }
                }
                self.player_velocity.z = 0.0; // Düşmeyi durdur
            }
        }

        // 8. Termodinamik ve Isı Yayılımı
        let cx = (cam_pos.x / 16.0).floor() as i32;
        let cy = (cam_pos.y / 16.0).floor() as i32;
        let cz = (cam_pos.z / 16.0).floor() as i32;
        let lx = (cam_pos.x.floor() as i32).rem_euclid(16);
        let ly = (cam_pos.y.floor() as i32).rem_euclid(16);
        let lz = (cam_pos.z.floor() as i32).rem_euclid(16);
        
        let mut heat_val = 128;
        if let Some(chunk_data) = self.chunk_cache.get(&(cx, cy, cz)) {
            let block_index = (lz * 256) + (ly * 16) + lx;
            heat_val = ((chunk_data[block_index as usize] >> 16) & 0xFF) as u8;
        }
        
        // 128 = 20°C (Oda Sıcaklığı)
        // Her 1 birim ısı = 0.5 derece değişimi
        let ambient_temp = 20.0 + (heat_val as f32 - 128.0) * 0.5; 
        
        let target_body_temp = if ambient_temp > 35.0 {
            36.5 + (ambient_temp - 35.0) * 0.1 // çok sıcaksa vücut ısısı hafif yükselir
        } else if ambient_temp < 10.0 {
            36.5 - (10.0 - ambient_temp) * 0.1 // çok soğuksa vücut ısısı hafif düşer
        } else {
            36.5 // İdeal sıcaklıkta (10-35 derece) vücut kendini 36.5'te korur
        };

        // Vücut ısısı yavaş yavaş hedefe adapte olur
        let temp_diff = target_body_temp - self.player_state.body_temperature;
        self.player_state.body_temperature += temp_diff * delta_time * 0.05; // Yavaş adaptasyon
        
        // Hipotermi (Donma)
        if self.player_state.body_temperature < 32.0 {
            // Eğer vücut sıcaklığı 32.0'in altındaysa saniyede 1 can hasar alır
            self.player_state.take_damage(1.0); // take_damage içerisindeki 1.0 saniye cooldown devrede
        }
        // Hipertermi (Isı Çarpması)
        else if self.player_state.body_temperature > 41.0 {
            // Lav yanı, çok yüksek ısı
            self.player_state.take_damage(1.0);
        }

        // 9. Metabolizma (Açlık ve Yorgunluk)
        let mut hunger_drain = 0.1; // Bazal metabolizma (saniyede 0.1)
        if input_dir.magnitude2() > 0.0 {
            if is_sprinting {
                hunger_drain = 1.0; // Koşarken çok daha hızlı acıkır
            } else {
                hunger_drain = 0.3; // Yürürken normal acıkma
            }
        }
        
        self.player_state.hunger -= hunger_drain * delta_time;
        
        if self.player_state.hunger < 0.0 {
            self.player_state.hunger = 0.0;
            self.player_state.take_damage(0.5); // Açlıktan saniyede 0.5 hasar
        } else if self.player_state.hunger > 90.0 && self.player_state.health < self.player_state.max_health {
            // Tokluk durumunda can yenilenir
            self.player_state.health += 0.5 * delta_time;
            self.player_state.hunger -= 1.0 * delta_time; // Can yenilemek fazladan enerji harcar
            if self.player_state.health > self.player_state.max_health {
                self.player_state.health = self.player_state.max_health;
            }
        }

        // KAPI ANİMASYONU İLERLET (v0.2.2): panel menteşe etrafında döner;
        // bitince statik mesh son hâliyle yeniden örülür.
        if let Some((dx_, dy_, dz_)) = self.door_anim_pos {
            let anim_speed = 1.0 / 0.25; // 0.25 saniyede tam aç/kapa
            let mut done = false;
            if self.door_anim_opening {
                self.door_anim_t += anim_speed * delta_time;
                if self.door_anim_t >= 1.0 { self.door_anim_t = 1.0; done = true; }
            } else {
                self.door_anim_t -= anim_speed * delta_time;
                if self.door_anim_t <= 0.0 { self.door_anim_t = 0.0; done = true; }
            }
            if done {
                self.door_anim_pos = None;
                for zz in dz_..=dz_ + 1 {
                    self.invalidate_mesh_cache_for_block(
                        dx_.div_euclid(16), dy_.div_euclid(16), zz.div_euclid(16),
                        dx_.rem_euclid(16), dy_.rem_euclid(16), zz.rem_euclid(16),
                    );
                }
                self.mesh_dirty = true;
            }
        }

        // SANDIK KAPAK ANİMASYONU İLERLET
        if self.chest_anim_pos.is_some() {
            let anim_speed = 1.0 / 0.3; // 0.3 saniyede tam aç/kapa
            if self.chest_anim_opening {
                self.chest_anim_t = (self.chest_anim_t + anim_speed * delta_time).min(1.0);
            } else {
                self.chest_anim_t -= anim_speed * delta_time;
                if self.chest_anim_t <= 0.0 {
                    self.chest_anim_t = 0.0;
                    // Sandığın chunk'ını yeniden ör → tekrar som (kapalı) küp
                    if let Some((px, py, pz)) = self.chest_anim_pos {
                        let cc = (px.div_euclid(16), py.div_euclid(16), pz.div_euclid(16));
                        self.dirty_meshes.insert(cc);
                        self.mesh_dirty = true;
                    }
                    self.chest_anim_pos = None; // tamamen kapandı, animasyonu bitir
                }
            }
        }

        // YERE DÜŞEN EŞYALARI GÜNCELLE (yerçekimi + toplama)
        {
            // Co-op client: host-yetkili (id>0) eşyaları İŞLEMEZ — konumları snapshot'tan
            // gelir, toplama host'ta yapılır. Yalnızca kendi yerel (id==0) eşyalarını işler.
            let coop_client = self.net.as_ref().map_or(false, |n| !n.is_host);
            let pick_x = cam_pos.x;
            let pick_y = cam_pos.y;
            let pick_z = cam_pos.z - 0.9; // oyuncu gövde ortasına yakın nokta
            let mut di = 0;
            while di < self.dropped_items.len() {
                if coop_client && self.dropped_items[di].id != 0 {
                    di += 1;
                    continue;
                }
                // Item'in chunk'ı yüklü değilse dondur: yaşlanmaz, despawn olmaz (uzaktayken kalıcı)
                let icx = (self.dropped_items[di].x / 16.0).floor() as i32;
                let icy = (self.dropped_items[di].y / 16.0).floor() as i32;
                let icz = (self.dropped_items[di].z / 16.0).floor() as i32;
                if !self.chunk_cache.contains_key(&(icx, icy, icz)) {
                    di += 1;
                    continue;
                }
                self.dropped_items[di].age += delta_time;
                // Yüklü chunk içinde 5 dakika alınmazsa despawn
                if self.dropped_items[di].age > 300.0 {
                    self.dropped_items.remove(di);
                    continue;
                }
                // Konveyörler blok aramak için taranmaz; zaten O(items) çalışan bu
                // döngü, eşyanın hemen altındaki tek hücreyi sorgular.
                let item_x = self.dropped_items[di].x;
                let item_y = self.dropped_items[di].y;
                let item_z = self.dropped_items[di].z;
                let belt_x = item_x.floor() as i32;
                let belt_y = item_y.floor() as i32;
                let belt_z = (item_z - 0.20).floor() as i32;
                if self.get_block_at(belt_x, belt_y, belt_z)
                    == crate::blocks::CONVEYOR_BELT_ID
                {
                    let belt_pos = crate::automation::mechanical::BlockPos::new(
                        belt_x, belt_y, belt_z,
                    );
                    if let Some(motion) = self.mechanical_graph.motion_at(belt_pos) {
                        let orient = self.get_orient(belt_x, belt_y, belt_z);
                        if let Some((vx, vy)) =
                            conveyor_velocity(orient, motion.rpm, motion.direction)
                        {
                            self.dropped_items[di].vx = vx;
                            self.dropped_items[di].vy = vy;
                        }
                    }
                }
                // Yatay atış hareketi (Q ile atılınca) — sürtünmeyle söner
                let (ix, iy, iz, ivx, ivy, ivz) = {
                    let it = &self.dropped_items[di];
                    (it.x, it.y, it.z, it.vx, it.vy, it.vz)
                };
                let mut nx = ix + ivx * delta_time;
                let mut ny = iy + ivy * delta_time;
                // Yatay çarpışma: eşya katı bloğun ya da KAPALI kapının içine
                // giremez (duvar arkasında kaybolma / çatıya merdivenleme hatası).
                // Açık kapı, su, bitki ve düz eşyalar geçilebilir (blocks::item_passable).
                {
                    let tz = (iz + 0.1).floor() as i32;
                    if !self.item_cell_passable(nx.floor() as i32, ny.floor() as i32, tz) {
                        // hedef hücre katı: olduğu yerde dur (önüne düşer)
                        nx = ix;
                        ny = iy;
                        self.dropped_items[di].vx = 0.0;
                        self.dropped_items[di].vy = 0.0;
                    }
                }
                self.dropped_items[di].x = nx;
                self.dropped_items[di].y = ny;
                self.dropped_items[di].vx *= 0.96; // daha az sürtünme → daha uzağa süzülür
                self.dropped_items[di].vy *= 0.96;

                let ix_c = nx.floor() as i32;
                let iy_c = ny.floor() as i32;
                let occ_z = (iz + 0.1).floor() as i32;
                if !self.item_cell_passable(ix_c, iy_c, occ_z) {
                    // Bloğun İÇİNE gömülmüş (yakın mesafe atışı vb.). Eskiden burada
                    // "altım katı" sanılıp her karede 1 blok yukarı zıplatılıyordu —
                    // eşya duvarı merdivenleyip ÇATIYA ışınlanıyordu. Doğrusu:
                    // önce boş bir YAN hücreye it; yoksa tek adım yukarı dene
                    // (normal iniş gömülmesi); o da doluysa olduğu yerde donsun.
                    let mut freed = false;
                    for (ddx, ddy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                        if self.item_cell_passable(ix_c + ddx, iy_c + ddy, occ_z) {
                            self.dropped_items[di].x = (ix_c + ddx) as f32 + 0.5;
                            self.dropped_items[di].y = (iy_c + ddy) as f32 + 0.5;
                            freed = true;
                            break;
                        }
                    }
                    if !freed && self.item_cell_passable(ix_c, iy_c, occ_z + 1) {
                        self.dropped_items[di].z = occ_z as f32 + 1.15;
                    }
                    self.dropped_items[di].vx = 0.0;
                    self.dropped_items[di].vy = 0.0;
                    self.dropped_items[di].vz = 0.0;
                } else {
                    // Yerçekimi + zemine oturma
                    let cell_z = (iz - 0.15).floor() as i32;
                    let below = self.get_block_at(ix_c, iy_c, cell_z);
                    if below != 0 && below != 6 && ivz <= 0.0 {
                        self.dropped_items[di].z = cell_z as f32 + 1.15;
                        self.dropped_items[di].vz = 0.0;
                    } else {
                        let nvz = ivz - 18.0 * delta_time;
                        let nz_ = iz + nvz * delta_time;
                        // Yukarı uçarken katı tavana girme (oradan da çatıya taşınmasın)
                        if nvz > 0.0 && !self.item_cell_passable(ix_c, iy_c, (nz_ + 0.1).floor() as i32) {
                            self.dropped_items[di].vz = 0.0;
                        } else {
                            self.dropped_items[di].vz = nvz;
                            self.dropped_items[di].z = nz_;
                        }
                    }
                }
                // Toplama (0.4 sn gecikme sonrası, yaklaşınca)
                if self.dropped_items[di].age > 0.4 {
                    let it = &self.dropped_items[di];
                    let dx = pick_x - it.x;
                    let dy = pick_y - it.y;
                    let dz = pick_z - it.z;
                    if dx * dx + dy * dy + dz * dz < 2.25 {
                        let bid = it.block_id;
                        let cnt = it.count;
                        let data = it.data;
                        self.inventory.add_item_data(bid, cnt, data);
                        self.dropped_items.remove(di);
                        continue;
                    }
                }
                di += 1;
            }
        }

        // Hesaplanmış son geçerli pozisyonu motorun belleğine yaz
        let mut i = 0;
        let mut landed_blocks = Vec::new();
        while i < self.collapses.len() {
            self.collapses[i].velocity_z -= 20.0 * delta_time; // Gravity
            let prev_z = self.collapses[i].base_z;
            self.collapses[i].base_z += self.collapses[i].velocity_z * delta_time;
            
            let current_floor = self.collapses[i].base_z.floor() as i32;
            let prev_floor = prev_z.floor() as i32;
            
            if current_floor < prev_floor {
                let mut collided = false;
                for &(dx, dy, dz, _) in &self.collapses[i].blocks {
                    let check_x = self.collapses[i].base_x + dx;
                    let check_y = self.collapses[i].base_y + dy;
                    let check_z = current_floor + dz;
                    
                    if check_z <= -128 {
                        collided = true;
                        break;
                    }
                    
                    let b_type = self.get_block_at(check_x, check_y, check_z);
                    if b_type != 0 && b_type != 6 && b_type != 8 {
                        collided = true;
                        break;
                    }
                }
                
                if collided {
                    let collapse = self.collapses.remove(i);
                    for (dx, dy, dz, b_id) in collapse.blocks {
                        let px = collapse.base_x + dx;
                        let py = collapse.base_y + dy;
                        let pz = current_floor + 1 + dz;
                        landed_blocks.push((px, py, pz, b_id));
                    }
                    continue;
                }
            }
            i += 1;
        }

        for (x, y, z, block_id) in landed_blocks {
            self.set_block_at(x, y, z, block_id);
            self.mesh_dirty = true;
            self.queue_surrounding_blocks(x, y, z);
            self.evaluate_and_propagate_support(x, y, z);
        }

        self.camera_pos = Some(cam_pos);
    }
}

#[cfg(test)]
mod tests {
    use super::conveyor_velocity;

    #[test]
    fn conveyor_orientation_and_mechanical_direction_control_item_velocity() {
        assert_eq!(conveyor_velocity(0, 12.0, 1), Some((0.0, 1.0)));
        assert_eq!(conveyor_velocity(1, 12.0, 1), Some((0.0, -1.0)));
        assert_eq!(conveyor_velocity(2, 12.0, 1), Some((1.0, 0.0)));
        assert_eq!(conveyor_velocity(3, 12.0, 1), Some((-1.0, 0.0)));
        assert_eq!(conveyor_velocity(2, 24.0, -1), Some((-2.0, 0.0)));
        assert_eq!(conveyor_velocity(2, 0.0, 1), None);
        assert_eq!(conveyor_velocity(2, 12.0, 0), None);
    }
}
