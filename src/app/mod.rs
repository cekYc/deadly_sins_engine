use ash::vk;
 // Vektörleri normalize etmek için gerekli
use cgmath::{Point3, Vector3};
use std::collections::HashMap;
use std::collections::HashSet;
use std::collections::VecDeque;
use std::sync::mpsc;
use std::time::Instant; // Dönüş hızı için zaman tutucu
use sysinfo::System;
use winit::event::DeviceEvent; // Saf fare girdisi için!
use winit::keyboard::KeyCode;
use winit::{
    application::ApplicationHandler,
    event::WindowEvent,
    event_loop::ActiveEventLoop,
    window::{Window, WindowId},
};

use crate::game_state::{GameState, GameMode, WorldMetadata};

use crate::vulkan::allocator::{ChunkAllocation, MegabufferAllocator};
use crate::vulkan::frame::FrameData;
use crate::vulkan::texture::ArrayTexture;
use crate::settings::Settings;
use crate::world::mesh::ChunkMesh;

use crate::inventory::{Inventory, ItemStack};

use crate::player::PlayerState;
use crate::physics::{CollapseGroup, DroppedItem};
use crate::entities::Entity;

mod entities;
mod save;
mod physics;
mod world;
mod vulkan;
mod render;
mod frame_loop;
mod streaming;
mod lighting;
mod hud;
mod ui_draw;
mod inventory_ui;
mod notify;
mod death;
mod menu_ui;
mod coop;
mod automation;
mod automation_net;
mod electrical_automation;
mod fluid_automation;
mod mechanical_render;
mod machines;
pub(crate) mod furnace;
pub(crate) mod farming;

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
    /// Dünyanın kaçıncı günü (v0.2.3): gün devrildikçe artar, mevsimi belirler,
    /// dünya kaydında saklanır.
    day_count: u32,
    /// Ekin/meyve büyüme tick zamanlayıcısı (v0.2.3)
    growth_timer: f32,
    /// Büyüme tick'i için basit xorshift rastgelelik durumu
    growth_rng: u32,
    // Keşif Çağı (v0.2.4)
    /// Sağ tık basılı mı? (dürbün yakınlaştırması için)
    is_right_holding: bool,
    /// Anlık görüş açısı (dürbünle 90 → 30'a yumuşak iner)
    fov_current: f32,
    /// Keşfedilmiş chunk sütunları → harita renk kodu
    explored: HashMap<(i32, i32), u8>,
    explore_timer: f32,
    // Düşen blok (collapse) + dinamik parçaların bu karedeki indeks sayısı
    collapse_index_count: u32,

    // Model (kutu-yaratık / oyuncu) render — v0.3.0 "3D Modeller"
    model_pipeline: Option<vk::Pipeline>,
    model_skin_image: Option<vk::Image>,
    model_skin_image_memory: Option<vk::DeviceMemory>,
    model_skin_image_view: Option<vk::ImageView>,
    model_skin_sampler: Option<vk::Sampler>,
    model_index_count: u32,
    camera_mode: CameraMode,
    player_move_phase: f32, // oyuncu yürüyüş animasyon fazı
    body_yaw: f32,          // gövde yönü — bakış yaw'ını sınırlı takip eder (MC tarzı)
    arm_swing: f32,         // kol vuruş animasyonu (kır/atak/koy ile 1.0'a set, söner)

    // Co-op (v0.2.1) — host-yetkili ağ
    net: Option<crate::net::Net>,
    remote_players: HashMap<u32, coop::RemotePlayer>,
    my_net_id: u32,
    net_send_timer: f32,
    automation_net_timer: f32,
    automation_net_sequence: u64,
    automation_full_sync_pending: bool,
    automation_net_cache:
        HashMap<crate::automation::mechanical::BlockPos, crate::net::AutomationState>,
    remote_automation:
        HashMap<crate::automation::mechanical::BlockPos, automation_net::RemoteAutomationState>,
    last_automation_sequence: u64,
    /// host→client kademeli dünya gönderimi: kalan chunk koordinatları (ana thread donmasın)
    coop_send_queue: Vec<(i32, i32, i32)>,
    /// katılma denemesi ayrı thread'de connect eder (yanlış adres UI'ı dondurmasın);
    /// sonuç (Net veya hata) bu kanaldan gelir, update_net her kare yoklar.
    pending_join: Option<std::sync::mpsc::Receiver<Result<crate::net::Net, String>>>,
    /// bu oyuncunun adı (ana menüde belirlenir; varsayılan "Player"; dosyada saklanır)
    nickname: String,
    /// id → görünen ad (host-yetkili roster; isim etiketlerinde kullanılır)
    player_names: HashMap<u32, String>,
    /// son sohbet satırları: (metin, kalan görünürlük saniyesi). Süre dolunca kaybolur.
    chat_log: Vec<(String, f32)>,
    /// Ekranda gösterilen oyuncu bildirimleri (notify.rs)
    notices: Vec<notify::Notice>,
    /// Dünya listesinde kaydırma (ilk görünen satır) ve silme onayı bekleyen dünya
    world_scroll: usize,
    confirm_delete: Option<usize>,
    /// Çift tıklamayla dünya açmak için son tıklanan satır
    last_world_click: Option<(usize, Instant)>,
    /// Ölüm ekranı açıksa ölüm bilgisi (death.rs)
    death: Option<death::DeathInfo>,
    /// Oyuncuya en son uygulanan hasarın kaynağı (ölüm ekranında gösterilir)
    last_damage: death::DamageCause,
    /// sohbet giriş kutusu açık mı (Playing'de T ile açılır; input_buffer'ı kullanır)
    chat_open: bool,
    /// sohbet giriş kutusu boştayken oto-kapanma sayacı (saniye; yazınca sıfırlanır)
    chat_idle: f32,
    /// host-yetkili ağ eşyaları (yaratık ganimeti) için artan kimlik sayacı
    next_drop_id: u32,
    /// oyuncu çömeliyor mu (ControlLeft) — avatar çömelme animasyonu + ağ senkronu için
    is_sneaking: bool,
    /// Host'un LAN IPv4'ü (paylaşınca hemen belirlenir). Aynı ağdaki arkadaşlar bunu
    /// yazarak sunucusuz, sıfır kurulumla katılır (PauseMenu'de gösterilir).
    coop_lan_ip: Option<String>,

    framebuffers: Vec<vk::Framebuffer>,
    command_pool: Option<vk::CommandPool>,
    swapchain_extent: Option<vk::Extent2D>,
    /// Swapchain renk biçimi (init ve yeniden kurulumda AYNI kalır).
    surface_format: vk::SurfaceFormatKHR,
    /// Etkin sunum modu (VSync kapalı → IMMEDIATE/MAILBOX, açık → FIFO).
    present_mode: vk::PresentModeKHR,
    /// Uçuştaki kareler (CPU bir kareyi hazırlarken GPU öncekini çizer).
    frames: Vec<FrameData>,
    current_frame: usize,
    /// Swapchain görüntüsü başına "çizim bitti" semaforu.
    render_finished_semaphores: Vec<vk::Semaphore>,
    /// Hangi uçuştaki karenin hangi swapchain görüntüsünü kullandığı.
    images_in_flight: Vec<vk::Fence>,
    graphics_queue: Option<vk::Queue>,
    multi_draw_indirect: bool,
    vertex_megabuffer: Option<vk::Buffer>,
    vertex_megabuffer_memory: Option<vk::DeviceMemory>,
    index_megabuffer: Option<vk::Buffer>,
    index_megabuffer_memory: Option<vk::DeviceMemory>,
    chunk_allocations: HashMap<(i32, i32, i32), ChunkAllocation>,
    vertex_allocator: Option<MegabufferAllocator>,
    index_allocator: Option<MegabufferAllocator>,
    descriptor_set_layout: Option<vk::DescriptorSetLayout>,
    descriptor_pool: Option<vk::DescriptorPool>,
    /// Dünya çizimi için mip'li blok doku dizisi (binding 4).
    block_array: Option<ArrayTexture>,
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
    /// Arayüz ikonları için doğrusal atlas örnekleyicisi (binding 5).
    ui_atlas_sampler: Option<vk::Sampler>,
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
    /// Bu karede nişangahın hedeflediği blok (x, y, z, tür).
    targeted_block: Option<(i32, i32, i32, u32)>,
    last_frame_time: Option<Instant>,
    movement_speed: f32,
    player_state: PlayerState,
    mesh_dirty: bool,
    dirty_meshes: HashSet<(i32, i32, i32)>,
    urgent_upload_chunks: HashSet<(i32, i32, i32)>,
    cached_opaque_index_count: u32,
    cached_transparent_index_count: u32,
    chunk_cache: HashMap<(i32, i32, i32), [u32; 4096]>,
    /// Görüş alanından çıkan kalıcı chunk verileri. Prosedürel ve değiştirilmemiş
    /// chunk'lar yeniden üretilebildiği için burada tutulmaz.
    unloaded_chunk_cache: HashMap<(i32, i32, i32), [u32; 4096]>,
    /// Diskten yüklenen veya blok kimliği/yönü değiştirilmiş chunk'lar.
    persistent_chunks: HashSet<(i32, i32, i32)>,
    pub(crate) mechanical_graph: crate::automation::mechanical::MechanicalGraph,
    pub(crate) pipe_graph: crate::automation::pipe::PipeGraph,
    pub(crate) electrical_graph: crate::automation::electrical::ElectricalGraph,
    mechanical_phases: HashMap<crate::automation::mechanical::BlockPos, f32>,
    /// Loaded power sources and windmill blades, grouped by owner chunk so
    /// activation/unload and nearby environment edits stay local.
    mechanical_source_chunks:
        HashMap<crate::automation::mechanical::ChunkPos, HashSet<crate::automation::mechanical::BlockPos>>,
    wind_blade_chunks:
        HashMap<crate::automation::mechanical::ChunkPos, HashSet<crate::automation::mechanical::BlockPos>>,
    mechanical_source_states:
        HashMap<crate::automation::mechanical::BlockPos, automation::MechanicalSourceState>,
    mechanical_source_timer: f32,
    pub(crate) mechanical_machines:
        HashMap<crate::automation::mechanical::BlockPos, crate::automation::machines::MachineState>,
    pub(crate) pump_states:
        HashMap<crate::automation::mechanical::BlockPos, fluid_automation::PumpState>,
    pub(crate) open_machine_pos: Option<crate::automation::mechanical::BlockPos>,
    current_chunk_data: [u32; 4096],
    current_chunk: (i32, i32, i32),
    mesh_cache: HashMap<(i32, i32, i32), ChunkMesh>,
    player_velocity: Vector3<f32>,
    // Varlık geri itmesi (input ezmesin diye player_velocity'den ayrı; her tick sönümlenir)
    knockback_velocity: Vector3<f32>,
    is_grounded: bool,
    chunk_receiver: Option<mpsc::Receiver<((i32, i32, i32), u64, [u32; 4096])>>,
    chunk_sender: Option<mpsc::Sender<((i32, i32, i32), u64, [u32; 4096])>>,
    generating_chunks: HashSet<(i32, i32, i32)>,
    chunk_job_tokens: HashMap<(i32, i32, i32), u64>,
    next_chunk_job_token: u64,
    mesh_receiver: Option<mpsc::Receiver<((i32, i32, i32), u64, ChunkMesh)>>,
    mesh_sender: Option<mpsc::Sender<((i32, i32, i32), u64, ChunkMesh)>>,
    generating_meshes: HashSet<(i32, i32, i32)>,
    /// Dünya değişince artar; eski dünyadan gelen geç mesh sonuçları atılır.
    mesh_epoch: u64,
    /// GPU'ya yüklenmeyi bekleyen mesh'ler (kare başı yükleme bütçesiyle akar).
    pending_meshes: streaming::PendingMeshes,
    /// Chunk akışı (görüş mesafesine göre üretim/örme/tutma) durumu.
    streaming: streaming::StreamingState,
    /// Yüklü chunk'ların ışık özeti (sütun tepeleri + parmak izi), bkz. lighting.rs.
    chunk_light: HashMap<(i32, i32, i32), lighting::ChunkLightInfo>,
    /// Üreticinin chunk sütunu başına yüzey yükseklikleri (gökyüzü maskesi için).
    generated_tops: HashMap<(i32, i32), Box<[i16; 256]>>,
    generated_tops_seed: u32,
    /// Grafik/oyun ayarları (ayarlar.txt).
    pub settings: Settings,
    /// Ayarlar menüsünden dönülecek ekran ve seçili satır.
    settings_return: GameState,
    settings_selection: usize,
    /// FPS ölçümü ve ekrandaki gösterge.
    frame_stats: hud::FrameStats,
    /// FPS sınırı için bir sonraki karenin zamanı.
    next_frame_at: Option<Instant>,
    /// Son karenin çizim istatistikleri (F3 paneli).
    draw_stats: hud::DrawStats,
    block_update_queue: VecDeque<(i32, i32, i32)>,
    last_tick_time: Option<Instant>,
    inventory: Inventory,
    /// Yaratıcı envanter: seçili katalog sekmesi (inventory_ui::TAB_*).
    creative_tab: usize,
    /// Yaratıcı katalogda kaydırma (satır).
    creative_scroll: usize,
    /// Yaratıcı katalog arama metni ve kutunun odakta olup olmadığı.
    creative_search: String,
    creative_search_focus: bool,
    last_selected_slot: usize,
    last_slot_change_time: Instant,

    // Noktasal Işık Kaynakları (Meşale, Işık Taşı vb.)
    light_sources: HashSet<(i32, i32, i32)>,
    powered_lamps: HashSet<crate::automation::mechanical::BlockPos>,

    // Debug ve Noclip
    is_noclip: bool,
    show_debug_menu: bool,
    is_new_world: bool,
    sys: System,
    /// F3 panelinde gösterilen CPU / RAM ölçümleri (yarım saniyede bir yenilenir).
    debug_cpu_usage: f32,
    debug_ram_used_mb: u64,
    debug_ram_total_mb: u64,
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

    // Isı tabanlı fırınlar (v0.2.2)
    pub furnaces: HashMap<(i32, i32, i32), furnace::FurnaceState>,
    pub open_furnace_pos: Option<(i32, i32, i32)>,

    // Sandık açma/kapama animasyonu (arkaya menteşeli kapak)
    chest_anim_pos: Option<(i32, i32, i32)>,
    chest_anim_t: f32,        // 0.0 kapalı .. 1.0 tam açık
    chest_anim_opening: bool, // true = açılıyor, false = kapanıyor

    // Kapı aç/kapa animasyonu (v0.2.2): menteşe etrafında dönen panel
    door_anim_pos: Option<(i32, i32, i32)>, // kapının ALT hücresi
    door_anim_t: f32,        // 0.0 kapalı .. 1.0 tam açık
    door_anim_opening: bool,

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
            day_count: 0,
            growth_timer: 0.0,
            growth_rng: 0x1234_5678,
            is_right_holding: false,
            fov_current: 90.0,
            explored: HashMap::new(),
            explore_timer: 0.0,
            collapse_index_count: 0,

            model_pipeline: None,
            model_skin_image: None,
            model_skin_image_memory: None,
            model_skin_image_view: None,
            model_skin_sampler: None,
            model_index_count: 0,
            camera_mode: CameraMode::FirstPersonBody, // varsayılan: gövde görünür
            player_move_phase: 0.0,
            body_yaw: 0.0,
            arm_swing: 0.0,
            net: None,
            remote_players: HashMap::new(),
            my_net_id: 0,
            net_send_timer: 0.0,
            automation_net_timer: 0.0,
            automation_net_sequence: 0,
            automation_full_sync_pending: false,
            automation_net_cache: HashMap::new(),
            remote_automation: HashMap::new(),
            last_automation_sequence: 0,
            coop_send_queue: Vec::new(),
            pending_join: None,
            nickname: std::fs::read_to_string("nickname.txt")
                .ok()
                .map(|s| s.trim().to_string())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| "Player".to_string()),
            player_names: HashMap::new(),
            chat_log: Vec::new(),
            notices: Vec::new(),
            world_scroll: 0,
            confirm_delete: None,
            last_world_click: None,
            death: None,
            last_damage: death::DamageCause::Unknown,
            chat_open: false,
            chat_idle: 0.0,
            next_drop_id: 1,
            is_sneaking: false,
            coop_lan_ip: None,

            framebuffers: Vec::new(),
            command_pool: None,
            swapchain_extent: None,
            surface_format: vk::SurfaceFormatKHR {
                format: vk::Format::B8G8R8A8_SRGB,
                color_space: vk::ColorSpaceKHR::SRGB_NONLINEAR,
            },
            present_mode: vk::PresentModeKHR::FIFO,
            frames: Vec::new(),
            current_frame: 0,
            render_finished_semaphores: Vec::new(),
            images_in_flight: Vec::new(),
            graphics_queue: None,
            multi_draw_indirect: false,
            vertex_megabuffer: None,
            vertex_megabuffer_memory: None,
            index_megabuffer: None,
            index_megabuffer_memory: None,
            chunk_allocations: HashMap::new(),
            vertex_allocator: None,
            index_allocator: None,
            descriptor_set_layout: None,
            descriptor_pool: None,
            block_array: None,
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
            ui_atlas_sampler: None,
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
            targeted_block: None,
            last_frame_time: None,
            movement_speed: 0.0,
            player_state: PlayerState::default(),
            mesh_dirty: true,
            dirty_meshes: HashSet::new(),
            urgent_upload_chunks: HashSet::new(),
            cached_opaque_index_count: 0,
            cached_transparent_index_count: 0,
            chunk_cache: HashMap::new(),
            unloaded_chunk_cache: HashMap::new(),
            persistent_chunks: HashSet::new(),
            mechanical_graph: crate::automation::mechanical::MechanicalGraph::new(),
            pipe_graph: crate::automation::pipe::PipeGraph::new(),
            electrical_graph: crate::automation::electrical::ElectricalGraph::new(),
            mechanical_phases: HashMap::new(),
            mechanical_source_chunks: HashMap::new(),
            wind_blade_chunks: HashMap::new(),
            mechanical_source_states: HashMap::new(),
            mechanical_source_timer: 0.0,
            mechanical_machines: HashMap::new(),
            pump_states: HashMap::new(),
            open_machine_pos: None,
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
            chunk_job_tokens: HashMap::new(),
            next_chunk_job_token: 1,
            mesh_receiver: None,
            mesh_sender: None,
            generating_meshes: HashSet::new(),
            mesh_epoch: 1,
            pending_meshes: streaming::PendingMeshes::default(),
            streaming: streaming::StreamingState::default(),
            chunk_light: HashMap::new(),
            generated_tops: HashMap::new(),
            generated_tops_seed: 0,
            settings: Settings::load(),
            settings_return: GameState::MainMenu,
            settings_selection: 0,
            frame_stats: hud::FrameStats::default(),
            next_frame_at: None,
            draw_stats: hud::DrawStats::default(),
            block_update_queue: VecDeque::new(),
            last_tick_time: None,
            inventory: Inventory::new(), // Varsayılan: Toprak (Dirt)
            creative_tab: inventory_ui::TAB_ALL,
            creative_scroll: 0,
            creative_search: String::new(),
            creative_search_focus: false,
            last_selected_slot: 0,
            last_slot_change_time: Instant::now(),
            light_sources: HashSet::new(),
            powered_lamps: HashSet::new(),
            is_noclip: false,
            show_debug_menu: false,
            is_new_world: false,
            sys: System::new(),
            debug_cpu_usage: 0.0,
            debug_ram_used_mb: 0,
            debug_ram_total_mb: 0,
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

            furnaces: HashMap::new(),
            open_furnace_pos: None,

            chest_anim_pos: None,
            chest_anim_t: 0.0,
            chest_anim_opening: false,

            door_anim_pos: None,
            door_anim_t: 0.0,
            door_anim_opening: false,

            dropped_items: Vec::new(),

            entities: Vec::new(),
            next_entity_id: 1,
            entity_spawn_timer: 6.0,
            cleanse_timer: 1.5,
        }
    }
}

