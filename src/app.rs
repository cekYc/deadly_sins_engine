use ash::vk;
use cgmath::InnerSpace; // Vektörleri normalize etmek için gerekli
use cgmath::{Matrix4, Point3, Vector3};
use noise::NoiseFn;
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use std::collections::HashMap;
use std::collections::HashSet;
use std::collections::VecDeque;
use std::ffi::CString;
use std::fs::File;
use std::io::{Read, Write};
use std::sync::mpsc;
use std::time::{Duration, Instant}; // Dönüş hızı için zaman tutucu
use sysinfo::System;
use winit::event::DeviceEvent; // Saf fare girdisi için!
use winit::keyboard::{KeyCode, PhysicalKey, Key, NamedKey};
use winit::{
    application::ApplicationHandler,
    event::WindowEvent,
    event_loop::ActiveEventLoop,
    window::{Window, WindowId, CursorGrabMode},
};

use crate::game_state::{GameState, GameMode, WorldMetadata};

use crate::vulkan::allocator::{ChunkAllocation, MegabufferAllocator};
use crate::vulkan::helpers::{
    copy_buffer_to_image, create_buffer, create_image, create_shader_module,
    transition_image_layout,
};
use crate::vulkan::types::{UniformBufferObject, Vertex, TextVertex};
use crate::world::mesh::{ChunkMesh, worker_build_chunk_mesh, worker_add_face};
use crate::world::terrain::worker_generate_chunk;

use crate::inventory::{Inventory, ItemStack};

use crate::player::PlayerState;
use crate::physics::{CollapseGroup, DroppedItem};
use crate::entities::{Entity, EntityType, EntityHit};

use crate::blocks::{get_block_hardness, get_tool_speed_multiplier};

/// Kamera/oyuncu görünüm modu (F5 ile döner) — v0.3.0.
#[derive(Clone, Copy, PartialEq)]
pub enum CameraMode {
    FirstPerson,     // sadece göz (oyuncu modeli çizilmez)
    FirstPersonBody, // gövde çizilir, kafa gizli (omuz/kol/bacak görünür)
    ThirdPerson,     // kamera geriye çekilir, tam model görünür
}

pub struct VoxelEngineApp {
    window: Option<Window>,
    entry: Option<ash::Entry>,
    instance: Option<ash::Instance>,
    surface_loader: Option<ash::khr::surface::Instance>,
    surface: Option<vk::SurfaceKHR>,
    physical_device: Option<vk::PhysicalDevice>,
    device: Option<ash::Device>,
    graphics_queue_index: Option<u32>,
    swapchain_loader: Option<ash::khr::swapchain::Device>,
    swapchain: Option<vk::SwapchainKHR>,
    swapchain_images: Vec<vk::Image>,
    swapchain_image_views: Vec<vk::ImageView>,
    render_pass: Option<vk::RenderPass>,
    pipeline_layout: Option<vk::PipelineLayout>,
    opaque_pipeline: Option<vk::Pipeline>,
    transparent_pipeline: Option<vk::Pipeline>,
    ui_pipeline: Option<vk::Pipeline>,
    text_pipeline: Option<vk::Pipeline>,

    // Güneş ve Zaman Sistemi
    day_time: f32,
    sun_vertex_buffer: Option<vk::Buffer>,
    sun_vertex_buffer_memory: Option<vk::DeviceMemory>,

    // Düşen blok (collapse) animasyonu için dinamik mesh buffer'ları
    collapse_vertex_buffer: Option<vk::Buffer>,
    collapse_vertex_buffer_memory: Option<vk::DeviceMemory>,
    collapse_index_buffer: Option<vk::Buffer>,
    collapse_index_buffer_memory: Option<vk::DeviceMemory>,
    collapse_index_count: u32,

    // Model (kutu-yaratık / oyuncu) render — v0.3.0 "3D Modeller"
    model_pipeline: Option<vk::Pipeline>,
    model_skin_image: Option<vk::Image>,
    model_skin_image_memory: Option<vk::DeviceMemory>,
    model_skin_image_view: Option<vk::ImageView>,
    model_skin_sampler: Option<vk::Sampler>,
    model_vertex_buffer: Option<vk::Buffer>,
    model_vertex_buffer_memory: Option<vk::DeviceMemory>,
    model_index_buffer: Option<vk::Buffer>,
    model_index_buffer_memory: Option<vk::DeviceMemory>,
    model_index_count: u32,
    camera_mode: CameraMode,
    player_move_phase: f32, // oyuncu yürüyüş animasyon fazı
    body_yaw: f32,          // gövde yönü — bakış yaw'ını sınırlı takip eder (MC tarzı)
    arm_swing: f32,         // kol vuruş animasyonu (kır/atak/koy ile 1.0'a set, söner)

    framebuffers: Vec<vk::Framebuffer>,
    command_pool: Option<vk::CommandPool>,
    command_buffer: Option<vk::CommandBuffer>,
    swapchain_extent: Option<vk::Extent2D>,
    image_available_semaphore: Option<vk::Semaphore>,
    render_finished_semaphore: Option<vk::Semaphore>,
    in_flight_fence: Option<vk::Fence>,
    vertex_megabuffer: Option<vk::Buffer>,
    vertex_megabuffer_memory: Option<vk::DeviceMemory>,
    index_megabuffer: Option<vk::Buffer>,
    index_megabuffer_memory: Option<vk::DeviceMemory>,
    indirect_buffer_opaque: Option<vk::Buffer>,
    indirect_buffer_opaque_memory: Option<vk::DeviceMemory>,
    indirect_buffer_transparent: Option<vk::Buffer>,
    indirect_buffer_transparent_memory: Option<vk::DeviceMemory>,
    chunk_allocations: HashMap<(i32, i32, i32), ChunkAllocation>,
    vertex_allocator: Option<MegabufferAllocator>,
    index_allocator: Option<MegabufferAllocator>,
    uniform_buffers: Vec<vk::Buffer>,
    uniform_buffers_memory: Vec<vk::DeviceMemory>,
    descriptor_set_layout: Option<vk::DescriptorSetLayout>,
    sun_index_buffer_memory: Option<vk::DeviceMemory>,
    text_vertex_buffers: Vec<vk::Buffer>,
    text_vertex_buffers_memory: Vec<vk::DeviceMemory>,
    descriptor_pool: Option<vk::DescriptorPool>,
    descriptor_sets: Vec<vk::DescriptorSet>,
    start_time: Option<Instant>,
    depth_image: Option<vk::Image>,
    depth_image_memory: Option<vk::DeviceMemory>,
    depth_image_view: Option<vk::ImageView>,
    texture_image: Option<vk::Image>,
    texture_image_memory: Option<vk::DeviceMemory>,
    texture_image_view: Option<vk::ImageView>,
    texture_sampler: Option<vk::Sampler>,
    
    font_image: Option<vk::Image>,
    font_image_memory: Option<vk::DeviceMemory>,
    font_image_view: Option<vk::ImageView>,
    font_sampler: Option<vk::Sampler>,
    // YENİ: FPS Kamera Sistemleri
    camera_pos: Option<Point3<f32>>,
    prev_camera_pos: Option<Point3<f32>>,
    camera_front: Option<Vector3<f32>>,
    camera_up: Option<Vector3<f32>>,
    yaw: f32,
    pitch: f32,
    keys_down: HashSet<KeyCode>,
    is_left_clicking: bool,
    has_broken_this_click: bool,
    breaking_pos: Option<(i32, i32, i32)>,
    breaking_timer: f32,
    last_frame_time: Option<Instant>,
    last_mesh_rebuild: Option<Instant>,
    mouse_sensitivity: f32,
    movement_speed: f32,
    player_state: PlayerState,
    mesh_dirty: bool,
    urgent_gpu_upload: bool,
    dirty_meshes: HashSet<(i32, i32, i32)>,
    urgent_upload_chunks: HashSet<(i32, i32, i32)>,
    cached_opaque_index_count: u32,
    cached_transparent_index_count: u32,
    chunk_cache: HashMap<(i32, i32, i32), [u32; 4096]>,
    current_chunk_data: [u32; 4096],
    current_chunk: (i32, i32, i32),
    mesh_cache: HashMap<(i32, i32, i32), ChunkMesh>,
    player_velocity: Vector3<f32>,
    // Varlık geri itmesi (input ezmesin diye player_velocity'den ayrı; her tick sönümlenir)
    knockback_velocity: Vector3<f32>,
    is_grounded: bool,
    chunk_receiver: Option<mpsc::Receiver<((i32, i32, i32), [u32; 4096])>>,
    chunk_sender: Option<mpsc::Sender<((i32, i32, i32), [u32; 4096])>>,
    generating_chunks: HashSet<(i32, i32, i32)>,
    mesh_receiver: Option<mpsc::Receiver<((i32, i32, i32), ChunkMesh)>>,
    mesh_sender: Option<mpsc::Sender<((i32, i32, i32), ChunkMesh)>>,
    generating_meshes: HashSet<(i32, i32, i32)>,
    block_update_queue: VecDeque<(i32, i32, i32)>,
    last_tick_time: Option<Instant>,
    inventory: Inventory,
    last_selected_slot: usize,
    last_slot_change_time: Instant,

    // Noktasal Işık Kaynakları (Meşale, Işık Taşı vb.)
    light_sources: HashSet<(i32, i32, i32)>,

    // Debug ve Noclip
    is_noclip: bool,
    show_debug_menu: bool,
    is_new_world: bool,
    sys: System,
    engine_vram_usage: u64,

    // Audio Engine
    audio_engine: Option<crate::audio::AudioEngine>,
    step_timer: f32,
    was_underwater: bool,
    last_debug_update: Option<Instant>,
    window_resized: bool,
    physics_accumulator: f32,
    collapses: Vec<CollapseGroup>,

    // YENİ: Oyun Durumu ve Dünyalar
    pub game_state: GameState,
    pub game_mode: GameMode,
    pub world_name: String,
    pub world_seed: u32,
    pub worlds_list: Vec<WorldMetadata>,
    pub input_buffer: String,
    pub menu_selection: usize,
    pub mouse_pos: (f64, f64),
    
    // YENİ: Sandık (Chest) Sistemi
    pub chest_inventories: HashMap<(i32, i32, i32), Vec<Option<ItemStack>>>,
    pub open_chest_pos: Option<(i32, i32, i32)>,

    // Sandık açma/kapama animasyonu (arkaya menteşeli kapak)
    chest_anim_pos: Option<(i32, i32, i32)>,
    chest_anim_t: f32,        // 0.0 kapalı .. 1.0 tam açık
    chest_anim_opening: bool, // true = açılıyor, false = kapanıyor

    // Yere düşen toplanabilir eşyalar
    dropped_items: Vec<DroppedItem>,

    // Varlıklar (Entities, v0.2.0)
    entities: Vec<Entity>,
    next_entity_id: u32,
    entity_spawn_timer: f32,
    cleanse_timer: f32, // Işık Taşı çevresindeki kirliliği arındırma sayacı
}

impl Default for VoxelEngineApp {
    fn default() -> Self {
        Self {
            window: None,
            entry: None,
            instance: None,
            surface_loader: None,
            surface: None,
            physical_device: None,
            device: None,
            graphics_queue_index: None,
            swapchain_loader: None,
            swapchain: None,
            swapchain_images: Vec::new(),
            swapchain_image_views: Vec::new(),
            render_pass: None,
            pipeline_layout: None,
            opaque_pipeline: None,
            transparent_pipeline: None,
            ui_pipeline: None,
            text_pipeline: None,

            day_time: 0.25, // Öğlen vakti başla
            sun_vertex_buffer: None,
            sun_vertex_buffer_memory: None,

            collapse_vertex_buffer: None,
            collapse_vertex_buffer_memory: None,
            collapse_index_buffer: None,
            collapse_index_buffer_memory: None,
            collapse_index_count: 0,

            model_pipeline: None,
            model_skin_image: None,
            model_skin_image_memory: None,
            model_skin_image_view: None,
            model_skin_sampler: None,
            model_vertex_buffer: None,
            model_vertex_buffer_memory: None,
            model_index_buffer: None,
            model_index_buffer_memory: None,
            model_index_count: 0,
            camera_mode: CameraMode::FirstPersonBody, // varsayılan: gövde görünür
            player_move_phase: 0.0,
            body_yaw: 0.0,
            arm_swing: 0.0,

            framebuffers: Vec::new(),
            command_pool: None,
            command_buffer: None,
            swapchain_extent: None,
            image_available_semaphore: None,
            render_finished_semaphore: None,
            in_flight_fence: None,
            vertex_megabuffer: None,
            vertex_megabuffer_memory: None,
            index_megabuffer: None,
            index_megabuffer_memory: None,
            indirect_buffer_opaque: None,
            indirect_buffer_opaque_memory: None,
            indirect_buffer_transparent: None,
            indirect_buffer_transparent_memory: None,
            chunk_allocations: HashMap::new(),
            vertex_allocator: None,
            index_allocator: None,
            uniform_buffers: Vec::new(),
            uniform_buffers_memory: Vec::new(),
            descriptor_set_layout: None,
            sun_index_buffer_memory: None,
            
            text_vertex_buffers: Vec::new(),
            text_vertex_buffers_memory: Vec::new(),
            
            descriptor_pool: None,
            descriptor_sets: Vec::new(),
            start_time: None,
            depth_image: None,
            depth_image_memory: None,
            depth_image_view: None,
            texture_image: None,
            texture_image_memory: None,
            texture_image_view: None,
            texture_sampler: None,
            
            font_image: None,
            font_image_memory: None,
            font_image_view: None,
            font_sampler: None,
            camera_pos: None,
            prev_camera_pos: None,
            camera_front: None,
            camera_up: None,
            yaw: 0.0,
            pitch: 0.0,
            keys_down: HashSet::new(),
            is_left_clicking: false,
            has_broken_this_click: false,
            breaking_pos: None,
            breaking_timer: 0.0,
            last_frame_time: None,
            last_mesh_rebuild: None,
            mouse_sensitivity: 0.0,
            movement_speed: 0.0,
            player_state: PlayerState::default(),
            mesh_dirty: true,
            urgent_gpu_upload: false,
            dirty_meshes: HashSet::new(),
            urgent_upload_chunks: HashSet::new(),
            cached_opaque_index_count: 0,
            cached_transparent_index_count: 0,
            chunk_cache: HashMap::new(),
            current_chunk_data: [0u32; 4096],

            audio_engine: crate::audio::AudioEngine::new(),
            step_timer: 0.0,
            was_underwater: false,
            current_chunk: (0, 0, 0),
            mesh_cache: HashMap::new(),
            player_velocity: Vector3::new(0.0, 0.0, 0.0),
            knockback_velocity: Vector3::new(0.0, 0.0, 0.0),
            is_grounded: false,
            chunk_receiver: None,
            chunk_sender: None,
            generating_chunks: HashSet::new(),
            mesh_receiver: None,
            mesh_sender: None,
            generating_meshes: HashSet::new(),
            block_update_queue: VecDeque::new(),
            last_tick_time: None,
            inventory: Inventory::new(), // Varsayılan: Toprak (Dirt)
            last_selected_slot: 0,
            last_slot_change_time: Instant::now(),
            light_sources: HashSet::new(),
            is_noclip: false,
            show_debug_menu: false,
            is_new_world: false,
            sys: System::new_all(),
            engine_vram_usage: 0,
            last_debug_update: None,
            window_resized: false,
            physics_accumulator: 0.0,
            collapses: Vec::new(),

            game_state: GameState::MainMenu,
            game_mode: GameMode::Survival,
            world_name: String::new(),
            world_seed: 0,
            worlds_list: Vec::new(),
            input_buffer: String::new(),
            menu_selection: 0,
            mouse_pos: (0.0, 0.0),
            
            chest_inventories: HashMap::new(),
            open_chest_pos: None,

            chest_anim_pos: None,
            chest_anim_t: 0.0,
            chest_anim_opening: false,

            dropped_items: Vec::new(),

            entities: Vec::new(),
            next_entity_id: 1,
            entity_spawn_timer: 6.0,
            cleanse_timer: 1.5,
        }
    }
}

// BAĞIMSIZ FONKSİYONLARIMIZ BURADA YAŞAR
impl VoxelEngineApp {
    // DÜNYAYI KAYDET (İkili / Binary Format)
    fn save_world(&self) {
        if self.world_name.is_empty() { return; }
        std::fs::create_dir_all("worlds").unwrap_or(());
        let file_path = format!("worlds/{}.bin", self.world_name);
        println!("💾 Dünya diske kaydediliyor: {}", file_path);
        if let Ok(mut file) = File::create(&file_path) {
            for (&(cx, cy, cz), data) in &self.chunk_cache {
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
            println!(
                "✅ Dünya başarıyla kaydedildi! (Aktif Chunk: {})",
                self.chunk_cache.len()
            );
        } else {
            println!("❌ Dosya oluşturulamadı!");
        }
        self.save_player_data();
    }

    // DÜNYAYI YÜKLE
    fn load_world(&mut self) {
        if self.world_name.is_empty() { return; }
        self.chunk_cache.clear();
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
        self.cached_opaque_index_count = 0;
        self.cached_transparent_index_count = 0;
        self.is_noclip = false;
        
        let file_path = format!("worlds/{}.bin", self.world_name);
        if let Ok(mut file) = File::open(&file_path) {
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

                if cx == -8 && cy == 4 && cz == 1 {
                    let lx = (-115i32).rem_euclid(16);
                    let ly = 68i32.rem_euclid(16);
                    let lz = 30i32.rem_euclid(16);
                    let idx = (lz * 256) + (ly * 16) + lx;
                    println!("DEBUG: Chunk(-8, 4, 1) loaded. Block({}, {}, {}) heat = {}", lx, ly, lz, (data[idx as usize] >> 16) & 0xFF);
                }
                self.chunk_cache.insert((cx, cy, cz), data);
                offset += chunk_size;
            }
            println!("✅ {} Chunk başarıyla belleğe yüklendi!", self.chunk_cache.len());
        } else {
            println!("🌱 Kayıtlı dünya yok, sıfırdan oluşturulacak.");
        }
        // Işık Taşı Hilesi (Slot 1'e 64 adet Işık Taşı ver) (Removed because load_player_data handles inventory now)
        
        // Başlangıç Güneş Işığı (Sadece Yüzey)
        self.initialize_sunlight();
        
        self.load_player_data();
    }

    fn save_metadata(&mut self) {
        if self.world_name.is_empty() { return; }
        
        if self.world_seed == 0 {
            let time_now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or(std::time::Duration::ZERO)
                .as_millis();
            self.world_seed = (time_now % u32::MAX as u128) as u32;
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

    fn save_player_data(&self) {
        if self.world_name.is_empty() { return; }
        let file_path = format!("worlds/{}.player", self.world_name);
        if let Ok(mut file) = std::fs::File::create(&file_path) {
            let p = self.camera_pos.unwrap_or(cgmath::Point3::new(0.0, 100.0, 0.0));
            writeln!(file, "pos={},{},{}", p.x, p.y, p.z).unwrap();
            writeln!(file, "rot={},{}", self.yaw, self.pitch).unwrap();
            writeln!(file, "stats={},{},{},{}", self.player_state.health, self.player_state.hunger, self.player_state.oxygen, self.player_state.body_temperature).unwrap();
            for (i, slot) in self.inventory.slots.iter().enumerate() {
                if let Some(item) = slot {
                    writeln!(file, "inv_{}={},{}", i, item.block_id, item.count).unwrap();
                } else {
                    writeln!(file, "inv_{}=0,0", i).unwrap();
                }
            }
            // Ana envanter (30 slot)
            for (i, slot) in self.inventory.main.iter().enumerate() {
                if let Some(item) = slot {
                    writeln!(file, "main_{}={},{}", i, item.block_id, item.count).unwrap();
                } else {
                    writeln!(file, "main_{}=0,0", i).unwrap();
                }
            }
            // Sandıklar: chest=x,y,z, ardından 24 slot için id,count çiftleri
            for (&(cx, cy, cz), items) in self.chest_inventories.iter() {
                let mut line = format!("chest={},{},{}", cx, cy, cz);
                for slot in items.iter() {
                    match slot {
                        Some(item) => line.push_str(&format!(",{},{}", item.block_id, item.count)),
                        None => line.push_str(",0,0"),
                    }
                }
                writeln!(file, "{}", line).unwrap();
            }
            // Yere düşmüş eşyalar: drop=x,y,z,block_id,count
            for it in self.dropped_items.iter() {
                writeln!(file, "drop={},{},{},{},{}", it.x, it.y, it.z, it.block_id, it.count).unwrap();
            }
        }
    }

    // Orijine yakın, su üstü ve mümkün olduğunca düz bir doğma noktası bul.
    fn find_spawn(&self) -> cgmath::Point3<f32> {
        let height = crate::world::terrain::make_height_fn(self.world_seed);
        let mut best = (0i32, 0i32);
        let mut best_h = height(0, 0);
        let mut best_score = i64::MAX;
        let mut y = -48;
        while y <= 48 {
            let mut x = -48;
            while x <= 48 {
                let h = height(x, y);
                if h >= 66 && h <= 88 {
                    // ne kadar düz (komşularla yükseklik farkı az) + orijine yakınlık
                    let flat = (h - height(x + 2, y)).abs()
                        + (h - height(x - 2, y)).abs()
                        + (h - height(x, y + 2)).abs()
                        + (h - height(x, y - 2)).abs();
                    let dist = (x.abs() + y.abs()) as i64;
                    let score = (flat as i64) * 8 + dist;
                    if score < best_score {
                        best_score = score;
                        best = (x, y);
                        best_h = h;
                    }
                }
                x += 2;
            }
            y += 2;
        }
        cgmath::Point3::new(best.0 as f32 + 0.5, best.1 as f32 + 0.5, best_h as f32 + 4.0)
    }

    // Yaratıcılık modunda envantere geniş bir blok paleti koyar (40 slot dolu).
    fn fill_creative_inventory(&mut self) {
        let hotbar: [u32; 10] = [1, 3, 2, 21, 23, 4, 5, 8, 9, 39];
        let main: [u32; 30] = [
            33, 34, 24, 25, 7, 40, 41, 10, 11, 12,
            13, 14, 15, 16, 17, 18, 19, 20, 22, 35,
            26, 27, 28, 29, 30, 31, 32, 115, 116, 117,
        ];
        for (i, &id) in hotbar.iter().enumerate() {
            self.inventory.slots[i] = Some(ItemStack { block_id: id, count: 1 });
        }
        for (i, &id) in main.iter().enumerate() {
            self.inventory.main[i] = Some(ItemStack { block_id: id, count: 1 });
        }
    }

    fn load_player_data(&mut self) {
        if self.world_name.is_empty() { return; }
        let file_path = format!("worlds/{}.player", self.world_name);

        // Varsayılan değerler (yeni dünyada düzgün spawn noktası bul)
        self.camera_pos = Some(self.find_spawn());
        self.prev_camera_pos = self.camera_pos;
        self.yaw = 0.0;
        self.pitch = 0.0;
        self.player_state.health = 20.0;
        self.player_state.hunger = 100.0;
        self.player_state.oxygen = 20.0;
        self.player_state.body_temperature = 37.0;
        // Tüm envanteri ve sandıkları sıfırla (dünyalar arası karışmasın)
        self.inventory.slots = [None; 10];
        self.inventory.main = [None; 30];
        self.inventory.crafting_mat = [None; 5];
        self.inventory.dragged_item = None;
        self.chest_inventories.clear();

        if let Ok(content) = std::fs::read_to_string(&file_path) {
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
                            if item_parts.len() == 2 && idx < 10 {
                                if let (Ok(id), Ok(count)) = (item_parts[0].parse::<u32>(), item_parts[1].parse::<u32>()) {
                                    if id > 0 && count > 0 {
                                        self.inventory.slots[idx] = Some(ItemStack { block_id: id, count });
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
                            if item_parts.len() == 2 && idx < 30 {
                                if let (Ok(id), Ok(count)) = (item_parts[0].parse::<u32>(), item_parts[1].parse::<u32>()) {
                                    if id > 0 && count > 0 {
                                        self.inventory.main[idx] = Some(ItemStack { block_id: id, count });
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
                            let mut si = 0usize;
                            let mut k = 3usize;
                            while k + 1 < nums.len() && si < 24 {
                                let id = nums[k].parse::<u32>().unwrap_or(0);
                                let cnt = nums[k + 1].parse::<u32>().unwrap_or(0);
                                if id > 0 && cnt > 0 {
                                    items[si] = Some(ItemStack { block_id: id, count: cnt });
                                }
                                si += 1;
                                k += 2;
                            }
                            self.chest_inventories.insert((cx, cy, cz), items);
                        }
                    }
                } else if let Some(rest) = line.strip_prefix("drop=") {
                    let n: Vec<&str> = rest.split(',').collect();
                    if n.len() == 5 {
                        if let (Ok(x), Ok(y), Ok(z), Ok(id), Ok(c)) =
                            (n[0].parse::<f32>(), n[1].parse::<f32>(), n[2].parse::<f32>(), n[3].parse::<u32>(), n[4].parse::<u32>())
                        {
                            if id > 0 && c > 0 {
                                self.dropped_items.push(DroppedItem { x, y, z, vx: 0.0, vy: 0.0, vz: 0.0, block_id: id, count: c, age: 0.0 });
                            }
                        }
                    }
                }
            }
        } else {
            // Hiç player verisi yoksa varsayılan envanter (tamamen boş)
            self.is_new_world = true;
        }

        // Yaratıcılık modunda her zaman geniş blok paleti ver
        if self.game_mode == GameMode::Creative {
            self.fill_creative_inventory();
        }
    }

    fn load_worlds_list(&mut self) {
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

    fn initialize_sunlight(&mut self) {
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
                            let is_transparent = b == 0 || b == 6 || b == 7 || b == 8 || b == 15 || b == 40 || b == 41 || b == 42 || (b >= 26 && b <= 32) || (b >= 100 && b <= 106) || (b >= 43 && b <= 52);
                            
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
                    let is_transparent = b == 0 || b == 6 || b == 7 || b == 8 || b == 15 || b == 40 || b == 41 || b == 42 || (b >= 26 && b <= 32) || (b >= 100 && b <= 106) || (b >= 43 && b <= 52);
                    if is_transparent {
                        self.set_sunlight(nx, ny, nz, light - 1);
                    }
                }
            }
        }
        println!("🌞 Güneş ışıkları tamamlandı.");
    }
    // Mesh kaldırırken aynı zamanda Megabuffer'daki yerini de serbest bırakmalıyız
    fn remove_mesh(&mut self, coords: (i32, i32, i32)) {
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
    fn check_collision(&self, pos: Point3<f32>, width: f32, height: f32) -> bool {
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
                    // 0: Hava, Su ve Bitkiler is passable
                    let is_water = block_type == 6 || (block_type >= 100 && block_type <= 106);
                    let is_plant = block_type >= 26 && block_type <= 32;
                    let is_item = (block_type >= 42 && block_type <= 52) || block_type == 113 || block_type == 114;
                    if block_type != 0 && !is_water && !is_plant && !is_item {
                        let mut b_max_x = (x as f32) + 1.0;
                        let mut b_max_y = (y as f32) + 1.0;
                        let mut b_max_z = (z as f32) + 1.0;

                        if block_type >= 115 && block_type <= 117 {
                            b_max_z -= 0.5;
                        } else if block_type >= 118 && block_type <= 120 {
                            b_max_y -= 0.5;
                        }

                        let p_min_x = pos.x - width / 2.0;
                        let p_max_x = pos.x + width / 2.0;
                        let p_min_y = pos.y - width / 2.0;
                        let p_max_y = pos.y + width / 2.0;
                        let p_min_z = pos.z - height;
                        let p_max_z = pos.z + 0.2;

                        if p_min_x < b_max_x && (x as f32) < p_max_x &&
                           p_min_y < b_max_y && (y as f32) < p_max_y &&
                           p_min_z < b_max_z && (z as f32) < p_max_z {
                            return true;
                        }
                    }
                }
            }
        }
        false
    }
    
