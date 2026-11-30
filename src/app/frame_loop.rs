// ============================================================================
//  KARE DÖNGÜSÜ — oyun mantığı güncellemesi, GPU yüklemeleri, komut kaydı,
//  gönderim ve sunum. (render.rs'teki dev RedrawRequested gövdesinden ayrıldı.)
// ----------------------------------------------------------------------------
//  Performans notları:
//  * İki kare uçuşta (MAX_FRAMES_IN_FLIGHT): CPU bir sonraki kareyi hazırlarken
//    GPU öncekini çizer; eskiden her karenin başında GPU'nun bitmesi bekleniyordu.
//  * Tüm kare-başı tamponlar kalıcı olarak eşlenmiştir (map/unmap yok).
//  * Chunk mesh'leri GPU-yerel megabuffer'da; yeni mesh'ler kare-başı staging
//    alanından komut tamponu içinde kopyalanır (kare başı bayt bütçesiyle).
//  * Çizim listesi her karede görüş konisine (frustum) göre elenir; opaklar
//    yakından uzağa (erken derinlik reddi), şeffaflar uzaktan yakına sıralanır.
// ============================================================================

use ash::vk;
use cgmath::InnerSpace;
use cgmath::{Matrix4, Point3, Vector3};
use std::time::{Duration, Instant};
use winit::event_loop::{ActiveEventLoop, ControlFlow};
use winit::keyboard::KeyCode;

use crate::blocks::{get_block_hardness, get_tool_speed_multiplier};
use crate::game_state::{GameMode, GameState};
use crate::vulkan::allocator::ChunkAllocation;
use crate::vulkan::frame::{Frustum, MAX_DYNAMIC_INDICES, MAX_DYNAMIC_VERTICES, MAX_FRAMES_IN_FLIGHT, MAX_INDIRECT_DRAWS, MAX_MODEL_INDICES, MAX_MODEL_VERTICES};
use crate::vulkan::types::{UniformBufferObject, Vertex};

use super::{CameraMode, VoxelEngineApp};

/// Bir karede hazırlanan ve komut kaydında kullanılan çizim bilgileri.
struct FrameDraws {
    opaque: u32,
    transparent: u32,
    text_vertices: u32,
    dynamic_indices: u32,
    model_indices: u32,
    sky_color: Vector3<f32>,
}