impl ApplicationHandler for VoxelEngineApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        self.run_resumed(event_loop);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        self.run_window_event(event_loop, _id, event);
    }

    fn device_event(
        &mut self,
        _event_loop: &ActiveEventLoop,
        _device_id: winit::event::DeviceId,
        event: DeviceEvent,
    ) {
        self.run_device_event(_event_loop, _device_id, event);
    }

    /// Olay kuyruğu boşaldığında: bir sonraki kareyi iste. FPS sınırı varsa
    /// kare zamanı gelene kadar işlemciyi boşa döndürmeden bekle.
    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        self.schedule_next_frame(event_loop);
    }
}


// VULKAN'IN ALTIN KURALI: Temizliği sen yaparsın!
// Rust'ın Drop özelliği sayesinde uygulama kapanırken Vulkan nesnelerimiz otomatik ve güvenli bir şekilde silinir.
impl Drop for VoxelEngineApp {
    fn drop(&mut self) {
        self.save_world();
        if let Some(device) = &self.device {
            // Uçuştaki kareler bitmeden hiçbir kaynak silinmemeli
            unsafe {
                let _ = device.device_wait_idle();
            }
        }
        // Swapchain'e bağlı görüntü-başı kaynaklar (framebuffer, derinlik, view, semafor)
        self.destroy_swapchain_objects();
        unsafe {
            if let Some(device) = &self.device {

                for pipeline in [
                    self.opaque_pipeline,
                    self.transparent_pipeline,
                    self.model_pipeline,
                    self.ui_pipeline,
                    self.text_pipeline,
                ]
                .into_iter()
                .flatten()
                {
                    device.destroy_pipeline(pipeline, None);
                }
                if let Some(layout) = &self.pipeline_layout {
                    device.destroy_pipeline_layout(*layout, None);
                }

                for frame in &self.frames {
                    frame.destroy(device);
                }
                self.frames.clear();

                // Model skin dokusu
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
                }
                if let Some(buffer) = self.index_megabuffer {
                    device.destroy_buffer(buffer, None);
                }
                if let Some(memory) = self.index_megabuffer_memory {
                    device.free_memory(memory, None);
                }

                if let Some(command_pool) = &self.command_pool {
                    device.destroy_command_pool(*command_pool, None);
                }
                if let Some(pool) = self.descriptor_pool {
                    device.destroy_descriptor_pool(pool, None);
                }
                if let Some(layout) = self.descriptor_set_layout {
                    device.destroy_descriptor_set_layout(layout, None);
                }

                if let Some(texture) = &self.block_array {
                    texture.destroy(device);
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
                if let Some(sampler) = self.font_sampler {
                    device.destroy_sampler(sampler, None);
                }
                if let Some(sampler) = self.ui_atlas_sampler {
                    device.destroy_sampler(sampler, None);
                }
                if let Some(view) = self.font_image_view {
                    device.destroy_image_view(view, None);
                }
                if let Some(image) = self.font_image {
                    device.destroy_image(image, None);
                }
                if let Some(memory) = self.font_image_memory {
                    device.free_memory(memory, None);
                }
                if let Some(render_pass) = &self.render_pass {
                    device.destroy_render_pass(*render_pass, None);
                }
            }
            // Mantıksal cihazdan önce Swapchain sökülür
            if let (Some(swapchain_loader), Some(swapchain)) =
                (&self.swapchain_loader, &self.swapchain)
            {
                swapchain_loader.destroy_swapchain(*swapchain, None);
            }

            if let Some(device) = &self.device {
                device.destroy_device(None);
            }

            // Instance'dan hemen önce Surface'ı siliyoruz
            if let (Some(surface_loader), Some(surface)) = (&self.surface_loader, &self.surface) {
                surface_loader.destroy_surface(*surface, None);
            }

            if let Some(instance) = &self.instance {
                instance.destroy_instance(None);
            }
            if self.instance.is_some() {
                println!("Vulkan kaynakları temizlendi.");
            }
        }
    }
}