    // Yere toplanabilir bir eşya bırak (blok merkezinde, küçük saçılma + hafif zıplama)
    fn spawn_drop(&mut self, bx: i32, by: i32, bz: i32, block_id: u32, count: u32) {
        if block_id == 0 || count == 0 { return; }
        // Creative'de fiziksel düşme yok, direkt envantere (eski davranış)
        if self.game_mode == GameMode::Creative {
            self.inventory.add_item(block_id, count);
            return;
        }
        let n = self.dropped_items.len() as u32;
        let h = ((bx.wrapping_mul(7) ^ by.wrapping_mul(13) ^ bz.wrapping_mul(17)) as u32)
            ^ n.wrapping_mul(2654435761);
        let jx = ((h & 0xFF) as f32 / 255.0 - 0.5) * 0.4;
        let jy = (((h >> 8) & 0xFF) as f32 / 255.0 - 0.5) * 0.4;
        self.dropped_items.push(DroppedItem {
            x: bx as f32 + 0.5 + jx,
            y: by as f32 + 0.5 + jy,
            z: bz as f32 + 0.3,
            vx: 0.0,
            vy: 0.0,
            vz: 1.5, // küçük zıplama
            block_id,
            count,
            age: 0.0,
        });
    }

    fn execute_block_break(
        &mut self,
        map_x: i32, map_y: i32, map_z: i32,
        chunk_x: i32, chunk_y: i32, chunk_z: i32,
        local_x: i32, local_y: i32, local_z: i32,
        block_type: u32,
    ) {
        if let Some(audio) = &self.audio_engine {
            audio.play_sound("sounds/break.ogg");
        }
        println!("💥 KÜRESEL BLOK KIRILDI -> Global X:{}, Y:{}, Z:{}", map_x, map_y, map_z);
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
                                self.spawn_drop(map_x, map_y, map_z, item.block_id, item.count);
                            }
                        }
                    }
                    if self.open_chest_pos == Some((map_x, map_y, map_z)) {
                        self.inventory.is_open = false;
                        self.inventory.return_crafting_to_inventory();
                        self.open_chest_pos = None;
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
                // Uzun Çimen: %50 bitki halatı, yoksa hiçbir şey
                26 => {
                    if hash % 2 == 0 {
                        self.spawn_drop(map_x, map_y, map_z, 46, 1);
                    }
                }
                // Çakıl: Kendini ve %20 ihtimalle çakmak taşı
                10 => {
                    self.spawn_drop(map_x, map_y, map_z, 10, 1);
                    if hash % 5 == 0 {
                        self.spawn_drop(map_x, map_y, map_z, 43, 1);
                    }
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
            println!("Blok kırıldı ama uygun alet kullanılmadığı için hiçbir şey düşmedi!");
        }

        if let Some(chunk_data) = self.chunk_cache.get_mut(&(chunk_x, chunk_y, chunk_z)) {
            let block_index = (local_z * 256) + (local_y * 16) + local_x;
            chunk_data[block_index as usize] = (chunk_data[block_index as usize] & 0xFFFFFF00) | 0;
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
                // Eşyasını düşür (uzun çimen %50 halat, diğerleri kendini)
                if above == 26 {
                    let h = (map_x.wrapping_mul(13) ^ map_y.wrapping_mul(7) ^ pz.wrapping_mul(17)) as u32;
                    if h % 2 == 0 { self.spawn_drop(map_x, map_y, pz, 46, 1); }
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
    }

    fn invalidate_mesh_cache_for_block(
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
    fn get_block_type(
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
            chunk_data[block_index as usize] = (chunk_data[block_index as usize] & 0xFFFFFF00) | 0;
            self.invalidate_mesh_cache_for_block(chunk_x, chunk_y, chunk_z, local_x, local_y, local_z);
            self.mesh_dirty = true;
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
                chunk_data[block_index as usize] = (chunk_data[block_index as usize] & 0xFFFFFF00) | 0;
                self.invalidate_mesh_cache_for_block(chunk_x, chunk_y, chunk_z, local_x, local_y, local_z);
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

    /// Düşmekte olan blokları (self.collapses) her kare için CPU-side bir mesh'e çevirir.
    /// base_z kesirli olduğundan bloklar yere doğru yumuşakça kayar görünür (artık "ışınlanmaz").
    fn build_collapse_mesh(&self) -> (Vec<Vertex>, Vec<u32>) {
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
                        false, face_light,
                    );
                }
            }
        }

        (vertices, indices)
    }

    /// Açılmakta/kapanmakta olan sandığın arkaya menteşeli dönen kapağını + iç yüzünü
    /// her kare için mesh'e çevirir. chest_anim_t: 0 kapalı .. 1 tam açık.
    fn build_chest_anim_mesh(&self) -> (Vec<Vertex>, Vec<u32>) {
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
        let mut quad = |verts: &mut Vec<Vertex>, indices: &mut Vec<u32>, p: [[f32; 3]; 4], tex: u16, v0: f32, v1: f32, light: f32| {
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
        let hinge_z = 0.69;
        let theta = t * 1.83; // ~105 derece
        let (sin, cos) = theta.sin_cos();
        let rot = |x: f32, y: f32, z: f32| -> [f32; 3] {
            let dz = z - hinge_z;
            let ny = y * cos - dz * sin;
            let nz = y * sin + dz * cos;
            [ox + x, oy + ny, oz + hinge_z + nz]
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
    fn build_dropped_items_mesh(&self, cam_right: Vector3<f32>, cam_up: Vector3<f32>) -> (Vec<Vertex>, Vec<u32>) {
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
    fn update_entities(&mut self, dt: f32) {
        // --- Doğurma (spawn) ---
        self.entity_spawn_timer -= dt;
        if self.entity_spawn_timer <= 0.0 {
            self.entity_spawn_timer = 5.0;
            self.try_spawn_entity();
        }

        // --- Arındırma: Işık Taşı çevresindeki kirliliği yavaşça geri al ---
        self.cleanse_timer -= dt;
        if self.cleanse_timer <= 0.0 {
            self.cleanse_timer = 1.5;
            self.cleanse_corruption();
        }

        let player = match self.camera_pos {
            Some(p) => [p.x, p.y, p.z],
            None => return,
        };

        // Oyuncunun ayakları su içinde mi? (Abyssal Snare çekimi için)
        let player_in_water = {
            let fx = player[0].floor() as i32;
            let fy = player[1].floor() as i32;
            let fz = (player[2] - 1.6).floor() as i32; // ayak hizası
            let b = self.get_block_global(fx, fy, fz);
            b == 6 || (b >= 100 && b <= 106)
        };

        // entities'i geçici olarak dışarı alıyoruz: is_solid kapanışı self'i ödünç
        // alırken varlıkları aynı anda &mut gezebilmek için (borrow checker).
        let mut ents = std::mem::take(&mut self.entities);
        let mut hits: Vec<EntityHit> = Vec::new();
        let mut corrupt_at: Vec<(i32, i32, i32)> = Vec::new();

        for e in ents.iter_mut() {
            // Oyuncu çarpışmasıyla aynı geçilebilirlik kuralı: hava/su/bitki/eşya geçilir.
            let is_solid = |bx: i32, by: i32, bz: i32| -> bool {
                let b = self.get_block_global(bx, by, bz);
                let water = b == 6 || (b >= 100 && b <= 106);
                let plant = b >= 26 && b <= 32;
                let item = (b >= 42 && b <= 52) || b == 113 || b == 114;
                b != 0 && !water && !plant && !item
            };
            if let Some(hit) = e.update(dt, player, player_in_water, &is_solid) {
                hits.push(hit);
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

        // Ölüleri VE oyuncudan çok uzaklaşanları çıkar (cap dolup spawn kurumasın;
        // uzakta kaybolan/çukura düşen varlıklar slot işgal etmesin).
        let despawn_r2 = 72.0_f32 * 72.0;
        ents.retain(|e| {
            if e.is_dead() { return false; }
            let dx = e.x - player[0];
            let dy = e.y - player[1];
            let dz = e.z - player[2];
            dx * dx + dy * dy + dz * dz <= despawn_r2
        });
        self.entities = ents;

        // --- Etkileri oyuncuya uygula ---
        for hit in hits {
            if hit.damage > 0.0 && self.game_mode != GameMode::Creative {
                self.player_state.take_damage(hit.damage);
            }
            // Yatay itme input tarafından ezilmesin diye knockback_velocity'ye gider.
            self.knockback_velocity.x += hit.knockback[0];
            self.knockback_velocity.y += hit.knockback[1];
            let kz = hit.knockback[2];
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

        // --- Cursed Taint: çevreyi kirlet (dünya yazımı + remesh) ---
        for (cx, cy, cz) in corrupt_at {
            self.corrupt_around(cx, cy, cz, 3);
        }

        // --- Cursed Taint ölünce değerli ganimet düşür (v0.1.9 item entity) ---
        for (cx, cy, cz) in loot_at {
            self.spawn_drop(cx, cy, cz, 9, 2); // Işık Taşı ×2
        }
    }

    /// Karada, oyuncudan belirli uzaklıkta rastgele bir noktada bir Echo doğurur.
    /// Yüklü olmayan chunk'larda tüm bloklar 0 döndüğü için zemin bulunamaz → doğmaz.
    /// Ortama göre uygun bir varlık doğurur: derin suda Abyssal Snare, karada
    /// çoğunlukla Echo (ara sıra Cursed Taint). Yüklü olmayan chunk'larda tüm
    /// bloklar 0 döndüğü için zemin bulunamaz → doğmaz.
    fn try_spawn_entity(&mut self) {
        if self.entities.len() >= 12 { return; } // küresel üst sınır

        // Taint sayısını sınırla: gezindikleri için fazlası tüm dünyayı kirletir
        let taint_count = self.entities.iter()
            .filter(|e| e.entity_type == EntityType::CursedTaint)
            .count();

        let p = match self.camera_pos {
            Some(p) => p,
            None => return,
        };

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
                            budget -= 1;
                        }
                    }
                }
            }
        }
    }

    /// Oyuncu sol tıkladığında bakış konisindeki yakın bir varlığa vurur.
    fn try_attack_entity(&mut self) {
        let (cam_pos, cam_front) = match (self.camera_pos, self.camera_front) {
            (Some(p), Some(f)) => (p, f),
            _ => return,
        };
        let fl = (cam_front.x * cam_front.x + cam_front.y * cam_front.y + cam_front.z * cam_front.z)
            .sqrt()
            .max(1e-6);

        let dmg = match self.inventory.get_selected_block_id() {
            47 => 6.0,        // Çakmak Taşı Kılıcı
            113 | 114 => 3.0, // Balta / Kazma
            _ => 2.0,         // Çıplak el
        };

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

        if let Some((i, _)) = best {
            let e = &mut self.entities[i];
            e.health -= dmg;
            e.on_damage();
            if let Some(audio) = &self.audio_engine {
                audio.play_sound("sounds/break.ogg");
            }
        }
    }

    /// Model-pipeline varlıklarının (Echo/Snare/Taint) mesh'ini üretir. Skin'li kutu
    /// modeller; model dinamik buffer'ına yüklenir.
    fn build_entity_models_mesh(&self) -> (Vec<Vertex>, Vec<u32>) {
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
                        light,
                        false,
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
                        yaw, 0.0, 0.0, 0.0, light, false,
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
                        yaw, 0.0, 0.0, 0.0, light, false,
                        &mut verts, &mut indices,
                    );
                }
            }
        }
        (verts, indices)
    }

    /// Gövde yaw'ını her karede günceller: hareket/aksiyonda bakışa/harekete döner,
    /// boşta sabit kalır (dönünce omuz görünür); ama her zaman canlı bakıştan en fazla
    /// `max` sapacak şekilde SERT kelepçelenir → 180° sarması (flick) ve tick titremesi olmaz.
    fn update_body_yaw(&mut self, dt: f32) {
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
    fn append_player_model(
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
        let foot = [
            eye.x - c * back,
            eye.y - s * back,
            eye.z - crate::models::PLAYER_EYE_HEIGHT,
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
            light,
            hide_head,
            verts,
            indices,
        );
    }

    /// 3. şahıs kamerası için göz noktasından geriye güvenli mesafe (duvara girmesin).
    fn third_person_dist(&self, eye: cgmath::Point3<f32>, front: Vector3<f32>) -> f32 {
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
        light: f32,
        skip_head: bool,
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
                corners[i] = [pos[0] + rx, pos[1] + ry, pos[2] + lz];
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

        if let Some(chunk_data) = self.chunk_cache.get_mut(&(chunk_x, chunk_y, chunk_z)) {
            let block_index = (local_z * 256) + (local_y * 16) + local_x;
            
            // Mevcut veriyi temizle (sadece ID kısmını 0-255) ve yeni ID'yi ekle
            chunk_data[block_index as usize] = (chunk_data[block_index as usize] & 0xFFFFFF00) | (block_id as u32 & 0xFF);
            
            // Mesh'in yeniden örülmesi için işarete al
            self.invalidate_mesh_cache_for_block(
                chunk_x, chunk_y, chunk_z,
                local_x, local_y, local_z
            );
            self.mesh_dirty = true;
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
                
                let block_id = self.get_block_from_cache(nx.div_euclid(16), ny.div_euclid(16), nz.div_euclid(16), nx.rem_euclid(16), ny.rem_euclid(16), nz.rem_euclid(16));
                let is_transparent = block_id == 0 || block_id == 6 || block_id == 7 || block_id == 8 || block_id == 15 || block_id == 40 || block_id == 41 || block_id == 42 || (block_id >= 26 && block_id <= 32) || (block_id >= 100 && block_id <= 106) || (block_id >= 43 && block_id <= 52);
                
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
                
                let block_id = self.get_block_from_cache(nx.div_euclid(16), ny.div_euclid(16), nz.div_euclid(16), nx.rem_euclid(16), ny.rem_euclid(16), nz.rem_euclid(16));
                
                let is_transparent = block_id == 0 || block_id == 6 || block_id == 7 || block_id == 8 || block_id == 15 || block_id == 40 || block_id == 41 || block_id == 42 || (block_id >= 26 && block_id <= 32) || (block_id >= 100 && block_id <= 106) || (block_id >= 43 && block_id <= 52);
                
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
                
                let block_id = self.get_block_from_cache(nx.div_euclid(16), ny.div_euclid(16), nz.div_euclid(16), nx.rem_euclid(16), ny.rem_euclid(16), nz.rem_euclid(16));
                let is_transparent = block_id == 0 || block_id == 6 || block_id == 7 || block_id == 8 || block_id == 15 || block_id == 40 || block_id == 41 || block_id == 42 || (block_id >= 26 && block_id <= 32) || (block_id >= 100 && block_id <= 106) || (block_id >= 43 && block_id <= 52);
                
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

    fn get_block_global(&self, x: i32, y: i32, z: i32) -> u32 {
        let chunk_x = (x as f32 / 16.0).floor() as i32;
        let chunk_y = (y as f32 / 16.0).floor() as i32;
        let chunk_z = (z as f32 / 16.0).floor() as i32;
        let local_x = x.rem_euclid(16);
        let local_y = y.rem_euclid(16);
        let local_z = z.rem_euclid(16);
        self.get_block_type(chunk_x, chunk_y, chunk_z, local_x, local_y, local_z)
    }

    fn get_water_level(block_type: u32) -> i32 {
        if block_type == 6 {
            7
        } else if block_type >= 100 && block_type <= 106 {
            (block_type - 100) as i32
        } else {
            -1
        }
    }

    fn set_block(&mut self, x: i32, y: i32, z: i32, block_type: u32) {
        let chunk_x = (x as f32 / 16.0).floor() as i32;
        let chunk_y = (y as f32 / 16.0).floor() as i32;
        let chunk_z = (z as f32 / 16.0).floor() as i32;
        let local_x = x.rem_euclid(16);
        let local_y = y.rem_euclid(16);
        let local_z = z.rem_euclid(16);

        if let Some(chunk_data) = self.chunk_cache.get_mut(&(chunk_x, chunk_y, chunk_z)) {
            let block_index = (local_z * 256) + (local_y * 16) + local_x;
            
            chunk_data[block_index as usize] = (chunk_data[block_index as usize] & 0xFFFFFF00) | (block_type as u32 & 0xFF);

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
    }

    fn queue_block_update(&mut self, x: i32, y: i32, z: i32) {
        if !self.block_update_queue.contains(&(x, y, z)) {
            self.block_update_queue.push_back((x, y, z));
        }
    }

    fn queue_surrounding_blocks(&mut self, x: i32, y: i32, z: i32) {
        self.queue_block_update(x, y, z);
        self.queue_block_update(x + 1, y, z);
        self.queue_block_update(x - 1, y, z);
        self.queue_block_update(x, y + 1, z);
        self.queue_block_update(x, y - 1, z);
        self.queue_block_update(x, y, z + 1);
        self.queue_block_update(x, y, z - 1);
    }

    fn process_block_ticks(&mut self) {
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

    fn update_physics(&mut self, delta_time: f32) {
        if self.game_mode == GameMode::Creative {
            self.player_state.health = 20.0;
            self.player_state.hunger = 100.0;
            self.player_state.oxygen = 20.0;
        }

        if self.player_state.is_dead() {
            println!("💀 Oyuncu öldü! Yeniden doğuluyor...");
            // Eşyaları öldüğün yere düşür, sonra envanteri boşalt
            if let Some(death_pos) = self.camera_pos {
                let mut to_drop: Vec<(u32, u32)> = Vec::new();
                for slot in self.inventory.slots.iter().chain(self.inventory.main.iter()) {
                    if let Some(item) = slot {
                        to_drop.push((item.block_id, item.count));
                    }
                }
                for (i, (bid, cnt)) in to_drop.into_iter().enumerate() {
                    let ang = i as f32 * 1.3;
                    self.dropped_items.push(DroppedItem {
                        x: death_pos.x + ang.cos() * 0.5,
                        y: death_pos.y + ang.sin() * 0.5,
                        z: death_pos.z - 0.5,
                        vx: ang.cos() * 1.5,
                        vy: ang.sin() * 1.5,
                        vz: 2.0,
                        block_id: bid,
                        count: cnt,
                        age: 0.0,
                    });
                }
                self.inventory.slots = [None; 10];
                self.inventory.main = [None; 30];
            }
            self.player_state.health = 20.0;
            self.player_state.hunger = 100.0;
            self.player_state.oxygen = 20.0;
            self.player_state.body_temperature = 37.0;
            self.camera_pos = Some(self.find_spawn());
            self.yaw = 0.0;
            self.pitch = 0.0;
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
                    // Düşme Hasarı (Fall Damage)
                    if self.player_velocity.z < -22.0 {
                        let damage = ((self.player_velocity.z.abs() - 22.0) * 0.8) as f32;
                        self.player_state.take_damage(damage);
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
            let pick_x = cam_pos.x;
            let pick_y = cam_pos.y;
            let pick_z = cam_pos.z - 0.9; // oyuncu gövde ortasına yakın nokta
            let mut di = 0;
            while di < self.dropped_items.len() {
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
                // Yatay atış hareketi (Q ile atılınca) — sürtünmeyle söner
                let (ix, iy, iz, ivx, ivy, ivz) = {
                    let it = &self.dropped_items[di];
                    (it.x, it.y, it.z, it.vx, it.vy, it.vz)
                };
                let nx = ix + ivx * delta_time;
                let ny = iy + ivy * delta_time;
                self.dropped_items[di].x = nx;
                self.dropped_items[di].y = ny;
                self.dropped_items[di].vx = ivx * 0.96; // daha az sürtünme → daha uzağa süzülür
                self.dropped_items[di].vy = ivy * 0.96;
                // Yerçekimi + zemine oturma
                let cell_z = (iz - 0.15).floor() as i32;
                let below = self.get_block_at(nx.floor() as i32, ny.floor() as i32, cell_z);
                if below != 0 && below != 6 && ivz <= 0.0 {
                    self.dropped_items[di].z = cell_z as f32 + 1.15;
                    self.dropped_items[di].vz = 0.0;
                } else {
                    let nvz = ivz - 18.0 * delta_time;
                    self.dropped_items[di].vz = nvz;
                    self.dropped_items[di].z = iz + nvz * delta_time;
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
                        self.inventory.add_item(bid, cnt);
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
            let chunk_x = x.div_euclid(16);
            let chunk_y = y.div_euclid(16);
            let chunk_z = z.div_euclid(16);
            if let Some(chunk_data) = self.chunk_cache.get_mut(&(chunk_x, chunk_y, chunk_z)) {
                let local_x = x.rem_euclid(16);
                let local_y = y.rem_euclid(16);
                let local_z = z.rem_euclid(16);
                let block_index = (local_z * 256) + (local_y * 16) + local_x;
                chunk_data[block_index as usize] = (chunk_data[block_index as usize] & 0xFFFFFF00) | (block_id as u32 & 0xFF);
                self.invalidate_mesh_cache_for_block(chunk_x, chunk_y, chunk_z, local_x, local_y, local_z);
            }
            self.mesh_dirty = true;
            self.queue_surrounding_blocks(x, y, z);
            self.evaluate_and_propagate_support(x, y, z);
        }

        self.camera_pos = Some(cam_pos);
    }

    pub fn recreate_swapchain(&mut self) {
        println!("recreate_swapchain ÇAĞRILDI!");
        let (width, height) = {
            let size = self.window.as_ref().unwrap().inner_size();
            (size.width, size.height)
        };

        if width == 0 || height == 0 {
            self.window_resized = true; // Tekrar denenmesi için işaretle
            return;
        }

        unsafe {
            let device = self.device.as_ref().unwrap();
            device.device_wait_idle().unwrap();

            // 1. Eski Framebuffer'ları Yok Et
            for &framebuffer in &self.framebuffers {
                device.destroy_framebuffer(framebuffer, None);
            }
            self.framebuffers.clear();

            // 2. Eski Depth Buffer'ı Yok Et
            if let Some(view) = self.depth_image_view {
                device.destroy_image_view(view, None);
            }
            if let Some(image) = self.depth_image {
                device.destroy_image(image, None);
            }
            if let Some(mem) = self.depth_image_memory {
                device.free_memory(mem, None);
            }

            // 3. Eski Image View'ları Yok Et
            for &view in &self.swapchain_image_views {
                device.destroy_image_view(view, None);
            }
            self.swapchain_image_views.clear();

            // 4. Yeni Swapchain Oluştur
            let surface_loader = self.surface_loader.as_ref().unwrap();
            let surface = self.surface.unwrap();
            let physical_device = self.physical_device.unwrap();
            let swapchain_loader = self.swapchain_loader.as_ref().unwrap();

            let surface_capabilities = surface_loader
                .get_physical_device_surface_capabilities(physical_device, surface)
                .unwrap();

            let mut extent = vk::Extent2D { width, height };
            if surface_capabilities.current_extent.width != std::u32::MAX {
                extent = surface_capabilities.current_extent;
            } else {
                extent.width = extent.width.clamp(
                    surface_capabilities.min_image_extent.width,
                    surface_capabilities.max_image_extent.width,
                );
                extent.height = extent.height.clamp(
                    surface_capabilities.min_image_extent.height,
                    surface_capabilities.max_image_extent.height,
                );
            }

            let min_image_count = surface_capabilities.min_image_count + 1;
            let image_count = if surface_capabilities.max_image_count > 0
                && min_image_count > surface_capabilities.max_image_count
            {
                surface_capabilities.max_image_count
            } else {
                min_image_count
            };

            // Present mode: init ile AYNI seçim (MAILBOX varsa, yoksa FIFO). Önceden
            // koşulsuz MAILBOX zorlanıyordu; MAILBOX'ı DESTEKLEMEYEN sürücülerde (bazı
            // AMD/Intel) bu, init'tekinden farklı görüntü sayısı yaratıp per-image
            // dizileri (uniform/descriptor/...) aşıyordu → "index out of bounds" çökmesi.
            let present_modes = surface_loader
                .get_physical_device_surface_present_modes(physical_device, surface)
                .unwrap_or_default();
            let present_mode = present_modes
                .iter()
                .copied()
                .find(|&m| m == vk::PresentModeKHR::MAILBOX)
                .unwrap_or(vk::PresentModeKHR::FIFO);

            let swapchain_create_info = vk::SwapchainCreateInfoKHR::default()
                .surface(surface)
                .min_image_count(image_count)
                .image_format(vk::Format::B8G8R8A8_SRGB)
                .image_color_space(vk::ColorSpaceKHR::SRGB_NONLINEAR)
                .image_extent(extent)
                .image_array_layers(1)
                .image_usage(vk::ImageUsageFlags::COLOR_ATTACHMENT)
                .image_sharing_mode(vk::SharingMode::EXCLUSIVE)
                .pre_transform(surface_capabilities.current_transform)
                .composite_alpha(vk::CompositeAlphaFlagsKHR::OPAQUE)
                .present_mode(present_mode)
                .clipped(true)
                .old_swapchain(self.swapchain.unwrap());

            let new_swapchain = swapchain_loader
                .create_swapchain(&swapchain_create_info, None)
                .expect("Yeni Swapchain oluşturulamadı!");

            swapchain_loader.destroy_swapchain(self.swapchain.unwrap(), None);
            self.swapchain = Some(new_swapchain);
            self.swapchain_extent = Some(extent);

            self.swapchain_images = swapchain_loader
                .get_swapchain_images(new_swapchain)
                .unwrap();

            for &image in &self.swapchain_images {
                let create_info = vk::ImageViewCreateInfo::default()
                    .image(image)
                    .view_type(vk::ImageViewType::TYPE_2D)
                    .format(vk::Format::B8G8R8A8_SRGB)
                    .components(vk::ComponentMapping {
                        r: vk::ComponentSwizzle::IDENTITY,
                        g: vk::ComponentSwizzle::IDENTITY,
                        b: vk::ComponentSwizzle::IDENTITY,
                        a: vk::ComponentSwizzle::IDENTITY,
                    })
                    .subresource_range(vk::ImageSubresourceRange {
                        aspect_mask: vk::ImageAspectFlags::COLOR,
                        base_mip_level: 0,
                        level_count: 1,
                        base_array_layer: 0,
                        layer_count: 1,
                    });

                let image_view = device.create_image_view(&create_info, None).unwrap();
                self.swapchain_image_views.push(image_view);
            }

            use crate::vulkan::helpers::create_image;
            let instance = self.instance.as_ref().unwrap();
            let depth_format = vk::Format::D32_SFLOAT;
            let (depth_image, depth_image_memory) = create_image(
                instance,
                device,
                physical_device,
                extent.width,
                extent.height,
                depth_format,
                vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT,
            );

            let depth_image_view_info = vk::ImageViewCreateInfo::default()
                .image(depth_image)
                .view_type(vk::ImageViewType::TYPE_2D)
                .format(depth_format)
                .subresource_range(vk::ImageSubresourceRange {
                    aspect_mask: vk::ImageAspectFlags::DEPTH,
                    base_mip_level: 0,
                    level_count: 1,
                    base_array_layer: 0,
                    layer_count: 1,
                });
            let depth_image_view = device
                .create_image_view(&depth_image_view_info, None)
                .unwrap();
            self.depth_image = Some(depth_image);
            self.depth_image_memory = Some(depth_image_memory);
            self.depth_image_view = Some(depth_image_view);

            for &image_view in &self.swapchain_image_views {
                let attachments = [image_view, depth_image_view];
                let framebuffer_info = vk::FramebufferCreateInfo::default()
                    .render_pass(self.render_pass.unwrap())
                    .attachments(&attachments)
                    .width(extent.width)
                    .height(extent.height)
                    .layers(1);

                let framebuffer = device.create_framebuffer(&framebuffer_info, None).unwrap();
                self.framebuffers.push(framebuffer);
            }
        }
    }
}

impl ApplicationHandler for VoxelEngineApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_none() {
            let window_attributes = Window::default_attributes()
                .with_title("Project M - Alpha v0.2")
                .with_inner_size(winit::dpi::LogicalSize::new(1280.0, 720.0));

            let window = event_loop
                .create_window(window_attributes)
                .expect("Pencere oluşturulamadı!");

            // === VULKAN BAŞLANGIÇ ===

            // 1. Vulkan kütüphanesini dinamik olarak yüklüyoruz
            let entry = unsafe {
                ash::Entry::load().expect("Vulkan kütüphanesi yüklenemedi! Sürücüler güncel mi?")
            };

            // 2. Motorumuzun kimlik kartını (Application Info) hazırlıyoruz
            // Vulkan, C tabanlı bir API olduğu için string'leri CString'e çevirmemiz gerekiyor.
            let app_name = CString::new("Voxel Engine").unwrap();
            let engine_name = CString::new("No Engine").unwrap();

            let app_info = vk::ApplicationInfo::default()
                .application_name(&app_name)
                .application_version(vk::make_api_version(0, 1, 0, 0))
                .engine_name(&engine_name)
                .engine_version(vk::make_api_version(0, 1, 0, 0))
                .api_version(vk::API_VERSION_1_3); // En güncel sürümlerden birini hedefliyoruz

            // 3. winit'in oluşturduğu pencere ile Vulkan'ın konuşabilmesi için işletim sisteminden
            // (Windows/Linux) gereken eklentilerin listesini çekiyoruz.
            let display_handle = event_loop
                .display_handle()
                .expect("Display handle alınamadı!")
                .as_raw();
            let required_extensions = ash_window::enumerate_required_extensions(display_handle)
                .expect("Gerekli Vulkan eklentileri bulunamadı!");

            // 4. Instance yaratma ayarlarını paketliyoruz
            let create_info = vk::InstanceCreateInfo::default()
                .application_info(&app_info)
                .enabled_extension_names(required_extensions);

            // 5. Ve nihayet... Sürücüye komutu gönderip Instance'ı yaratıyoruz!
            // Vulkan'da nesne yaratmak her zaman 'unsafe' bir işlemdir çünkü kontrol tamamen bizdedir.
            let instance = unsafe {
                entry
                    .create_instance(&create_info, None)
                    .expect("Vulkan Instance oluşturulamadı!")
            };

            println!("Vulkan Instance başarıyla ayağa kalktı! Sürücüyle el sıkışıldı.");

            // === VULKAN SURFACE (YÜZEY) OLUŞTURMA ===

            // winit penceresinin Windows 11'deki fiziksel adreslerini (Handle) alıyoruz
            let display_handle = window
                .display_handle()
                .expect("Display handle alınamadı!")
                .as_raw();
            let window_handle = window
                .window_handle()
                .expect("Window handle alınamadı!")
                .as_raw();

            let surface = unsafe {
                ash_window::create_surface(&entry, &instance, display_handle, window_handle, None)
                    .expect("Vulkan Surface oluşturulamadı!")
            };

            // Surface üzerindeki işlemleri (format sorgulama vs.) yapabilmek için gerekli aracı yükleyici
            let surface_loader = ash::khr::surface::Instance::new(&entry, &instance);

            println!("Vulkan Surface (Köprü) başarıyla kuruldu!");

            // === DONANIM TARAMA VE SEÇİMİ ===

            // Sistemdeki Vulkan destekli tüm fiziksel cihazları (GPU'ları) çekiyoruz
            let physical_devices = unsafe {
                instance
                    .enumerate_physical_devices()
                    .expect("Fiziksel cihazlar bulunamadı!")
            };

            let mut chosen_device = vk::PhysicalDevice::null();

            println!("\nSistemdeki Ekran Kartları Taranıyor...");
            for &device in &physical_devices {
                // Cihazın özelliklerini (adını, tipini, limitlerini) donanımdan sorguluyoruz
                let properties = unsafe { instance.get_physical_device_properties(device) };

                // C tabanlı donanım ismini, Rust'ın okuyabileceği formata çeviriyoruz
                let device_name =
                    unsafe { std::ffi::CStr::from_ptr(properties.device_name.as_ptr()) }
                        .to_str()
                        .unwrap_or("Bilinmeyen Cihaz");

                let device_type = properties.device_type;
                println!("- Bulunan: {} (Tip: {:?})", device_name, device_type);

                // Motorumuz için her zaman Harici (Discrete) GPU'yu önceliklendiriyoruz
                if device_type == vk::PhysicalDeviceType::DISCRETE_GPU {
                    chosen_device = device;
                }
            }

            // Eğer sistemde sadece işlemci içi (Integrated) GPU varsa mecbur onu seçeceğiz
            if chosen_device == vk::PhysicalDevice::null() && !physical_devices.is_empty() {
                chosen_device = physical_devices[0];
            }

            let chosen_properties =
                unsafe { instance.get_physical_device_properties(chosen_device) };
            let chosen_name =
                unsafe { std::ffi::CStr::from_ptr(chosen_properties.device_name.as_ptr()) }
                    .to_str()
                    .unwrap();

            println!(">>> Motor İçin Seçilen Donanım: {}\n", chosen_name);

            // === KUYRUKLARI BULMA VE MANTIKSAL CİHAZ YARATMA ===

            // 1. Seçilen ekran kartının hangi kuyruk ailelerine sahip olduğunu öğreniyoruz
            let queue_families =
                unsafe { instance.get_physical_device_queue_family_properties(chosen_device) };

            let mut graphics_queue_index = None;
            for (index, info) in queue_families.iter().enumerate() {
                // Grafik işlemlerini destekleyen ilk kuyruğu buluyoruz
                if info.queue_flags.contains(vk::QueueFlags::GRAPHICS) {
                    graphics_queue_index = Some(index as u32);
                    break;
                }
            }

            let graphics_queue_index =
                graphics_queue_index.expect("Bu ekran kartında grafik kuyruğu bulunamadı!");
            println!(
                "Grafik Kuyruğu (Queue Family Index) Bulundu: {}",
                graphics_queue_index
            );

            // 2. Mantıksal cihazı yaratırken sürücüye vereceğimiz kuyruk ayarları
            let queue_priorities = [1.0]; // Kuyruğun önceliği (0.0 ile 1.0 arası)
            let queue_create_info = vk::DeviceQueueCreateInfo::default()
                .queue_family_index(graphics_queue_index)
                .queue_priorities(&queue_priorities);
            let queue_create_infos = [queue_create_info];

            // 3. Ekrana çizim yapacağımız için "Swapchain" (Takas Zinciri) eklentisini talep ediyoruz
            // YENİ GÜNCEL KULLANIM: ash::khr::swapchain
            let device_extension_names_raw = [ash::khr::swapchain::NAME.as_ptr()];

            // 4. Şimdilik ekran kartından özel bir donanım yeteneği (örneğin geometri shader) istemiyoruz
            // YENİ: Multi-Draw Indirect özelliğini aktif ediyoruz
            let features = vk::PhysicalDeviceFeatures::default().multi_draw_indirect(true);

            let device_create_info = vk::DeviceCreateInfo::default()
                .queue_create_infos(&queue_create_infos)
                .enabled_extension_names(&device_extension_names_raw)
                .enabled_features(&features);

            // 5. Mantıksal cihazı yaratıyoruz!
            let device = unsafe {
                instance
                    .create_device(chosen_device, &device_create_info, None)
                    .expect("Mantıksal cihaz oluşturulamadı!")
            };

            println!("Mantıksal Cihaz (Logical Device) başarıyla oluşturuldu!");

            // ===================================================

            // === SWAPCHAIN (TAKAS ZİNCİRİ) OLUŞTURMA ===

            // 1. Surface Yeteneklerini ve Formatlarını Sorgulama
            let surface_capabilities = unsafe {
                surface_loader
                    .get_physical_device_surface_capabilities(chosen_device, surface)
                    .expect("Surface yetenekleri alınamadı!")
            };

            let surface_formats = unsafe {
                surface_loader
                    .get_physical_device_surface_formats(chosen_device, surface)
                    .expect("Surface formatları alınamadı!")
            };

            let present_modes = unsafe {
                surface_loader
                    .get_physical_device_surface_present_modes(chosen_device, surface)
                    .expect("Sunum modları alınamadı!")
            };

            // 2. Renk Formatı: En standart 32-bit renk uzayını (SRGB) arıyoruz
            let format = surface_formats
                .iter()
                .find(|f| {
                    f.format == vk::Format::B8G8R8A8_SRGB
                        && f.color_space == vk::ColorSpaceKHR::SRGB_NONLINEAR
                })
                .unwrap_or(&surface_formats[0]);

            // 3. Sunum Modu: Minimum gecikme için önce MAILBOX arıyoruz, yoksa standart FIFO'ya dönüyoruz
            let present_mode = present_modes
                .iter()
                .cloned()
                .find(|&mode| mode == vk::PresentModeKHR::MAILBOX)
                .unwrap_or(vk::PresentModeKHR::FIFO);

            // 4. Çözünürlük ve Görüntü Sayısı (Buffer Sayısı)
            let extent = surface_capabilities.current_extent; // Pencerenin anlık boyutları

            // Çökmeyi önlemek için güvenli bir buffer sayısı belirliyoruz (Minimum + 1)
            let mut image_count = surface_capabilities.min_image_count + 1;
            if surface_capabilities.max_image_count > 0
                && image_count > surface_capabilities.max_image_count
            {
                image_count = surface_capabilities.max_image_count;
            }

            // 5. Swapchain'in paketlenmesi
            let swapchain_create_info = vk::SwapchainCreateInfoKHR::default()
                .surface(surface)
                .min_image_count(image_count)
                .image_format(format.format)
                .image_color_space(format.color_space)
                .image_extent(extent)
                .image_array_layers(1)
                .image_usage(vk::ImageUsageFlags::COLOR_ATTACHMENT) // Buraya renk çizeceğiz
                .image_sharing_mode(vk::SharingMode::EXCLUSIVE) // Sadece grafik kuyruğu kullanacak
                .pre_transform(surface_capabilities.current_transform)
                .composite_alpha(vk::CompositeAlphaFlagsKHR::OPAQUE) // Pencere saydam olmasın
                .present_mode(present_mode)
                .clipped(true); // Başka bir pencere motorun üstünü kapatırsa o pikselleri çizmeyi bırak

            // Swapchain_loader device seviyesinde çalışır, khr modülünden çağırılır
            let swapchain_loader = ash::khr::swapchain::Device::new(&instance, &device);

            let swapchain = unsafe {
                swapchain_loader
                    .create_swapchain(&swapchain_create_info, None)
                    .expect("Swapchain oluşturulamadı!")
            };

            println!(
                "Swapchain başarıyla kuruldu! (Hedeflenen Mod: {:?})",
                present_mode
            );

            // === IMAGE VIEWS OLUŞTURMA ===

            // 1. Swapchain'in bizim için arka planda yarattığı ham resimleri (Images) çekiyoruz
            let swapchain_images = unsafe {
                swapchain_loader
                    .get_swapchain_images(swapchain)
                    .expect("Swapchain resimleri alınamadı!")
            };

            let mut swapchain_image_views = Vec::new();

            // 2. Her bir resim için bir Image View oluşturuyoruz
            for &image in &swapchain_images {
                let create_info = vk::ImageViewCreateInfo::default()
                    .image(image)
                    .view_type(vk::ImageViewType::TYPE_2D) // 2 Boyutlu standart bir resim
                    .format(format.format) // Swapchain'i kurarken seçtiğimiz SRGB renk formatı
                    // Renk kanallarının yerini değiştirmek istemiyoruz (Kırmızı kırmızı kalsın)
                    .components(vk::ComponentMapping {
                        r: vk::ComponentSwizzle::IDENTITY,
                        g: vk::ComponentSwizzle::IDENTITY,
                        b: vk::ComponentSwizzle::IDENTITY,
                        a: vk::ComponentSwizzle::IDENTITY,
                    })
                    // Resmin hangi kısmına çizim yapacağımızı belirtiyoruz (Renk katmanı, tek seviye)
                    .subresource_range(vk::ImageSubresourceRange {
                        aspect_mask: vk::ImageAspectFlags::COLOR,
                        base_mip_level: 0,
                        level_count: 1,
                        base_array_layer: 0,
                        layer_count: 1,
                    });

                let image_view = unsafe {
                    device
                        .create_image_view(&create_info, None)
                        .expect("Image View oluşturulamadı!")
                };
                swapchain_image_views.push(image_view);
            }

            println!(
                "{} adet Swapchain Image View başarıyla oluşturuldu!",
                swapchain_image_views.len()
            );

            // === RENDER PASS (ÇİZİM TASLAĞI) OLUŞTURMA ===

            // 1. Renk Eklentisi (Color Attachment) Tanımı
            let color_attachment = vk::AttachmentDescription::default()
                .format(format.format) // Swapchain'deki resimlerle aynı formatı kullan
                .samples(vk::SampleCountFlags::TYPE_1) // Kenar yumuşatma (MSAA) şimdilik kapalı
                .load_op(vk::AttachmentLoadOp::CLEAR) // Çizime başlamadan önce ekranı temizle (Siyah yap)
                .store_op(vk::AttachmentStoreOp::STORE) // Çizim bitince resmi monitöre göndermek için sakla
                .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
                .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
                .initial_layout(vk::ImageLayout::UNDEFINED) // Çizim başlarken resmin eski hali umurumuzda değil
                .final_layout(vk::ImageLayout::PRESENT_SRC_KHR); // Çizim bitince resim "Sunum" formatına geçsin

            // YENİ: Derinlik Eklentisi (Siyah-Beyaz derinlik haritası)
            let depth_attachment = vk::AttachmentDescription::default()
                .format(vk::Format::D32_SFLOAT) // 32-bit küsuratlı derinlik formatı
                .samples(vk::SampleCountFlags::TYPE_1)
                .load_op(vk::AttachmentLoadOp::CLEAR) // Her karede derinliği sıfırla (temizle)
                .store_op(vk::AttachmentStoreOp::DONT_CARE) // Çizim bitince RAM'de tutmaya gerek yok
                .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
                .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
                .initial_layout(vk::ImageLayout::UNDEFINED)
                .final_layout(vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL);

            let color_attachment_ref = vk::AttachmentReference::default()
                .attachment(0)
                .layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL);

            // YENİ: Derinlik Referansı (1. İndeks)
            let depth_attachment_ref = vk::AttachmentReference::default()
                .attachment(1)
                .layout(vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL);

            let color_attachments = [color_attachment_ref];
            let subpass = vk::SubpassDescription::default()
                .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
                .color_attachments(&color_attachments)
                .depth_stencil_attachment(&depth_attachment_ref); // Subpass'e derinliği bağladık!

            // 4. Senkronizasyon (Subpass Dependency)
            // Çizime başlamadan önce resmin Swapchain tarafından hazır edildiğinden emin oluyoruz
            let dependency = vk::SubpassDependency::default()
                .src_subpass(vk::SUBPASS_EXTERNAL)
                .dst_subpass(0)
                .src_stage_mask(
                    vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
                        | vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS,
                )
                .src_access_mask(vk::AccessFlags::empty())
                .dst_stage_mask(
                    vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
                        | vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS,
                )
                .dst_access_mask(
                    vk::AccessFlags::COLOR_ATTACHMENT_WRITE
                        | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE,
                );

            // 5. Render Pass'i Paketleme ve Sürücüye Gönderme
            let attachments = [color_attachment, depth_attachment];
            let subpasses = [subpass];
            let dependencies = [dependency];

            let render_pass_info = vk::RenderPassCreateInfo::default()
                .attachments(&attachments)
                .subpasses(&subpasses)
                .dependencies(&dependencies);

            let render_pass = unsafe {
                device
                    .create_render_pass(&render_pass_info, None)
                    .expect("Render Pass oluşturulamadı!")
            };

            println!("Render Pass (Çizim Taslağı) başarıyla oluşturuldu!");
            // ============================================

            // === DESCRIPTOR SET LAYOUT (UBO VE DOKU TASLAĞI) OLUŞTURMA ===
            let ubo_layout_binding = vk::DescriptorSetLayoutBinding::default()
                .binding(0)
                .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
                .descriptor_count(1)
                // DİKKAT: Buradaki sadece VERTEX olan izne, FRAGMENT iznini de ekliyoruz!
                .stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT);

            // YENİ: Doku Okuyucusu (Binding 1)
            let sampler_layout_binding = vk::DescriptorSetLayoutBinding::default()
                .binding(1)
                .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::FRAGMENT); // Doku pikselleri (Fragment) boyar!

            // FONT Doku Okuyucusu (Binding 2)
            let font_sampler_layout_binding = vk::DescriptorSetLayoutBinding::default()
                .binding(2)
                .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::FRAGMENT);

            // MODEL SKIN Doku Okuyucusu (Binding 3) — v0.3.0
            let model_sampler_layout_binding = vk::DescriptorSetLayoutBinding::default()
                .binding(3)
                .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::FRAGMENT);

            let bindings = [ubo_layout_binding, sampler_layout_binding, font_sampler_layout_binding, model_sampler_layout_binding];
            let layout_info = vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings);

            let descriptor_set_layout = unsafe {
                device
                    .create_descriptor_set_layout(&layout_info, None)
                    .expect("Descriptor Set Layout oluşturulamadı!")
            };

            // === GRAPHICS PIPELINE (GRAFİK BORU HATTI) OLUŞTURMA ===

            // 1. Shader kodlarını .exe'nin içine gömüp GPU modüllerine çeviriyoruz
            // Not: ../ diyerek src klasöründen bir üst dizine çıkıp shaders klasörünü buluyoruz
            let vert_shader_code = include_bytes!("shaders/vert.spv");
            let frag_shader_code = include_bytes!("shaders/frag.spv");

            let vert_shader_module = create_shader_module(&device, vert_shader_code);
            let frag_shader_module = create_shader_module(&device, frag_shader_code);

            let main_function_name = std::ffi::CString::new("main").unwrap();

            let vert_shader_stage_info = vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::VERTEX)
                .module(vert_shader_module)
                .name(&main_function_name);

            let frag_shader_stage_info = vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::FRAGMENT)
                .module(frag_shader_module)
                .name(&main_function_name);

            let shader_stages = [vert_shader_stage_info, frag_shader_stage_info];

            // 2. Vertex Input: Veriler artık dışarıdan (Vertex Buffer'dan) gelecek!
            let binding_descriptions = [vk::VertexInputBindingDescription::default()
                .binding(0)
                .stride(std::mem::size_of::<Vertex>() as u32)
                .input_rate(vk::VertexInputRate::VERTEX)];

            let attribute_descriptions = [
                vk::VertexInputAttributeDescription::default() // Pozisyon [f32; 3]
                    .binding(0)
                    .location(0)
                    .format(vk::Format::R32G32B32_SFLOAT)
                    .offset(0),
                vk::VertexInputAttributeDescription::default() // UV Koordinatı [f32; 2]
                    .binding(0)
                    .location(1)
                    .format(vk::Format::R32G32_SFLOAT)
                    .offset(12),
                vk::VertexInputAttributeDescription::default() // isiklendirme (float)
                    .binding(0)
                    .location(2)
                    .format(vk::Format::R32_SFLOAT)
                    .offset(20),
            ];

            let vertex_input_info = vk::PipelineVertexInputStateCreateInfo::default()
                .vertex_binding_descriptions(&binding_descriptions)
                .vertex_attribute_descriptions(&attribute_descriptions);

            // 3. Input Assembly: Gelen noktaları neye çevireceğiz? (Üçgenlere)
            let input_assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
                .topology(vk::PrimitiveTopology::TRIANGLE_LIST)
                .primitive_restart_enable(false);

            // 4. Viewport (Kamera) ve Scissor (Kırpma Alanı)
            let viewport_state = vk::PipelineViewportStateCreateInfo::default()
                .viewport_count(1)
                .scissor_count(1);

            let dynamic_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
            let dynamic_state_info =
                vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic_states);

            // 5. Rasterizer: Çizilen o 3D uzaydaki sınırların içini piksellerle nasıl dolduracağız?
            let rasterizer = vk::PipelineRasterizationStateCreateInfo::default()
                .depth_clamp_enable(false)
                .rasterizer_discard_enable(false)
                .polygon_mode(vk::PolygonMode::FILL)
                .line_width(1.0)
                .cull_mode(vk::CullModeFlags::BACK)
                // DÜZELTME: Ekranı kamerada ters çevirdiğimiz için artık ön yüzeyimiz saat yönünün tersi!
                .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
                .depth_bias_enable(false);

            // 6. Multisampling: Kenar Yumuşatma (Performans için şimdilik kapalı tutuyoruz)
            let multisampling = vk::PipelineMultisampleStateCreateInfo::default()
                .sample_shading_enable(false)
                .rasterization_samples(vk::SampleCountFlags::TYPE_1);

            // 7. Color Blending: Alfa (Saydamlık) kanalı ve renk karışımları
            let color_blend_attachment = vk::PipelineColorBlendAttachmentState::default()
                .color_write_mask(vk::ColorComponentFlags::RGBA)
                .blend_enable(false);
            let attachments = [color_blend_attachment];

            let color_blending = vk::PipelineColorBlendStateCreateInfo::default()
                .logic_op_enable(false)
                .attachments(&attachments);

            // YENİ: Derinlik Testini (Z-Test) Aktif Et
            let depth_stencil = vk::PipelineDepthStencilStateCreateInfo::default()
                .depth_test_enable(true) // Pikselin derinliğini test et
                .depth_write_enable(true) // Kendi derinliğini Z-Buffer'a yaz
                .depth_compare_op(vk::CompareOp::LESS) // Eğer daha "küçükse" (kameraya yakınsa) çiz
                .depth_bounds_test_enable(false)
                .stencil_test_enable(false);

            // 8. Pipeline Layout: Artık UBO taslağımızı Pipeline'a bağlıyoruz!
            let set_layouts = [descriptor_set_layout];
            let pipeline_layout_info =
                vk::PipelineLayoutCreateInfo::default().set_layouts(&set_layouts);

            let pipeline_layout = unsafe {
                device
                    .create_pipeline_layout(&pipeline_layout_info, None)
                    .expect("Pipeline Layout oluşturulamadı!")
            };
            // 9. NİHAYET! Tüm bu kuralları birleştirip Ekran Kartı için Nihai Boru Hattını yaratıyoruz!
            let pipeline_info = vk::GraphicsPipelineCreateInfo::default()
                .stages(&shader_stages)
                .vertex_input_state(&vertex_input_info)
                .input_assembly_state(&input_assembly)
                .viewport_state(&viewport_state)
                .rasterization_state(&rasterizer)
                .multisample_state(&multisampling)
                .color_blend_state(&color_blending)
                .depth_stencil_state(&depth_stencil)
                .dynamic_state(&dynamic_state_info)
                .layout(pipeline_layout)
                .render_pass(render_pass)
                .subpass(0);

            let graphics_pipelines = unsafe {
                device
                    .create_graphics_pipelines(vk::PipelineCache::null(), &[pipeline_info], None)
                    .expect("Opaque Pipeline oluşturulamadı!")
            };
            let opaque_pipeline = graphics_pipelines[0];

            // === MODEL PIPELINE (kutu-yaratık / oyuncu) — v0.3.0 ===
            // Opaque ile aynı durum (BACK cull, CCW, derinlik test+yaz); fark sadece shader'lar
            // (skin'i binding 3'ten standart UV ile örnekler).
            let model_vert_code = include_bytes!("shaders/model_vert.spv");
            let model_frag_code = include_bytes!("shaders/model_frag.spv");
            let model_vert_module = create_shader_module(&device, model_vert_code);
            let model_frag_module = create_shader_module(&device, model_frag_code);
            let model_shader_stages = [
                vk::PipelineShaderStageCreateInfo::default()
                    .stage(vk::ShaderStageFlags::VERTEX)
                    .module(model_vert_module)
                    .name(&main_function_name),
                vk::PipelineShaderStageCreateInfo::default()
                    .stage(vk::ShaderStageFlags::FRAGMENT)
                    .module(model_frag_module)
                    .name(&main_function_name),
            ];
            let model_pipeline_info = vk::GraphicsPipelineCreateInfo::default()
                .stages(&model_shader_stages)
                .vertex_input_state(&vertex_input_info)
                .input_assembly_state(&input_assembly)
                .viewport_state(&viewport_state)
                .rasterization_state(&rasterizer)
                .multisample_state(&multisampling)
                .color_blend_state(&color_blending)
                .depth_stencil_state(&depth_stencil)
                .dynamic_state(&dynamic_state_info)
                .layout(pipeline_layout)
                .render_pass(render_pass)
                .subpass(0);
            let model_pipelines = unsafe {
                device
                    .create_graphics_pipelines(vk::PipelineCache::null(), &[model_pipeline_info], None)
                    .expect("Model Pipeline oluşturulamadı!")
            };
            let model_pipeline = model_pipelines[0];
            unsafe {
                device.destroy_shader_module(model_vert_module, None);
                device.destroy_shader_module(model_frag_module, None);
            }

            let mut transparent_blending = color_blend_attachment;
            transparent_blending.blend_enable = vk::TRUE;
            transparent_blending.src_color_blend_factor = vk::BlendFactor::SRC_ALPHA;
            transparent_blending.dst_color_blend_factor = vk::BlendFactor::ONE_MINUS_SRC_ALPHA;
            transparent_blending.color_blend_op = vk::BlendOp::ADD;
            transparent_blending.src_alpha_blend_factor = vk::BlendFactor::ONE;
            transparent_blending.dst_alpha_blend_factor = vk::BlendFactor::ZERO;
            transparent_blending.alpha_blend_op = vk::BlendOp::ADD;

            let transparent_attachments = [transparent_blending];
            let transparent_color_blending = vk::PipelineColorBlendStateCreateInfo::default()
                .logic_op_enable(false)
                .attachments(&transparent_attachments);

            let mut transparent_depth = depth_stencil;
            transparent_depth.depth_write_enable = vk::FALSE;

            let transparent_pipeline_info = vk::GraphicsPipelineCreateInfo::default()
                .stages(&shader_stages)
                .vertex_input_state(&vertex_input_info)
                .input_assembly_state(&input_assembly)
                .viewport_state(&viewport_state)
                .rasterization_state(&rasterizer)
                .multisample_state(&multisampling)
                .color_blend_state(&transparent_color_blending)
                .depth_stencil_state(&transparent_depth)
                .dynamic_state(&dynamic_state_info)
                .layout(pipeline_layout)
                .render_pass(render_pass)
                .subpass(0);

            let transparent_pipelines = unsafe {
                device
                    .create_graphics_pipelines(
                        vk::PipelineCache::null(),
                        &[transparent_pipeline_info],
                        None,
                    )
                    .expect("Transparent Pipeline oluşturulamadı!")
            };
            let transparent_pipeline = transparent_pipelines[0];

            // === UI PIPELINE OLUŞTURMA ===
            let ui_vert_code = include_bytes!("shaders/ui_vert.spv");
            let ui_frag_code = include_bytes!("shaders/ui_frag.spv"); // Updated for background
            let ui_vert_module = create_shader_module(&device, ui_vert_code);
            let ui_frag_module = create_shader_module(&device, ui_frag_code);
            let ui_vert_stage = vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::VERTEX)
                .module(ui_vert_module)
                .name(&main_function_name);
            let ui_frag_stage = vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::FRAGMENT)
                .module(ui_frag_module)
                .name(&main_function_name);
            let ui_shader_stages = [ui_vert_stage, ui_frag_stage];
            let empty_vertex_input = vk::PipelineVertexInputStateCreateInfo::default();

            let mut ui_depth = depth_stencil;
            ui_depth.depth_test_enable = vk::FALSE;
            ui_depth.depth_write_enable = vk::FALSE;

            let ui_pipeline_info = vk::GraphicsPipelineCreateInfo::default()
                .stages(&ui_shader_stages)
                .vertex_input_state(&empty_vertex_input)
                .input_assembly_state(&input_assembly)
                .viewport_state(&viewport_state)
                .rasterization_state(&rasterizer)
                .multisample_state(&multisampling)
                .color_blend_state(&transparent_color_blending)
                .depth_stencil_state(&ui_depth)
                .dynamic_state(&dynamic_state_info)
                .layout(pipeline_layout)
                .render_pass(render_pass)
                .subpass(0);

            let ui_pipelines = unsafe {
                device
                    .create_graphics_pipelines(vk::PipelineCache::null(), &[ui_pipeline_info], None)
                    .expect("UI Pipeline oluşturulamadı!")
            };
            let ui_pipeline = ui_pipelines[0];

            // === 4. TEXT PIPELINE ===
            let text_vert_code = include_bytes!("shaders/text_vert.spv");
            let text_frag_code = include_bytes!("shaders/text_frag.spv");
            
            let text_vert_module = create_shader_module(&device, text_vert_code);
            let text_frag_module = create_shader_module(&device, text_frag_code);
            
            let text_shader_stages = [
                vk::PipelineShaderStageCreateInfo::default().stage(vk::ShaderStageFlags::VERTEX).module(text_vert_module).name(c"main"),
                vk::PipelineShaderStageCreateInfo::default().stage(vk::ShaderStageFlags::FRAGMENT).module(text_frag_module).name(c"main"),
            ];

            let text_binding_descriptions = [vk::VertexInputBindingDescription::default()
                .binding(0)
                .stride(std::mem::size_of::<TextVertex>() as u32)
                .input_rate(vk::VertexInputRate::VERTEX)];

            let text_attribute_descriptions = [
                vk::VertexInputAttributeDescription::default().binding(0).location(0).format(vk::Format::R32G32B32A32_SFLOAT).offset(0), // pos_uv
                vk::VertexInputAttributeDescription::default().binding(0).location(1).format(vk::Format::R32G32B32A32_SFLOAT).offset(16), // color
            ];

            let text_vertex_input = vk::PipelineVertexInputStateCreateInfo::default()
                .vertex_binding_descriptions(&text_binding_descriptions)
                .vertex_attribute_descriptions(&text_attribute_descriptions);

            let mut text_rasterizer = rasterizer;
            text_rasterizer.cull_mode = vk::CullModeFlags::NONE;

            let text_pipeline_info = vk::GraphicsPipelineCreateInfo::default()
                .stages(&text_shader_stages)
                .vertex_input_state(&text_vertex_input)
                .input_assembly_state(&input_assembly)
                .viewport_state(&viewport_state)
                .rasterization_state(&text_rasterizer)
                .multisample_state(&multisampling)
                .depth_stencil_state(&ui_depth) // No depth test for text
                .color_blend_state(&transparent_color_blending) // Alpha blending
                .dynamic_state(&dynamic_state_info)
                .layout(pipeline_layout)
                .render_pass(render_pass)
                .subpass(0);

            let text_pipelines = unsafe {
                device.create_graphics_pipelines(vk::PipelineCache::null(), &[text_pipeline_info], None).expect("Text Pipeline oluşturulamadı!")
            };
            let text_pipeline = text_pipelines[0];

            unsafe {
                device.destroy_shader_module(text_vert_module, None);
                device.destroy_shader_module(text_frag_module, None);
            }

            // ÇOK KRİTİK: Pipeline yaratıldıktan sonra, makine kodları doğrudan Pipeline'ın
            // içine kopyalanır. Artık geçici Shader Modüllerine ihtiyacımız yok, çöpe atıyoruz!
            unsafe {
                device.destroy_shader_module(vert_shader_module, None);
                device.destroy_shader_module(frag_shader_module, None);
                device.destroy_shader_module(ui_vert_module, None);
                device.destroy_shader_module(ui_frag_module, None);
            }

            println!(
                "Grafik Boru Hattı (Graphics Pipeline) ve Makine Kodları başarıyla GPU'ya işlendi!"
            );
            // ============================================

            // === Z-BUFFER OLUŞTURMA ===
            let (depth_image, depth_image_memory) = create_image(
                &instance,
                &device,
                chosen_device,
                extent.width,
                extent.height,
                vk::Format::D32_SFLOAT,
                vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT,
            );

            let view_info = vk::ImageViewCreateInfo::default()
                .image(depth_image)
                .view_type(vk::ImageViewType::TYPE_2D)
                .format(vk::Format::D32_SFLOAT)
                .subresource_range(vk::ImageSubresourceRange {
                    aspect_mask: vk::ImageAspectFlags::DEPTH,
                    base_mip_level: 0,
                    level_count: 1,
                    base_array_layer: 0,
                    layer_count: 1,
                });

            let depth_image_view = unsafe { device.create_image_view(&view_info, None).unwrap() };

            // Atamaları kaydet (Bu blok resumed sonundaki atamalarda olmalı)

            // === FRAMEBUFFERS (KARE ARABELLEKLERİ) OLUŞTURMA ===

            let mut framebuffers = Vec::new();

            // Swapchain'den gelen her bir Image View için bir Framebuffer üretiyoruz
            for &image_view in &swapchain_image_views {
                let attachments = [image_view, depth_image_view];

                let framebuffer_info = vk::FramebufferCreateInfo::default()
                    .render_pass(render_pass) // Hangi taslağı kullanacağız?
                    .attachments(&attachments) // O taslağa hangi resmi bağlayacağız?
                    .width(extent.width)
                    .height(extent.height)
                    .layers(1);

                let framebuffer = unsafe {
                    device
                        .create_framebuffer(&framebuffer_info, None)
                        .expect("Framebuffer oluşturulamadı!")
                };
                framebuffers.push(framebuffer);
            }

            println!(
                "{} adet Framebuffer başarıyla oluşturuldu!",
                framebuffers.len()
            );
            // ============================================

            // === KOMUT HAVUZU VE ARABELLEĞİ OLUŞTURMA ===

            // 1. Komut Havuzunu Kuruyoruz
            let pool_info = vk::CommandPoolCreateInfo::default()
                .queue_family_index(graphics_queue_index) // RTX 3060'ın o en başta bulduğumuz Grafik Kuyruğu
                // Bu bayrak (flag) çok kritik: Her karede (frame) defteri silip baştan yazmamıza izin verir
                .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER);

            let command_pool = unsafe {
                device
                    .create_command_pool(&pool_info, None)
                    .expect("Komut Havuzu oluşturulamadı!")
            };

            // 2. Havuzdan 1 adet Komut Arabelleği (Defter) talep ediyoruz
            let alloc_info = vk::CommandBufferAllocateInfo::default()
                .command_pool(command_pool)
                .level(vk::CommandBufferLevel::PRIMARY) // Birincil seviye defter (Doğrudan GPU'ya gidecek)
                .command_buffer_count(1);

            let command_buffers = unsafe {
                device
                    .allocate_command_buffers(&alloc_info)
                    .expect("Komut Arabelleği oluşturulamadı!")
            };

            // Sadece 1 tane istediğimiz için dizinin ilk elemanını alıyoruz
            let command_buffer = command_buffers[0];

            println!("Komut Havuzu ve Arabelleği başarıyla oluşturuldu! GPU emir bekliyor.");
            // ============================================

            // === MEGABUFFER VE ALLOCATOR OLUŞTURMA ===
            let max_vertices = 15_000_000;
            let max_indices = 15_000_000;
            let max_vertices_size = (max_vertices * std::mem::size_of::<Vertex>()) as u64;
            let max_indices_size = (max_indices * std::mem::size_of::<u32>()) as u64;

            let (vertex_megabuffer, vertex_megabuffer_memory) = create_buffer(
                &instance,
                &device,
                chosen_device,
                max_vertices_size,
                vk::BufferUsageFlags::VERTEX_BUFFER | vk::BufferUsageFlags::TRANSFER_DST,
                vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
            );

            let (index_megabuffer, index_megabuffer_memory) = create_buffer(
                &instance,
                &device,
                chosen_device,
                max_indices_size,
                vk::BufferUsageFlags::INDEX_BUFFER | vk::BufferUsageFlags::TRANSFER_DST,
                vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
            );

            let indirect_capacity = 4096; // Maksimum 4096 chunk çizim komutu
            let indirect_size =
                (indirect_capacity * std::mem::size_of::<vk::DrawIndexedIndirectCommand>()) as u64;

            let (indirect_buffer_opaque, indirect_buffer_opaque_memory) = create_buffer(
                &instance,
                &device,
                chosen_device,
                indirect_size,
                vk::BufferUsageFlags::INDIRECT_BUFFER | vk::BufferUsageFlags::TRANSFER_DST,
                vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
            );

            let (indirect_buffer_transparent, indirect_buffer_transparent_memory) = create_buffer(
                &instance,
                &device,
                chosen_device,
                indirect_size,
                vk::BufferUsageFlags::INDIRECT_BUFFER | vk::BufferUsageFlags::TRANSFER_DST,
                vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
            );

            self.vertex_megabuffer = Some(vertex_megabuffer);
            self.vertex_megabuffer_memory = Some(vertex_megabuffer_memory);
            self.index_megabuffer = Some(index_megabuffer);
            self.index_megabuffer_memory = Some(index_megabuffer_memory);
            self.indirect_buffer_opaque = Some(indirect_buffer_opaque);
            self.indirect_buffer_opaque_memory = Some(indirect_buffer_opaque_memory);
            self.indirect_buffer_transparent = Some(indirect_buffer_transparent);
            self.indirect_buffer_transparent_memory = Some(indirect_buffer_transparent_memory);
            self.vertex_allocator = Some(MegabufferAllocator::new(max_vertices_size as u32));
            self.index_allocator = Some(MegabufferAllocator::new(max_indices_size as u32));

            println!("Megabuffer ve MDI Hazır!");

            // === SENKRONİZASYON (TRAFİK IŞIKLARI) OLUŞTURMA ===

            let semaphore_info = vk::SemaphoreCreateInfo::default();
            // Fence'i "Signaled" (Yeşil Işık) olarak başlatıyoruz ki, motor çalışır çalışmaz
            // işlemci ilk karenin çizilmesi için boşuna beklemeyip hemen komut göndersin.
            let fence_info = vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED);

            let image_available_semaphore =
                unsafe { device.create_semaphore(&semaphore_info, None).unwrap() };
            let render_finished_semaphore =
                unsafe { device.create_semaphore(&semaphore_info, None).unwrap() };
            let in_flight_fence = unsafe { device.create_fence(&fence_info, None).unwrap() };
            // ============================================

            let (sun_vertex_buffer, sun_vertex_buffer_memory) = create_buffer(
                &instance,
                &device,
                chosen_device,
                (6 * std::mem::size_of::<Vertex>()) as u64, // Güneş için 6 köşe (2 üçgen)
                vk::BufferUsageFlags::VERTEX_BUFFER,
                vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
            );

            // === DÜŞEN BLOK (COLLAPSE) DİNAMİK MESH BUFFER'LARI ===
            // Aynı anda düşebilecek blok sayısı için bolca yer. Her blok = 6 yüz × 4 köşe = 24 vertex, 36 index.
            // MAX_COLLAPSE_VERTS / 24 ≈ 2730 blok kapasitesi.
            let max_collapse_verts: u64 = 65_536;
            let max_collapse_indices: u64 = 98_304;
            let (collapse_vertex_buffer, collapse_vertex_buffer_memory) = create_buffer(
                &instance,
                &device,
                chosen_device,
                max_collapse_verts * std::mem::size_of::<Vertex>() as u64,
                vk::BufferUsageFlags::VERTEX_BUFFER,
                vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
            );
            let (collapse_index_buffer, collapse_index_buffer_memory) = create_buffer(
                &instance,
                &device,
                chosen_device,
                max_collapse_indices * std::mem::size_of::<u32>() as u64,
                vk::BufferUsageFlags::INDEX_BUFFER,
                vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
            );

            // === MODEL (kutu-yaratık / oyuncu) DİNAMİK MESH BUFFER'LARI — v0.3.0 ===
            let max_model_verts: u64 = 32_768;
            let max_model_indices: u64 = 49_152;
            let (model_vertex_buffer, model_vertex_buffer_memory) = create_buffer(
                &instance,
                &device,
                chosen_device,
                max_model_verts * std::mem::size_of::<Vertex>() as u64,
                vk::BufferUsageFlags::VERTEX_BUFFER,
                vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
            );
            let (model_index_buffer, model_index_buffer_memory) = create_buffer(
                &instance,
                &device,
                chosen_device,
                max_model_indices * std::mem::size_of::<u32>() as u64,
                vk::BufferUsageFlags::INDEX_BUFFER,
                vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
            );

            // === TEXTURE ATLAS YÜKLEME ===VE VRAM'E KOPYALAMA ===

            // 1. Resmi Diskten Okuma (CPU)
            // Resmi klasörden aç, RGB formatındaysa bile zorla RGBA (4 Kanal) yap ki bayt hizalaması GPU ile uyumlu olsun.
            let image_bytes = include_bytes!("../textures/block.png");
            let image_object = image::load_from_memory(image_bytes)
                .expect("Resim hafızadan okunamadı! block.png verisi bozuk.")
                .to_rgba8();
            let (tex_width, tex_height) = image_object.dimensions();
            let image_size = (tex_width * tex_height * 4) as u64; // 4 bayt = R, G, B, A
            let pixels = image_object.into_raw();

            // 2. RAM'de Geçici Kutu (Staging Buffer) Yaratma
            let (staging_buffer, staging_buffer_memory) = create_buffer(
                &instance,
                &device,
                chosen_device,
                image_size,
                vk::BufferUsageFlags::TRANSFER_SRC, // Veri buradan kopyalanacak
                vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
            );

            // 3. CPU ile Pikselleri RAM'e Yazma
            unsafe {
                let data_ptr = device
                    .map_memory(
                        staging_buffer_memory,
                        0,
                        image_size,
                        vk::MemoryMapFlags::empty(),
                    )
                    .unwrap();
                std::ptr::copy_nonoverlapping(pixels.as_ptr(), data_ptr.cast(), pixels.len());
                device.unmap_memory(staging_buffer_memory);
            }

            // 4. VRAM'de Asıl Resmi (Image) Yaratma
            let (texture_image, texture_image_memory) = create_image(
                &instance,
                &device,
                chosen_device,
                tex_width,
                tex_height,
                vk::Format::R8G8B8A8_SRGB, // Piksellerimiz RGBA formatında
                vk::ImageUsageFlags::TRANSFER_DST | vk::ImageUsageFlags::SAMPLED, // Buraya kopyalanacak ve Shader okuyacak
            );

            let graphics_queue = unsafe { device.get_device_queue(graphics_queue_index, 0) };

            // 5. Trafik Işığı: Resmi "Boş" durumdan "Kopyalanabilir" duruma geçir
            transition_image_layout(
                &device,
                command_pool,
                graphics_queue,
                texture_image,
                vk::Format::R8G8B8A8_SRGB,
                vk::ImageLayout::UNDEFINED,
                vk::ImageLayout::TRANSFER_DST_OPTIMAL,
            );
            // 6. Kurye: RAM'deki Pikselleri VRAM'e Kopyala
            copy_buffer_to_image(
                &device,
                command_pool,
                graphics_queue,
                staging_buffer,
                texture_image,
                tex_width,
                tex_height,
            );

            // 7. Trafik Işığı: Resmi "Kopyalanabilir" durumdan "Shader Okuyabilir" duruma geçir
            transition_image_layout(
                &device,
                command_pool,
                graphics_queue,
                texture_image,
                vk::Format::R8G8B8A8_SRGB,
                vk::ImageLayout::TRANSFER_DST_OPTIMAL,
                vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL,
            );
            // 8. İşimiz bitti, RAM'deki geçici kutuyu siliyoruz
            unsafe {
                device.destroy_buffer(staging_buffer, None);
                device.free_memory(staging_buffer_memory, None);
            }
            println!("16x16 Doku, VRAM'e başarıyla kopyalandı ve Shader için hazır!");

            // === IMAGE VIEW VE SAMPLER OLUŞTURMA ===

            let view_info = vk::ImageViewCreateInfo::default()
                .image(texture_image)
                .view_type(vk::ImageViewType::TYPE_2D)
                .format(vk::Format::R8G8B8A8_SRGB)
                .subresource_range(vk::ImageSubresourceRange {
                    aspect_mask: vk::ImageAspectFlags::COLOR,
                    base_mip_level: 0,
                    level_count: 1,
                    base_array_layer: 0,
                    layer_count: 1,
                });
            let texture_image_view = unsafe { device.create_image_view(&view_info, None).unwrap() };

            // O efsanevi Voxel/Retro merceği! (Pikselleri bulanıklaştırmadan sipsivri gösterir)
            let sampler_info = vk::SamplerCreateInfo::default()
                .mag_filter(vk::Filter::NEAREST) // Yakınlaşınca pikselleri KESKİN tut (Linear yaparsan bulanıklaşır)
                .min_filter(vk::Filter::NEAREST) // Uzaklaşınca pikselleri KESKİN tut
                .address_mode_u(vk::SamplerAddressMode::REPEAT) // Kaplama sınırları aşarsa resmi tekrarla
                .address_mode_v(vk::SamplerAddressMode::REPEAT)
                .address_mode_w(vk::SamplerAddressMode::REPEAT)
                .anisotropy_enable(false)
                .unnormalized_coordinates(false)
                .compare_enable(false)
                .mipmap_mode(vk::SamplerMipmapMode::LINEAR);

            let texture_sampler = unsafe { device.create_sampler(&sampler_info, None).unwrap() };

            // === FONT TEXTURE YÜKLEME ===
            let font_image_bytes = include_bytes!("../textures/font.png");
            let font_image_object = image::load_from_memory(font_image_bytes).unwrap().to_rgba8();
            let (ftex_width, ftex_height) = font_image_object.dimensions();
            let fimage_size = (ftex_width * ftex_height * 4) as u64;
            let fpixels = font_image_object.into_raw();

            let (fstaging_buffer, fstaging_buffer_memory) = create_buffer(
                &instance, &device, chosen_device, fimage_size,
                vk::BufferUsageFlags::TRANSFER_SRC,
                vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
            );
            unsafe {
                let data_ptr = device.map_memory(fstaging_buffer_memory, 0, fimage_size, vk::MemoryMapFlags::empty()).unwrap();
                std::ptr::copy_nonoverlapping(fpixels.as_ptr(), data_ptr.cast(), fpixels.len());
                device.unmap_memory(fstaging_buffer_memory);
            }
            let (font_image_l, font_image_memory_l) = create_image(
                &instance, &device, chosen_device, ftex_width, ftex_height,
                vk::Format::R8G8B8A8_SRGB, vk::ImageUsageFlags::TRANSFER_DST | vk::ImageUsageFlags::SAMPLED,
            );
            transition_image_layout(&device, command_pool, graphics_queue, font_image_l, vk::Format::R8G8B8A8_SRGB, vk::ImageLayout::UNDEFINED, vk::ImageLayout::TRANSFER_DST_OPTIMAL);
            copy_buffer_to_image(&device, command_pool, graphics_queue, fstaging_buffer, font_image_l, ftex_width, ftex_height);
            transition_image_layout(&device, command_pool, graphics_queue, font_image_l, vk::Format::R8G8B8A8_SRGB, vk::ImageLayout::TRANSFER_DST_OPTIMAL, vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL);
            unsafe {
                device.destroy_buffer(fstaging_buffer, None);
                device.free_memory(fstaging_buffer_memory, None);
            }
            let fview_info = vk::ImageViewCreateInfo::default()
                .image(font_image_l).view_type(vk::ImageViewType::TYPE_2D).format(vk::Format::R8G8B8A8_SRGB)
                .subresource_range(vk::ImageSubresourceRange { aspect_mask: vk::ImageAspectFlags::COLOR, base_mip_level: 0, level_count: 1, base_array_layer: 0, layer_count: 1 });
            let font_image_view_l = unsafe { device.create_image_view(&fview_info, None).unwrap() };
            // Font için linear interpolation iyi olabilir ama pixel art için nearest kullanıyoruz
            let font_sampler_l = unsafe { device.create_sampler(&sampler_info, None).unwrap() };

            // === MODEL SKIN DOKUSU YÜKLEME (binding 3) — v0.3.0 ===
            // Tüm yaratık modelleri tek bir atlasta (models.png); her model yüz-başı
            // UV ile kendi bölgesini örnekler. Oyuncu skin'i adım 5'te eklenecek.
            let skin_image_bytes = include_bytes!("../textures/models.png");
            let skin_image_object = image::load_from_memory(skin_image_bytes)
                .expect("Skin dokusu okunamadı! models.png bozuk.")
                .to_rgba8();
            let (stex_width, stex_height) = skin_image_object.dimensions();
            let simage_size = (stex_width * stex_height * 4) as u64;
            let spixels = skin_image_object.into_raw();

            let (sstaging_buffer, sstaging_buffer_memory) = create_buffer(
                &instance, &device, chosen_device, simage_size,
                vk::BufferUsageFlags::TRANSFER_SRC,
                vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
            );
            unsafe {
                let data_ptr = device.map_memory(sstaging_buffer_memory, 0, simage_size, vk::MemoryMapFlags::empty()).unwrap();
                std::ptr::copy_nonoverlapping(spixels.as_ptr(), data_ptr.cast(), spixels.len());
                device.unmap_memory(sstaging_buffer_memory);
            }
            let (skin_image_l, skin_image_memory_l) = create_image(
                &instance, &device, chosen_device, stex_width, stex_height,
                vk::Format::R8G8B8A8_SRGB, vk::ImageUsageFlags::TRANSFER_DST | vk::ImageUsageFlags::SAMPLED,
            );
            transition_image_layout(&device, command_pool, graphics_queue, skin_image_l, vk::Format::R8G8B8A8_SRGB, vk::ImageLayout::UNDEFINED, vk::ImageLayout::TRANSFER_DST_OPTIMAL);
            copy_buffer_to_image(&device, command_pool, graphics_queue, sstaging_buffer, skin_image_l, stex_width, stex_height);
            transition_image_layout(&device, command_pool, graphics_queue, skin_image_l, vk::Format::R8G8B8A8_SRGB, vk::ImageLayout::TRANSFER_DST_OPTIMAL, vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL);
            unsafe {
                device.destroy_buffer(sstaging_buffer, None);
                device.free_memory(sstaging_buffer_memory, None);
            }
            let sview_info = vk::ImageViewCreateInfo::default()
                .image(skin_image_l).view_type(vk::ImageViewType::TYPE_2D).format(vk::Format::R8G8B8A8_SRGB)
                .subresource_range(vk::ImageSubresourceRange { aspect_mask: vk::ImageAspectFlags::COLOR, base_mip_level: 0, level_count: 1, base_array_layer: 0, layer_count: 1 });
            let skin_image_view_l = unsafe { device.create_image_view(&sview_info, None).unwrap() };
            let skin_sampler_l = unsafe { device.create_sampler(&sampler_info, None).unwrap() };

            // === UNIFORM BUFFERS VE DESCRIPTORS OLUŞTURMA ===
            // Swapchain'de kaç tuval (Image) varsa o kadar UBO yaratıyoruz (Her kare için ayrı bellek)
            let swapchain_images_count = swapchain_image_views.len();
            let ubo_size = std::mem::size_of::<UniformBufferObject>() as u64;

            let mut uniform_buffers = Vec::new();
            let mut uniform_buffers_memory = Vec::new();
            
            let mut text_vertex_buffers = Vec::new();
            let mut text_vertex_buffers_memory = Vec::new();

            for _ in 0..swapchain_images_count {
                let (buffer, memory) = create_buffer(
                    &instance,
                    &device,
                    chosen_device,
                    ubo_size,
                    vk::BufferUsageFlags::UNIFORM_BUFFER,
                    vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
                );
                uniform_buffers.push(buffer);
                uniform_buffers_memory.push(memory);
                
                // Text Engine için her kareye 4096 vertex'lik (yaklaşık 1000 karakter) yer ayırıyoruz.
                let max_text_vertices = 4096;
                let text_buffer_size = (std::mem::size_of::<TextVertex>() * max_text_vertices) as u64;
                let (t_buffer, t_memory) = create_buffer(
                    &instance,
                    &device,
                    chosen_device,
                    text_buffer_size,
                    vk::BufferUsageFlags::VERTEX_BUFFER,
                    vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
                );
                text_vertex_buffers.push(t_buffer);
                text_vertex_buffers_memory.push(t_memory);
            }

            // Descriptor Pool (Havuz) Yaratımı
            let pool_sizes = [
                vk::DescriptorPoolSize::default()
                    .ty(vk::DescriptorType::UNIFORM_BUFFER)
                    .descriptor_count(swapchain_images_count as u32),
                // Her set'te 3 adet sampler var (block + font + model skin)
                vk::DescriptorPoolSize::default()
                    .ty(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                    .descriptor_count(swapchain_images_count as u32 * 3),
            ];

            let pool_info = vk::DescriptorPoolCreateInfo::default()
                .pool_sizes(&pool_sizes)
                .max_sets(swapchain_images_count as u32);

            let descriptor_pool = unsafe {
                device
                    .create_descriptor_pool(&pool_info, None)
                    .expect("Descriptor Havuzu yaratılamadı!")
            };
            // Descriptor Sets (Setler) Yaratımı
            let mut layouts = Vec::new();
            for _ in 0..swapchain_images_count {
                layouts.push(descriptor_set_layout);
            }

            let alloc_info = vk::DescriptorSetAllocateInfo::default()
                .descriptor_pool(descriptor_pool)
                .set_layouts(&layouts);

            let descriptor_sets = unsafe {
                device
                    .allocate_descriptor_sets(&alloc_info)
                    .expect("Descriptor Setleri yaratılamadı!")
            };

            // === DESCRIPTOR SET'LERİ GÜNCELLEME (MATRİS + DOKU) ===

            // 1. ÖNCE KAYIT: Nesneleri döngüden hemen önce güvenle motorun (self) içine kaydediyoruz
            // (Not: Eğer bu atamaları resumed fonksiyonunun en altına da yazdıysan, oradakileri silebilirsin)
            self.font_image = Some(font_image_l);
            self.font_image_memory = Some(font_image_memory_l);
            self.font_image_view = Some(font_image_view_l);
            self.font_sampler = Some(font_sampler_l);
            self.texture_image = Some(texture_image);
            self.texture_image_memory = Some(texture_image_memory);
            self.texture_image_view = Some(texture_image_view);
            self.texture_sampler = Some(texture_sampler);
            self.model_skin_image = Some(skin_image_l);
            self.model_skin_image_memory = Some(skin_image_memory_l);
            self.model_skin_image_view = Some(skin_image_view_l);
            self.model_skin_sampler = Some(skin_sampler_l);

            // 2. SONRA GÜNCELLEME: Artık scope (kapsam) sorunu yok, her şeyi self üzerinden çekeceğiz!
            let swapchain_images_count = swapchain_image_views.len();
            let ubo_size = std::mem::size_of::<UniformBufferObject>() as u64;

            for i in 0..swapchain_images_count {
                // 1. Matris (UBO) Bilgisi
                let buffer_info = vk::DescriptorBufferInfo::default()
                    .buffer(uniform_buffers[i])
                    .offset(0)
                    .range(ubo_size);
                let buffer_infos = [buffer_info];

                // 2. Doku (Texture/Sampler) Bilgisi
                let image_infos = [vk::DescriptorImageInfo::default()
                    .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                    .image_view(self.texture_image_view.unwrap())
                    .sampler(self.texture_sampler.unwrap())];

                // FONT
                let font_image_infos = [vk::DescriptorImageInfo::default()
                    .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                    .image_view(self.font_image_view.unwrap())
                    .sampler(self.font_sampler.unwrap())];

                // MODEL SKIN (binding 3)
                let skin_image_infos = [vk::DescriptorImageInfo::default()
                    .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                    .image_view(self.model_skin_image_view.unwrap())
                    .sampler(self.model_skin_sampler.unwrap())];

                let descriptor_writes = [
                    // UBO'yu Binding 0'a yaz
                    vk::WriteDescriptorSet::default()
                        .dst_set(descriptor_sets[i])
                        .dst_binding(0)
                        .dst_array_element(0)
                        .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
                        .buffer_info(&buffer_infos),
                    // Dokuyu Binding 1'e yaz
                    vk::WriteDescriptorSet::default()
                        .dst_set(descriptor_sets[i])
                        .dst_binding(1)
                        .dst_array_element(0)
                        .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                        .image_info(&image_infos),
                    // Fontu Binding 2'ye yaz
                    vk::WriteDescriptorSet::default()
                        .dst_set(descriptor_sets[i])
                        .dst_binding(2)
                        .dst_array_element(0)
                        .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                        .image_info(&font_image_infos),
                    // Model skin'i Binding 3'e yaz
                    vk::WriteDescriptorSet::default()
                        .dst_set(descriptor_sets[i])
                        .dst_binding(3)
                        .dst_array_element(0)
                        .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                        .image_info(&skin_image_infos),
                ];

                unsafe {
                    device.update_descriptor_sets(&descriptor_writes, &[]);
                }
            }

            // Fareyi pencerenin içine kilitle ve gizle (Gerçek FPS modu)
            if self.game_state == GameState::Playing {
                let _ = window.set_cursor_grab(winit::window::CursorGrabMode::Confined);
                window.set_cursor_visible(false);
            } else {
                let _ = window.set_cursor_grab(winit::window::CursorGrabMode::None);
                window.set_cursor_visible(true);
            }

            // ... (diğer atamalar)
            self.camera_up = Some(Vector3::new(0.0, 0.0, 1.0)); // Z ekseni yukarı
            self.yaw = -135.0; // Merkeze doğru bak
            self.pitch = -45.0;
            let initial_front = Vector3::new(
                self.pitch.to_radians().cos() * self.yaw.to_radians().cos(),
                self.pitch.to_radians().cos() * self.yaw.to_radians().sin(),
                self.pitch.to_radians().sin(),
            )
            .normalize();
            self.camera_front = Some(initial_front);
            self.keys_down = HashSet::new();
            let (tx, rx) = mpsc::channel();
            self.chunk_sender = Some(tx);
            self.chunk_receiver = Some(rx);

            let (mtx, mrx) = mpsc::channel();
            self.mesh_sender = Some(mtx);
            self.mesh_receiver = Some(mrx);
            self.last_frame_time = Some(Instant::now());
            self.last_mesh_rebuild = Some(Instant::now());
            self.mouse_sensitivity = 0.1; // Fare hassasiyetin (eDPI çarpanı gibi düşünebilirsin)
            self.movement_speed = 5.0; // Yürüme hızı
            // === DÜNYAYI YÜKLE (VEYA BAŞLANGIÇ CHUNK'INI ÜRET) ===
            self.current_chunk = (0, 0, 0);

            // 1. Varsa eski dünyayı diskten çek
            self.load_world();

            let mut world_has_blocks = false;
            if !self.chunk_cache.is_empty() {
                for data in self.chunk_cache.values() {
                    if data.iter().any(|&d| d != 0) {
                        world_has_blocks = true;
                        break;
                    }
                }

                if !world_has_blocks {
                    println!("Warning: loaded world is empty or invalid, rebuilding.");
                    self.chunk_cache.clear();
                }
            }

            // 2. Eğer kayıtlı dünya yoksa veya merkez chunk (0,0,0)
            if !self.chunk_cache.contains_key(&(0, 0, 0)) {
                let start_data = worker_generate_chunk(0, 0, 0, self.world_seed);
                self.chunk_cache.insert((0, 0, 0), start_data);
            }
            // Başlangıç noktasındaki blok verisini güncelle
            self.current_chunk_data = *self.chunk_cache.get(&(0, 0, 0)).unwrap();

            let spawn_x = 8.0_f32;
            let spawn_y = 8.0_f32;
            let perlin = noise::Perlin::new(1);
            let base_scale = 0.008_f64;
            let detail_scale = 0.03_f64;
            let base_noise = perlin.get([spawn_x as f64 * base_scale, spawn_y as f64 * base_scale]);
            let detail_noise =
                perlin.get([spawn_x as f64 * detail_scale, spawn_y as f64 * detail_scale]);
            let expected_z = (base_noise * 50.0 + detail_noise * 15.0).floor() as f32 + 80.0;
            self.camera_pos = Some(Point3::new(spawn_x, spawn_y, expected_z + 8.0));

            // === EN SON ADIM: STATE (DURUM) KAYDI ===
            // Artık instance ve diğer tüm değişkenlerle "kurulum" işimiz bitti.
            // Hepsini güvenle motorumuzun kalıcı durumuna (state) taşıyabiliriz.
            self.window = Some(window);
            self.command_pool = Some(command_pool);
            self.command_buffer = Some(command_buffer);
            self.framebuffers = framebuffers;
            self.entry = Some(entry);
            self.instance = Some(instance);
            self.physical_device = Some(chosen_device);
            self.device = Some(device);
            self.graphics_queue_index = Some(graphics_queue_index);
            self.surface_loader = Some(surface_loader);
            self.surface = Some(surface);
            self.swapchain_loader = Some(swapchain_loader);
            self.swapchain = Some(swapchain);
            self.swapchain_images = swapchain_images;
            self.swapchain_image_views = swapchain_image_views;
            self.render_pass = Some(render_pass);
            self.pipeline_layout = Some(pipeline_layout);
            self.opaque_pipeline = Some(opaque_pipeline);
            self.transparent_pipeline = Some(transparent_pipeline);
            self.ui_pipeline = Some(ui_pipeline);
            self.text_pipeline = Some(text_pipeline);
            self.model_pipeline = Some(model_pipeline);
            self.swapchain_extent = Some(extent);
            self.image_available_semaphore = Some(image_available_semaphore);
            self.render_finished_semaphore = Some(render_finished_semaphore);
            self.in_flight_fence = Some(in_flight_fence);

            self.sun_vertex_buffer = Some(sun_vertex_buffer);
            self.sun_vertex_buffer_memory = Some(sun_vertex_buffer_memory);
            self.collapse_vertex_buffer = Some(collapse_vertex_buffer);
            self.collapse_vertex_buffer_memory = Some(collapse_vertex_buffer_memory);
            self.collapse_index_buffer = Some(collapse_index_buffer);
            self.collapse_index_buffer_memory = Some(collapse_index_buffer_memory);
            self.model_vertex_buffer = Some(model_vertex_buffer);
            self.model_vertex_buffer_memory = Some(model_vertex_buffer_memory);
            self.model_index_buffer = Some(model_index_buffer);
            self.model_index_buffer_memory = Some(model_index_buffer_memory);

            self.uniform_buffers = uniform_buffers;
            self.uniform_buffers_memory = uniform_buffers_memory;
            self.text_vertex_buffers = text_vertex_buffers;
            self.text_vertex_buffers_memory = text_vertex_buffers_memory;
            self.descriptor_set_layout = Some(descriptor_set_layout);
            self.descriptor_pool = Some(descriptor_pool);
            self.descriptor_sets = descriptor_sets;
            self.start_time = Some(Instant::now());
            self.depth_image = Some(depth_image);
            self.depth_image_memory = Some(depth_image_memory);
            self.depth_image_view = Some(depth_image_view);
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            // 1. Kapatma İsteği
            WindowEvent::CloseRequested => {
                println!("Motor kapatılıyor...");
                event_loop.exit();
            }

            // Pencere Boyutlandırma
            WindowEvent::Resized(_) => {
                self.window_resized = true;
            }

            // 2. Klavye Girdileri (WASD vb.)
            WindowEvent::KeyboardInput {
                event: kb_event, ..
            } => {
                if self.game_state == GameState::WorldCreate {
                    if kb_event.state.is_pressed() {
                        if kb_event.logical_key == Key::Named(NamedKey::Backspace) {
                            self.input_buffer.pop();
                        } else if let Key::Character(c) = kb_event.logical_key.as_ref() {
                            if c.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == ' ' || ch == '_') {
                                self.input_buffer.push_str(c);
                            }
                        }
                    }
                    return; // Menüde diğer tuşları (WASD vs) işletme
                }

                if self.game_state != GameState::Playing {
                    return; // Sadece oyundayken tuş girdilerini al
                }

                if let PhysicalKey::Code(keycode) = kb_event.physical_key {
                    if kb_event.state.is_pressed() {
                        self.keys_down.insert(keycode);

                        // F1: 1. şahışta gövdeyi aç/kapat
                        if keycode == KeyCode::F1 && !kb_event.repeat && self.game_state == GameState::Playing {
                            self.camera_mode = match self.camera_mode {
                                CameraMode::FirstPersonBody => CameraMode::FirstPerson,
                                _ => CameraMode::FirstPersonBody, // FirstPerson / ThirdPerson → gövdeli
                            };
                        }
                        // F5: 3. şahıs aç/kapat
                        if keycode == KeyCode::F5 && !kb_event.repeat && self.game_state == GameState::Playing {
                            self.camera_mode = match self.camera_mode {
                                CameraMode::ThirdPerson => CameraMode::FirstPersonBody,
                                _ => CameraMode::ThirdPerson,
                            };
                        }

                        if keycode == KeyCode::Escape && !kb_event.repeat {
                            if self.inventory.is_open {
                                self.inventory.is_open = false;
                                self.inventory.return_crafting_to_inventory(); // mat depolama olmasın
                                self.open_chest_pos = None;
                                self.chest_anim_opening = false; // kapak kapanma animasyonu
                                if let Some(window) = &self.window {
                                    let _ = window.set_cursor_grab(CursorGrabMode::Confined);
                                    window.set_cursor_visible(false);
                                }
                            } else if self.game_state == GameState::Playing {
                                self.game_state = GameState::PauseMenu;
                                if let Some(window) = &self.window {
                                    let _ = window.set_cursor_grab(CursorGrabMode::None);
                                    window.set_cursor_visible(true);
                                }
                            } else if self.game_state == GameState::PauseMenu {
                                self.game_state = GameState::Playing;
                                if let Some(window) = &self.window {
                                    let _ = window.set_cursor_grab(CursorGrabMode::Confined);
                                    window.set_cursor_visible(false);
                                }
                            }
                            self.keys_down.clear(); // Reset keys
                        }

                        if keycode == KeyCode::KeyV && !kb_event.repeat {
                            if self.game_mode == GameMode::Creative {
                                self.is_noclip = !self.is_noclip;
                                println!("Noclip Modu: {}", if self.is_noclip { "AÇIK" } else { "KAPALI" });
                            }
                        }
                        
                        if keycode == KeyCode::KeyM && !kb_event.repeat {
                            if let Some(audio) = &mut self.audio_engine {
                                audio.toggle_music();
                            }
                        }
                        // Q: seçili hotbar eşyasından bir adet at (oyuncunun baktığı yöne fırlat)
                        if keycode == KeyCode::KeyQ && !kb_event.repeat
                            && self.game_state == GameState::Playing && !self.inventory.is_open
                        {
                            let sel = self.inventory.selected_slot;
                            if let Some(item) = self.inventory.slots[sel] {
                                let block_id = item.block_id;
                                if item.count > 1 {
                                    self.inventory.slots[sel] = Some(ItemStack { block_id, count: item.count - 1 });
                                } else {
                                    self.inventory.slots[sel] = None;
                                }
                                if let (Some(cam), Some(front)) = (self.camera_pos, self.camera_front) {
                                    let len = (front.x * front.x + front.y * front.y).sqrt();
                                    let (fx, fy) = if len > 0.001 { (front.x / len, front.y / len) } else { (1.0, 0.0) };
                                    self.dropped_items.push(DroppedItem {
                                        x: cam.x + fx * 0.6,
                                        y: cam.y + fy * 0.6,
                                        z: cam.z - 0.3,
                                        vx: fx * 7.0,
                                        vy: fy * 7.0,
                                        vz: 2.0,
                                        block_id,
                                        count: 1,
                                        age: -0.7, // atılan eşya ~0.7sn boyunca toplanamaz (uzağa uçsun)
                                    });
                                }
                            }
                        }
                        if keycode == KeyCode::KeyE && !kb_event.repeat {
                            self.inventory.is_open = !self.inventory.is_open;
                            if !self.inventory.is_open {
                                self.inventory.return_crafting_to_inventory(); // mat depolama olmasın
                            }
                            if let Some(window) = &self.window {
                                if self.inventory.is_open {
                                    let _ = window.set_cursor_grab(CursorGrabMode::None);
                                    window.set_cursor_visible(true);
                                } else {
                                    self.open_chest_pos = None;
                                    self.chest_anim_opening = false; // kapak kapanma animasyonu
                                    let _ = window.set_cursor_grab(CursorGrabMode::Confined);
                                    window.set_cursor_visible(false);
                                }
                            }
                        }
                        if keycode == KeyCode::F3 && !kb_event.repeat {
                            self.show_debug_menu = !self.show_debug_menu;
                            if !self.show_debug_menu {
                                println!("\x1B[2J\x1B[1;1H"); // Temizle
                            }
                        }
                    } else {
                        self.keys_down.remove(&keycode);
                    }
                }
            }
            // Farenin sol (Kırma) ve sağ (Koyma) tıkını dinliyoruz.
            WindowEvent::MouseWheel { delta, .. } => {
                if let winit::event::MouseScrollDelta::LineDelta(_x, y) = delta {
                    if y < 0.0 {
                        self.inventory.selected_slot += 1;
                        if self.inventory.selected_slot > 9 {
                            self.inventory.selected_slot = 0;
                        }
                    } else if y > 0.0 {
                        if self.inventory.selected_slot == 0 {
                            self.inventory.selected_slot = 9;
                        } else {
                            self.inventory.selected_slot -= 1;
                        }
                    }

                    let block_name = crate::blocks::def(self.inventory.get_selected_block_id()).name;
                    println!("Seçilen Slot: {} | Blok: {} ({})", self.inventory.selected_slot, block_name, self.inventory.get_selected_block_id());
                }
            }

            WindowEvent::CursorMoved { position, .. } => {
                self.mouse_pos = (position.x, position.y);
            }
            
            WindowEvent::MouseInput { state, button, .. } => {
                if self.game_state != GameState::Playing && state.is_pressed() && button == winit::event::MouseButton::Left {
                    let extent = self.swapchain_extent.unwrap();
                    let ui_scale = ((extent.width as f32) / 600.0).floor().max(2.0);
                    let mx = self.mouse_pos.0 as f32;
                    let my = self.mouse_pos.1 as f32;
                    
                    if self.game_state == GameState::MainMenu {
                        let cx = extent.width as f32 / 2.0;
                        let cy = extent.height as f32 / 2.0;
                        
                        // btn1: TEK OYUNCULU
                        if my > cy - 30.0 * ui_scale && my < cy {
                            self.load_worlds_list();
                            if self.worlds_list.is_empty() {
                                self.game_state = GameState::WorldCreate;
                            } else {
                                self.game_state = GameState::WorldSelect;
                            }
                        }
                        // btn3: CIKIS
                        else if my > cy + 70.0 * ui_scale && my < cy + 100.0 * ui_scale {
                            event_loop.exit();
                        }
                    } else if self.game_state == GameState::WorldSelect {
                        let cx = extent.width as f32 / 2.0;
                        let mut btn_y = 50.0 * ui_scale + 60.0 * ui_scale;
                        
                        // Select world
                        for i in 0..self.worlds_list.len() {
                            if my > btn_y - 10.0 * ui_scale && my < btn_y + 20.0 * ui_scale {
                                self.menu_selection = i;
                            }
                            btn_y += 30.0 * ui_scale;
                        }
                        btn_y += 20.0 * ui_scale;
                        
                        if !self.worlds_list.is_empty() {
                            // LOAD
                            if my > btn_y - 10.0 * ui_scale && my < btn_y + 20.0 * ui_scale {
                                self.world_name = self.worlds_list[self.menu_selection].name.clone();
                                self.game_mode = self.worlds_list[self.menu_selection].mode;
                                self.world_seed = self.worlds_list[self.menu_selection].seed;
                                self.load_world();
                                self.game_state = GameState::Loading;
                                if let Some(window) = &self.window {
                                    let _ = window.set_cursor_grab(CursorGrabMode::Confined);
                                    window.set_cursor_visible(false);
                                }
                            }
                            btn_y += 30.0 * ui_scale;
                            // DELETE
                            if my > btn_y - 10.0 * ui_scale && my < btn_y + 20.0 * ui_scale {
                                let name = self.worlds_list[self.menu_selection].name.clone();
                                let _ = std::fs::remove_file(format!("worlds/{}.meta", name));
                                let _ = std::fs::remove_file(format!("worlds/{}.bin", name));
                                let _ = std::fs::remove_file(format!("worlds/{}.player", name));
                                self.load_worlds_list();
                                if self.worlds_list.is_empty() {
                                    self.game_state = GameState::MainMenu;
                                }
                            }
                            btn_y += 30.0 * ui_scale;
                        } else {
                            btn_y += 40.0 * ui_scale;
                        }
                        btn_y += 20.0 * ui_scale;
                        
                        // NEW WORLD
                        if my > btn_y - 10.0 * ui_scale && my < btn_y + 20.0 * ui_scale {
                            self.game_state = GameState::WorldCreate;
                            self.input_buffer.clear();
                        }
                        btn_y += 30.0 * ui_scale;
                        
                        // BACK
                        if my > btn_y - 10.0 * ui_scale && my < btn_y + 20.0 * ui_scale {
                            self.game_state = GameState::MainMenu;
                        }
                    } else if self.game_state == GameState::WorldCreate {
                        let mut cy = 100.0 * ui_scale + 80.0 * ui_scale + 60.0 * ui_scale;
                        
                        // MODE TOGGLE
                        if my > cy - 10.0 * ui_scale && my < cy + 20.0 * ui_scale {
                            if self.game_mode == GameMode::Survival {
                                self.game_mode = GameMode::Creative;
                            } else {
                                self.game_mode = GameMode::Survival;
                            }
                        }
                        cy += 60.0 * ui_scale;
                        
                        // CREATE AND PLAY
                        if my > cy - 10.0 * ui_scale && my < cy + 20.0 * ui_scale {
                            if self.input_buffer.is_empty() {
                                let mut idx = 1;
                                loop {
                                    let candidate = if idx == 1 { "dünyam".to_string() } else { format!("dünyam {}", idx) };
                                    if !std::path::Path::new(&format!("worlds/{}.meta", candidate)).exists() {
                                        self.input_buffer = candidate;
                                        break;
                                    }
                                    idx += 1;
                                }
                            }
                            
                            // Check existing
                            if std::path::Path::new(&format!("worlds/{}.meta", self.input_buffer)).exists() {
                                let mut idx = 1;
                                loop {
                                    let candidate = format!("{} ({})", self.input_buffer, idx);
                                    if !std::path::Path::new(&format!("worlds/{}.meta", candidate)).exists() {
                                        self.input_buffer = candidate;
                                        break;
                                    }
                                    idx += 1;
                                }
                            }
                            
                            self.world_name = self.input_buffer.clone();
                            self.world_seed = 0; // Force generating a new seed
                            self.save_metadata();
                            self.chunk_cache.clear();
                            self.mesh_cache.clear();
                            self.load_world(); // Loads if exists, else starts empty
                            self.game_state = GameState::Loading;
                            if let Some(window) = &self.window {
                                let _ = window.set_cursor_grab(CursorGrabMode::Confined);
                                window.set_cursor_visible(false);
                            }
                        }
                        cy += 40.0 * ui_scale;
                        
                        // CANCEL
                        if my > cy - 10.0 * ui_scale && my < cy + 20.0 * ui_scale {
                            if self.worlds_list.is_empty() {
                                self.game_state = GameState::MainMenu;
                            } else {
                                self.game_state = GameState::WorldSelect;
                            }
                        }
                    } else if self.game_state == GameState::PauseMenu {
                        let cx = extent.width as f32 / 2.0;
                        let cy = extent.height as f32 / 2.0;
                        
                        // RESUME
                        if my > cy - 30.0 * ui_scale && my < cy {
                            self.game_state = GameState::Playing;
                            if let Some(window) = &self.window {
                                let _ = window.set_cursor_grab(CursorGrabMode::Confined);
                                window.set_cursor_visible(false);
                            }
                        }
                        // SAVE AND QUIT
                        else if my > cy + 30.0 * ui_scale && my < cy + 60.0 * ui_scale {
                            self.save_world();
                            self.save_player_data();
                            self.game_state = GameState::MainMenu;
                        }
                    }
                    return; // Oyun girdilerine geçme
                }

                if self.game_state == GameState::Playing && self.inventory.is_open {
                    if state.is_pressed() {
                        let extent = self.swapchain_extent.unwrap();
                        let ui_scale = ((extent.width as f32) / 600.0).floor().max(2.0);
                        let mx = self.mouse_pos.0 as f32;
                        let my = self.mouse_pos.1 as f32;
                        let cx = extent.width as f32 / 2.0;
                        let cy = extent.height as f32 / 2.0;
                        
                        // get_mut cannot be used directly without a temporary binding because it borrows self mutably
                        // Wait! self.inventory.handle_left_click also borrows self mutably.
                        // We can't borrow self.chest_inventories mutably and self.inventory mutably at the same time if they are fields of self?
                        // Yes we can, they are disjoint fields! 
                        // Let's do it safely:
                        
                        let chest_ref = if let Some(pos) = self.open_chest_pos {
                            self.chest_inventories.get_mut(&pos)
                        } else {
                            None
                        };
                        
                        if button == winit::event::MouseButton::Left {
                            self.inventory.handle_left_click(mx, my, ui_scale, cx, cy, chest_ref);
                        } else if button == winit::event::MouseButton::Right {
                            self.inventory.handle_right_click(mx, my, ui_scale, cx, cy, chest_ref);
                        }
                    }
                    return; // Envanter açıkken oyun dünyasına tıklamayı engelle
                }

                if button == winit::event::MouseButton::Left {
                    self.is_left_clicking = state.is_pressed();
                    if !self.is_left_clicking {
                        self.breaking_pos = None;
                        self.breaking_timer = 0.0;
                        self.has_broken_this_click = false;
                    }
                    // Tıklama anında bakıştaki varlığa vur (sürekli değil, menü kapalıyken)
                    if state.is_pressed()
                        && self.game_state == GameState::Playing
                        && !self.inventory.is_open
                        && self.open_chest_pos.is_none()
                    {
                        self.try_attack_entity();
                    }
                }
                
                if state.is_pressed() && button == winit::event::MouseButton::Right && self.game_state == GameState::Playing {
                    self.arm_swing = 1.0; // kol vuruş animasyonu (blok koyma/kullanma)
                    if let (Some(cam_pos), Some(cam_front)) = (self.camera_pos, self.camera_front) {
                        let mut map_x = cam_pos.x.floor() as i32;
                        let mut map_y = cam_pos.y.floor() as i32;
                        let mut map_z = cam_pos.z.floor() as i32;

                        let mut prev_map_x = map_x;
                        let mut prev_map_y = map_y;
                        let mut prev_map_z = map_z;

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

                        let max_ray_steps = 50;
                        let mut hit = false;

                        for _ in 0..max_ray_steps {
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

                            // === GLOBAL IŞIN (RAYCAST) SİSTEMİ ===
                            if map_z >= -128 && map_z < 384 {
                                let chunk_x = (map_x as f32 / 16.0).floor() as i32;
                                let chunk_y = (map_y as f32 / 16.0).floor() as i32;
                                let chunk_z = (map_z as f32 / 16.0).floor() as i32;
                                let local_x = map_x.rem_euclid(16);
                                let local_y = map_y.rem_euclid(16);
                                let local_z = map_z.rem_euclid(16);

                                let mut hit_detected = false;
                                if let Some(chunk_data) = self.chunk_cache.get(&(chunk_x, chunk_y, chunk_z)) {
                                    let block_index = (local_z * 256) + (local_y * 16) + local_x;
                                    let existing_block = chunk_data[block_index as usize] & 0xFF;
                                    let is_water = existing_block == 6 || (existing_block >= 100 && existing_block <= 106);
                                    if existing_block != 0 && !is_water {
                                        hit_detected = true;
                                    }
                                }

                                if hit_detected {
                                    if button == winit::event::MouseButton::Right {
                                        let selected_block = self.inventory.get_selected_block_id();
                                        
                                        let chunk_x = (map_x as f32 / 16.0).floor() as i32;
                                        let chunk_y = (map_y as f32 / 16.0).floor() as i32;
                                        let chunk_z = (map_z as f32 / 16.0).floor() as i32;
                                        let target_block = self.get_block_from_cache(chunk_x, chunk_y, chunk_z, map_x.rem_euclid(16), map_y.rem_euclid(16), map_z.rem_euclid(16));

                                        // SANDIK KONTROLÜ
                                        if target_block == 39 && !self.keys_down.contains(&KeyCode::ShiftLeft) {
                                            let pos = (map_x, map_y, map_z);
                                            if !self.chest_inventories.contains_key(&pos) {
                                                self.chest_inventories.insert(pos, vec![None; 24]);
                                            }
                                            self.open_chest_pos = Some(pos);
                                            self.inventory.is_open = true;
                                            // Kapak açılma animasyonunu başlat + ses
                                            if self.chest_anim_pos != Some(pos) { self.chest_anim_t = 0.0; }
                                            self.chest_anim_pos = Some(pos);
                                            self.chest_anim_opening = true;
                                            // Sandığın chunk'ını yeniden ör → som küp yerine oyuk açık model
                                            let cc = (pos.0.div_euclid(16), pos.1.div_euclid(16), pos.2.div_euclid(16));
                                            self.dirty_meshes.insert(cc);
                                            self.mesh_dirty = true;
                                            if let Some(audio) = &self.audio_engine {
                                                audio.play_sound("sounds/place.ogg");
                                            }
                                            if let Some(window) = &self.window {
                                                let _ = window.set_cursor_grab(CursorGrabMode::None);
                                                window.set_cursor_visible(true);
                                            }
                                            break;
                                        }
                                        
                                        // YEMEK YEME KONTROLÜ
                                        if selected_block == 42 { // Elma
                                            if self.player_state.hunger < self.player_state.max_hunger {
                                                if self.inventory.consume_selected() {
                                                    self.player_state.hunger += 30.0;
                                                    if self.player_state.hunger > self.player_state.max_hunger {
                                                        self.player_state.hunger = self.player_state.max_hunger;
                                                    }
                                                    if let Some(audio) = &self.audio_engine {
                                                        audio.play_sound("sounds/eat.ogg");
                                                    }
                                                    println!("🍎 Elma yedin! +30 Tokluk");
                                                }
                                            } else {
                                                println!("Miden tamamen dolu, daha fazla yiyemezsin!");
                                            }
                                        } 
                                        // CRAFTING VE BLOK KOYMA
                                        else if selected_block != 0 && prev_map_z >= -128 && prev_map_z < 384 {
                                            
                                            let mut final_place_block = selected_block;
                                            let mut placement_x = prev_map_x;
                                            let mut placement_y = prev_map_y;
                                            let mut placement_z = prev_map_z;
                                            let mut replace_target = false;
                                            let mut should_place = true;

                                            if (selected_block >= 47 && selected_block <= 52) || selected_block == 113 || selected_block == 114 { // Crafting eşyaları yere konulamaz
                                                should_place = false;
                                            }
                                            // Halat (46) ve su (6 / akan su 100-106) yere konulamaz
                                            if selected_block == 46 || selected_block == 6 || (selected_block >= 100 && selected_block <= 106) {
                                                should_place = false;
                                            }
                                            // Bitkiler (cross-quad): altında katı destek yoksa konulamaz (havada/üst üste olmasın)
                                            if matches!(crate::blocks::def(selected_block).render, crate::blocks::RenderType::Cross { .. }) {
                                                let below = self.get_block_at(prev_map_x, prev_map_y, prev_map_z - 1);
                                                let solid_support = below != 0 && below != 6
                                                    && !matches!(crate::blocks::def(below).render, crate::blocks::RenderType::Cross { .. });
                                                if !solid_support {
                                                    should_place = false;
                                                }
                                            }

                                            if replace_target {
                                                placement_x = map_x;
                                                placement_y = map_y;
                                                placement_z = map_z;
                                            }

                                            if should_place {
                                            // === SNEAK: ÜSTÜNDE DURDUĞUN BLOĞA BAKINCA BAKTIĞIN YÖNE KOY ===
                                            // Kenarda dur → sneak → ayağının dibindeki bloğa bak → gitmesini istediğin yöne dön → koy.
                                            let sneaking = self.keys_down.contains(&KeyCode::ControlLeft);
                                            if sneaking {
                                                let feet_bx = cam_pos.x.floor() as i32;
                                                let feet_by = cam_pos.y.floor() as i32;
                                                let feet_bz = (cam_pos.z - 1.7).floor() as i32;
                                                if map_x == feet_bx && map_y == feet_by && map_z == feet_bz {
                                                    let dx = if cam_front.x.abs() > cam_front.y.abs() { if cam_front.x > 0.0 { 1 } else { -1 } } else { 0 };
                                                    let dy = if cam_front.y.abs() >= cam_front.x.abs() { if cam_front.y > 0.0 { 1 } else { -1 } } else { 0 };
                                                    if (dx != 0 || dy != 0) && self.get_block_at(map_x + dx, map_y + dy, map_z) == 0 {
                                                        placement_x = map_x + dx;
                                                        placement_y = map_y + dy;
                                                        placement_z = map_z;
                                                    }
                                                }
                                            }
                                            // Gövdeyle (AABB) çakışan hedefi engelle (içine girmesin)
                                            let p_width = 0.8;
                                            let p_height = 1.6;
                                            let intersect_x = (placement_x as f32) < (cam_pos.x + p_width / 2.0) && (placement_x as f32 + 1.0) > (cam_pos.x - p_width / 2.0);
                                            let intersect_y = (placement_y as f32) < (cam_pos.y + p_width / 2.0) && (placement_y as f32 + 1.0) > (cam_pos.y - p_width / 2.0);
                                            let intersect_z = (placement_z as f32) < (cam_pos.z + 0.2) && (placement_z as f32 + 1.0) > (cam_pos.z - p_height);
                                            let is_inside_player = intersect_x && intersect_y && intersect_z;

                                            if !is_inside_player || replace_target { // replace_target ise player içinde olsa bile izin verilebilir
                                                let p_chunk_x = (placement_x as f32 / 16.0).floor() as i32;
                                                let p_chunk_y = (placement_y as f32 / 16.0).floor() as i32;
                                                let p_chunk_z = (placement_z as f32 / 16.0).floor() as i32;
                                                let p_local_x = placement_x.rem_euclid(16);
                                                let p_local_y = placement_y.rem_euclid(16);
                                                let p_local_z = placement_z.rem_euclid(16);

                                                if let Some(p_chunk_data) = self.chunk_cache.get_mut(&(p_chunk_x, p_chunk_y, p_chunk_z)) {
                                                    let p_index = (p_local_z * 256) + (p_local_y * 16) + p_local_x;
                                                    
                                                    let existing_block = p_chunk_data[p_index as usize] & 0xFF;
                                                    let is_water = existing_block == 6 || (existing_block >= 100 && existing_block <= 106);
                                                    
                                                    if existing_block == 0 || is_water || replace_target {
                                                    // Yaratıcılık modunda eşya tükenmez (sınırsız)
                                                    let placed_ok = if self.game_mode == GameMode::Creative {
                                                        self.inventory.slots[self.inventory.selected_slot].is_some()
                                                    } else {
                                                        self.inventory.consume_selected()
                                                    };
                                                    if placed_ok {
                                                        if let Some(audio) = &self.audio_engine {
                                                            audio.play_sound("sounds/place.ogg");
                                                        }
                                                        p_chunk_data[p_index as usize] = (p_chunk_data[p_index as usize] & 0xFFFFFF00) | (final_place_block as u32 & 0xFF);

                                                        if final_place_block == 9 {
                                                            self.light_sources.insert((placement_x, placement_y, placement_z));
                                                            self.propagate_torchlight(placement_x, placement_y, placement_z, 15);
                                                            self.propagate_heat(placement_x, placement_y, placement_z, 160); // Torch emits heat
                                                        } else {
                                                            let is_transparent = final_place_block == 0 || final_place_block == 6 || final_place_block == 7 || final_place_block == 8 || final_place_block == 15 || final_place_block == 40 || final_place_block == 41 || final_place_block == 42 || (final_place_block >= 26 && final_place_block <= 32) || (final_place_block >= 100 && final_place_block <= 106) || (final_place_block >= 43 && final_place_block <= 52);
                                                            self.light_sources.remove(&(placement_x, placement_y, placement_z));
                                                            if !is_transparent {
                                                                self.remove_torchlight(placement_x, placement_y, placement_z);
                                                                self.remove_sunlight(placement_x, placement_y, placement_z);
                                                            }
                                                        }

                                                        // KOYMA İÇİNDEKİ CACHE TEMİZLİĞİ:
                                                        self.invalidate_mesh_cache_for_block(
                                                            p_chunk_x, p_chunk_y, p_chunk_z,
                                                            p_local_x, p_local_y, p_local_z,
                                                        );
                                                        self.mesh_dirty = true;
                                                        self.queue_surrounding_blocks(
                                                            placement_x, placement_y, placement_z,
                                                        );
                                                        self.evaluate_and_propagate_support(placement_x, placement_y, placement_z);

                                                        // Blok oyuncuyla çakışıyorsa oyuncuyu yatayda en yakın boş tarafa it (içinde sıkışma)
                                                        let pw = 0.4;
                                                        let bx0 = placement_x as f32; let bx1 = bx0 + 1.0;
                                                        let by0 = placement_y as f32; let by1 = by0 + 1.0;
                                                        let bz0 = placement_z as f32; let bz1 = bz0 + 1.0;
                                                        let ov_x = (cam_pos.x + pw > bx0) && (cam_pos.x - pw < bx1);
                                                        let ov_y = (cam_pos.y + pw > by0) && (cam_pos.y - pw < by1);
                                                        let ov_z = (cam_pos.z + 0.2 > bz0) && (cam_pos.z - p_height < bz1);
                                                        if ov_x && ov_y && ov_z {
                                                            let pen_xp = bx1 - (cam_pos.x - pw);
                                                            let pen_xn = (cam_pos.x + pw) - bx0;
                                                            let pen_yp = by1 - (cam_pos.y - pw);
                                                            let pen_yn = (cam_pos.y + pw) - by0;
                                                            let mut np = cam_pos;
                                                            if pen_xp.min(pen_xn) <= pen_yp.min(pen_yn) {
                                                                np.x = if pen_xp < pen_xn { bx1 + pw + 0.001 } else { bx0 - pw - 0.001 };
                                                            } else {
                                                                np.y = if pen_yp < pen_yn { by1 + pw + 0.001 } else { by0 - pw - 0.001 };
                                                            }
                                                            self.camera_pos = Some(np);
                                                            self.prev_camera_pos = Some(np);
                                                        }
                                                    }
                                                }
                                            }
                                        }
                                        } // should_place
                                        } // else if
                                    } // if button == Right
                                    hit = true;
                                    break;
                                }
                            }
                            prev_map_x = map_x;
                            prev_map_y = map_y;
                            prev_map_z = map_z;
                        }
                        if !hit {
                            println!("Işın boşluğa gitti.");
                        }
                    }
                }
            }

            // Oyun motorunun asıl kalbi (Frame çizimi) burada atacak
            WindowEvent::RedrawRequested => {
                self.process_block_ticks();
                unsafe {
                    // Güvenli referanslarımızı açıyoruz
                    let device = self.device.as_ref().unwrap().clone();
                    let swapchain_loader = self.swapchain_loader.as_ref().unwrap().clone();
                    let swapchain = self.swapchain.unwrap();
                    let command_buffer = self.command_buffer.unwrap();
                    let in_flight_fence = self.in_flight_fence.unwrap();
                    let image_available_sem = self.image_available_semaphore.unwrap();
                    let render_finished_sem = self.render_finished_semaphore.unwrap();

                    device
                        .wait_for_fences(&[in_flight_fence], true, std::u64::MAX)
                        .unwrap();

                    // 2. Swapchain'den sıradaki boş tuvalin (Image) indeksini istiyoruz
                    let acquire_result = swapchain_loader.acquire_next_image(
                        swapchain,
                        std::u64::MAX,
                        image_available_sem,
                        vk::Fence::null(),
                    );

                    let (image_index, is_suboptimal) = match acquire_result {
                        Ok(result) => result,
                        Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => {
                            println!(
                                "RedrawRequested: Swapchain güncel değil, yeniden oluşturuluyor."
                            );
                            self.recreate_swapchain();
                            if let Some(window) = &self.window {
                                window.request_redraw();
                            }
                            return;
                        }
                        Err(e) => panic!("Swapchain acquire failed: {:?}", e),
                    };

                    if self.window_resized {
                        self.window_resized = false;
                        self.recreate_swapchain();
                        if let Some(window) = &self.window {
                            window.request_redraw();
                        }
                        return;
                    }

                    device.reset_fences(&[in_flight_fence]).unwrap(); // YENİ YERİ: Early return'lerden sonra!

                    // === FPS KAMERA FİZİĞİ VE MATRİSLER ===

                    let now = Instant::now();
                    let delta_time = now
                        .duration_since(self.last_frame_time.unwrap())
                        .as_secs_f32()
                        .min(0.05);
                    self.last_frame_time = Some(now);

                    // === AABB FİZİK VE HAREKET MOTORU ===

                    self.physics_accumulator += delta_time;
                    let tick_rate = 1.0 / 64.0;

                    while self.physics_accumulator >= tick_rate {
                        self.update_physics(tick_rate);
                        self.physics_accumulator -= tick_rate;
                    }

                    // === VARLIK (ENTITY) GÜNCELLEMESİ ===
                    if self.game_state == GameState::Playing {
                        self.update_entities(delta_time);
                    }

                    // Physics updated self, so we read the latest state:
                    let cam_pos = self.camera_pos.unwrap();
                    let cam_front = self.camera_front.unwrap();
                    let cam_up = self.camera_up.unwrap();

                    // ============================================

                    let current_extent = self.swapchain_extent.unwrap();

                    // === 1. MPSC KANALINDAN GELEN PAKETLERİ OKU ===
                    let mut new_chunks_arrived = false;
                    if self.chunk_receiver.is_some() {
                        while let Ok((coords, data)) =
                            self.chunk_receiver.as_ref().unwrap().try_recv()
                        {
                            self.chunk_cache.insert(coords, data);
                            self.generating_chunks.remove(&coords);
                            new_chunks_arrived = true;

                            let (cx, cy, cz) = coords;
                            // Işık Kaynaklarını (9) Tara ve Ekle
                            for z in 0..16 {
                                for y in 0..16 {
                                    for x in 0..16 {
                                        let block_index = (z * 256) + (y * 16) + x;
                                        let block_type = (data[block_index as usize] & 0xFF) as u32;
                                        if block_type == 9 {
                                            self.light_sources.insert((
                                                cx * 16 + x,
                                                cy * 16 + y,
                                                cz * 16 + z,
                                            ));
                                            self.propagate_heat(cx * 16 + x, cy * 16 + y, cz * 16 + z, 160); // Torch generates heat
                                        }
                                    }
                                }
                            }

                            // YENİ: Akıllı Komşu Temizliği (Smart Neighbor Invalidation)
                            let (cx, cy, cz) = coords;
                            let neighbors = [
                                (cx - 1, cy, cz), (cx + 1, cy, cz),
                                (cx, cy - 1, cz), (cx, cy + 1, cz),
                                (cx, cy, cz - 1), (cx, cy, cz + 1)
                            ];
                            for n in neighbors {
                                if self.mesh_cache.contains_key(&n) {
                                    self.dirty_meshes.insert(n);
                                    self.urgent_upload_chunks.insert(n);
                                }
                            }
                        }
                    }

                    let mut new_meshes_arrived = false;
                    if self.mesh_receiver.is_some() {
                        while let Ok((coords, mesh)) =
                            self.mesh_receiver.as_ref().unwrap().try_recv()
                        {
                            let v_count = mesh.vertices.len();
                            let op_count = mesh.indices.len();
                            let tr_count = mesh.transparent_indices.len();
                            let i_count = op_count + tr_count;

                            if v_count > 0 && i_count > 0 {
                                let v_size_bytes = (v_count * std::mem::size_of::<Vertex>()) as u32;
                                let i_size_bytes = (i_count * std::mem::size_of::<u32>()) as u32;

                                // Eski tahsisi al ama HENÜZ serbest bırakma (Flickering önlemek için yeni hafıza başka yerden gelsin)
                                let old_alloc = self.chunk_allocations.get(&coords).cloned();

                                let v_offset_bytes = self
                                    .vertex_allocator
                                    .as_mut()
                                    .unwrap()
                                    .allocate(v_size_bytes);
                                let i_offset_bytes = self
                                    .index_allocator
                                    .as_mut()
                                    .unwrap()
                                    .allocate(i_size_bytes);

                                if let (Some(v_off), Some(i_off)) = (v_offset_bytes, i_offset_bytes)
                                {
                                    // Upload Vertices
                                    let v_ptr = device
                                        .map_memory(
                                            self.vertex_megabuffer_memory.unwrap(),
                                            v_off as u64,
                                            v_size_bytes as u64,
                                            vk::MemoryMapFlags::empty(),
                                        )
                                        .unwrap();
                                    std::ptr::copy_nonoverlapping(
                                        mesh.vertices.as_ptr(),
                                        v_ptr.cast(),
                                        v_count,
                                    );
                                    device.unmap_memory(self.vertex_megabuffer_memory.unwrap());

                                    // Upload Indices
                                    let i_ptr = device
                                        .map_memory(
                                            self.index_megabuffer_memory.unwrap(),
                                            i_off as u64,
                                            i_size_bytes as u64,
                                            vk::MemoryMapFlags::empty(),
                                        )
                                        .unwrap();
                                    let i_ptr_u32 = i_ptr as *mut u32;
                                    std::ptr::copy_nonoverlapping(
                                        mesh.indices.as_ptr(),
                                        i_ptr_u32,
                                        op_count,
                                    );
                                    std::ptr::copy_nonoverlapping(
                                        mesh.transparent_indices.as_ptr(),
                                        i_ptr_u32.add(op_count),
                                        tr_count,
                                    );
                                    device.unmap_memory(self.index_megabuffer_memory.unwrap());

                                    self.chunk_allocations.insert(
                                        coords,
                                        ChunkAllocation {
                                            vertex_offset: v_off
                                                / std::mem::size_of::<Vertex>() as u32,
                                            index_offset: i_off / std::mem::size_of::<u32>() as u32,
                                            vertex_count: v_count as u32,
                                            opaque_index_count: op_count as u32,
                                            transparent_index_count: tr_count as u32,
                                            vertex_size_bytes: v_size_bytes,
                                            index_size_bytes: i_size_bytes,
                                        },
                                    );
                                    
                                    // YENİ TAHSISE VERİLERİ YAZDIKTAN SONRA ESKİSİNİ SİLİYORUZ (FLICKERING ÇÖZÜMÜ)
                                    if let Some(alloc) = old_alloc {
                                        self.vertex_allocator.as_mut().unwrap().free(
                                            alloc.vertex_offset as u32 * std::mem::size_of::<Vertex>() as u32,
                                            alloc.vertex_size_bytes,
                                        );
                                        self.index_allocator.as_mut().unwrap().free(
                                            alloc.index_offset as u32 * std::mem::size_of::<u32>() as u32,
                                            alloc.index_size_bytes,
                                        );
                                    }
                                } else {
                                    println!("⚠️ MEGABUFFER DOLDU! Chunk atlanıyor: {:?}", coords);
                                }
                            } else {
                                // v_count veya i_count 0 ise mesh tamamen boşalmıştır, eski belleği de temizle!
                                if let Some(alloc) = self.chunk_allocations.remove(&coords) {
                                    self.vertex_allocator.as_mut().unwrap().free(
                                        alloc.vertex_offset as u32 * std::mem::size_of::<Vertex>() as u32,
                                        alloc.vertex_size_bytes,
                                    );
                                    self.index_allocator.as_mut().unwrap().free(
                                        alloc.index_offset as u32 * std::mem::size_of::<u32>() as u32,
                                        alloc.index_size_bytes,
                                    );
                                }
                            }

                            self.mesh_cache.insert(coords, mesh);
                            self.generating_meshes.remove(&coords);
                            new_meshes_arrived = true;
                            
                            // HER YENİ MESH GELDİĞİNDE GPU'YA BİLDİR! (Yoksa oyuncu hareket ederken ilerideki chunklar görünmez olur)
                            self.urgent_gpu_upload = true;
                            
                            if self.urgent_upload_chunks.contains(&coords) {
                                self.urgent_upload_chunks.remove(&coords);
                            }
                        }
                    }

                    if new_chunks_arrived || new_meshes_arrived {
                        self.mesh_dirty = true;
                    }

                    // === 1.5 LOADING -> PLAYING GEÇİŞİ ===
                    if self.game_state == GameState::Loading {
                        if self.mesh_cache.len() > 200 {
                            self.game_state = GameState::Playing;
                            println!("✅ Dünya başarıyla yüklendi! ({} mesh hazır)", self.mesh_cache.len());
                            
                            if self.is_new_world {
                                println!("🌍 Yeni dünyadasınız, güvenli zemin aranıyor...");
                                let mut spawn_z = 100.0;
                                // Merkez (0,0) koordinatlarında gökyüzünden aşağı inerek en yüksek katı bloğu bul
                                'z_search: for cz in (0..=23).rev() {
                                    if let Some(chunk_data) = self.chunk_cache.get(&(0, 0, cz)) {
                                        for lz in (0..16).rev() {
                                            let block_index = (lz * 256) + (0 * 16) + 0;
                                            let block_type = chunk_data[block_index as usize] & 0xFF;
                                            // Katı zemin kontrolü (Boşluk=0, Su=6, Buz=15, Yaprak=7)
                                            if block_type != 0 && block_type != 6 && block_type != 15 && block_type != 7 {
                                                spawn_z = (cz * 16 + lz) as f32 + 2.5; // Zeminin 2.5 blok üstü
                                                break 'z_search;
                                            }
                                        }
                                    }
                                }
                                println!("📍 Karakter {} yüksekliğine ışınlanıyor.", spawn_z);
                                self.camera_pos = Some(cgmath::Point3::new(0.5, 0.5, spawn_z));
                                self.is_new_world = false;
                            }
                        }
                    }

                    // === 2. RADAR VE İŞÇİ ATAMASI (ASENKRON ÜRETİM) ===
                    let player_chunk_x = (cam_pos.x / 16.0).floor() as i32;
                    let player_chunk_y = (cam_pos.y / 16.0).floor() as i32;
                    let player_chunk_z = (cam_pos.z / 16.0).floor() as i32;
                    let clamped_chunk_z = player_chunk_z.clamp(-8, 23);
                    let player_chunk = (player_chunk_x, player_chunk_y, clamped_chunk_z);

                    if self.current_chunk != player_chunk {
                        self.current_chunk = player_chunk;
                        self.mesh_dirty = true;
                        
                        // OYUNCU YENİ CHUNKA GEÇTİĞİNDE ESKİ CHUNKLAR SİLİNİR, GPU'YA HEMEN BİLDİR!
                        self.urgent_gpu_upload = true;

                        let retention_radius_h = 8; // Yatay tutma yarıçapı
                        let retention_radius_v = 8; // Dikey tutma yarıçapı
                        let mut to_remove = Vec::new();
                        for &(cx, cy, cz) in self.mesh_cache.keys() {
                            if (cx - player_chunk_x).abs() > retention_radius_h
                                || (cy - player_chunk_y).abs() > retention_radius_h
                                || (cz - clamped_chunk_z).abs() > retention_radius_v
                            {
                                to_remove.push((cx, cy, cz));
                            }
                        }
                        for coords in to_remove {
                            self.remove_mesh(coords);
                        }
                        self.chunk_cache.retain(|&(cx, cy, cz), _| {
                            (cx - player_chunk_x).abs() <= retention_radius_h
                                && (cy - player_chunk_y).abs() <= retention_radius_h
                                && (cz - clamped_chunk_z).abs() <= retention_radius_v
                        });
                        self.generating_chunks.retain(|&(cx, cy, cz)| {
                            (cx - player_chunk_x).abs() <= retention_radius_h
                                && (cy - player_chunk_y).abs() <= retention_radius_h
                                && (cz - clamped_chunk_z).abs() <= retention_radius_v
                        });
                    }

                    // İşçilere mesafe-sıralı dikey sütunları ata!
                    let spawn_budget = 8_usize; // Boğulmayı önlemek için frame başına 8 chunk

                    // Mesafe-bazlı öncelikli spawn: Oyuncuya yakın chunk'lar önce üretilir
                    let mut spawn_targets: Vec<(i32, i32, i32)> = Vec::new();
                    for dy in -7..=7 {
                        for dx in -7..=7 {
                            let target_x = player_chunk_x + dx;
                            let target_y = player_chunk_y + dy;
                            for target_z in -8..=23 {
                                if !self
                                    .chunk_cache
                                    .contains_key(&(target_x, target_y, target_z))
                                    && !self
                                        .generating_chunks
                                        .contains(&(target_x, target_y, target_z))
                                {
                                    spawn_targets.push((target_x, target_y, target_z));
                                }
                            }
                        }
                    }
                    // Oyuncuya en yakın chunk'ları önce sırala
                    spawn_targets.sort_by_key(|&(tx, ty, tz)| {
                        let dx = tx - player_chunk_x;
                        let dy = ty - player_chunk_y;
                        let dz = tz - clamped_chunk_z;
                        dx * dx + dy * dy + dz * dz
                    });

                    for (target_x, target_y, target_z) in
                        spawn_targets.into_iter().take(spawn_budget)
                    {
                        self.generating_chunks
                            .insert((target_x, target_y, target_z));
                        let tx = self.chunk_sender.as_ref().unwrap().clone();
                        let chunk_seed = self.world_seed;
                        rayon::spawn(move || {
                            let data = worker_generate_chunk(target_x, target_y, target_z, chunk_seed);
                            let _ = tx.send(((target_x, target_y, target_z), data));
                        });
                    }

                    // === 3. MESH (AĞ) ÖRÜMÜ VE EKRAN KARTINA KOPYALAMA ===
                    let mut meshes_spawned_this_frame = 0;
                    let max_meshes_to_spawn = 4; // Her frame en fazla 4 mesh görevini arka plana at
                    let mut new_mesh_tasks_sent = false;

                    let mesh_z_min = (clamped_chunk_z - 4).max(-8);
                    let mesh_z_max = (clamped_chunk_z + 4).min(23);

                    for dy in -6..=6 {
                        for dx in -6..=6 {
                            let target_x = player_chunk_x + dx;
                            let target_y = player_chunk_y + dy;

                            for target_z in mesh_z_min..=mesh_z_max {
                                let coords = (target_x, target_y, target_z);
                                if self.chunk_cache.contains_key(&coords) {
                                    let is_missing = !self.mesh_cache.contains_key(&coords);
                                    let is_dirty = self.dirty_meshes.contains(&coords);

                                    if (is_missing || is_dirty)
                                        && !self.generating_meshes.contains(&coords)
                                    {
                                        if meshes_spawned_this_frame < max_meshes_to_spawn {
                                            self.dirty_meshes.remove(&coords);
                                            // Verileri arka plan işçisine kopyala
                                            let center = *self.chunk_cache.get(&coords).unwrap();
                                            let mut is_empty = true;
                                            for &d in &center {
                                                if d != 0 {
                                                    is_empty = false;
                                                    break;
                                                }
                                            }

                                            if is_empty {
                                                // Boşsa hemen boş mesh ekle
                                                self.mesh_cache.insert(
                                                    coords,
                                                    ChunkMesh {
                                                        vertices: Vec::new(),
                                                        indices: Vec::new(),
                                                        transparent_indices: Vec::new(),
                                                    },
                                                );
                                                if self.urgent_upload_chunks.contains(&coords) {
                                                    self.urgent_upload_chunks.remove(&coords);
                                                    self.urgent_gpu_upload = true;
                                                }
                                            } else {
                                                let nx = self
                                                    .chunk_cache
                                                    .get(&(target_x - 1, target_y, target_z))
                                                    .copied();
                                                let px = self
                                                    .chunk_cache
                                                    .get(&(target_x + 1, target_y, target_z))
                                                    .copied();
                                                let ny = self
                                                    .chunk_cache
                                                    .get(&(target_x, target_y - 1, target_z))
                                                    .copied();
                                                let py = self
                                                    .chunk_cache
                                                    .get(&(target_x, target_y + 1, target_z))
                                                    .copied();
                                                let nz = self
                                                    .chunk_cache
                                                    .get(&(target_x, target_y, target_z - 1))
                                                    .copied();
                                                let pz = self
                                                    .chunk_cache
                                                    .get(&(target_x, target_y, target_z + 1))
                                                    .copied();

                                                self.generating_meshes.insert(coords);
                                                let tx = self.mesh_sender.as_ref().unwrap().clone();

                                                // Açık sandık bu chunk'ta mı? Yerel koordinatını mesher'a geçir.
                                                let open_chest_local = self.chest_anim_pos.and_then(|(ocx, ocy, ocz)| {
                                                    if ocx.div_euclid(16) == target_x
                                                        && ocy.div_euclid(16) == target_y
                                                        && ocz.div_euclid(16) == target_z
                                                    {
                                                        Some((ocx.rem_euclid(16), ocy.rem_euclid(16), ocz.rem_euclid(16)))
                                                    } else {
                                                        None
                                                    }
                                                });

                                                // Rayon ile tüm CPU çekirdeklerini kullan!
                                                rayon::spawn(move || {
                                                    let mesh = worker_build_chunk_mesh(
                                                        target_x, target_y, target_z, center, nx,
                                                        px, ny, py, nz, pz,
                                                        open_chest_local,
                                                    );
                                                    let _ = tx.send((coords, mesh));
                                                });
                                                meshes_spawned_this_frame += 1;
                                                new_mesh_tasks_sent = true;
                                            }
                                        } else {
                                            self.mesh_dirty = true; // Hepsini yapamadık, sonra devam et
                                        }
                                    }
                                }
                            }
                        }
                    }

                    // Sadece düzenleme yapıldıysa VEYA 500ms geçip tüm meshler bittiyse GPU'yu güncelle
                    let mut should_upload_to_gpu = false;

                    if self.urgent_gpu_upload {
                        should_upload_to_gpu = true;
                    } else if self.mesh_dirty && self.generating_meshes.is_empty() {
                        let ready = self.last_mesh_rebuild.map_or(true, |t| {
                            now.duration_since(t) >= Duration::from_millis(500)
                        });
                        if ready && !new_mesh_tasks_sent {
                            should_upload_to_gpu = true;
                        }
                    }

                    if should_upload_to_gpu {
                        let mut opaque_commands = Vec::new();
                        let mut transparent_commands_with_dist = Vec::new();

                        for dy in -6..=6 {
                            for dx in -6..=6 {
                                let target_x = player_chunk_x + dx;
                                let target_y = player_chunk_y + dy;
                                for target_z in mesh_z_min..=mesh_z_max {
                                    if let Some(alloc) =
                                        self.chunk_allocations.get(&(target_x, target_y, target_z))
                                    {
                                        if alloc.opaque_index_count > 0 {
                                            opaque_commands.push(vk::DrawIndexedIndirectCommand {
                                                index_count: alloc.opaque_index_count,
                                                instance_count: 1,
                                                first_index: alloc.index_offset,
                                                vertex_offset: alloc.vertex_offset as i32,
                                                first_instance: 0,
                                            });
                                        }
                                        if alloc.transparent_index_count > 0 {
                                            // Chunk merkezinin kameraya olan uzaklığının karesi (magnitude2)
                                            let chunk_center_x = target_x as f32 * 16.0 + 8.0;
                                            let chunk_center_y = target_y as f32 * 16.0 + 8.0;
                                            let chunk_center_z = target_z as f32 * 16.0 + 8.0;
                                            let dist_sq = (chunk_center_x - cam_pos.x).powi(2)
                                                + (chunk_center_y - cam_pos.y).powi(2)
                                                + (chunk_center_z - cam_pos.z).powi(2);

                                            transparent_commands_with_dist.push((
                                                vk::DrawIndexedIndirectCommand {
                                                    index_count: alloc.transparent_index_count,
                                                    instance_count: 1,
                                                    first_index: alloc.index_offset
                                                        + alloc.opaque_index_count,
                                                    vertex_offset: alloc.vertex_offset as i32,
                                                    first_instance: 0,
                                                },
                                                dist_sq,
                                            ));
                                        }
                                    }
                                }
                            }
                        }

                        // Uzaktan yakına doğru sırala (Back-to-Front). Büyük mesafe önce çizilecek.
                        transparent_commands_with_dist.sort_by(|a, b| {
                            b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal)
                        });

                        let transparent_commands: Vec<_> = transparent_commands_with_dist
                            .into_iter()
                            .map(|(cmd, _)| cmd)
                            .collect();

                        let opaque_size = (opaque_commands.len()
                            * std::mem::size_of::<vk::DrawIndexedIndirectCommand>())
                            as u64;
                        let transparent_size = (transparent_commands.len()
                            * std::mem::size_of::<vk::DrawIndexedIndirectCommand>())
                            as u64;

                        if opaque_size > 0 {
                            let ptr = device
                                .map_memory(
                                    self.indirect_buffer_opaque_memory.unwrap(),
                                    0,
                                    opaque_size,
                                    vk::MemoryMapFlags::empty(),
                                )
                                .unwrap();
                            std::ptr::copy_nonoverlapping(
                                opaque_commands.as_ptr(),
                                ptr.cast(),
                                opaque_commands.len(),
                            );
                            device.unmap_memory(self.indirect_buffer_opaque_memory.unwrap());
                        }
                        if transparent_size > 0 {
                            let ptr = device
                                .map_memory(
                                    self.indirect_buffer_transparent_memory.unwrap(),
                                    0,
                                    transparent_size,
                                    vk::MemoryMapFlags::empty(),
                                )
                                .unwrap();
                            std::ptr::copy_nonoverlapping(
                                transparent_commands.as_ptr(),
                                ptr.cast(),
                                transparent_commands.len(),
                            );
                            device.unmap_memory(self.indirect_buffer_transparent_memory.unwrap());
                        }

                        // We repurpose these to store the DRAW COUNT
                        self.cached_opaque_index_count = opaque_commands.len() as u32;
                        self.cached_transparent_index_count = transparent_commands.len() as u32;

                        self.mesh_dirty = false;
                        self.urgent_gpu_upload = false;
                        self.last_mesh_rebuild = Some(now);
                    }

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
                        
                        // Lonsdaleit (53) kırılamaz — creative dahil hiçbir şekilde kırılmaz
                        // Su (6, akan su 100-106) ve lonsdaleit (53) kırılamaz
                        let is_water_target = target_block_type == 6 || (target_block_type >= 100 && target_block_type <= 106);
                        if self.is_left_clicking && target_block_type != 0 && !is_water_target && target_block_type != 53 {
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

                    // === GÜNDÜZ/GECE DÖNGÜSÜ ===
                    self.day_time += delta_time * (1.0 / 1800.0); // 30 Dakikada bir tam tur (1800 saniye)
                    if self.day_time > 1.0 {
                        self.day_time -= 1.0;
                    }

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

                    let ubo = UniformBufferObject {
                        model: Matrix4::from_scale(1.0),
                        view: Matrix4::look_at_rh(
                            render_eye,
                            render_eye + cam_front,
                            cam_up,
                        ),
                        proj: {
                            let mut p = cgmath::perspective(
                                cgmath::Deg(90.0),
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
                            0.0, 0.0
                        ),
                        inventory_slots: {
                            let mut arr = [cgmath::Vector4::new(0.0, 0.0, 0.0, 0.0); 10];
                            for (i, slot) in self.inventory.slots.iter().enumerate() {
                                let is_selected = if i == self.inventory.selected_slot { 1.0 } else { 0.0 };
                                if let Some(item) = slot {
                                    arr[i] = cgmath::Vector4::new(item.block_id as f32, item.count as f32, is_selected, 0.0);
                                } else {
                                    arr[i] = cgmath::Vector4::new(0.0, 0.0, is_selected, 0.0);
                                }
                            }
                            arr
                        },
                        main_inventory: {
                            let mut arr = [cgmath::Vector4::new(0.0, 0.0, 0.0, 0.0); 30];
                            for (i, slot) in self.inventory.main.iter().enumerate() {
                                if let Some(item) = slot {
                                    arr[i] = cgmath::Vector4::new(item.block_id as f32, item.count as f32, 0.0, 0.0);
                                }
                            }
                            arr
                        },
                        crafting_area: {
                            let mut arr = [cgmath::Vector4::new(0.0, 0.0, 0.0, 0.0); 5];
                            for (i, slot) in self.inventory.crafting_mat.iter().enumerate() {
                                if let Some(item) = slot {
                                    arr[i] = cgmath::Vector4::new(item.block_id as f32, item.count as f32, 0.0, 0.0);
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
                                cgmath::Vector4::new(item.block_id as f32, item.count as f32, 0.0, 0.0)
                            } else {
                                cgmath::Vector4::new(0.0, 0.0, 0.0, 0.0)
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
                            let mut arr = [cgmath::Vector4::new(0.0, 0.0, 0.0, 0.0); 24];
                            if let Some(pos) = self.open_chest_pos {
                                if let Some(chest) = self.chest_inventories.get(&pos) {
                                    for (i, slot) in chest.iter().enumerate() {
                                        if i < 24 {
                                            if let Some(item) = slot {
                                                arr[i] = cgmath::Vector4::new(item.block_id as f32, item.count as f32, 0.0, 0.0);
                                            }
                                        }
                                    }
                                }
                            }
                            arr
                        },
                    };

                    // === METİN MOTORU (TEXT ENGINE) VERTEX OLUŞTURMA ===
                    if self.inventory.selected_slot != self.last_selected_slot {
                        self.last_selected_slot = self.inventory.selected_slot;
                        self.last_slot_change_time = Instant::now();
                    }

                    let mut text_vertices = Vec::new();
                    let ui_scale = ((current_extent.width as f32) / 600.0).floor().max(2.0);
                    let slot_size = 28.0 * ui_scale;
                    let hotbar_width = slot_size * 10.0;
                    let start_x = (current_extent.width as f32 - hotbar_width) / 2.0;
                    let start_y = current_extent.height as f32 - slot_size - 10.0 * ui_scale;

                    let push_char = |verts: &mut Vec<TextVertex>, c: char, x: f32, y: f32, size: f32, color: [f32; 4]| {
                        let mut c_int = c as u32;
                        if c_int > 255 {
                            match c {
                                'Ç' => c_int = 128, 'ç' => c_int = 129, 'Ğ' => c_int = 130, 'ğ' => c_int = 131,
                                'İ' => c_int = 132, 'ı' => c_int = 133, 'Ö' => c_int = 134, 'ö' => c_int = 135,
                                'Ş' => c_int = 136, 'ş' => c_int = 137, 'Ü' => c_int = 138, 'ü' => c_int = 139,
                                _ => c_int = 63,
                            }
                        }
                        
                        let u = (c_int % 16) as f32 * (32.0 / 512.0);
                        let v = (c_int / 16) as f32 * (32.0 / 512.0);
                        let uw = 32.0 / 512.0;
                        let vh = 32.0 / 512.0;
                        
                        let v0 = TextVertex { pos_uv: [x, y, u, v], color };
                        let v1 = TextVertex { pos_uv: [x + size, y, u + uw, v], color };
                        let v2 = TextVertex { pos_uv: [x, y + size, u, v + vh], color };
                        let v3 = TextVertex { pos_uv: [x + size, y + size, u + uw, v + vh], color };
                        
                        verts.push(v0); verts.push(v1); verts.push(v2);
                        verts.push(v2); verts.push(v1); verts.push(v3);
                    };

                    let mut push_string = |verts: &mut Vec<TextVertex>, s: &str, mut x: f32, y: f32, size: f32, color: [f32; 4]| {
                        for c in s.chars() {
                            push_char(verts, c, x, y, size, color);
                            x += size * 0.55; 
                        }
                    };

                    if self.game_state == GameState::Playing {
                        // Envanterdeki eşya sayılarını (count) yaz
                        let text_size = 10.0 * ui_scale;
                        
                        let draw_count = |verts: &mut Vec<TextVertex>, count: u32, slot_x: f32, slot_y: f32| {
                            if count > 1 {
                                let text = format!("{}", count);
                                let text_width = text.chars().count() as f32 * text_size * 0.55;
                                let text_x = slot_x + slot_size - text_width - 2.0 * ui_scale;
                                let text_y = slot_y + slot_size - text_size - 2.0 * ui_scale; // Sağ alt köşe
                                // push_string cannot be captured directly if mutably borrowing verts, so we inline it
                                // Actually, let's just use push_string (which we will redefine outside or just inline the logic here)
                            }
                        };
                        
                        // We will inline the logic since push_string takes &mut Vec<TextVertex>
                        let mut draw_item_count = |verts: &mut Vec<TextVertex>, count: u32, slot_x: f32, slot_y: f32| {
                            if count > 1 {
                                let text = format!("{}", count);
                                let text_width = text.chars().count() as f32 * text_size * 0.55;
                                let mut cx = slot_x + slot_size - text_width - 2.0 * ui_scale;
                                let cy = slot_y + slot_size - text_size - 2.0 * ui_scale;
                                for c in text.chars() {
                                    // Inline push_char logic here? No, push_string is available
                                    // But push_string is defined above, we can just call it
                                }
                            }
                        };

                        // Let's just use a macro or inline loop for counts
                        // Hotbar
                        for (i, slot) in self.inventory.slots.iter().enumerate() {
                            if let Some(item) = slot {
                                if item.count > 1 {
                                    let text = format!("{}", item.count);
                                    let text_width = text.chars().count() as f32 * text_size * 0.55;
                                    let slot_x = start_x + (i as f32) * slot_size;
                                    let text_x = slot_x + slot_size - text_width - 2.0 * ui_scale;
                                    let text_y = start_y + slot_size - text_size - 2.0 * ui_scale;
                                    push_string(&mut text_vertices, &text, text_x, text_y, text_size, [0.75, 0.75, 0.75, 1.0]);
                                }
                            }
                        }

                        if self.inventory.is_open {
                            let cx = current_extent.width as f32 / 2.0;
                            let cy = current_extent.height as f32 / 2.0;
                            
                            // Left Main
                            let left_start_x = cx - 8.0 * slot_size;
                            let main_start_y = cy - 1.5 * slot_size;
                            for row in 0..3 {
                                for col in 0..5 {
                                    if let Some(item) = self.inventory.main[row * 5 + col] {
                                        if item.count > 1 {
                                            let text = format!("{}", item.count);
                                            let text_width = text.chars().count() as f32 * text_size * 0.55;
                                            let slot_x = left_start_x + col as f32 * slot_size;
                                            let slot_y = main_start_y + row as f32 * slot_size;
                                            push_string(&mut text_vertices, &text, slot_x + slot_size - text_width - 2.0 * ui_scale, slot_y + slot_size - text_size - 2.0 * ui_scale, text_size, [0.75, 0.75, 0.75, 1.0]);
                                        }
                                    }
                                }
                            }
                            
                            // Right Main
                            let right_start_x = cx + 3.0 * slot_size;
                            for row in 0..3 {
                                for col in 0..5 {
                                    if let Some(item) = self.inventory.main[15 + row * 5 + col] {
                                        if item.count > 1 {
                                            let text = format!("{}", item.count);
                                            let text_width = text.chars().count() as f32 * text_size * 0.55;
                                            let slot_x = right_start_x + col as f32 * slot_size;
                                            let slot_y = main_start_y + row as f32 * slot_size;
                                            push_string(&mut text_vertices, &text, slot_x + slot_size - text_width - 2.0 * ui_scale, slot_y + slot_size - text_size - 2.0 * ui_scale, text_size, [0.75, 0.75, 0.75, 1.0]);
                                        }
                                    }
                                }
                            }
                            
                            // Crafting Mat
                            let mat_start_x = cx - 2.5 * slot_size;
                            let mat_y = cy - slot_size / 2.0;
                            for i in 0..5 {
                                if let Some(item) = self.inventory.crafting_mat[i] {
                                    if item.count > 1 {
                                        let text = format!("{}", item.count);
                                        let text_width = text.chars().count() as f32 * text_size * 0.55;
                                        let slot_x = mat_start_x + i as f32 * slot_size;
                                        push_string(&mut text_vertices, &text, slot_x + slot_size - text_width - 2.0 * ui_scale, mat_y + slot_size - text_size - 2.0 * ui_scale, text_size, [0.75, 0.75, 0.75, 1.0]);
                                    }
                                }
                            }

                            // Cursor Item Text
                            if let Some(item) = self.inventory.dragged_item {
                                if item.count > 1 {
                                    let text = format!("{}", item.count);
                                    let text_width = text.chars().count() as f32 * text_size * 0.55;
                                    let slot_x = self.mouse_pos.0 as f32 - slot_size / 2.0;
                                    let slot_y = self.mouse_pos.1 as f32 - slot_size / 2.0;
                                    push_string(&mut text_vertices, &text, slot_x + slot_size - text_width - 2.0 * ui_scale, slot_y + slot_size - text_size - 2.0 * ui_scale, text_size, [1.0, 1.0, 0.5, 1.0]);
                                }
                            }
                        }

                        // Seçili bloğun adını yaz (3 saniye sonra kaybolsun)
                        let selected_block_id = self.inventory.get_selected_block_id();
                        let elapsed_time = self.last_slot_change_time.elapsed().as_secs_f32();
                        
                        if selected_block_id > 0 && elapsed_time < 3.0 {
                            let name = crate::blocks::def(selected_block_id).name;
                            
                            let size = 16.0 * ui_scale;
                            let text_width = name.chars().count() as f32 * size * 0.55;
                            let cx = (current_extent.width as f32 - text_width) / 2.0;
                            let cy = start_y - size - 35.0 * ui_scale; 
                            
                            let alpha = if elapsed_time > 2.0 { 3.0 - elapsed_time } else { 1.0 };
                            push_string(&mut text_vertices, name, cx, cy, size, [0.75, 0.75, 0.75, alpha]);
                        }
                    } else if self.game_state == GameState::Loading {
                        let cx = current_extent.width as f32 / 2.0;
                        let cy = current_extent.height as f32 / 2.0;
                        push_string(&mut text_vertices, "Dunya Yukleniyor...", cx, cy, 32.0, [1.0, 1.0, 1.0, 1.0]);
                    } else if self.game_state == GameState::MainMenu {
                        let cx = current_extent.width as f32 / 2.0;
                        let cy = current_extent.height as f32 / 2.0;
                        let size = 24.0 * ui_scale;
                        
                        let title = "PROJECT M - Alpha v0.2";
                        let title_size = size * 1.15; // ekrana sığsın
                        let title_w = title.chars().count() as f32 * title_size * 0.55;
                        push_string(&mut text_vertices, title, cx - title_w / 2.0, cy - 100.0 * ui_scale, title_size, [1.0, 0.2, 0.2, 1.0]);

                        let btn1 = "[ TEK OYUNCULU ]";
                        push_string(&mut text_vertices, btn1, cx - (btn1.chars().count() as f32 * size * 0.55) / 2.0, cy - 20.0 * ui_scale, size, [1.0, 1.0, 1.0, 1.0]);
                        
                        let btn2 = "[ AYARLAR ]";
                        push_string(&mut text_vertices, btn2, cx - (btn2.chars().count() as f32 * size * 0.55) / 2.0, cy + 30.0 * ui_scale, size, [0.5, 0.5, 0.5, 1.0]);
                        
                        let btn3 = "[ OYUNDAN CIK ]";
                        push_string(&mut text_vertices, btn3, cx - (btn3.chars().count() as f32 * size * 0.55) / 2.0, cy + 80.0 * ui_scale, size, [1.0, 1.0, 1.0, 1.0]);
                        
                    } else if self.game_state == GameState::WorldSelect {
                        let cx = current_extent.width as f32 / 2.0;
                        let size = 16.0 * ui_scale;
                        let mut cy = 50.0 * ui_scale;
                        
                        let title = "DUNYALAR";
                        push_string(&mut text_vertices, title, cx - (title.chars().count() as f32 * size * 0.55) / 2.0, cy, size * 1.5, [1.0, 1.0, 1.0, 1.0]);
                        cy += 60.0 * ui_scale;
                        
                        for (i, w) in self.worlds_list.iter().enumerate() {
                            let mut color = [0.8, 0.8, 0.8, 1.0];
                            if i == self.menu_selection { color = [1.0, 1.0, 0.2, 1.0]; }
                            let text = format!("{} ({:?})", w.name, w.mode);
                            push_string(&mut text_vertices, &text, cx - (text.chars().count() as f32 * size * 0.55) / 2.0, cy, size, color);
                            cy += 30.0 * ui_scale;
                        }
                        
                        cy += 20.0 * ui_scale;
                        if self.worlds_list.is_empty() {
                            let text = "Hic dunya yok!";
                            push_string(&mut text_vertices, text, cx - (text.chars().count() as f32 * size * 0.55) / 2.0, cy, size, [0.5, 0.5, 0.5, 1.0]);
                            cy += 30.0 * ui_scale;
                        } else {
                            let btn_load = "[ SECILENI YUKLE ]";
                            push_string(&mut text_vertices, btn_load, cx - (btn_load.chars().count() as f32 * size * 0.55) / 2.0, cy, size, [0.4, 1.0, 0.4, 1.0]);
                            cy += 30.0 * ui_scale;
                            let btn_del = "[ SECILENI SIL ]";
                            push_string(&mut text_vertices, btn_del, cx - (btn_del.chars().count() as f32 * size * 0.55) / 2.0, cy, size, [1.0, 0.4, 0.4, 1.0]);
                            cy += 30.0 * ui_scale;
                        }
                        
                        cy += 20.0 * ui_scale;
                        let btn_new = "[ YENI DUNYA OLUSTUR ]";
                        push_string(&mut text_vertices, btn_new, cx - (btn_new.chars().count() as f32 * size * 0.55) / 2.0, cy, size, [1.0, 1.0, 1.0, 1.0]);
                        cy += 30.0 * ui_scale;
                        let btn_back = "[ GERI ]";
                        push_string(&mut text_vertices, btn_back, cx - (btn_back.chars().count() as f32 * size * 0.55) / 2.0, cy, size, [1.0, 1.0, 1.0, 1.0]);

                    } else if self.game_state == GameState::WorldCreate {
                        let cx = current_extent.width as f32 / 2.0;
                        let size = 16.0 * ui_scale;
                        let mut cy = 100.0 * ui_scale;
                        
                        let title = "YENI DUNYA OLUSTUR";
                        push_string(&mut text_vertices, title, cx - (title.chars().count() as f32 * size * 0.55) / 2.0, cy, size * 1.5, [1.0, 1.0, 1.0, 1.0]);
                        cy += 80.0 * ui_scale;
                        
                        let input_text = format!("DUNYA ADI: {}", self.input_buffer);
                        push_string(&mut text_vertices, &input_text, cx - (input_text.chars().count() as f32 * size * 0.55) / 2.0, cy, size, [1.0, 1.0, 0.2, 1.0]);
                        cy += 60.0 * ui_scale;
                        
                        let mode_str = match self.game_mode { GameMode::Survival => "HAYATTA KALMA", GameMode::Creative => "YARATICILIK" };
                        let mode_text = format!("[ MOD: {} ]", mode_str);
                        push_string(&mut text_vertices, &mode_text, cx - (mode_text.chars().count() as f32 * size * 0.55) / 2.0, cy, size, [0.4, 0.8, 1.0, 1.0]);
                        cy += 60.0 * ui_scale;
                        
                        let btn_create = "[ OLUSTUR VE BASLA ]";
                        push_string(&mut text_vertices, btn_create, cx - (btn_create.chars().count() as f32 * size * 0.55) / 2.0, cy, size, [0.4, 1.0, 0.4, 1.0]);
                        cy += 40.0 * ui_scale;
                        let btn_back = "[ IPTAL ]";
                        push_string(&mut text_vertices, btn_back, cx - (btn_back.chars().count() as f32 * size * 0.55) / 2.0, cy, size, [1.0, 1.0, 1.0, 1.0]);
                    } else if self.game_state == GameState::PauseMenu {
                        let cx = current_extent.width as f32 / 2.0;
                        let cy = current_extent.height as f32 / 2.0;
                        let size = 24.0 * ui_scale;
                        
                        let title = "DURAKLATILDI";
                        push_string(&mut text_vertices, title, cx - (title.chars().count() as f32 * size * 0.55) / 2.0, cy - 100.0 * ui_scale, size * 1.5, [1.0, 1.0, 1.0, 1.0]);

                        let btn1 = "[ OYUNA DON ]";
                        push_string(&mut text_vertices, btn1, cx - (btn1.chars().count() as f32 * size * 0.55) / 2.0, cy - 20.0 * ui_scale, size, [0.4, 1.0, 0.4, 1.0]);
                        
                        let btn2 = "[ KAYDET VE MENUYE DON ]";
                        push_string(&mut text_vertices, btn2, cx - (btn2.chars().count() as f32 * size * 0.55) / 2.0, cy + 40.0 * ui_scale, size, [1.0, 0.4, 0.4, 1.0]);
                    }

                    // Dinamik Text Buffer'a Kopyala
                    let text_vertex_count = text_vertices.len();
                    if text_vertex_count > 0 {
                        let size = (text_vertex_count * std::mem::size_of::<TextVertex>()) as u64;
                        unsafe {
                            let data_ptr = device.map_memory(self.text_vertex_buffers_memory[image_index as usize], 0, size, vk::MemoryMapFlags::empty()).unwrap();
                            std::ptr::copy_nonoverlapping(text_vertices.as_ptr(), data_ptr.cast(), text_vertices.len());
                            device.unmap_memory(self.text_vertex_buffers_memory[image_index as usize]);
                        }
                    }

                    // === GÜNEŞ MESH'İNİ GÜNCELLE (BILLBOARD) ===
                    let cam_right = cam_front.cross(cam_up).normalize();
                    let cam_up_actual = cam_right.cross(cam_front).normalize();
                    let sun_dist = 400.0;
                    let sun_size = 20.0;
                    let sun_center = render_cam_pos + sun_dir * sun_dist;

                    let p1 = sun_center + (cam_right + cam_up_actual) * sun_size;
                    let p2 = sun_center + (cam_right - cam_up_actual) * sun_size;
                    let p3 = sun_center + (-cam_right - cam_up_actual) * sun_size;
                    let p4 = sun_center + (-cam_right + cam_up_actual) * sun_size;

                    let sun_vertices = [
                        Vertex {
                            pos: [p1.x, p1.y, p1.z],
                            tex_coord: [0.0, 0.0],
                            light: -1.0,
                        },
                        Vertex {
                            pos: [p3.x, p3.y, p3.z],
                            tex_coord: [1.0, 1.0],
                            light: -1.0,
                        },
                        Vertex {
                            pos: [p2.x, p2.y, p2.z],
                            tex_coord: [1.0, 0.0],
                            light: -1.0,
                        },
                        Vertex {
                            pos: [p3.x, p3.y, p3.z],
                            tex_coord: [1.0, 1.0],
                            light: -1.0,
                        },
                        Vertex {
                            pos: [p1.x, p1.y, p1.z],
                            tex_coord: [0.0, 0.0],
                            light: -1.0,
                        },
                        Vertex {
                            pos: [p4.x, p4.y, p4.z],
                            tex_coord: [0.0, 1.0],
                            light: -1.0,
                        },
                    ];

                    let sun_v_size = (6 * std::mem::size_of::<Vertex>()) as u64;
                    let sun_ptr = device
                        .map_memory(
                            self.sun_vertex_buffer_memory.unwrap(),
                            0,
                            sun_v_size,
                            vk::MemoryMapFlags::empty(),
                        )
                        .unwrap();
                    std::ptr::copy_nonoverlapping(sun_vertices.as_ptr(), sun_ptr.cast(), 6);
                    device.unmap_memory(self.sun_vertex_buffer_memory.unwrap());

                    // === DÜŞEN BLOK (COLLAPSE) MESH'İNİ GÜNCELLE ===
                    {
                        let (mut c_verts, mut c_indices) = self.build_collapse_mesh();
                        // Sandık kapak animasyonunu da aynı dinamik buffer'a ekle (indeksleri kaydır)
                        let (ch_verts, ch_indices) = self.build_chest_anim_mesh();
                        if !ch_verts.is_empty() {
                            let base = c_verts.len() as u32;
                            c_verts.extend_from_slice(&ch_verts);
                            for idx in &ch_indices { c_indices.push(base + idx); }
                        }
                        // Yere düşen eşyaları (billboard) da ekle
                        let (dr_verts, dr_indices) = self.build_dropped_items_mesh(cam_right, cam_up_actual);
                        if !dr_verts.is_empty() {
                            let base = c_verts.len() as u32;
                            c_verts.extend_from_slice(&dr_verts);
                            for idx in &dr_indices { c_indices.push(base + idx); }
                        }
                        // (Varlıklar artık model pipeline'ında çiziliyor — build_entity_models_mesh)
                        // Buffer kapasitesini aşma (güvenlik kıskacı)
                        const MAX_V: usize = 65_536;
                        const MAX_I: usize = 98_304;
                        if c_verts.len() > MAX_V { c_verts.truncate(MAX_V); }
                        if c_indices.len() > MAX_I { c_indices.truncate(MAX_I); }
                        self.collapse_index_count = c_indices.len() as u32;
                        if !c_indices.is_empty() {
                            let v_size = (c_verts.len() * std::mem::size_of::<Vertex>()) as u64;
                            let v_ptr = device
                                .map_memory(self.collapse_vertex_buffer_memory.unwrap(), 0, v_size, vk::MemoryMapFlags::empty())
                                .unwrap();
                            std::ptr::copy_nonoverlapping(c_verts.as_ptr(), v_ptr.cast(), c_verts.len());
                            device.unmap_memory(self.collapse_vertex_buffer_memory.unwrap());

                            let i_size = (c_indices.len() * std::mem::size_of::<u32>()) as u64;
                            let i_ptr = device
                                .map_memory(self.collapse_index_buffer_memory.unwrap(), 0, i_size, vk::MemoryMapFlags::empty())
                                .unwrap();
                            std::ptr::copy_nonoverlapping(c_indices.as_ptr(), i_ptr.cast(), c_indices.len());
                            device.unmap_memory(self.collapse_index_buffer_memory.unwrap());
                        }
                    }

                    // === MODEL MESH'İNİ GÜNCELLE — v0.3.0 (kutu-yaratıklar + oyuncu) ===
                    if self.game_state == GameState::Playing {
                        self.update_body_yaw(delta_time); // gövde yaw'ı (her kare, kelepçeli)
                        let (mut m_verts, mut m_indices) = self.build_entity_models_mesh();
                        // Oyuncu modeli (kamera moduna göre)
                        match self.camera_mode {
                            CameraMode::FirstPerson => {}
                            CameraMode::FirstPersonBody => {
                                self.append_player_model(render_cam_pos, true, &mut m_verts, &mut m_indices)
                            }
                            CameraMode::ThirdPerson => {
                                self.append_player_model(render_cam_pos, false, &mut m_verts, &mut m_indices)
                            }
                        }
                        self.model_index_count = m_indices.len() as u32;
                        if !m_indices.is_empty() {
                            let v_size = (m_verts.len() * std::mem::size_of::<Vertex>()) as u64;
                            let v_ptr = device
                                .map_memory(self.model_vertex_buffer_memory.unwrap(), 0, v_size, vk::MemoryMapFlags::empty())
                                .unwrap();
                            std::ptr::copy_nonoverlapping(m_verts.as_ptr(), v_ptr.cast(), m_verts.len());
                            device.unmap_memory(self.model_vertex_buffer_memory.unwrap());

                            let i_size = (m_indices.len() * std::mem::size_of::<u32>()) as u64;
                            let i_ptr = device
                                .map_memory(self.model_index_buffer_memory.unwrap(), 0, i_size, vk::MemoryMapFlags::empty())
                                .unwrap();
                            std::ptr::copy_nonoverlapping(m_indices.as_ptr(), i_ptr.cast(), m_indices.len());
                            device.unmap_memory(self.model_index_buffer_memory.unwrap());
                        }
                    } else {
                        self.model_index_count = 0;
                    }

                    // Hesaplanan matrisi RAM'e yaz
                    let ubo_size = std::mem::size_of::<UniformBufferObject>() as u64;
                    let data_ptr = device
                        .map_memory(
                            self.uniform_buffers_memory[image_index as usize],
                            0,
                            ubo_size,
                            vk::MemoryMapFlags::empty(),
                        )
                        .unwrap();
                    std::ptr::copy_nonoverlapping(&ubo, data_ptr.cast(), 1);
                    device.unmap_memory(self.uniform_buffers_memory[image_index as usize]);
                    // ====================================================================================

                    // 3. Geçen kareden kalan komut defterini siliyoruz ve yeni kayıt için açıyoruz
                    device
                        .reset_command_buffer(command_buffer, vk::CommandBufferResetFlags::empty())
                        .unwrap();
                    let begin_info = vk::CommandBufferBeginInfo::default();
                    device
                        .begin_command_buffer(command_buffer, &begin_info)
                        .unwrap();

                    // 4. Render Pass Taslağını Başlat
                    let clear_values = [
                        vk::ClearValue {
                            color: vk::ClearColorValue {
                                float32: [sky_color.x, sky_color.y, sky_color.z, 1.0],
                            },
                        },
                        // YENİ: Z-Buffer'ı en uzak mesafe (1.0) ile temizle
                        vk::ClearValue {
                            depth_stencil: vk::ClearDepthStencilValue {
                                depth: 1.0,
                                stencil: 0,
                            },
                        },
                    ];
                    let render_area = vk::Rect2D {
                        offset: vk::Offset2D { x: 0, y: 0 },
                        extent: self.swapchain_extent.unwrap(),
                    };
                    let render_pass_begin_info = vk::RenderPassBeginInfo::default()
                        .render_pass(self.render_pass.unwrap())
                        .framebuffer(self.framebuffers[image_index as usize])
                        .render_area(render_area)
                        .clear_values(&clear_values);

                    device.cmd_begin_render_pass(
                        command_buffer,
                        &render_pass_begin_info,
                        vk::SubpassContents::INLINE,
                    );

                    // YENİ: Dinamik Viewport ve Scissor Ayarla
                    let viewport = vk::Viewport {
                        x: 0.0,
                        y: 0.0,
                        width: current_extent.width as f32,
                        height: current_extent.height as f32,
                        min_depth: 0.0,
                        max_depth: 1.0,
                    };
                    device.cmd_set_viewport(command_buffer, 0, &[viewport]);

                    let scissor = vk::Rect2D {
                        offset: vk::Offset2D { x: 0, y: 0 },
                        extent: current_extent,
                    };
                    device.cmd_set_scissor(command_buffer, 0, &[scissor]);

                    // 5. BORU HATTINI VE BUFFER'LARI BAĞLA

                    device.cmd_bind_vertex_buffers(
                        command_buffer,
                        0,
                        &[self.vertex_megabuffer.unwrap()],
                        &[0],
                    );
                    // DIKKAT: Indekslerimiz artik devasa oldugu icin UINT16 degil UINT32 kullaniliyor
                    device.cmd_bind_index_buffer(
                        command_buffer,
                        self.index_megabuffer.unwrap(),
                        0,
                        vk::IndexType::UINT32,
                    );

                    // UBO setlerini bağla!
                    device.cmd_bind_descriptor_sets(
                        command_buffer,
                        vk::PipelineBindPoint::GRAPHICS,
                        self.pipeline_layout.unwrap(),
                        0,
                        &[self.descriptor_sets[image_index as usize]],
                        &[],
                    );

                    // 1. OPAQUE PASS
                    if self.game_state != GameState::Loading {
                    if self.cached_opaque_index_count > 0 {
                        device.cmd_bind_pipeline(
                            command_buffer,
                            vk::PipelineBindPoint::GRAPHICS,
                            self.opaque_pipeline.unwrap(),
                        );
                        device.cmd_draw_indexed_indirect(
                            command_buffer,
                            self.indirect_buffer_opaque.unwrap(),
                            0,
                            self.cached_opaque_index_count, // Here cached_count is actually draw_count
                            std::mem::size_of::<vk::DrawIndexedIndirectCommand>() as u32,
                        );
                    }
                    }

                    // 1.5 DÜŞEN BLOK (COLLAPSE) PASS — opak; kendi dinamik buffer'ından çizilir
                    if self.game_state != GameState::Loading && self.collapse_index_count > 0 {
                        device.cmd_bind_pipeline(
                            command_buffer,
                            vk::PipelineBindPoint::GRAPHICS,
                            self.opaque_pipeline.unwrap(),
                        );
                        device.cmd_bind_vertex_buffers(
                            command_buffer,
                            0,
                            &[self.collapse_vertex_buffer.unwrap()],
                            &[0],
                        );
                        device.cmd_bind_index_buffer(
                            command_buffer,
                            self.collapse_index_buffer.unwrap(),
                            0,
                            vk::IndexType::UINT32,
                        );
                        device.cmd_draw_indexed(command_buffer, self.collapse_index_count, 1, 0, 0, 0);

                        // Transparent pass yine megabuffer'ı kullanır; ana vertex+index buffer'larını geri bağla
                        device.cmd_bind_vertex_buffers(
                            command_buffer,
                            0,
                            &[self.vertex_megabuffer.unwrap()],
                            &[0],
                        );
                        device.cmd_bind_index_buffer(
                            command_buffer,
                            self.index_megabuffer.unwrap(),
                            0,
                            vk::IndexType::UINT32,
                        );
                    }

                    // 1.6 MODEL PASS — kutu-yaratık/oyuncu; skin (binding 3) + model_pipeline
                    if self.game_state != GameState::Loading && self.model_index_count > 0 {
                        device.cmd_bind_pipeline(
                            command_buffer,
                            vk::PipelineBindPoint::GRAPHICS,
                            self.model_pipeline.unwrap(),
                        );
                        device.cmd_bind_vertex_buffers(
                            command_buffer,
                            0,
                            &[self.model_vertex_buffer.unwrap()],
                            &[0],
                        );
                        device.cmd_bind_index_buffer(
                            command_buffer,
                            self.model_index_buffer.unwrap(),
                            0,
                            vk::IndexType::UINT32,
                        );
                        device.cmd_draw_indexed(command_buffer, self.model_index_count, 1, 0, 0, 0);

                        // Megabuffer'ları geri bağla (sonraki pass'ler için)
                        device.cmd_bind_vertex_buffers(
                            command_buffer,
                            0,
                            &[self.vertex_megabuffer.unwrap()],
                            &[0],
                        );
                        device.cmd_bind_index_buffer(
                            command_buffer,
                            self.index_megabuffer.unwrap(),
                            0,
                            vk::IndexType::UINT32,
                        );
                    }

                    // 2. TRANSPARENT PASS
                    if self.game_state != GameState::Loading {
                    if self.cached_transparent_index_count > 0 {
                        device.cmd_bind_pipeline(
                            command_buffer,
                            vk::PipelineBindPoint::GRAPHICS,
                            self.transparent_pipeline.unwrap(),
                        );
                        device.cmd_draw_indexed_indirect(
                            command_buffer,
                            self.indirect_buffer_transparent.unwrap(),
                            0,
                            self.cached_transparent_index_count, // Here cached_count is actually draw_count
                            std::mem::size_of::<vk::DrawIndexedIndirectCommand>() as u32,
                        );
                    }
                    }

                    // 3. SUN PASS
                    if self.game_state != GameState::Loading {
                    device.cmd_bind_pipeline(
                        command_buffer,
                        vk::PipelineBindPoint::GRAPHICS,
                        self.opaque_pipeline.unwrap(),
                    );
                    device.cmd_bind_vertex_buffers(
                        command_buffer,
                        0,
                        &[self.sun_vertex_buffer.unwrap()],
                        &[0],
                    );
                    device.cmd_draw(command_buffer, 6, 1, 0, 0);
                    }

                    // 4. UI PASS (Envanter ve Crosshair)
                    device.cmd_bind_pipeline(
                        command_buffer,
                        vk::PipelineBindPoint::GRAPHICS,
                        self.ui_pipeline.unwrap(),
                    );
                    device.cmd_draw(command_buffer, 3, 1, 0, 0); // 3 vertex (Tam ekran üçgeni)

                    // 5. TEXT PASS (Yazılar)
                    if text_vertex_count > 0 {
                        device.cmd_bind_pipeline(
                            command_buffer,
                            vk::PipelineBindPoint::GRAPHICS,
                            self.text_pipeline.unwrap(),
                        );
                        device.cmd_bind_vertex_buffers(
                            command_buffer,
                            0,
                            &[self.text_vertex_buffers[image_index as usize]],
                            &[0],
                        );
                        device.cmd_draw(command_buffer, text_vertex_count as u32, 1, 0, 0);
                    }

                    // 6. Kaydı Bitir
                    device.cmd_end_render_pass(command_buffer);
                    device.end_command_buffer(command_buffer).unwrap();

                    // 7. GPU'ya Gönder (Submit)
                    let submit_info = vk::SubmitInfo::default()
                        .wait_semaphores(std::slice::from_ref(&image_available_sem))
                        .wait_dst_stage_mask(&[vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT])
                        .command_buffers(std::slice::from_ref(&command_buffer))
                        .signal_semaphores(std::slice::from_ref(&render_finished_sem));

                    // İşlemi Grafik Kuyruğuna (RTX 3060) fırlatıyoruz ve bittiğinde Fence'i yeşil yakmasını söylüyoruz
                    let graphics_queue =
                        device.get_device_queue(self.graphics_queue_index.unwrap(), 0);
                    device
                        .queue_submit(graphics_queue, &[submit_info], in_flight_fence)
                        .unwrap();

                    // 8. Ekrana Sun (Present)
                    let present_info = vk::PresentInfoKHR::default()
                        .wait_semaphores(std::slice::from_ref(&render_finished_sem))
                        .swapchains(std::slice::from_ref(&swapchain))
                        .image_indices(std::slice::from_ref(&image_index));

                    let present_result =
                        swapchain_loader.queue_present(graphics_queue, &present_info);

                    match present_result {
                        Ok(_is_suboptimal) => {
                            if self.window_resized {
                                self.window_resized = false;
                                self.recreate_swapchain();
                            }
                        }
                        Err(vk::Result::ERROR_OUT_OF_DATE_KHR) => {
                            self.window_resized = false;
                            self.recreate_swapchain();
                        }
                        Err(e) => panic!("Queue present failed: {:?}", e),
                    }
                }

                // === CANLI DASHBOARD (F3 EKRANI) ===
                let now = Instant::now();
                if self.show_debug_menu {
                    let should_update = match self.last_debug_update {
                        Some(t) => now.duration_since(t).as_millis() >= 500, // Yarım saniyede bir
                        None => true,
                    };
                    if should_update {
                        self.last_debug_update = Some(now);
                        self.sys.refresh_memory();
                        self.sys.refresh_cpu_usage();
                        let total_ram = self.sys.total_memory() / 1048576; // MB
                        let used_ram = self.sys.used_memory() / 1048576; // MB
                        let cpu_usage = self.sys.global_cpu_usage();

                        println!("\x1B[2J\x1B[1;1H"); // Terminali Temizle
                        println!("========================================");
                        println!("        CEKY ENGINE - F3 METRİKLERİ     ");
                        println!("========================================");
                        println!(
                            "Kamera       : X:{:.1} Y:{:.1} Z:{:.1}",
                            self.camera_pos.unwrap().x,
                            self.camera_pos.unwrap().y,
                            self.camera_pos.unwrap().z
                        );
                        println!("Yön (Yaw/Pt) : {:.1} / {:.1}", self.yaw, self.pitch);
                        println!("Seçili Slot  : {} (Blok ID: {})", self.inventory.selected_slot, self.inventory.get_selected_block_id());
                        println!(
                            "Noclip Modu  : {}",
                            if self.is_noclip { "AÇIK" } else { "KAPALI" }
                        );
                        println!("----------------------------------------");
                        println!("Aktif Chunk  : {}", self.chunk_cache.len());
                        println!("Sıradaki Ağ  : {}", self.dirty_meshes.len());
                        println!("----------------------------------------");
                        println!("CPU Kullanımı: %{:.1}", cpu_usage);
                        println!("Sistem RAM   : {} MB / {} MB", used_ram, total_ram);
                        println!("Motor VRAM   : ~600 MB (Statik Ayırılmış)"); // Sabit Vertex+Index+UBO ayırımı
                        println!("========================================");
                    }
                }

                // Döngünün hiç durmadan, sürekli bir sonraki kareyi çizmesini talep et
                if let Some(window) = &self.window {
                    window.request_redraw();
                }
            }
            _ => (),
        }
    }
    // Fare sensöründen gelen ham (raw) veriyi okuyan bölüm
    fn device_event(
        &mut self,
        _event_loop: &ActiveEventLoop,
        _device_id: winit::event::DeviceId,
        event: DeviceEvent,
    ) {
        if self.game_state != GameState::Playing || self.inventory.is_open { return; }

        if let DeviceEvent::MouseMotion { delta } = event {
            let x_offset = delta.0 as f32 * self.mouse_sensitivity;
            let y_offset = delta.1 as f32 * self.mouse_sensitivity;

            self.yaw -= x_offset;
            // Fareyi yukarı kaydırınca ekranın da yukarı gitmesi için eksi(-) kullanıyoruz
            self.pitch -= y_offset;

            // Boynumuz kırılmasın diye yukarı/aşağı bakış açısını sınırla
            if self.pitch > 89.0 {
                self.pitch = 89.0;
            }
            if self.pitch < -89.0 {
                self.pitch = -89.0;
            }

            // Trigonometri büyüsü: Euler açılarını 3D yön vektörüne çeviriyoruz
            let front = Vector3::new(
                self.pitch.to_radians().cos() * self.yaw.to_radians().cos(),
                self.pitch.to_radians().cos() * self.yaw.to_radians().sin(),
                self.pitch.to_radians().sin(),
            );
            self.camera_front = Some(front.normalize());
        }
    }
}