impl VoxelEngineApp {
    /// Olay kuyruğu boşaldığında çağrılır: bir sonraki kareyi ister. FPS sınırı
    /// varsa kare zamanı gelene kadar bekler (işlemciyi boşa döndürmeden).
    pub(crate) fn schedule_next_frame(&mut self, event_loop: &ActiveEventLoop) {
        let Some(window) = &self.window else { return };
        let size = window.inner_size();
        if size.width == 0 || size.height == 0 {
            // Küçültülmüş pencere: çizim yok, işlemciyi yakma
            event_loop.set_control_flow(ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(50)));
            return;
        }
        let limit = self.settings.fps_limit;
        if limit == 0 {
            event_loop.set_control_flow(ControlFlow::Poll);
            window.request_redraw();
            return;
        }
        let now = Instant::now();
        let deadline = *self.next_frame_at.get_or_insert(now);
        if now >= deadline {
            event_loop.set_control_flow(ControlFlow::Poll);
            window.request_redraw();
            return;
        }
        let remaining = deadline - now;
        if remaining > Duration::from_micros(1500) {
            // Uzun bekleme: işletim sistemine bırak (son ~1 ms hassas bekleme için ayrılır)
            event_loop.set_control_flow(ControlFlow::WaitUntil(deadline - Duration::from_millis(1)));
        } else {
            // Kısa bekleme: zamanlayıcı çözünürlüğüne takılmamak için ince bekleme
            while Instant::now() < deadline {
                std::hint::spin_loop();
            }
            event_loop.set_control_flow(ControlFlow::Poll);
            window.request_redraw();
        }
    }

    /// Kare çizildikten sonra FPS sınırına göre bir sonraki kare zamanını ilerletir.
    fn advance_frame_deadline(&mut self, frame_start: Instant) {
        let limit = self.settings.fps_limit;
        if limit == 0 {
            self.next_frame_at = None;
            return;
        }
        let period = Duration::from_secs_f64(1.0 / limit as f64);
        let base = self.next_frame_at.unwrap_or(frame_start);
        let mut next = base + period;
        let now = Instant::now();
        // Çok geride kaldıysak (takılma) yakalamaya çalışma, ritmi şimdiden yeniden başlat
        if next + period < now {
            next = now;
        }
        self.next_frame_at = Some(next);
    }

    /// Tek bir kareyi günceller ve çizer.
    pub(crate) fn render_frame(&mut self) {
        if self.device.is_none() || self.frames.is_empty() {
            return;
        }
        let frame_start = Instant::now();
        let device = self.device.as_ref().unwrap().clone();
        let frame_index = self.current_frame;
        let fence = self.frames[frame_index].in_flight;

        // 1) Bu kare yuvasının GPU işi bitsin (genelde zaten bitmiştir: 2 kare önceki)
        unsafe {
            device.wait_for_fences(&[fence], true, u64::MAX).unwrap();
        }

        // 2) Boyut/VSync değiştiyse swapchain'i görüntü almadan ÖNCE yeniden kur
        if self.window_resized || self.swapchain.is_none() || self.framebuffers.is_empty() {
            self.window_resized = false;
            self.recreate_swapchain();
            if self.framebuffers.is_empty() || self.window_resized {
                return; // küçültülmüş pencere vb. — sonra tekrar denenecek
            }
        }

        // 3) Swapchain'den çizilecek görüntüyü al
        let swapchain_loader = self.swapchain_loader.as_ref().unwrap().clone();
        let swapchain = self.swapchain.unwrap();
        let image_available = self.frames[frame_index].image_available;
        let acquire = unsafe {
            swapchain_loader.acquire_next_image(swapchain, u64::MAX, image_available, vk::Fence::null())
        };
        let (image_index, suboptimal) = match acquire {
            Ok(result) => result,
            Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => {
                self.recreate_swapchain();
                return;
            }
            Err(e) => panic!("Swapchain acquire failed: {:?}", e),
        };
        if suboptimal {
            self.window_resized = true; // sunumdan sonra yeniden kurulacak
        }
        let image_fence = self.images_in_flight[image_index as usize];
        if image_fence != vk::Fence::null() && image_fence != fence {
            unsafe {
                device.wait_for_fences(&[image_fence], true, u64::MAX).unwrap();
            }
        }
        self.images_in_flight[image_index as usize] = fence;
        // Buradan sonra gönderim (submit) ZORUNLU: aksi halde fence bir daha sinyal vermez.
        unsafe {
            device.reset_fences(&[fence]).unwrap();
        }
        self.frames[frame_index].reset_uploads();

        // 4) Oyun mantığı
        let now = Instant::now();
        let raw_dt = self
            .last_frame_time
            .map_or(0.0, |t| now.duration_since(t).as_secs_f32());
        let delta_time = raw_dt.min(0.05);
        self.last_frame_time = Some(now);
        self.frame_stats.record(raw_dt, now);
        self.update_game_logic(delta_time);

        // 5) Yeni chunk mesh'lerini GPU'ya kopyalanmak üzere staging'e yaz
        self.process_mesh_uploads(frame_index);

        // 6) Kamera, UBO, çizim listeleri, dinamik geometri, yazılar
        let draws = self.prepare_frame_data(frame_index, delta_time);

        // 7) Komutları kaydet, gönder, sun
        self.record_commands(frame_index, image_index, &draws);
        self.draw_stats.cpu_ms = now.elapsed().as_secs_f32() * 1000.0;
        let command_buffer = self.frames[frame_index].command_buffer;
        let render_finished = self.render_finished_semaphores[image_index as usize];
        let graphics_queue = self.graphics_queue.unwrap();
        let wait_stages = [vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT | vk::PipelineStageFlags::TRANSFER];
        let submit_info = vk::SubmitInfo::default()
            .wait_semaphores(std::slice::from_ref(&image_available))
            .wait_dst_stage_mask(&wait_stages)
            .command_buffers(std::slice::from_ref(&command_buffer))
            .signal_semaphores(std::slice::from_ref(&render_finished));
        unsafe {
            device
                .queue_submit(graphics_queue, &[submit_info], fence)
                .expect("Kare GPU'ya gönderilemedi!");
        }
        let present_info = vk::PresentInfoKHR::default()
            .wait_semaphores(std::slice::from_ref(&render_finished))
            .swapchains(std::slice::from_ref(&swapchain))
            .image_indices(std::slice::from_ref(&image_index));
        match unsafe { swapchain_loader.queue_present(graphics_queue, &present_info) } {
            Ok(false) => {}
            Ok(true) | Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => self.window_resized = true,
            Err(e) => panic!("Queue present failed: {:?}", e),
        }

        self.current_frame = (self.current_frame + 1) % MAX_FRAMES_IN_FLIGHT;
        self.update_debug_metrics(now);
        self.advance_frame_deadline(frame_start);
    }

    /// Kareye bağlı oyun mantığı (fizik, varlıklar, ağ, chunk akışı, hedefleme...).
    fn update_game_logic(&mut self, delta_time: f32) {
        if self.net.as_ref().map_or(true, |net| net.is_host) {
            self.process_block_ticks();
        }
        self.update_mechanical_graph();
        self.update_pipe_graph();
        self.update_electrical_graph();
        self.update_mechanical_sources(delta_time);
        self.update_mechanical_machines(delta_time);
        self.update_mechanical_pumps(delta_time);
        self.update_mechanical_generators();
        self.advance_mechanical_animation(delta_time);

        // === AABB FİZİK VE HAREKET MOTORU ===

        self.physics_accumulator += delta_time;
        let tick_rate = 1.0 / 64.0;

        while self.physics_accumulator >= tick_rate {
            self.update_physics(tick_rate);
            self.physics_accumulator -= tick_rate;
        }

        // === VARLIK (ENTITY) GÜNCELLEMESİ === (co-op: yalnızca host yürütür;
        // client'lar host'tan gelen EntityStates ile render eder)
        let run_entities = self.net.as_ref().map_or(true, |n| n.is_host);
        if self.game_state == GameState::Playing && run_entities {
            self.update_entities(delta_time);
        }

        // Çömelme durumu (avatar animasyonu + ağ senkronu için her kare güncellenir)
        self.is_sneaking = self.game_state == GameState::Playing
            && self.keys_down.contains(&KeyCode::ControlLeft);

        // === CO-OP AĞ SENKRONU (v0.2.1) ===
        self.update_net(delta_time);

        // === CHUNK AKIŞI: üretim / örme / tutma (görüş mesafesine göre) ===
        // Yalnızca bir dünya açıkken (menülerde arka planda boşa chunk üretilmez)
        let world_active = matches!(
            self.game_state,
            GameState::Playing | GameState::Loading | GameState::PauseMenu
        ) || (self.game_state == GameState::Settings && self.settings_return == GameState::PauseMenu);
        if world_active {
            self.update_chunk_streaming();
        }

        let cam_pos = self.camera_pos.unwrap();
        let cam_front = self.camera_front.unwrap();

        // === GERÇEK ZAMANLI HEDEFLEME (RAYCAST) ===
        let mut hit_block = cgmath::Vector4::new(0.0, 0.0, 0.0, 0.0);

        let mut map_x = cam_pos.x.floor() as i32;
        let mut map_y = cam_pos.y.floor() as i32;
        let mut map_z = cam_pos.z.floor() as i32;

        let delta_dist_x = (1.0 / cam_front.x).abs();
        let delta_dist_y = (1.0 / cam_front.y).abs();
        let delta_dist_z = (1.0 / cam_front.z).abs();

        let step_x: i32 = if cam_front.x < 0.0 { -1 } else { 1 };
        let step_y: i32 = if cam_front.y < 0.0 { -1 } else { 1 };
        let step_z: i32 = if cam_front.z < 0.0 { -1 } else { 1 };

        let mut side_dist_x = if cam_front.x < 0.0 {
            (cam_pos.x - map_x as f32) * delta_dist_x
        } else {
            ((map_x as f32 + 1.0) - cam_pos.x) * delta_dist_x
        };
        let mut side_dist_y = if cam_front.y < 0.0 {
            (cam_pos.y - map_y as f32) * delta_dist_y
        } else {
            ((map_y as f32 + 1.0) - cam_pos.y) * delta_dist_y
        };
        let mut side_dist_z = if cam_front.z < 0.0 {
            (cam_pos.z - map_z as f32) * delta_dist_z
        } else {
            ((map_z as f32 + 1.0) - cam_pos.z) * delta_dist_z
        };

        for _ in 0..10 {
            // 10 blokluk (metre) menzil yeterli
            if side_dist_x < side_dist_y && side_dist_x < side_dist_z {
                side_dist_x += delta_dist_x;
                map_x += step_x;
            } else if side_dist_y < side_dist_x && side_dist_y < side_dist_z {
                side_dist_y += delta_dist_y;
                map_y += step_y;
            } else {
                side_dist_z += delta_dist_z;
                map_z += step_z;
            }

            if map_z >= -128 && map_z < 384 {
                let hit_chunk_x = (map_x as f32 / 16.0).floor() as i32;
                let hit_chunk_y = (map_y as f32 / 16.0).floor() as i32;
                let hit_chunk_z = (map_z as f32 / 16.0).floor() as i32;
                let local_x = map_x.rem_euclid(16);
                let local_y = map_y.rem_euclid(16);
                let local_z = map_z.rem_euclid(16);

                if let Some(chunk_data) =
                    self.chunk_cache
                        .get_mut(&(hit_chunk_x, hit_chunk_y, hit_chunk_z))
                {
                    let block_index = (local_z * 256) + (local_y * 16) + local_x;
                    let block_type = (chunk_data[block_index as usize] & 0xFF) as u32;
                    // Tüm suyu (durgun 6 + akan 100-106) atla → su altındaki katı bloğu hedefle
                    let is_water = block_type == 6 || (block_type >= 100 && block_type <= 106);
                    if block_type != 0 && !is_water {
                        hit_block = cgmath::Vector4::new(
                            map_x as f32,
                            map_y as f32,
                            map_z as f32,
                            block_type as f32,
                        );
                        break;
                    }
                }
            }
        }

        if hit_block.w > 0.5 {
            let hit_x = hit_block.x as i32;
            let hit_y = hit_block.y as i32;
            let hit_z = hit_block.z as i32;

            let hit_chunk_x = (hit_x as f32 / 16.0).floor() as i32;
            let hit_chunk_y = (hit_y as f32 / 16.0).floor() as i32;
            let hit_chunk_z = (hit_z as f32 / 16.0).floor() as i32;

            let local_x = hit_x.rem_euclid(16);
            let local_y = hit_y.rem_euclid(16);
            let local_z = hit_z.rem_euclid(16);

            let mut target_block_type = 0;
            if let Some(chunk_data) = self.chunk_cache.get(&(hit_chunk_x, hit_chunk_y, hit_chunk_z)) {
                let block_index = (local_z * 256) + (local_y * 16) + local_x;
                target_block_type = (chunk_data[block_index as usize] & 0xFF) as u32;
            }

            // Lonsdaleit (53) ve Lav (138) kırılamaz — creative dahil
            // Su (6, akan su 100-106) da kırılamaz
            let is_water_target = target_block_type == 6 || (target_block_type >= 100 && target_block_type <= 106);
            if self.is_left_clicking && target_block_type != 0 && !is_water_target && target_block_type != 53 && target_block_type != 138 {
                let tool_id = self.inventory.get_selected_block_id();
                let current_hit_pos = (hit_x, hit_y, hit_z);

                if let Some(breaking) = self.breaking_pos {
                    if breaking == current_hit_pos {
                        self.breaking_timer += delta_time;

                        let hardness = get_block_hardness(target_block_type);
                        let tool_mult = get_tool_speed_multiplier(tool_id, target_block_type);
                        let delay = if self.game_mode == GameMode::Creative { 0.0 } else { hardness / tool_mult };

                        if self.breaking_timer >= delay {
                            if !(self.game_mode == GameMode::Creative && self.has_broken_this_click) {
                                self.execute_block_break(hit_x, hit_y, hit_z, hit_chunk_x, hit_chunk_y, hit_chunk_z, local_x, local_y, local_z, target_block_type);
                                self.has_broken_this_click = true;
                            }
                            self.breaking_pos = None;
                            self.breaking_timer = 0.0;
                        }
                    } else {
                        self.breaking_pos = Some(current_hit_pos);
                        self.breaking_timer = 0.0;
                    }
                } else {
                    self.breaking_pos = Some(current_hit_pos);
                    self.breaking_timer = 0.0;
                }
            } else {
                self.breaking_pos = None;
                self.breaking_timer = 0.0;
            }
        } else {
            self.breaking_pos = None;
            self.breaking_timer = 0.0;
        }

        // Hedeflenen blok (tel kafes + kırılma katmanı için UBO'ya gider)
        self.targeted_block = if hit_block.w > 0.5 {
            Some((hit_block.x as i32, hit_block.y as i32, hit_block.z as i32, hit_block.w as u32))
        } else {
            None
        };

        // === FIRIN SİMÜLASYONU (v0.2.2): sıcaklık/tutuşma/pişme ===
        self.update_furnaces(delta_time);

        // === DÜRBÜN (v0.2.4): FOV yumuşak yakınlaştırma ===
        let base_fov = self.settings.fov;
        let fov_target = if self.inventory.get_selected_block_id() == 145 && self.is_right_holding {
            base_fov / 3.0
        } else {
            base_fov
        };
        self.fov_current += (fov_target - self.fov_current) * (delta_time * 10.0).min(1.0);

        // === HARİTA KEŞFİ (v0.2.4): çevre chunk'ları renk koduyla işaretle ===
        self.explore_timer += delta_time;
        if self.explore_timer >= 0.5 {
            self.explore_timer = 0.0;
            if let Some(cp) = self.camera_pos {
                let pcx = (cp.x / 16.0).floor() as i32;
                let pcy = (cp.y / 16.0).floor() as i32;
                let seed = self.world_seed;
                for dy in -4..=4i32 {
                    for dx in -4..=4i32 {
                        self.explored
                            .entry((pcx + dx, pcy + dy))
                            .or_insert_with(|| crate::world::terrain::map_color(seed, pcx + dx, pcy + dy));
                    }
                }
            }
        }

        // === GÜNDÜZ/GECE DÖNGÜSÜ ===
        self.day_time += delta_time * (1.0 / 1800.0); // 30 Dakikada bir tam tur (1800 saniye)
        if self.day_time > 1.0 {
            self.day_time -= 1.0;
            self.day_count += 1; // yeni gün → mevsim ilerler (v0.2.3)
            let s = crate::game_state::Season::from_day(self.day_count);
            println!("🌅 Gün {} — {} ({}. gün)", self.day_count + 1, s.name(), crate::game_state::Season::day_in_season(self.day_count));
        }

        // === BÜYÜME TICK'İ (v0.2.3): ekinler, meyve, toprak ıslaklığı ===
        self.update_growth(delta_time);
    }

    /// GPU'ya yüklenmeyi bekleyen mesh'leri bu karenin staging alanına yazar ve
    /// kopya bölgelerini kaydeder. Kare başı bayt bütçesi aşılmaz; kalanlar sonraki
    /// karelere kalır (ani takılma yok).
    fn process_mesh_uploads(&mut self, frame_index: usize) {
        let budget = self.settings.chunk_speed.upload_budget_bytes() as u64;
        let vsize = std::mem::size_of::<Vertex>() as u64;
        let mut uploaded: u64 = 0;
        let mut uploaded_meshes = 0u32;
        while let Some((coords, mesh)) = self.pending_meshes.pop_front() {
            let v_count = mesh.vertices.len();
            let op_count = mesh.indices.len();
            let tr_count = mesh.transparent_indices.len();
            let i_count = op_count + tr_count;

            if v_count == 0 || i_count == 0 {
                // Mesh tamamen boşaldı: eski belleği bırak
                if let Some(alloc) = self.chunk_allocations.remove(&coords) {
                    self.free_chunk_allocation(&alloc);
                }
                self.mesh_cache.insert(coords, crate::world::mesh::ChunkMesh::default());
                self.urgent_upload_chunks.remove(&coords);
                continue;
            }

            let v_bytes = v_count as u64 * vsize;
            let i_bytes = i_count as u64 * 4;
            if uploaded > 0 && uploaded + v_bytes + i_bytes > budget {
                self.pending_meshes.push_front(coords, mesh);
                break;
            }
            let frame = &mut self.frames[frame_index];
            let (Some(v_src), Some(i_src)) = (frame.reserve_staging(v_bytes), frame.reserve_staging(i_bytes)) else {
                self.pending_meshes.push_front(coords, mesh);
                break;
            };

            let v_off = self.vertex_allocator.as_mut().unwrap().allocate(v_bytes as u32);
            let i_off = self.index_allocator.as_mut().unwrap().allocate(i_bytes as u32);
            let (Some(v_off), Some(i_off)) = (v_off, i_off) else {
                // Megabuffer dolu: yarım kalan tahsisi geri ver, bu mesh'i atla
                if let Some(v) = v_off {
                    self.vertex_allocator.as_mut().unwrap().free(v, v_bytes as u32);
                }
                if let Some(i) = i_off {
                    self.index_allocator.as_mut().unwrap().free(i, i_bytes as u32);
                }
                if !self.streaming.warned_full {
                    self.streaming.warned_full = true;
                    println!("⚠️ MEGABUFFER DOLDU! Uzak chunk'lar atlanıyor ({:?}). Görüş mesafesini düşürmeyi deneyin.", coords);
                }
                self.mesh_cache.insert(coords, crate::world::mesh::ChunkMesh::default());
                continue;
            };

            let frame = &mut self.frames[frame_index];
            frame.staging.write(v_src, &mesh.vertices);
            frame.staging.write(i_src, &mesh.indices);
            frame.staging.write(i_src + op_count as u64 * 4, &mesh.transparent_indices);
            frame.vertex_copies.push(vk::BufferCopy { src_offset: v_src, dst_offset: v_off as u64, size: v_bytes });
            frame.index_copies.push(vk::BufferCopy { src_offset: i_src, dst_offset: i_off as u64, size: i_bytes });

            let new_alloc = ChunkAllocation {
                vertex_offset: v_off / vsize as u32,
                index_offset: i_off / 4,
                vertex_count: v_count as u32,
                opaque_index_count: op_count as u32,
                transparent_index_count: tr_count as u32,
                vertex_size_bytes: v_bytes as u32,
                index_size_bytes: i_bytes as u32,
            };
            // Yeni bölge yazıldıktan sonra eskisini bırak (titreme yok). Önceki karelerin
            // eski bölgeyi okuması, kopyalardan önceki bariyerle güvence altında.
            if let Some(old) = self.chunk_allocations.insert(coords, new_alloc) {
                self.free_chunk_allocation(&old);
            }
            // CPU tarafında köşe verisini tutmaya gerek yok (yalnızca "hazır" işareti)
            self.mesh_cache.insert(coords, crate::world::mesh::ChunkMesh::default());
            self.urgent_upload_chunks.remove(&coords);
            uploaded += v_bytes + i_bytes;
            uploaded_meshes += 1;
        }
        self.draw_stats.uploaded_bytes = uploaded;
        self.draw_stats.uploaded_meshes = uploaded_meshes;
    }

    pub(crate) fn free_chunk_allocation(&mut self, alloc: &ChunkAllocation) {
        let vsize = std::mem::size_of::<Vertex>() as u32;
        if let Some(va) = &mut self.vertex_allocator {
            va.free(alloc.vertex_offset * vsize, alloc.vertex_size_bytes);
        }
        if let Some(ia) = &mut self.index_allocator {
            ia.free(alloc.index_offset * 4, alloc.index_size_bytes);
        }
    }

    /// Kamera matrisleri + UBO + çizim listeleri + dinamik geometri + yazılar.
    fn prepare_frame_data(&mut self, frame_index: usize, delta_time: f32) -> FrameDraws {
        let cam_pos = self.camera_pos.unwrap();
        let cam_front = self.camera_front.unwrap();
        let cam_up = self.camera_up.unwrap();
        let current_extent = self.swapchain_extent.unwrap();
        let hit_block = self.current_hit_block();

        let pi2 = std::f32::consts::PI * 2.0;
        let angle = self.day_time * pi2;
        let sun_dir = cgmath::Vector3::new(angle.cos(), 0.0, angle.sin());

        // Gökyüzü renkleri
        let day_color = cgmath::Vector3::new(0.4, 0.6, 1.0);
        let sunset_color = cgmath::Vector3::new(0.8, 0.4, 0.2);
        let night_color = cgmath::Vector3::new(0.01, 0.01, 0.05);

        let mut sky_color = night_color;
        let mut sun_intensity = 0.1;

        if sun_dir.z > 0.1 {
            // Gündüz
            sky_color = day_color;
            sun_intensity = 1.0;
        } else if sun_dir.z > -0.1 {
            // Gün doğumu / Gün batımı (Geçiş)
            let t = (sun_dir.z + 0.1) / 0.2; // 0.0 to 1.0
            sky_color = night_color + (sunset_color - night_color) * t;
            if sun_dir.z > 0.0 {
                sky_color =
                    sunset_color + (day_color - sunset_color) * (sun_dir.z / 0.1);
            }
            sun_intensity = 0.1 + 0.9 * t;
        }

        // UBO GUNCELLEMESI
        let tick_rate = 1.0 / 64.0;
        let alpha = self.physics_accumulator / tick_rate;
        let mut render_cam_pos = if let (Some(prev), Some(curr)) = (self.prev_camera_pos, self.camera_pos) {
            cgmath::Point3::new(
                prev.x * (1.0 - alpha) + curr.x * alpha,
                prev.y * (1.0 - alpha) + curr.y * alpha,
                prev.z * (1.0 - alpha) + curr.z * alpha,
            )
        } else {
            cam_pos
        };

        if self.keys_down.contains(&KeyCode::ControlLeft) {
            render_cam_pos.z -= 0.4; // Eğilirken kamera aşağı iner
        }

        // 3. şahıs: render gözünü oyuncunun arkasına kaydır (duvara girmeden)
        let render_eye = if self.camera_mode == CameraMode::ThirdPerson {
            let d = self.third_person_dist(render_cam_pos, cam_front);
            render_cam_pos - cam_front * d
        } else {
            render_cam_pos
        };

        // Sis: görüş mesafesinin sonunda tamamen gökyüzü rengine karışır (chunk sınırı görünmez)
        let fog_end = (self.settings.render_distance as f32 * 16.0).max(48.0);

        let ubo = UniformBufferObject {
            model: Matrix4::from_scale(1.0),
            view: Matrix4::look_at_rh(
                render_eye,
                render_eye + cam_front,
                cam_up,
            ),
            proj: {
                // FOV dürbünle daralır (v0.2.4)
                let mut p = cgmath::perspective(
                    cgmath::Deg(self.fov_current),
                    current_extent.width as f32 / current_extent.height as f32,
                    0.01,
                    1000.0,
                );
                p[1][1] *= -1.0;
                p
            },
            screen_res: cgmath::Vector4::new(
                current_extent.width as f32,
                current_extent.height as f32,
                self.inventory.get_selected_block_id() as f32,
                0.0,
            ),
            hit_block,
            sky_color: cgmath::Vector4::new(sky_color.x, sky_color.y, sky_color.z, 1.0),
            sun_intensity: cgmath::Vector4::new(
                sun_intensity,
                if self.breaking_timer > 0.0 {
                    let mut stage = -1.0;
                    if let Some((hx, hy, hz)) = self.breaking_pos {
                        let chunk_x = (hx as f32 / 16.0).floor() as i32;
                        let chunk_y = (hy as f32 / 16.0).floor() as i32;
                        let chunk_z = (hz as f32 / 16.0).floor() as i32;
                        let target_block = self.get_block_from_cache(chunk_x, chunk_y, chunk_z, hx.rem_euclid(16), hy.rem_euclid(16), hz.rem_euclid(16));

                        if target_block != 0 {
                            let h = get_block_hardness(target_block);
                            let t = get_tool_speed_multiplier(self.inventory.get_selected_block_id(), target_block);
                            let delay = if self.game_mode == GameMode::Creative { 0.0 } else { h / t };
                            if delay > 0.0 {
                                stage = ((self.breaking_timer / delay).min(1.0) * 6.0).floor().min(6.0);
                            } else {
                                stage = 6.0;
                            }
                        }
                    }
                    stage
                } else {
                    -1.0
                },
                fog_end, 0.0
            ),
            inventory_slots: {
                let mut arr = [cgmath::Vector4::new(0.0, 0.0, 0.0, -1.0); 10];
                for (i, slot) in self.inventory.slots.iter().enumerate() {
                    let is_selected = if i == self.inventory.selected_slot { 1.0 } else { 0.0 };
                    if let Some(item) = slot {
                        arr[i] = cgmath::Vector4::new(item.block_id as f32, item.count as f32, is_selected, crate::blocks::durability_fraction(item.block_id, item.data));
                    } else {
                        arr[i] = cgmath::Vector4::new(0.0, 0.0, is_selected, -1.0);
                    }
                }
                arr
            },
            main_inventory: {
                let mut arr = [cgmath::Vector4::new(0.0, 0.0, 0.0, -1.0); 30];
                for (i, slot) in self.inventory.main.iter().enumerate() {
                    if let Some(item) = slot {
                        arr[i] = cgmath::Vector4::new(item.block_id as f32, item.count as f32, 0.0, crate::blocks::durability_fraction(item.block_id, item.data));
                    }
                }
                arr
            },
            crafting_area: {
                let mut arr = [cgmath::Vector4::new(0.0, 0.0, 0.0, -1.0); 5];
                for (i, slot) in self.inventory.crafting_mat.iter().enumerate() {
                    if let Some(item) = slot {
                        arr[i] = cgmath::Vector4::new(item.block_id as f32, item.count as f32, 0.0, crate::blocks::durability_fraction(item.block_id, item.data));
                    }
                }
                let options = self.inventory.get_craftable_options();
                for i in 0..options.len().min(5) {
                    arr[i].z = options[i].0 as f32;
                }
                arr
            },
            mouse_item: {
                if let Some(item) = self.inventory.dragged_item {
                    cgmath::Vector4::new(item.block_id as f32, item.count as f32, 0.0, crate::blocks::durability_fraction(item.block_id, item.data))
                } else {
                    cgmath::Vector4::new(0.0, 0.0, 0.0, -1.0)
                }
            },
            player_stats: cgmath::Vector4::new(
                if self.game_mode == GameMode::Creative { -1.0 } else { self.player_state.health },
                if self.game_mode == GameMode::Creative { -1.0 } else { self.player_state.oxygen },
                if self.game_mode == GameMode::Creative { -1.0 } else { self.player_state.hunger },
                if self.player_state.damage_cooldown > 0.0 { 1.0 } else { 0.0 }, // w -> is_flashing flag
            ),
            player_stats_2: cgmath::Vector4::new(
                if self.game_mode == GameMode::Creative { -100.0 } else { self.player_state.body_temperature },
                if self.open_chest_pos.is_some() { 1.0 } else { 0.0 }, // y = is_chest_open
                if self.game_state == GameState::Playing { 0.0 } else if self.game_state == GameState::Loading { 3.0 } else { 1.0 }, // state_id
                if self.inventory.is_open { 1.0 } else { 0.0 }, // is_inventory_open flag
            ),
            chest_inventory: {
                let mut arr = [cgmath::Vector4::new(0.0, 0.0, 0.0, -1.0); 24];
                if let Some(pos) = self.open_chest_pos {
                    if let Some(chest) = self.chest_inventories.get(&pos) {
                        for (i, slot) in chest.iter().enumerate() {
                            if i < 24 {
                                if let Some(item) = slot {
                                    arr[i] = cgmath::Vector4::new(item.block_id as f32, item.count as f32, 0.0, crate::blocks::durability_fraction(item.block_id, item.data));
                                }
                            }
                        }
                    }
                }
                arr
            },
            armor_slots: {
                let mut arr = [cgmath::Vector4::new(0.0, 0.0, 0.0, -1.0); 4];
                for (i, slot) in self.inventory.armor.iter().enumerate() {
                    if let Some(item) = slot {
                        arr[i] = cgmath::Vector4::new(item.block_id as f32, item.count as f32, 0.0, crate::blocks::durability_fraction(item.block_id, item.data));
                    }
                }
                arr
            },
            furnace: self.furnace_ubo(),
        };

        // === ÇİZİM LİSTESİ: görüş konisi elemesi ===
        let view_proj = ubo.proj * ubo.view;
        let (opaque, transparent) = self.build_draw_lists(frame_index, &view_proj, render_eye);

        // === YAZILAR (HUD, menüler, FPS göstergesi, F3 paneli) ===
        let text_vertices = self.build_text_vertices(&ubo, render_eye, current_extent);
        let text_count = self.frames[frame_index].text_vertices.write(0, &text_vertices) as u32;

        // === GÜNEŞ (BILLBOARD) ===
        let cam_right = cam_front.cross(cam_up).normalize();
        let cam_up_actual = cam_right.cross(cam_front).normalize();
        let sun_center = render_cam_pos + sun_dir * 400.0;
        let sun_size = 20.0;
        let p1 = sun_center + (cam_right + cam_up_actual) * sun_size;
        let p2 = sun_center + (cam_right - cam_up_actual) * sun_size;
        let p3 = sun_center + (-cam_right - cam_up_actual) * sun_size;
        let p4 = sun_center + (-cam_right + cam_up_actual) * sun_size;
        let sv = |p: Point3<f32>, u: f32, v: f32| Vertex { pos: [p.x, p.y, p.z], tex_coord: [u, v], light: -1.0 };
        let sun_vertices = [
            sv(p1, 0.0, 0.0),
            sv(p3, 1.0, 1.0),
            sv(p2, 1.0, 0.0),
            sv(p3, 1.0, 1.0),
            sv(p1, 0.0, 0.0),
            sv(p4, 0.0, 1.0),
        ];
        self.frames[frame_index].sun_vertices.write(0, &sun_vertices);

        // === DÜŞEN BLOKLAR + SANDIK/KAPI ANİMASYONU + YERDEKİ EŞYALAR + MEKANİK PARÇALAR ===
        let dynamic_indices = {
            let (mut c_verts, mut c_indices) = self.build_collapse_mesh();
            let append = |verts: Vec<Vertex>, indices: Vec<u32>, cv: &mut Vec<Vertex>, ci: &mut Vec<u32>| {
                if !verts.is_empty() {
                    let base = cv.len() as u32;
                    cv.extend_from_slice(&verts);
                    ci.extend(indices.into_iter().map(|i| base + i));
                }
            };
            let (v, i) = self.build_chest_anim_mesh();
            append(v, i, &mut c_verts, &mut c_indices);
            let (v, i) = self.build_door_anim_mesh();
            append(v, i, &mut c_verts, &mut c_indices);
            let (v, i) = self.build_dropped_items_mesh(cam_right, cam_up_actual);
            append(v, i, &mut c_verts, &mut c_indices);
            let max_v = MAX_DYNAMIC_VERTICES as usize;
            let max_i = MAX_DYNAMIC_INDICES as usize;
            let (v, i) = self.build_mechanical_mesh(
                [render_cam_pos.x, render_cam_pos.y, render_cam_pos.z],
                max_v.saturating_sub(c_verts.len()),
                max_i.saturating_sub(c_indices.len()),
            );
            append(v, i, &mut c_verts, &mut c_indices);
            // Tampon kapasitesini aşma (güvenlik kıskacı)
            c_verts.truncate(max_v);
            c_indices.retain(|&index| (index as usize) < c_verts.len());
            c_indices.truncate(max_i);
            c_indices.truncate(c_indices.len() - c_indices.len() % 3);
            let frame = &self.frames[frame_index];
            frame.dynamic_vertices.write(0, &c_verts);
            frame.dynamic_indices.write(0, &c_indices);
            c_indices.len() as u32
        };
        self.collapse_index_count = dynamic_indices;

        // === MODELLER (kutu-yaratıklar + oyuncu) ===
        let model_indices = if self.game_state == GameState::Playing {
            self.update_body_yaw(delta_time); // gövde yaw'ı (her kare, kelepçeli)
            let (mut m_verts, mut m_indices) = self.build_entity_models_mesh();
            match self.camera_mode {
                CameraMode::FirstPerson => {}
                CameraMode::FirstPersonBody => {
                    self.append_player_model(render_cam_pos, true, &mut m_verts, &mut m_indices)
                }
                CameraMode::ThirdPerson => {
                    self.append_player_model(render_cam_pos, false, &mut m_verts, &mut m_indices)
                }
            }
            let max_v = MAX_MODEL_VERTICES as usize;
            m_verts.truncate(max_v);
            m_indices.retain(|&index| (index as usize) < m_verts.len());
            m_indices.truncate(MAX_MODEL_INDICES as usize);
            m_indices.truncate(m_indices.len() - m_indices.len() % 3);
            let frame = &self.frames[frame_index];
            frame.model_vertices.write(0, &m_verts);
            frame.model_indices.write(0, &m_indices);
            m_indices.len() as u32
        } else {
            0
        };
        self.model_index_count = model_indices;

        self.frames[frame_index].uniform.write_value(&ubo);

        FrameDraws {
            opaque,
            transparent,
            text_vertices: text_count,
            dynamic_indices,
            model_indices,
            sky_color,
        }
    }

    /// Bakılan bloğun konumu + türü (w > 0.5 ise hedef var). Tel kafes ve kırılma
    /// katmanı için shader'a gider.
    fn current_hit_block(&self) -> cgmath::Vector4<f32> {
        match self.targeted_block {
            Some((x, y, z, block)) => cgmath::Vector4::new(x as f32, y as f32, z as f32, block as f32),
            None => cgmath::Vector4::new(0.0, 0.0, 0.0, 0.0),
        }
    }

    /// Görünür chunk'ların dolaylı çizim komutlarını bu karenin tamponuna yazar.
    fn build_draw_lists(&mut self, frame_index: usize, view_proj: &Matrix4<f32>, eye: Point3<f32>) -> (u32, u32) {
        let frustum = Frustum::from_view_proj(view_proj);
        let r = self.settings.render_distance;
        let v = self.settings.vertical_distance;
        let center = self.streaming_center();
        let mut opaque: Vec<(f32, vk::DrawIndexedIndirectCommand)> = Vec::with_capacity(self.chunk_allocations.len());
        let mut transparent: Vec<(f32, vk::DrawIndexedIndirectCommand)> = Vec::new();
        let mut culled = 0u32;
        for (&(cx, cy, cz), alloc) in &self.chunk_allocations {
            // Görüş mesafesi dışında kalan (henüz bırakılmamış) chunk'ları çizme
            if !crate::settings::horizontal_in_radius(cx - center.0, cy - center.1, r) || (cz - center.2).abs() > v {
                culled += 1;
                continue;
            }
            let min = [cx as f32 * 16.0 - 1.0, cy as f32 * 16.0 - 1.0, cz as f32 * 16.0 - 1.0];
            let max = [min[0] + 18.0, min[1] + 18.0, min[2] + 18.0];
            if !frustum.intersects_aabb(min, max) {
                culled += 1;
                continue;
            }
            let dx = cx as f32 * 16.0 + 8.0 - eye.x;
            let dy = cy as f32 * 16.0 + 8.0 - eye.y;
            let dz = cz as f32 * 16.0 + 8.0 - eye.z;
            let dist_sq = dx * dx + dy * dy + dz * dz;
            if alloc.opaque_index_count > 0 {
                opaque.push((
                    dist_sq,
                    vk::DrawIndexedIndirectCommand {
                        index_count: alloc.opaque_index_count,
                        instance_count: 1,
                        first_index: alloc.index_offset,
                        vertex_offset: alloc.vertex_offset as i32,
                        first_instance: 0,
                    },
                ));
            }
            if alloc.transparent_index_count > 0 {
                transparent.push((
                    dist_sq,
                    vk::DrawIndexedIndirectCommand {
                        index_count: alloc.transparent_index_count,
                        instance_count: 1,
                        first_index: alloc.index_offset + alloc.opaque_index_count,
                        vertex_offset: alloc.vertex_offset as i32,
                        first_instance: 0,
                    },
                ));
            }
        }
        // Opaklar yakından uzağa (erken derinlik testi uzak pikselleri boyamadan eler),
        // şeffaflar uzaktan yakına (doğru karışım).
        opaque.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        transparent.sort_unstable_by(|a, b| b.0.total_cmp(&a.0));
        let opaque_cmds: Vec<_> = opaque.into_iter().map(|(_, c)| c).take(MAX_INDIRECT_DRAWS as usize).collect();
        let transparent_cmds: Vec<_> = transparent.into_iter().map(|(_, c)| c).take(MAX_INDIRECT_DRAWS as usize).collect();
        let frame = &self.frames[frame_index];
        let o = frame.indirect_opaque.write(0, &opaque_cmds) as u32;
        let t = frame.indirect_transparent.write(0, &transparent_cmds) as u32;

        self.cached_opaque_index_count = o;
        self.cached_transparent_index_count = t;
        self.draw_stats.drawn_chunks = o.max(t);
        self.draw_stats.culled_chunks = culled;
        self.draw_stats.total_chunks = self.chunk_allocations.len() as u32;
        self.draw_stats.triangles = opaque_cmds.iter().chain(transparent_cmds.iter()).map(|c| c.index_count as u64 / 3).sum();
        (o, t)
    }

    /// Komut tamponunu kaydeder: mesh kopyaları + render pass + tüm çizim geçişleri.
    fn record_commands(&mut self, frame_index: usize, image_index: u32, draws: &FrameDraws) {
        let device = self.device.as_ref().unwrap();
        let frame = &self.frames[frame_index];
        let cb = frame.command_buffer;
        let extent = self.swapchain_extent.unwrap();
        unsafe {
            device
                .reset_command_buffer(cb, vk::CommandBufferResetFlags::empty())
                .unwrap();
            let begin_info = vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
            device.begin_command_buffer(cb, &begin_info).unwrap();

            // --- Mesh yüklemeleri (staging → GPU-yerel megabuffer) ---
            if !frame.vertex_copies.is_empty() || !frame.index_copies.is_empty() {
                // WAR: önceki karelerin bu bölgeleri okuması bitmeden üzerine yazma
                let before = vk::MemoryBarrier::default()
                    .src_access_mask(vk::AccessFlags::empty())
                    .dst_access_mask(vk::AccessFlags::TRANSFER_WRITE);
                device.cmd_pipeline_barrier(
                    cb,
                    vk::PipelineStageFlags::VERTEX_INPUT | vk::PipelineStageFlags::DRAW_INDIRECT,
                    vk::PipelineStageFlags::TRANSFER,
                    vk::DependencyFlags::empty(),
                    &[before],
                    &[],
                    &[],
                );
                if !frame.vertex_copies.is_empty() {
                    device.cmd_copy_buffer(cb, frame.staging.buffer, self.vertex_megabuffer.unwrap(), &frame.vertex_copies);
                }
                if !frame.index_copies.is_empty() {
                    device.cmd_copy_buffer(cb, frame.staging.buffer, self.index_megabuffer.unwrap(), &frame.index_copies);
                }
                // RAW: kopyalar bitmeden köşe/indeks okunmasın
                let after = vk::MemoryBarrier::default()
                    .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
                    .dst_access_mask(vk::AccessFlags::VERTEX_ATTRIBUTE_READ | vk::AccessFlags::INDEX_READ);
                device.cmd_pipeline_barrier(
                    cb,
                    vk::PipelineStageFlags::TRANSFER,
                    vk::PipelineStageFlags::VERTEX_INPUT,
                    vk::DependencyFlags::empty(),
                    &[after],
                    &[],
                    &[],
                );
            }

            let sky = draws.sky_color;
            let clear_values = [
                vk::ClearValue { color: vk::ClearColorValue { float32: [sky.x, sky.y, sky.z, 1.0] } },
                vk::ClearValue { depth_stencil: vk::ClearDepthStencilValue { depth: 1.0, stencil: 0 } },
            ];
            let render_pass_begin_info = vk::RenderPassBeginInfo::default()
                .render_pass(self.render_pass.unwrap())
                .framebuffer(self.framebuffers[image_index as usize])
                .render_area(vk::Rect2D { offset: vk::Offset2D { x: 0, y: 0 }, extent })
                .clear_values(&clear_values);
            device.cmd_begin_render_pass(cb, &render_pass_begin_info, vk::SubpassContents::INLINE);

            let viewport = vk::Viewport {
                x: 0.0,
                y: 0.0,
                width: extent.width as f32,
                height: extent.height as f32,
                min_depth: 0.0,
                max_depth: 1.0,
            };
            device.cmd_set_viewport(cb, 0, &[viewport]);
            let full_scissor = vk::Rect2D { offset: vk::Offset2D { x: 0, y: 0 }, extent };
            device.cmd_set_scissor(cb, 0, &[full_scissor]);
            device.cmd_bind_descriptor_sets(
                cb,
                vk::PipelineBindPoint::GRAPHICS,
                self.pipeline_layout.unwrap(),
                0,
                &[frame.descriptor_set],
                &[],
            );

            let draw_world = self.game_state == GameState::Playing;
            let stride = std::mem::size_of::<vk::DrawIndexedIndirectCommand>() as u32;
            let draw_indirect = |buffer: vk::Buffer, count: u32| {
                if count == 0 {
                    return;
                }
                if self.multi_draw_indirect {
                    device.cmd_draw_indexed_indirect(cb, buffer, 0, count, stride);
                } else {
                    for i in 0..count {
                        device.cmd_draw_indexed_indirect(cb, buffer, i as u64 * stride as u64, 1, stride);
                    }
                }
            };

            if draw_world {
                // 1. OPAK CHUNK'LAR
                if draws.opaque > 0 {
                    device.cmd_bind_pipeline(cb, vk::PipelineBindPoint::GRAPHICS, self.opaque_pipeline.unwrap());
                    device.cmd_bind_vertex_buffers(cb, 0, &[self.vertex_megabuffer.unwrap()], &[0]);
                    device.cmd_bind_index_buffer(cb, self.index_megabuffer.unwrap(), 0, vk::IndexType::UINT32);
                    draw_indirect(frame.indirect_opaque.buffer, draws.opaque);
                }
                // 1.5 DİNAMİK GEOMETRİ (düşen bloklar, sandık/kapı, eşyalar, mekanik)
                if draws.dynamic_indices > 0 {
                    device.cmd_bind_pipeline(cb, vk::PipelineBindPoint::GRAPHICS, self.opaque_pipeline.unwrap());
                    device.cmd_bind_vertex_buffers(cb, 0, &[frame.dynamic_vertices.buffer], &[0]);
                    device.cmd_bind_index_buffer(cb, frame.dynamic_indices.buffer, 0, vk::IndexType::UINT32);
                    device.cmd_draw_indexed(cb, draws.dynamic_indices, 1, 0, 0, 0);
                }
                // 1.6 MODELLER (yaratıklar + oyuncu)
                if draws.model_indices > 0 {
                    device.cmd_bind_pipeline(cb, vk::PipelineBindPoint::GRAPHICS, self.model_pipeline.unwrap());
                    device.cmd_bind_vertex_buffers(cb, 0, &[frame.model_vertices.buffer], &[0]);
                    device.cmd_bind_index_buffer(cb, frame.model_indices.buffer, 0, vk::IndexType::UINT32);
                    device.cmd_draw_indexed(cb, draws.model_indices, 1, 0, 0, 0);
                }
                // 2. ŞEFFAF CHUNK'LAR (su, buz)
                if draws.transparent > 0 {
                    device.cmd_bind_pipeline(cb, vk::PipelineBindPoint::GRAPHICS, self.transparent_pipeline.unwrap());
                    device.cmd_bind_vertex_buffers(cb, 0, &[self.vertex_megabuffer.unwrap()], &[0]);
                    device.cmd_bind_index_buffer(cb, self.index_megabuffer.unwrap(), 0, vk::IndexType::UINT32);
                    draw_indirect(frame.indirect_transparent.buffer, draws.transparent);
                }
                // 3. GÜNEŞ
                device.cmd_bind_pipeline(cb, vk::PipelineBindPoint::GRAPHICS, self.opaque_pipeline.unwrap());
                device.cmd_bind_vertex_buffers(cb, 0, &[frame.sun_vertices.buffer], &[0]);
                device.cmd_draw(cb, 6, 1, 0, 0);
            }

            // 4. ARAYÜZ (tam ekran SDF shader). Oyun sırasında envanter kapalıyken
            // yalnızca nişangah ve alt HUD şeridi boyanır (piksel maliyeti ~%85 azalır).
            device.cmd_bind_pipeline(cb, vk::PipelineBindPoint::GRAPHICS, self.ui_pipeline.unwrap());
            for rect in self.ui_scissor_rects(extent) {
                device.cmd_set_scissor(cb, 0, &[rect]);
                device.cmd_draw(cb, 3, 1, 0, 0);
            }
            device.cmd_set_scissor(cb, 0, &[full_scissor]);

            // 5. YAZILAR
            if draws.text_vertices > 0 {
                device.cmd_bind_pipeline(cb, vk::PipelineBindPoint::GRAPHICS, self.text_pipeline.unwrap());
                device.cmd_bind_vertex_buffers(cb, 0, &[frame.text_vertices.buffer], &[0]);
                device.cmd_draw(cb, draws.text_vertices, 1, 0, 0);
            }

            device.cmd_end_render_pass(cb);
            device.end_command_buffer(cb).unwrap();
        }
    }

    /// Arayüz shader'ının boyaması gereken ekran bölgeleri.
    fn ui_scissor_rects(&self, extent: vk::Extent2D) -> Vec<vk::Rect2D> {
        let full = vk::Rect2D { offset: vk::Offset2D { x: 0, y: 0 }, extent };
        if self.game_state != GameState::Playing || self.inventory.is_open {
            return vec![full];
        }
        let w = extent.width as i32;
        let h = extent.height as i32;
        // ui.frag ile aynı ölçek: alt şerit = hotbar + kalp/açlık + oksijen + sıcaklık
        let ui_scale = ((extent.width as f32) / 600.0).floor().max(2.0);
        let slot = 28.0 * ui_scale;
        let stat = 13.0 * ui_scale;
        let hud_top = h as f32 - slot - 10.0 * ui_scale - 3.0 * (stat + 5.0 * ui_scale) - 4.0 * ui_scale;
        let hud_top = (hud_top.floor() as i32).clamp(0, h);
        let cx = w / 2;
        let cy = h / 2;
        let cross = 16;
        let mut rects = vec![vk::Rect2D {
            offset: vk::Offset2D { x: 0, y: hud_top },
            extent: vk::Extent2D { width: extent.width, height: (h - hud_top) as u32 },
        }];
        let cross_y = (cy - cross).max(0);
        if cross_y + 2 * cross <= hud_top {
            rects.push(vk::Rect2D {
                offset: vk::Offset2D { x: (cx - cross).max(0), y: cross_y },
                extent: vk::Extent2D { width: (2 * cross) as u32, height: (2 * cross) as u32 },
            });
        }
        rects
    }

    fn streaming_center(&self) -> (i32, i32, i32) {
        self.player_chunk()
    }
}