// VULKAN'IN ALTIN KURALI: Temizliği sen yaparsın!
// Rust'ın Drop özelliği sayesinde uygulama kapanırken Vulkan nesnelerimiz otomatik ve güvenli bir şekilde silinir.
impl Drop for VoxelEngineApp {
    fn drop(&mut self) {
        self.save_world();
        unsafe {
            // YENİ: Swapchain'den hemen ÖNCE Image View'ları siliyoruz
            if let Some(device) = &self.device {
                // YENİ: Pipeline ve Layout temizliği
                if let Some(pipeline) = &self.opaque_pipeline {
                    device.destroy_pipeline(*pipeline, None);
                    println!("Opaque Boru Hattı yıkıldı.");
                }
                if let Some(pipeline) = &self.transparent_pipeline {
                    device.destroy_pipeline(*pipeline, None);
                    println!("Transparent Boru Hattı yıkıldı.");
                }
                if let Some(pipeline) = &self.model_pipeline {
                    device.destroy_pipeline(*pipeline, None);
                    println!("Model Boru Hattı yıkıldı.");
                }
                if let Some(layout) = &self.pipeline_layout {
                    device.destroy_pipeline_layout(*layout, None);
                }
                // YENİ: VRAM'deki Vertex Buffer temizliği
                if let Some(buffer) = self.sun_vertex_buffer {
                    device.destroy_buffer(buffer, None);
                }
                if let Some(memory) = self.sun_vertex_buffer_memory {
                    device.free_memory(memory, None);
                }

                if let Some(buffer) = self.collapse_vertex_buffer {
                    device.destroy_buffer(buffer, None);
                }
                if let Some(memory) = self.collapse_vertex_buffer_memory {
                    device.free_memory(memory, None);
                }
                if let Some(buffer) = self.collapse_index_buffer {
                    device.destroy_buffer(buffer, None);
                }
                if let Some(memory) = self.collapse_index_buffer_memory {
                    device.free_memory(memory, None);
                }

                // Model (v0.3.0): buffer'lar, skin dokusu
                if let Some(buffer) = self.model_vertex_buffer {
                    device.destroy_buffer(buffer, None);
                }
                if let Some(memory) = self.model_vertex_buffer_memory {
                    device.free_memory(memory, None);
                }
                if let Some(buffer) = self.model_index_buffer {
                    device.destroy_buffer(buffer, None);
                }
                if let Some(memory) = self.model_index_buffer_memory {
                    device.free_memory(memory, None);
                }
                if let Some(sampler) = self.model_skin_sampler {
                    device.destroy_sampler(sampler, None);
                }
                if let Some(view) = self.model_skin_image_view {
                    device.destroy_image_view(view, None);
                }
                if let Some(image) = self.model_skin_image {
                    device.destroy_image(image, None);
                }
                if let Some(memory) = self.model_skin_image_memory {
                    device.free_memory(memory, None);
                }

                if let Some(buffer) = self.vertex_megabuffer {
                    device.destroy_buffer(buffer, None);
                }
                if let Some(memory) = self.vertex_megabuffer_memory {
                    device.free_memory(memory, None);
                    println!("Vertex Megabuffer bellekten temizlendi.");
                }
                if let Some(buffer) = self.index_megabuffer {
                    device.destroy_buffer(buffer, None);
                }
                if let Some(memory) = self.index_megabuffer_memory {
                    device.free_memory(memory, None);
                    println!("Index Megabuffer temizlendi.");
                }
                if let Some(buffer) = self.indirect_buffer_opaque {
                    device.destroy_buffer(buffer, None);
                }
                if let Some(memory) = self.indirect_buffer_opaque_memory {
                    device.free_memory(memory, None);
                }
                if let Some(buffer) = self.indirect_buffer_transparent {
                    device.destroy_buffer(buffer, None);
                }
                if let Some(memory) = self.indirect_buffer_transparent_memory {
                    device.free_memory(memory, None);
                }
                // YENİ: Senkronizasyon nesneleri temizleniyor
                if let Some(fence) = self.in_flight_fence {
                    device.destroy_fence(fence, None);
                }
                if let Some(sem) = self.render_finished_semaphore {
                    device.destroy_semaphore(sem, None);
                }
                if let Some(sem) = self.image_available_semaphore {
                    device.destroy_semaphore(sem, None);
                }
                // YENİ: Havuz temizliği (İçindeki arabellekler otomatik silinir)
                if let Some(command_pool) = &self.command_pool {
                    device.destroy_command_pool(*command_pool, None);
                    println!("Komut Havuzu bellekten temizlendi.");
                }
                // YENİ: Framebuffer'ları döngüyle siliyoruz
                for &framebuffer in &self.framebuffers {
                    device.destroy_framebuffer(framebuffer, None);
                }
                if !self.framebuffers.is_empty() {
                    println!("Framebuffer'lar bellekten temizlendi.");
                }
                if let Some(pool) = self.descriptor_pool {
                    device.destroy_descriptor_pool(pool, None);
                }
                if let Some(layout) = self.descriptor_set_layout {
                    device.destroy_descriptor_set_layout(layout, None);
                }
                // Z-Buffer temizliği
                if let Some(view) = self.depth_image_view {
                    device.destroy_image_view(view, None);
                }
                if let Some(image) = self.depth_image {
                    device.destroy_image(image, None);
                }
                if let Some(memory) = self.depth_image_memory {
                    device.free_memory(memory, None);
                }
                if let Some(sampler) = self.texture_sampler {
                    device.destroy_sampler(sampler, None);
                }
                if let Some(view) = self.texture_image_view {
                    device.destroy_image_view(view, None);
                }
                if let Some(image) = self.texture_image {
                    device.destroy_image(image, None);
                }
                if let Some(memory) = self.texture_image_memory {
                    device.free_memory(memory, None);
                }
                for i in 0..self.uniform_buffers.len() {
                    device.destroy_buffer(self.uniform_buffers[i], None);
                    device.free_memory(self.uniform_buffers_memory[i], None);
                }
                // YENİ: Image View'lardan önce Render Pass silinir
                if let Some(render_pass) = &self.render_pass {
                    device.destroy_render_pass(*render_pass, None);
                    println!("Render Pass bellekten temizlendi.");
                }
                for &image_view in &self.swapchain_image_views {
                    device.destroy_image_view(image_view, None);
                }
                if !self.swapchain_image_views.is_empty() {
                    println!("Image View'lar bellekten temizlendi.");
                }
            }
            // YENİ: Mantıksal cihazdan önce Swapchain sökülür
            if let (Some(swapchain_loader), Some(swapchain)) =
                (&self.swapchain_loader, &self.swapchain)
            {
                swapchain_loader.destroy_swapchain(*swapchain, None);
                println!("Swapchain bellekten temizlendi.");
            }

            if let Some(device) = &self.device {
                device.destroy_device(None);
                println!("Mantıksal Cihaz bellekten temizlendi.");
            }

            // YENİ: Instance'dan hemen önce Surface'ı siliyoruz
            if let (Some(surface_loader), Some(surface)) = (&self.surface_loader, &self.surface) {
                surface_loader.destroy_surface(*surface, None);
                println!("Vulkan Surface köprüsü yıkıldı.");
            }

            if let Some(instance) = &self.instance {
                instance.destroy_instance(None);
                println!("Vulkan Instance bellekten temizlendi.");
            }
        }
    }
}

