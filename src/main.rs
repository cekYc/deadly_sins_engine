use std::collections::HashMap;
use noise::NoiseFn;
use std::collections::HashSet;
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::event::DeviceEvent; // Saf fare girdisi için!
use cgmath::InnerSpace; // Vektörleri normalize etmek için gerekli
use cgmath::{Matrix4, Point3, Vector3};
use std::time::Instant; // Dönüş hızı için zaman tutucu
use std::io::Cursor;
use ash::vk;
use std::ffi::CString;
use raw_window_handle::{HasDisplayHandle, HasWindowHandle}; // Ekran tanıtıcısını (handle) almak için gerekli
use winit::{
    application::ApplicationHandler,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop},
    window::{Window, WindowId},
};

struct VoxelEngineApp {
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
    graphics_pipeline: Option<vk::Pipeline>,
    framebuffers: Vec<vk::Framebuffer>,
    command_pool: Option<vk::CommandPool>,
    command_buffer: Option<vk::CommandBuffer>,
    swapchain_extent: Option<vk::Extent2D>,
    image_available_semaphore: Option<vk::Semaphore>,
    render_finished_semaphore: Option<vk::Semaphore>,
    in_flight_fence: Option<vk::Fence>,
    vertex_buffer: Option<vk::Buffer>,
    vertex_buffer_memory: Option<vk::DeviceMemory>,
    index_buffer: Option<vk::Buffer>,
    index_buffer_memory: Option<vk::DeviceMemory>,
    uniform_buffers: Vec<vk::Buffer>,
    uniform_buffers_memory: Vec<vk::DeviceMemory>,
    descriptor_set_layout: Option<vk::DescriptorSetLayout>,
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
    // YENİ: FPS Kamera Sistemleri
    camera_pos: Option<Point3<f32>>,
    camera_front: Option<Vector3<f32>>,
    camera_up: Option<Vector3<f32>>,
    yaw: f32,
    pitch: f32,
    keys_down: HashSet<KeyCode>,
    last_frame_time: Option<Instant>,
    mouse_sensitivity: f32,
    movement_speed: f32,
    last_draw_stats: Option<(usize, usize)>,
    mesh_dirty: bool,
    cached_index_count: u32,
    chunk_cache: HashMap<(i32, i32), [u32; 1024]>,
    current_chunk_data: [u32; 1024],
    current_chunk: (i32, i32),
    perlin_seed: noise::Perlin,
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
            graphics_pipeline: None,
            framebuffers: Vec::new(),
            command_pool: None,
            command_buffer: None,
            swapchain_extent: None,
            image_available_semaphore: None,
            render_finished_semaphore: None,
            in_flight_fence: None,
            vertex_buffer: None,
            vertex_buffer_memory: None,
            index_buffer: None,
            index_buffer_memory: None,
            uniform_buffers: Vec::new(),
            uniform_buffers_memory: Vec::new(),
            descriptor_set_layout: None,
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
            camera_pos: None,
            camera_front: None,
            camera_up: None,
            yaw: 0.0,
            pitch: 0.0,
            keys_down: HashSet::new(),
            last_frame_time: None,
            mouse_sensitivity: 0.0,
            movement_speed: 0.0,
            last_draw_stats: None,
            mesh_dirty: true,
            cached_index_count: 0,
            chunk_cache: HashMap::new(),
            current_chunk_data: [0; 1024],
            current_chunk: (0, 0),
            perlin_seed: noise::Perlin::new(1),
        }
    }
}

// Ekran kartına göndereceğimiz tek bir noktanın matematiksel yapısı
// #[repr(C)] çok kritiktir: Rust'ın bellek dizilimini C dili gibi katı bir sıraya sokar, 
// böylece ekran kartı veriyi okurken baytların yeri kaymaz.
// Ekran kartına göndereceğimiz Kamera ve Dünya matrisleri (UBO)
// 1. Ekran kartına gidecek yeni, esnek noktamız
#[repr(C)]
#[derive(Clone, Debug, Copy)]
struct Vertex {
    pos: [f32; 3],       // X, Y, Z (Artık 1x1 değil, herhangi bir boyut olabilir)
    tex_coord: [f32; 2], // U, V (Doku atlası için)
    // Gelecekte buraya normal (ışıklandırma yönü) eklenecek
}

// Her Chunk'ın kendine ait özel 3D ağıa
#[derive(Clone, Default)]
struct ChunkMesh {
    vertices: Vec<Vertex>,
    indices: Vec<u32>, // Chunk'lar büyüdükçe u16 sınırı yetmeyebilir, u32'ye geçiyoruz
}

// Her bir Chunk'ın kendi koordinatı ve kendi blokları var
#[repr(C)]
#[derive(Clone, Copy)]
struct ChunkData {
    offset: cgmath::Vector4<f32>,
    blocks: [u32; 1024],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct UniformBufferObject {
    model: cgmath::Matrix4<f32>,
    view: cgmath::Matrix4<f32>,
    proj: cgmath::Matrix4<f32>,
}



// Trafik Işığı (Memory Barrier): Resmin durumunu (Layout) değiştirir.
// Örn: "Şu an üzerine kopyalama yapılıyor" -> "Artık Shader tarafından okunabilir"
fn transition_image_layout(
    device: &ash::Device,
    command_pool: vk::CommandPool,
    submit_queue: vk::Queue,
    image: vk::Image,
    _format: vk::Format,
    old_layout: vk::ImageLayout,
    new_layout: vk::ImageLayout,
) {
    let alloc_info = vk::CommandBufferAllocateInfo::default()
        .level(vk::CommandBufferLevel::PRIMARY)
        .command_pool(command_pool)
        .command_buffer_count(1);

    let command_buffer = unsafe { device.allocate_command_buffers(&alloc_info).unwrap()[0] };
    let begin_info = vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);

    unsafe {
        device.begin_command_buffer(command_buffer, &begin_info).unwrap();

        let mut barrier = vk::ImageMemoryBarrier::default()
            .old_layout(old_layout)
            .new_layout(new_layout)
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .image(image)
            .subresource_range(vk::ImageSubresourceRange {
                aspect_mask: vk::ImageAspectFlags::COLOR,
                base_mip_level: 0,
                level_count: 1,
                base_array_layer: 0,
                layer_count: 1,
            });

        let source_stage;
        let destination_stage;

        if old_layout == vk::ImageLayout::UNDEFINED && new_layout == vk::ImageLayout::TRANSFER_DST_OPTIMAL {
            barrier.src_access_mask = vk::AccessFlags::empty();
            barrier.dst_access_mask = vk::AccessFlags::TRANSFER_WRITE;
            source_stage = vk::PipelineStageFlags::TOP_OF_PIPE;
            destination_stage = vk::PipelineStageFlags::TRANSFER;
        } else if old_layout == vk::ImageLayout::TRANSFER_DST_OPTIMAL && new_layout == vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL {
            barrier.src_access_mask = vk::AccessFlags::TRANSFER_WRITE;
            barrier.dst_access_mask = vk::AccessFlags::SHADER_READ;
            source_stage = vk::PipelineStageFlags::TRANSFER;
            destination_stage = vk::PipelineStageFlags::FRAGMENT_SHADER;
        } else {
            panic!("Desteklenmeyen layout geçişi!");
        }

        device.cmd_pipeline_barrier(command_buffer, source_stage, destination_stage, vk::DependencyFlags::empty(), &[], &[], &[barrier]);
        device.end_command_buffer(command_buffer).unwrap();

        let submit_info = vk::SubmitInfo::default().command_buffers(std::slice::from_ref(&command_buffer));
        device.queue_submit(submit_queue, &[submit_info], vk::Fence::null()).unwrap();
        device.queue_wait_idle(submit_queue).unwrap();
        device.free_command_buffers(command_pool, &[command_buffer]);
    }
}

// Kurye: RAM'deki (Buffer) geçici veriyi, VRAM'deki asıl tuvale (Image) kopyalar
fn copy_buffer_to_image(
    device: &ash::Device,
    command_pool: vk::CommandPool,
    submit_queue: vk::Queue,
    buffer: vk::Buffer,
    image: vk::Image,
    width: u32,
    height: u32,
) {
    let alloc_info = vk::CommandBufferAllocateInfo::default()
        .level(vk::CommandBufferLevel::PRIMARY)
        .command_pool(command_pool)
        .command_buffer_count(1);

    let command_buffer = unsafe { device.allocate_command_buffers(&alloc_info).unwrap()[0] };
    let begin_info = vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);

    unsafe {
        device.begin_command_buffer(command_buffer, &begin_info).unwrap();

        let region = vk::BufferImageCopy::default()
            .buffer_offset(0)
            .buffer_row_length(0)
            .buffer_image_height(0)
            .image_subresource(vk::ImageSubresourceLayers {
                aspect_mask: vk::ImageAspectFlags::COLOR,
                mip_level: 0,
                base_array_layer: 0,
                layer_count: 1,
            })
            .image_offset(vk::Offset3D { x: 0, y: 0, z: 0 })
            .image_extent(vk::Extent3D { width, height, depth: 1 });

        device.cmd_copy_buffer_to_image(command_buffer, buffer, image, vk::ImageLayout::TRANSFER_DST_OPTIMAL, &[region]);

        device.end_command_buffer(command_buffer).unwrap();

        let submit_info = vk::SubmitInfo::default().command_buffers(std::slice::from_ref(&command_buffer));
        device.queue_submit(submit_queue, &[submit_info], vk::Fence::null()).unwrap();
        device.queue_wait_idle(submit_queue).unwrap();
        device.free_command_buffers(command_pool, &[command_buffer]);
    }
}

// RAM'den VRAM'e veri kopyalama emrini ekran kartına ileten kuryemiz
fn copy_buffer(
    device: &ash::Device,
    command_pool: vk::CommandPool,
    submit_queue: vk::Queue,
    src_buffer: vk::Buffer,
    dst_buffer: vk::Buffer,
    size: vk::DeviceSize,
) {
    // 1. Kurye için geçici bir emir defteri açıyoruz
    let alloc_info = vk::CommandBufferAllocateInfo::default()
        .level(vk::CommandBufferLevel::PRIMARY)
        .command_pool(command_pool)
        .command_buffer_count(1);

    let command_buffer = unsafe { device.allocate_command_buffers(&alloc_info).unwrap()[0] };

    // Sadece bir kere kullanıp atacağımız bir emir olduğunu belirtiyoruz
    let begin_info = vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);

    unsafe {
        device.begin_command_buffer(command_buffer, &begin_info).unwrap();

        // 2. Kopyalama Emri
        let copy_region = vk::BufferCopy::default().size(size);
        device.cmd_copy_buffer(command_buffer, src_buffer, dst_buffer, &[copy_region]);

        device.end_command_buffer(command_buffer).unwrap();

        // 3. Emri Transfer Kuyruğuna Fırlat ve Bekle
        let submit_info = vk::SubmitInfo::default().command_buffers(std::slice::from_ref(&command_buffer));
        device.queue_submit(submit_queue, &[submit_info], vk::Fence::null()).unwrap();
        
        // Bu işlem bitene kadar CPU'yu donduruyoruz (Çünkü veri kopyalanmadan çizim yapamayız)
        device.queue_wait_idle(submit_queue).unwrap();

        // 4. Kuryeyi (defteri) çöpe atıyoruz
        device.free_command_buffers(command_pool, &[command_buffer]);
    }
}

// 1. Ekran kartının içinde, bizim istediğimiz özelliklere (RAM mi, VRAM mi?) sahip olan bellek havuzunu bulan radarımız.
fn find_memory_type(
    instance: &ash::Instance,
    physical_device: vk::PhysicalDevice,
    type_filter: u32,
    properties: vk::MemoryPropertyFlags,
) -> u32 {
    let mem_properties = unsafe { instance.get_physical_device_memory_properties(physical_device) };
    for i in 0..mem_properties.memory_type_count {
        if (type_filter & (1 << i)) != 0
            && (mem_properties.memory_types[i as usize].property_flags & properties) == properties
        {
            return i;
        }
    }
    panic!("Uygun bellek türü bulunamadı!");
}

// 2. Hem Buffer'ı (Mantıksal Kutu) yaratan hem de ona belleği (Fiziksel Alan) bağlayan fabrikamız.
fn create_buffer(
    instance: &ash::Instance,
    device: &ash::Device,
    physical_device: vk::PhysicalDevice,
    size: vk::DeviceSize,
    usage: vk::BufferUsageFlags,
    properties: vk::MemoryPropertyFlags,
) -> (vk::Buffer, vk::DeviceMemory) {
    // Önce mantıksal kutuyu yaratıyoruz
    let buffer_info = vk::BufferCreateInfo::default()
        .size(size)
        .usage(usage)
        .sharing_mode(vk::SharingMode::EXCLUSIVE);

    let buffer = unsafe { device.create_buffer(&buffer_info, None).expect("Buffer oluşturulamadı!") };

    // Bu kutu fiziksel olarak ne kadar alan istiyor? (Vulkan bazen hizalama/alignment için fazlasını ister)
    let mem_requirements = unsafe { device.get_buffer_memory_requirements(buffer) };
    
    // O alanı verebilecek doğru bellek havuzunu buluyoruz
    let memory_type_index = find_memory_type(instance, physical_device, mem_requirements.memory_type_bits, properties);

    // Fiziksel belleği tahsis ediyoruz (İşte manuel Memory Allocation budur!)
    let alloc_info = vk::MemoryAllocateInfo::default()
        .allocation_size(mem_requirements.size)
        .memory_type_index(memory_type_index);

    let buffer_memory = unsafe { device.allocate_memory(&alloc_info, None).expect("Bellek tahsis edilemedi!") };
    
    // Son olarak kutu ile fiziksel belleği birbirine zımbalıyoruz
    unsafe { device.bind_buffer_memory(buffer, buffer_memory, 0).expect("Bellek buffer'a bağlanamadı!") };

    (buffer, buffer_memory)
}

// Z-Buffer (Derinlik Haritası) için özel resim ve bellek yaratıcı
fn create_image(
    instance: &ash::Instance,
    device: &ash::Device,
    physical_device: vk::PhysicalDevice,
    width: u32,
    height: u32,
    format: vk::Format,
    usage: vk::ImageUsageFlags,
) -> (vk::Image, vk::DeviceMemory) {
    let image_info = vk::ImageCreateInfo::default()
        .image_type(vk::ImageType::TYPE_2D)
        .extent(vk::Extent3D { width, height, depth: 1 })
        .mip_levels(1)
        .array_layers(1)
        .format(format)
        .tiling(vk::ImageTiling::OPTIMAL)
        .initial_layout(vk::ImageLayout::UNDEFINED)
        .usage(usage)
        .sharing_mode(vk::SharingMode::EXCLUSIVE)
        .samples(vk::SampleCountFlags::TYPE_1);

    let image = unsafe { device.create_image(&image_info, None).expect("Image oluşturulamadı!") };
    let mem_reqs = unsafe { device.get_image_memory_requirements(image) };
    
    let mem_type = find_memory_type(instance, physical_device, mem_reqs.memory_type_bits, vk::MemoryPropertyFlags::DEVICE_LOCAL);
    
    let alloc_info = vk::MemoryAllocateInfo::default()
        .allocation_size(mem_reqs.size)
        .memory_type_index(mem_type);
        
    let memory = unsafe { device.allocate_memory(&alloc_info, None).expect("Image belleği tahsis edilemedi!") };
    unsafe { device.bind_image_memory(image, memory, 0).unwrap() };
    
    (image, memory)
}

// Baytları alıp, GPU'da çalışacak güvenli bir Shader Modülüne çeviren aracımız
fn create_shader_module(device: &ash::Device, code: &[u8]) -> vk::ShaderModule {
    let mut cursor = Cursor::new(code);
    let code_u32 = ash::util::read_spv(&mut cursor).expect("SPIR-V kodları okunamadı!");
    
    let create_info = vk::ShaderModuleCreateInfo::default().code(&code_u32);
    unsafe {
        device.create_shader_module(&create_info, None)
            .expect("Shader Modülü oluşturulamadı!")
    }
}


    // BAĞIMSIZ FONKSİYONLARIMIZ BURADA YAŞAR
impl VoxelEngineApp {
    // Güvenli blok okuma aracı (Sınır dışına çıkarsa 'Hava' döner)
fn get_block_type(&self, chunk_x: i32, chunk_y: i32, x: i32, y: i32, z: i32) -> u32 {
        // Eğer z ekseni sınır dışındaysa (yeraltı/gök), hava dön
        if z < 0 || z >= 16 { return 0; }

        // Yerel koordinatları 0-15 arasına çek ve hangi Chunk'ta olduğumuzu hesapla
        let mut target_cx = chunk_x;
        let mut target_cy = chunk_y;
        let mut lx = x;
        let mut ly = y;

        // X sınırlarını aşarsak komşu Chunk'a geç
        if lx < 0 { lx = 15; target_cx -= 1; }
        else if lx > 15 { lx = 0; target_cx += 1; }
        
        // Y sınırlarını aşarsak komşu Chunk'a geç
        if ly < 0 { ly = 15; target_cy -= 1; }
        else if ly > 15 { ly = 0; target_cy += 1; }

        // Komşu Chunk'ı Cache'ten al
        if let Some(data) = self.chunk_cache.get(&(target_cx, target_cy)) {
            let idx = (z * 256) + (ly * 16) + lx;
            (data[(idx / 4) as usize] >> ((idx % 4) * 8)) & 0xFF
        } else {
            0 // Henüz üretilmemiş Chunk'lara "hava" muamelesi yap
        }
    }

    // FAZ 1: GÖRÜNMEYEN YÜZLERİ SİL (Face Culling)
    // Bu fonksiyon 98.000 köşelik çöp veriyi, sadece görünen yüzeylere indirgeyecek!
fn build_chunk_mesh(&self, chunk_x: i32, chunk_y: i32, _data: &[u32; 1024]) -> ChunkMesh {
        let mut vertices = Vec::new();
        let mut indices = Vec::new();

        for z in 0..16 {
            for y in 0..16 {
                for x in 0..16 {
                    let block_type = self.get_block_type(chunk_x, chunk_y, x, y, z);
                    if block_type == 0 { continue; } // Hava bloğu çizilmez

                    // GPU'nun yapacağı UV matematiğini artık CPU'da yapıp köşelere (Vertex) gömüyoruz!
                    let tex_id = block_type - 1;
                    let atlas_cols = 3.0;
                    let atlas_rows = 1.0;
                    let tex_x = (tex_id % 3) as f32;
                    let tex_y = (tex_id / 3) as f32;
                    let u0 = tex_x / atlas_cols;
                    let v0 = tex_y / atlas_rows;
                    let u1 = u0 + (1.0 / atlas_cols);
                    let v1 = v0 + (1.0 / atlas_rows);

                    let fx = x as f32; let fy = y as f32; let fz = z as f32;

                    // ÜST YÜZ (Komşusu boşsa çiz!)
                   if self.get_block_type(chunk_x, chunk_y, x, y, z + 1) == 0 {
                        let start_idx = vertices.len() as u32;
                        vertices.push(Vertex { pos: [fx, fy, fz + 1.0], tex_coord: [u0, v0] });
                        vertices.push(Vertex { pos: [fx + 1.0, fy, fz + 1.0], tex_coord: [u1, v0] });
                        vertices.push(Vertex { pos: [fx + 1.0, fy + 1.0, fz + 1.0], tex_coord: [u1, v1] });
                        vertices.push(Vertex { pos: [fx, fy + 1.0, fz + 1.0], tex_coord: [u0, v1] });
                        indices.extend_from_slice(&[start_idx, start_idx+1, start_idx+2, start_idx+2, start_idx+3, start_idx]);
                    }

                    // ALT YÜZ
                    if self.get_block_type(chunk_x, chunk_y, x, y, z - 1) == 0 {
                        let start_idx = vertices.len() as u32;
                        vertices.push(Vertex { pos: [fx, fy + 1.0, fz], tex_coord: [u0, v0] });
                        vertices.push(Vertex { pos: [fx + 1.0, fy + 1.0, fz], tex_coord: [u1, v0] });
                        vertices.push(Vertex { pos: [fx + 1.0, fy, fz], tex_coord: [u1, v1] });
                        vertices.push(Vertex { pos: [fx, fy, fz], tex_coord: [u0, v1] });
                        indices.extend_from_slice(&[start_idx, start_idx+1, start_idx+2, start_idx+2, start_idx+3, start_idx]);
                    }

                    // ÖN YÜZ
                    if self.get_block_type(chunk_x, chunk_y, x, y + 1, z) == 0 {
                        let start_idx = vertices.len() as u32;
                        vertices.push(Vertex { pos: [fx, fy + 1.0, fz + 1.0], tex_coord: [u0, v0] });
                        vertices.push(Vertex { pos: [fx + 1.0, fy + 1.0, fz + 1.0], tex_coord: [u1, v0] });
                        vertices.push(Vertex { pos: [fx + 1.0, fy + 1.0, fz], tex_coord: [u1, v1] });
                        vertices.push(Vertex { pos: [fx, fy + 1.0, fz], tex_coord: [u0, v1] });
                        indices.extend_from_slice(&[start_idx, start_idx+1, start_idx+2, start_idx+2, start_idx+3, start_idx]);
                    }

                    // ARKA YÜZ
                   if self.get_block_type(chunk_x, chunk_y, x, y - 1, z) == 0 {
                        let start_idx = vertices.len() as u32;
                        vertices.push(Vertex { pos: [fx + 1.0, fy, fz + 1.0], tex_coord: [u0, v0] });
                        vertices.push(Vertex { pos: [fx, fy, fz + 1.0], tex_coord: [u1, v0] });
                        vertices.push(Vertex { pos: [fx, fy, fz], tex_coord: [u1, v1] });
                        vertices.push(Vertex { pos: [fx + 1.0, fy, fz], tex_coord: [u0, v1] });
                        indices.extend_from_slice(&[start_idx, start_idx+1, start_idx+2, start_idx+2, start_idx+3, start_idx]);
                    }

                    // SAĞ YÜZ
                   if self.get_block_type(chunk_x, chunk_y, x + 1, y, z) == 0 {
                        let start_idx = vertices.len() as u32;
                        vertices.push(Vertex { pos: [fx + 1.0, fy + 1.0, fz + 1.0], tex_coord: [u0, v0] });
                        vertices.push(Vertex { pos: [fx + 1.0, fy, fz + 1.0], tex_coord: [u1, v0] });
                        vertices.push(Vertex { pos: [fx + 1.0, fy, fz], tex_coord: [u1, v1] });
                        vertices.push(Vertex { pos: [fx + 1.0, fy + 1.0, fz], tex_coord: [u0, v1] });
                        indices.extend_from_slice(&[start_idx, start_idx+1, start_idx+2, start_idx+2, start_idx+3, start_idx]);
                    }

                    // SOL YÜZ
                    if self.get_block_type(chunk_x, chunk_y, x - 1, y, z) == 0 {
                        let start_idx = vertices.len() as u32;
                        vertices.push(Vertex { pos: [fx, fy, fz + 1.0], tex_coord: [u0, v0] });
                        vertices.push(Vertex { pos: [fx, fy + 1.0, fz + 1.0], tex_coord: [u1, v0] });
                        vertices.push(Vertex { pos: [fx, fy + 1.0, fz], tex_coord: [u1, v1] });
                        vertices.push(Vertex { pos: [fx, fy, fz], tex_coord: [u0, v1] });
                        indices.extend_from_slice(&[start_idx, start_idx+1, start_idx+2, start_idx+2, start_idx+3, start_idx]);
                    }
                }
            }
        }
        ChunkMesh { vertices, indices }
    }
    fn generate_chunk_data(&self, chunk_x: i32, chunk_y: i32) -> [u32; 1024] {
        let mut data = [0u32; 1024];

        for z in 0..16 {
            for y in 0..16 {
                for x in 0..16 {
                    let global_x = (chunk_x * 16) + x;
                    let global_y = (chunk_y * 16) + y;
                    let scale = 0.15; 
                    let noise_val = self.perlin_seed.get([(global_x as f64) * scale, (global_y as f64) * scale]);
                    
                    let expected_z = (noise_val * 4.0).floor() as i32;
                    let adjusted_z = expected_z + 8;

                    if (z as i32) <= adjusted_z {
                        let block_type: u32 = if (z as i32) == adjusted_z { 1 } 
                                              else if (z as i32) > adjusted_z - 3 { 2 } 
                                              else { 3 };

                        let block_index = (z * 256) + (y * 16) + x;
                        let array_idx = (block_index / 4) as usize; 
                        let byte_shift = (block_index % 4) * 8; 
                        
                        data[array_idx] |= block_type << byte_shift; 
                    }
                }
            }
        }
        data
    }
}

impl ApplicationHandler for VoxelEngineApp {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_none() {
            let window_attributes = Window::default_attributes()
                .with_title("Voxel Engine - Saf Performans")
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
            let display_handle = event_loop.display_handle().expect("Display handle alınamadı!").as_raw();
            let required_extensions = ash_window::enumerate_required_extensions(display_handle)
                .expect("Gerekli Vulkan eklentileri bulunamadı!");

            // 4. Instance yaratma ayarlarını paketliyoruz
            let create_info = vk::InstanceCreateInfo::default()
                .application_info(&app_info)
                .enabled_extension_names(required_extensions);

            // 5. Ve nihayet... Sürücüye komutu gönderip Instance'ı yaratıyoruz!
            // Vulkan'da nesne yaratmak her zaman 'unsafe' bir işlemdir çünkü kontrol tamamen bizdedir.
            let instance = unsafe {
                entry.create_instance(&create_info, None)
                    .expect("Vulkan Instance oluşturulamadı!")
            };

            println!("Vulkan Instance başarıyla ayağa kalktı! Sürücüyle el sıkışıldı.");
            
            // === VULKAN SURFACE (YÜZEY) OLUŞTURMA ===
            
            // winit penceresinin Windows 11'deki fiziksel adreslerini (Handle) alıyoruz
            let display_handle = window.display_handle().expect("Display handle alınamadı!").as_raw();
            let window_handle = window.window_handle().expect("Window handle alınamadı!").as_raw();

            let surface = unsafe {
                ash_window::create_surface(
                    &entry,
                    &instance,
                    display_handle,
                    window_handle,
                    None,
                ).expect("Vulkan Surface oluşturulamadı!")
            };

            // Surface üzerindeki işlemleri (format sorgulama vs.) yapabilmek için gerekli aracı yükleyici
            let surface_loader = ash::khr::surface::Instance::new(&entry, &instance);

            println!("Vulkan Surface (Köprü) başarıyla kuruldu!");

            // === DONANIM TARAMA VE SEÇİMİ ===
            
            // Sistemdeki Vulkan destekli tüm fiziksel cihazları (GPU'ları) çekiyoruz
            let physical_devices = unsafe { 
                instance.enumerate_physical_devices()
                    .expect("Fiziksel cihazlar bulunamadı!") 
            };

            let mut chosen_device = vk::PhysicalDevice::null();

            println!("\nSistemdeki Ekran Kartları Taranıyor...");
            for &device in &physical_devices {
                // Cihazın özelliklerini (adını, tipini, limitlerini) donanımdan sorguluyoruz
                let properties = unsafe { instance.get_physical_device_properties(device) };
                
                // C tabanlı donanım ismini, Rust'ın okuyabileceği formata çeviriyoruz
                let device_name = unsafe { std::ffi::CStr::from_ptr(properties.device_name.as_ptr()) }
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

            let chosen_properties = unsafe { instance.get_physical_device_properties(chosen_device) };
            let chosen_name = unsafe { std::ffi::CStr::from_ptr(chosen_properties.device_name.as_ptr()) }.to_str().unwrap();
            
            println!(">>> Motor İçin Seçilen Donanım: {}\n", chosen_name);
       
            // === KUYRUKLARI BULMA VE MANTIKSAL CİHAZ YARATMA ===

            // 1. Seçilen ekran kartının hangi kuyruk ailelerine sahip olduğunu öğreniyoruz
            let queue_families = unsafe { 
                instance.get_physical_device_queue_family_properties(chosen_device) 
            };

            let mut graphics_queue_index = None;
            for (index, info) in queue_families.iter().enumerate() {
                // Grafik işlemlerini destekleyen ilk kuyruğu buluyoruz
                if info.queue_flags.contains(vk::QueueFlags::GRAPHICS) {
                    graphics_queue_index = Some(index as u32);
                    break;
                }
            }
            
            let graphics_queue_index = graphics_queue_index.expect("Bu ekran kartında grafik kuyruğu bulunamadı!");
            println!("Grafik Kuyruğu (Queue Family Index) Bulundu: {}", graphics_queue_index);

            // 2. Mantıksal cihazı yaratırken sürücüye vereceğimiz kuyruk ayarları
            let queue_priorities = [1.0]; // Kuyruğun önceliği (0.0 ile 1.0 arası)
            let queue_create_info = vk::DeviceQueueCreateInfo::default()
                .queue_family_index(graphics_queue_index)
                .queue_priorities(&queue_priorities);
            let queue_create_infos = [queue_create_info];

            // 3. Ekrana çizim yapacağımız için "Swapchain" (Takas Zinciri) eklentisini talep ediyoruz
            // YENİ GÜNCEL KULLANIM: ash::khr::swapchain
            let device_extension_names_raw = [
                ash::khr::swapchain::NAME.as_ptr()
            ];

            // 4. Şimdilik ekran kartından özel bir donanım yeteneği (örneğin geometri shader) istemiyoruz
            let features = vk::PhysicalDeviceFeatures::default();

            let device_create_info = vk::DeviceCreateInfo::default()
                .queue_create_infos(&queue_create_infos)
                .enabled_extension_names(&device_extension_names_raw)
                .enabled_features(&features);

            // 5. Mantıksal cihazı yaratıyoruz!
            let device = unsafe {
                instance.create_device(chosen_device, &device_create_info, None)
                    .expect("Mantıksal cihaz oluşturulamadı!")
            };

            println!("Mantıksal Cihaz (Logical Device) başarıyla oluşturuldu!");
            
            // ===================================================

            // === SWAPCHAIN (TAKAS ZİNCİRİ) OLUŞTURMA ===

            // 1. Surface Yeteneklerini ve Formatlarını Sorgulama
            let surface_capabilities = unsafe {
                surface_loader.get_physical_device_surface_capabilities(chosen_device, surface)
                    .expect("Surface yetenekleri alınamadı!")
            };

            let surface_formats = unsafe {
                surface_loader.get_physical_device_surface_formats(chosen_device, surface)
                    .expect("Surface formatları alınamadı!")
            };

            let present_modes = unsafe {
                surface_loader.get_physical_device_surface_present_modes(chosen_device, surface)
                    .expect("Sunum modları alınamadı!")
            };

            // 2. Renk Formatı: En standart 32-bit renk uzayını (SRGB) arıyoruz
            let format = surface_formats.iter()
                .find(|f| f.format == vk::Format::B8G8R8A8_SRGB && f.color_space == vk::ColorSpaceKHR::SRGB_NONLINEAR)
                .unwrap_or(&surface_formats[0]);

            // 3. Sunum Modu: Minimum gecikme için önce MAILBOX arıyoruz, yoksa standart FIFO'ya dönüyoruz
            let present_mode = present_modes.iter().cloned()
                .find(|&mode| mode == vk::PresentModeKHR::MAILBOX)
                .unwrap_or(vk::PresentModeKHR::FIFO);

            // 4. Çözünürlük ve Görüntü Sayısı (Buffer Sayısı)
            let extent = surface_capabilities.current_extent; // Pencerenin anlık boyutları
            
            // Çökmeyi önlemek için güvenli bir buffer sayısı belirliyoruz (Minimum + 1)
            let mut image_count = surface_capabilities.min_image_count + 1;
            if surface_capabilities.max_image_count > 0 && image_count > surface_capabilities.max_image_count {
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
                swapchain_loader.create_swapchain(&swapchain_create_info, None)
                    .expect("Swapchain oluşturulamadı!")
            };

            println!("Swapchain başarıyla kuruldu! (Hedeflenen Mod: {:?})", present_mode);
           
            // === IMAGE VIEWS OLUŞTURMA ===

            // 1. Swapchain'in bizim için arka planda yarattığı ham resimleri (Images) çekiyoruz
            let swapchain_images = unsafe {
                swapchain_loader.get_swapchain_images(swapchain)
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
                    device.create_image_view(&create_info, None)
                        .expect("Image View oluşturulamadı!")
                };
                swapchain_image_views.push(image_view);
            }

            println!("{} adet Swapchain Image View başarıyla oluşturuldu!", swapchain_image_views.len());
            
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
                .src_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT | vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS)
                .src_access_mask(vk::AccessFlags::empty())
                .dst_stage_mask(vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT | vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS)
                .dst_access_mask(vk::AccessFlags::COLOR_ATTACHMENT_WRITE | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE);

            // 5. Render Pass'i Paketleme ve Sürücüye Gönderme
            let attachments = [color_attachment, depth_attachment];
            let subpasses = [subpass];
            let dependencies = [dependency];
            
            let render_pass_info = vk::RenderPassCreateInfo::default()
                .attachments(&attachments)
                .subpasses(&subpasses)
                .dependencies(&dependencies);

            let render_pass = unsafe {
                device.create_render_pass(&render_pass_info, None)
                    .expect("Render Pass oluşturulamadı!")
            };

            println!("Render Pass (Çizim Taslağı) başarıyla oluşturuldu!");
            // ============================================

            // === DESCRIPTOR SET LAYOUT (UBO VE DOKU TASLAĞI) OLUŞTURMA ===
            let ubo_layout_binding = vk::DescriptorSetLayoutBinding::default()
                .binding(0)
                .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::VERTEX);

            // YENİ: Doku Okuyucusu (Binding 1)
            let sampler_layout_binding = vk::DescriptorSetLayoutBinding::default()
                .binding(1)
                .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::FRAGMENT); // Doku pikselleri (Fragment) boyar!

            let bindings = [ubo_layout_binding, sampler_layout_binding];
            let layout_info = vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings);

            let descriptor_set_layout = unsafe {
                device.create_descriptor_set_layout(&layout_info, None)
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
                    .binding(0).location(0).format(vk::Format::R32G32B32_SFLOAT).offset(0),
                vk::VertexInputAttributeDescription::default() // UV Koordinatı [f32; 2]
                    .binding(0).location(1).format(vk::Format::R32G32_SFLOAT).offset(12),
            ];

            let vertex_input_info = vk::PipelineVertexInputStateCreateInfo::default()
                .vertex_binding_descriptions(&binding_descriptions)
                .vertex_attribute_descriptions(&attribute_descriptions);

            // 3. Input Assembly: Gelen noktaları neye çevireceğiz? (Üçgenlere)
            let input_assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
                .topology(vk::PrimitiveTopology::TRIANGLE_LIST)
                .primitive_restart_enable(false);

            // 4. Viewport (Kamera) ve Scissor (Kırpma Alanı)
            let viewport = vk::Viewport {
                x: 0.0,
                y: 0.0,
                width: extent.width as f32,
                height: extent.height as f32,
                min_depth: 0.0,
                max_depth: 1.0,
            };
            let viewports = [viewport];

            let scissor = vk::Rect2D {
                offset: vk::Offset2D { x: 0, y: 0 },
                extent,
            };
            let scissors = [scissor];

            let viewport_state = vk::PipelineViewportStateCreateInfo::default()
                .viewports(&viewports)
                .scissors(&scissors);

            // 5. Rasterizer: Çizilen o 3D uzaydaki sınırların içini piksellerle nasıl dolduracağız?
            let rasterizer = vk::PipelineRasterizationStateCreateInfo::default()
                .depth_clamp_enable(false)
                .rasterizer_discard_enable(false)
                .polygon_mode(vk::PolygonMode::FILL)
                .line_width(1.0)
                .cull_mode(vk::CullModeFlags::BACK) // Arka yüzleri silmeye devam et (Performans için şart)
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
            let pipeline_layout_info = vk::PipelineLayoutCreateInfo::default().set_layouts(&set_layouts);
            
            let pipeline_layout = unsafe {
                device.create_pipeline_layout(&pipeline_layout_info, None)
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
                .layout(pipeline_layout)
                .render_pass(render_pass)
                .subpass(0);

            let graphics_pipelines = unsafe {
                device.create_graphics_pipelines(vk::PipelineCache::null(), &[pipeline_info], None)
                    .expect("Grafik Boru Hattı oluşturulamadı!")
            };
            let graphics_pipeline = graphics_pipelines[0];

            // ÇOK KRİTİK: Pipeline yaratıldıktan sonra, makine kodları doğrudan Pipeline'ın 
            // içine kopyalanır. Artık geçici Shader Modüllerine ihtiyacımız yok, çöpe atıyoruz!
            unsafe {
                device.destroy_shader_module(vert_shader_module, None);
                device.destroy_shader_module(frag_shader_module, None);
            }

            println!("Grafik Boru Hattı (Graphics Pipeline) ve Makine Kodları başarıyla GPU'ya işlendi!");
            // ============================================

            // === Z-BUFFER OLUŞTURMA ===
            let (depth_image, depth_image_memory) = create_image(
                &instance, &device, chosen_device, extent.width, extent.height,
                vk::Format::D32_SFLOAT, vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT,
            );

            let view_info = vk::ImageViewCreateInfo::default()
                .image(depth_image)
                .view_type(vk::ImageViewType::TYPE_2D)
                .format(vk::Format::D32_SFLOAT)
                .subresource_range(vk::ImageSubresourceRange {
                    aspect_mask: vk::ImageAspectFlags::DEPTH,
                    base_mip_level: 0, level_count: 1, base_array_layer: 0, layer_count: 1,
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
                    device.create_framebuffer(&framebuffer_info, None)
                        .expect("Framebuffer oluşturulamadı!")
                };
                framebuffers.push(framebuffer);
            }

            println!("{} adet Framebuffer başarıyla oluşturuldu!", framebuffers.len());
            // ============================================

            // === KOMUT HAVUZU VE ARABELLEĞİ OLUŞTURMA ===
            
            // 1. Komut Havuzunu Kuruyoruz
            let pool_info = vk::CommandPoolCreateInfo::default()
                .queue_family_index(graphics_queue_index) // RTX 3060'ın o en başta bulduğumuz Grafik Kuyruğu
                // Bu bayrak (flag) çok kritik: Her karede (frame) defteri silip baştan yazmamıza izin verir
                .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER);

            let command_pool = unsafe {
                device.create_command_pool(&pool_info, None)
                    .expect("Komut Havuzu oluşturulamadı!")
            };

            // 2. Havuzdan 1 adet Komut Arabelleği (Defter) talep ediyoruz
            let alloc_info = vk::CommandBufferAllocateInfo::default()
                .command_pool(command_pool)
                .level(vk::CommandBufferLevel::PRIMARY) // Birincil seviye defter (Doğrudan GPU'ya gidecek)
                .command_buffer_count(1);

            let command_buffers = unsafe {
                device.allocate_command_buffers(&alloc_info)
                    .expect("Komut Arabelleği oluşturulamadı!")
            };
            
            // Sadece 1 tane istediğimiz için dizinin ilk elemanını alıyoruz
            let command_buffer = command_buffers[0];

            println!("Komut Havuzu ve Arabelleği başarıyla oluşturuldu! GPU emir bekliyor.");
            // ============================================

            // === DİNAMİK MESH BELLEĞİ OLUŞTURMA ===
            // Her karede yeni ağlar (mesh) geleceği için doğrudan işlemcinin yazabileceği (HOST_VISIBLE) devasa bir alan açıyoruz.
            let max_vertices_size = (500_000 * std::mem::size_of::<Vertex>()) as u64;
            let max_indices_size = (500_000 * std::mem::size_of::<u32>()) as u64; // DİKKAT u32!

            let (vertex_buffer, vertex_buffer_memory) = create_buffer(
                &instance, &device, chosen_device, max_vertices_size,
                vk::BufferUsageFlags::VERTEX_BUFFER,
                vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
            );

            let (index_buffer, index_buffer_memory) = create_buffer(
                &instance, &device, chosen_device, max_indices_size,
                vk::BufferUsageFlags::INDEX_BUFFER,
                vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
            );
            println!("500.000 Köşelik Dinamik Mesh Belleği Hazır!");

            // === SENKRONİZASYON (TRAFİK IŞIKLARI) OLUŞTURMA ===
            
            let semaphore_info = vk::SemaphoreCreateInfo::default();
            // Fence'i "Signaled" (Yeşil Işık) olarak başlatıyoruz ki, motor çalışır çalışmaz
            // işlemci ilk karenin çizilmesi için boşuna beklemeyip hemen komut göndersin.
            let fence_info = vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED);

            let image_available_semaphore = unsafe { device.create_semaphore(&semaphore_info, None).unwrap() };
            let render_finished_semaphore = unsafe { device.create_semaphore(&semaphore_info, None).unwrap() };
            let in_flight_fence = unsafe { device.create_fence(&fence_info, None).unwrap() };
            // ============================================

            // === DOKU (TEXTURE) YÜKLEME VE VRAM'E KOPYALAMA ===
            
            // 1. Resmi Diskten Okuma (CPU)
            // Resmi klasörden aç, RGB formatındaysa bile zorla RGBA (4 Kanal) yap ki bayt hizalaması GPU ile uyumlu olsun.
            let image_object = image::open("textures/block.png").expect("Resim bulunamadı! textures/block.png dosyasını kontrol et.").to_rgba8();
            let (tex_width, tex_height) = image_object.dimensions();
            let image_size = (tex_width * tex_height * 4) as u64; // 4 bayt = R, G, B, A
            let pixels = image_object.into_raw();

            // 2. RAM'de Geçici Kutu (Staging Buffer) Yaratma
            let (staging_buffer, staging_buffer_memory) = create_buffer(
                &instance, &device, chosen_device, image_size,
                vk::BufferUsageFlags::TRANSFER_SRC, // Veri buradan kopyalanacak
                vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
            );

            // 3. CPU ile Pikselleri RAM'e Yazma
            unsafe {
                let data_ptr = device.map_memory(staging_buffer_memory, 0, image_size, vk::MemoryMapFlags::empty()).unwrap();
                std::ptr::copy_nonoverlapping(pixels.as_ptr(), data_ptr.cast(), pixels.len());
                device.unmap_memory(staging_buffer_memory);
            }

            // 4. VRAM'de Asıl Resmi (Image) Yaratma
            let (texture_image, texture_image_memory) = create_image(
                &instance, &device, chosen_device, tex_width, tex_height,
                vk::Format::R8G8B8A8_SRGB, // Piksellerimiz RGBA formatında
                vk::ImageUsageFlags::TRANSFER_DST | vk::ImageUsageFlags::SAMPLED, // Buraya kopyalanacak ve Shader okuyacak
            );

            let graphics_queue = unsafe { device.get_device_queue(graphics_queue_index, 0) };

            // 5. Trafik Işığı: Resmi "Boş" durumdan "Kopyalanabilir" duruma geçir
            transition_image_layout(&device,command_pool, graphics_queue, texture_image, vk::Format::R8G8B8A8_SRGB, vk::ImageLayout::UNDEFINED, vk::ImageLayout::TRANSFER_DST_OPTIMAL);
            // 6. Kurye: RAM'deki Pikselleri VRAM'e Kopyala
            copy_buffer_to_image(&device, command_pool, graphics_queue, staging_buffer, texture_image, tex_width, tex_height);

            // 7. Trafik Işığı: Resmi "Kopyalanabilir" durumdan "Shader Okuyabilir" duruma geçir
            transition_image_layout(&device, command_pool, graphics_queue, texture_image, vk::Format::R8G8B8A8_SRGB, vk::ImageLayout::TRANSFER_DST_OPTIMAL, vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL);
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
                    base_mip_level: 0, level_count: 1, base_array_layer: 0, layer_count: 1,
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

            // === UNIFORM BUFFERS VE DESCRIPTORS OLUŞTURMA ===
            // Swapchain'de kaç tuval (Image) varsa o kadar UBO yaratıyoruz (Her kare için ayrı bellek)
            let swapchain_images_count = swapchain_image_views.len();
            let ubo_size = std::mem::size_of::<UniformBufferObject>() as u64;

            let mut uniform_buffers = Vec::new();
            let mut uniform_buffers_memory = Vec::new();

            for _ in 0..swapchain_images_count {
                let (buffer, memory) = create_buffer(
                    &instance, &device, chosen_device, ubo_size,
                    vk::BufferUsageFlags::UNIFORM_BUFFER,
                    // Bu sefer DEVICE_LOCAL değil! CPU her karede buraya veri yazacağı için
                    // RAM'de (HOST_VISIBLE) tutuyoruz ki sürekli PCIe kopyalaması ile uğraşmayalım.
                    vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
                );
                uniform_buffers.push(buffer);
                uniform_buffers_memory.push(memory);
            }

            // Descriptor Pool (Havuz) Yaratımı
            let pool_sizes = [
                vk::DescriptorPoolSize::default()
                    .ty(vk::DescriptorType::UNIFORM_BUFFER)
                    .descriptor_count(swapchain_images_count as u32),
                // YENİ: Doku için havuzda yer açıyoruz
                vk::DescriptorPoolSize::default()
                    .ty(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                    .descriptor_count(swapchain_images_count as u32),
            ];

            let pool_info = vk::DescriptorPoolCreateInfo::default()
                .pool_sizes(&pool_sizes)
                .max_sets(swapchain_images_count as u32);

            let descriptor_pool = unsafe {
                device.create_descriptor_pool(&pool_info, None).expect("Descriptor Havuzu yaratılamadı!")
            };
            // Descriptor Sets (Setler) Yaratımı
            let mut layouts = Vec::new();
            for _ in 0..swapchain_images_count { layouts.push(descriptor_set_layout); }
            
            let alloc_info = vk::DescriptorSetAllocateInfo::default()
                .descriptor_pool(descriptor_pool)
                .set_layouts(&layouts);

            let descriptor_sets = unsafe {
                device.allocate_descriptor_sets(&alloc_info).expect("Descriptor Setleri yaratılamadı!")
            };

            // === DESCRIPTOR SET'LERİ GÜNCELLEME (MATRİS + DOKU) ===
            
            // 1. ÖNCE KAYIT: Nesneleri döngüden hemen önce güvenle motorun (self) içine kaydediyoruz
            // (Not: Eğer bu atamaları resumed fonksiyonunun en altına da yazdıysan, oradakileri silebilirsin)
            self.texture_image = Some(texture_image);
            self.texture_image_memory = Some(texture_image_memory);
            self.texture_image_view = Some(texture_image_view);
            self.texture_sampler = Some(texture_sampler);

            // 2. SONRA GÜNCELLEME: Artık scope (kapsam) sorunu yok, her şeyi self üzerinden çekeceğiz!
            let swapchain_images_count = swapchain_image_views.len();
            let ubo_size = std::mem::size_of::<UniformBufferObject>() as u64;

            for i in 0..swapchain_images_count {
                // 1. Matris (UBO) Bilgisi
                let buffer_info = vk::DescriptorBufferInfo::default()
                    .buffer(uniform_buffers[i]) // DÜZELTME: Başındaki 'self.' silindi!
                    .offset(0)
                    .range(ubo_size);
                let buffer_infos = [buffer_info];

                // 2. Doku (Texture/Sampler) Bilgisi
                let image_info = vk::DescriptorImageInfo::default()
                    .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                    .image_view(self.texture_image_view.unwrap()) // DİKKAT: Bunlar kalıyor, çünkü bunları üste kaydetmiştik!
                    .sampler(self.texture_sampler.unwrap());      // DİKKAT: Bu da kalıyor!
                let image_infos = [image_info];

                let descriptor_writes = [
                    // UBO'yu Binding 0'a yaz
                    vk::WriteDescriptorSet::default()
                        .dst_set(descriptor_sets[i]) // DÜZELTME: Başındaki 'self.' silindi!
                        .dst_binding(0)
                        .dst_array_element(0)
                        .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
                        .buffer_info(&buffer_infos),
                    // Dokuyu Binding 1'e yaz
                    vk::WriteDescriptorSet::default()
                        .dst_set(descriptor_sets[i]) // DÜZELTME: Başındaki 'self.' silindi!
                        .dst_binding(1)
                        .dst_array_element(0)
                        .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                        .image_info(&image_infos),
                ];

                unsafe { device.update_descriptor_sets(&descriptor_writes, &[]); }
            }

            // Fareyi pencerenin içine kilitle ve gizle (Gerçek FPS modu)
            let _ = window.set_cursor_grab(winit::window::CursorGrabMode::Confined);
            window.set_cursor_visible(false);

            // ... (diğer atamalar)
           self.camera_pos = Some(Point3::new(2.0, 2.0, 2.0));
            self.camera_front = Some(Vector3::new(-1.0, -1.0, -1.0).normalize());
            self.camera_up = Some(Vector3::new(0.0, 0.0, 1.0)); // Z ekseni yukarı
            self.yaw = -135.0; // Merkeze doğru bak
            self.pitch = -35.0;
            self.keys_down = HashSet::new();
            self.last_frame_time = Some(Instant::now());
            self.mouse_sensitivity = 0.1; // Fare hassasiyetin (eDPI çarpanı gibi düşünebilirsin)
            self.movement_speed = 5.0;    // Yürüme hızı
            // === BAŞLANGIÇ CHUNK'INI ÜRET VE HAFIZAYA AL ===
            self.current_chunk = (0, 0);
            let start_data = self.generate_chunk_data(0, 0);
            self.chunk_cache.insert((0, 0), start_data);
            self.current_chunk_data = start_data;            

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
            self.graphics_pipeline = Some(graphics_pipeline);
            self.swapchain_extent = Some(extent);
            self.image_available_semaphore = Some(image_available_semaphore);
            self.render_finished_semaphore = Some(render_finished_semaphore);
            self.in_flight_fence = Some(in_flight_fence);
            self.vertex_buffer = Some(vertex_buffer);
            self.vertex_buffer_memory = Some(vertex_buffer_memory);
            self.index_buffer = Some(index_buffer);
            self.index_buffer_memory = Some(index_buffer_memory);
            self.uniform_buffers = uniform_buffers;
            self.uniform_buffers_memory = uniform_buffers_memory;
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
            
            // 2. Klavye Girdileri (WASD vb.)
            WindowEvent::KeyboardInput { event: kb_event, .. } => {
                if let PhysicalKey::Code(keycode) = kb_event.physical_key {
                    if kb_event.state.is_pressed() {
                        self.keys_down.insert(keycode);
                    } else {
                        self.keys_down.remove(&keycode);
                    }
                }
            }
// Farenin sol (Kırma) ve sağ (Koyma) tıkını dinliyoruz.
            WindowEvent::MouseInput { state, button, .. } => {
               if state.is_pressed() && (button == winit::event::MouseButton::Left || button == winit::event::MouseButton::Right) {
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

                        let mut side_dist_x = if cam_front.x < 0.0 { (cam_pos.x - map_x as f32) * delta_dist_x } else { ((map_x as f32 + 1.0) - cam_pos.x) * delta_dist_x };
                        let mut side_dist_y = if cam_front.y < 0.0 { (cam_pos.y - map_y as f32) * delta_dist_y } else { ((map_y as f32 + 1.0) - cam_pos.y) * delta_dist_y };
                        let mut side_dist_z = if cam_front.z < 0.0 { (cam_pos.z - map_z as f32) * delta_dist_z } else { ((map_z as f32 + 1.0) - cam_pos.z) * delta_dist_z };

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
                            // Z ekseni hala 0 ile 15 arasında sınırlı (Çünkü dağlarımız sadece 16 blok yüksekliğinde)
                            if map_z >= 0 && map_z < 16 {
                                
                                // 1. Işının ulaştığı Global Koordinat hangi Chunk'a düşüyor?
                                let hit_chunk_x = (map_x as f32 / 16.0).floor() as i32;
                                let hit_chunk_y = (map_y as f32 / 16.0).floor() as i32;
                                
                                // 2. O Chunk'ın içindeki Yerel (Lokal) koordinatı bul 
                                // (rem_euclid eksi sayıları da matematiğe uygun olarak 0-15 arasına kıvırır)
                                let local_x = map_x.rem_euclid(16);
                                let local_y = map_y.rem_euclid(16);
                                let local_z = map_z;

                                // 3. O Chunk hafızamızda (Cache) yüklü mü? (get_mut ile alıyoruz ki bloğu anında silebilelim)
                                if let Some(chunk_data) = self.chunk_cache.get_mut(&(hit_chunk_x, hit_chunk_y)) {
                                    
                                    // Lokal koordinattan byte adresini bul
                                    let block_index = (local_z * 256) + (local_y * 16) + local_x;
                                    let array_idx = (block_index / 4) as usize;
                                    let byte_shift = (block_index % 4) * 8;

                                    let block_type = (chunk_data[array_idx] >> byte_shift) & 0xFF;

                                    // VURDUK MU?
                                    if block_type != 0 {
                                        
                                        // SOL TIK: KIR
                                        if button == winit::event::MouseButton::Left {
                                            println!("💥 KÜRESEL BLOK KIRILDI -> Global X:{}, Y:{}, Z:{}", map_x, map_y, map_z);
                                            // Hafızayı doğrudan değiştiriyoruz. Render döngüsü cache'i okuduğu için ekran anında güncellenir!
                                            chunk_data[array_idx] &= !(0xFF << byte_shift);
                                            self.mesh_dirty = true;
                                        } 
                                        // SAĞ TIK: KOY (Önceki boşluğa)
                                        else if button == winit::event::MouseButton::Right {
                                            if prev_map_z >= 0 && prev_map_z < 16 {
                                                // Koyulacak yerin Chunk'ını ve Lokal koordinatını hesapla
                                                let p_chunk_x = (prev_map_x as f32 / 16.0).floor() as i32;
                                                let p_chunk_y = (prev_map_y as f32 / 16.0).floor() as i32;
                                                let p_local_x = prev_map_x.rem_euclid(16);
                                                let p_local_y = prev_map_y.rem_euclid(16);
                                                let p_local_z = prev_map_z;

                                                if let Some(p_chunk_data) = self.chunk_cache.get_mut(&(p_chunk_x, p_chunk_y)) {
                                                    println!("🧱 KÜRESEL TOPRAK KOYULDU -> Global X:{}, Y:{}, Z:{}", prev_map_x, prev_map_y, prev_map_z);
                                                    let p_index = (p_local_z * 256) + (p_local_y * 16) + p_local_x;
                                                    let p_array_idx = (p_index / 4) as usize;
                                                    let p_byte_shift = (p_index % 4) * 8;
                                                    
                                                    // 2 (Toprak) ID'sini byte'a yazdır
                                                    p_chunk_data[p_array_idx] |= 2 << p_byte_shift;
                                                    self.mesh_dirty = true;
                                                }
                                            }
                                        }
                                        hit = true;
                                        break; 
                                    }
                                }
                            }
                            prev_map_x = map_x;
                            prev_map_y = map_y;
                            prev_map_z = map_z;
                        }
                        if !hit { println!("Işın boşluğa gitti."); }
                    }
                }
            }
        
            // Oyun motorunun asıl kalbi (Frame çizimi) burada atacak
            WindowEvent::RedrawRequested => {
                unsafe {
                    // Güvenli referanslarımızı açıyoruz
                    let device = self.device.as_ref().unwrap();
                    let swapchain_loader = self.swapchain_loader.as_ref().unwrap();
                    let swapchain = self.swapchain.unwrap();
                    let command_buffer = self.command_buffer.unwrap();
                    let in_flight_fence = self.in_flight_fence.unwrap();
                    let image_available_sem = self.image_available_semaphore.unwrap();
                    let render_finished_sem = self.render_finished_semaphore.unwrap();

                    // 1. İşlemciyi bekleterek önceki karenin GPU tarafından çizilmesinin bitmesini sağlıyoruz
                    device.wait_for_fences(&[in_flight_fence], true, std::u64::MAX).unwrap();
                    device.reset_fences(&[in_flight_fence]).unwrap(); // Kırmızı ışık yaktık

                    // 2. Swapchain'den sıradaki boş tuvalin (Image) indeksini istiyoruz
                    let (image_index, _is_suboptimal) = swapchain_loader
                        .acquire_next_image(swapchain, std::u64::MAX, image_available_sem, vk::Fence::null())
                        .unwrap();

                    // === FPS KAMERA FİZİĞİ VE MATRİSLER ===
                    
                    let now = Instant::now();
                    let delta_time = now.duration_since(self.last_frame_time.unwrap()).as_secs_f32();
                    self.last_frame_time = Some(now);

                    let velocity = self.movement_speed * delta_time;

                    // Option'ların içinden mevcut değerleri çıkarıyoruz
                    let mut cam_pos = self.camera_pos.unwrap();
                    let cam_front = self.camera_front.unwrap();
                    let cam_up = self.camera_up.unwrap();

                    // WASD Hareketi
                    if self.keys_down.contains(&KeyCode::KeyW) { cam_pos += cam_front * velocity; }
                    if self.keys_down.contains(&KeyCode::KeyS) { cam_pos -= cam_front * velocity; }
                    if self.keys_down.contains(&KeyCode::KeyA) { cam_pos -= cam_front.cross(cam_up).normalize() * velocity; }
                    if self.keys_down.contains(&KeyCode::KeyD) { cam_pos += cam_front.cross(cam_up).normalize() * velocity; }
                    if self.keys_down.contains(&KeyCode::Space) { cam_pos += cam_up * velocity; }
                    if self.keys_down.contains(&KeyCode::ShiftLeft) { cam_pos -= cam_up * velocity; }

                    // Hesaplanan yeni pozisyonu state'e geri kaydet
                    self.camera_pos = Some(cam_pos);

                    let current_extent = self.swapchain_extent.unwrap();

                    // === 7X7 RADAR VE DINAMIK MESH BIRLESTIRME ===
                    let player_chunk_x = (cam_pos.x / 16.0).floor() as i32;
                    let player_chunk_y = (cam_pos.y / 16.0).floor() as i32;
                    let player_chunk = (player_chunk_x, player_chunk_y);
                    if self.current_chunk != player_chunk {
                        self.current_chunk = player_chunk;
                        self.mesh_dirty = true;
                    }

                    if self.mesh_dirty {
                        let mut combined_vertices = Vec::new();
                        let mut combined_indices: Vec<u32> = Vec::new();
                        let mut vertex_offset = 0u32; // Indekslerin karismamasi icin kaydirma degeri

                       // ... (yukarısı aynı)
                        for dy in -3..=3 {
                            for dx in -3..=3 {
                                let target_x = player_chunk_x + dx;
                                let target_y = player_chunk_y + dy;

                                // Cache'ten veriyi al veya yeni üret
                                let data = if let Some(cached) = self.chunk_cache.get(&(target_x, target_y)) {
                                    *cached
                                } else {
                                    let new_data = self.generate_chunk_data(target_x, target_y);
                                    self.chunk_cache.insert((target_x, target_y), new_data);
                                    new_data
                                };

                                // DİKKAT: Veriyi artık 'data' değişkeni ile çağırıyoruz ve scope sorunu bitti!
                                let mesh = self.build_chunk_mesh(target_x, target_y, &data);
                                
                                let chunk_world_x = (target_x * 16) as f32;
                                let chunk_world_y = (target_y * 16) as f32;

                                let vertex_count = mesh.vertices.len() as u32;
                                for mut v in mesh.vertices {
                                    v.pos[0] += chunk_world_x;
                                    v.pos[1] += chunk_world_y;
                                    combined_vertices.push(v);
                                }

                                for i in mesh.indices {
                                    combined_indices.push(i + vertex_offset);
                                }
                                vertex_offset += vertex_count;
                            }
                        }

                        // EKRAN KARTINA (RAM'DEN VRAM'E) ANINDA KOPYALAMA!
                        let vert_size = (combined_vertices.len() * std::mem::size_of::<Vertex>()) as u64;
                        let ind_size = (combined_indices.len() * std::mem::size_of::<u32>()) as u64;

                        let draw_stats = (combined_vertices.len(), combined_indices.len());
                        if self.last_draw_stats != Some(draw_stats) {
                            println!(
                                "Draw stats -> vertices: {}, indices: {}",
                                draw_stats.0,
                                draw_stats.1
                            );
                            self.last_draw_stats = Some(draw_stats);
                        }

                        if vert_size > 0 && ind_size > 0 {
                            let v_ptr = device.map_memory(self.vertex_buffer_memory.unwrap(), 0, vert_size, vk::MemoryMapFlags::empty()).unwrap();
                            std::ptr::copy_nonoverlapping(combined_vertices.as_ptr(), v_ptr.cast(), combined_vertices.len());
                            device.unmap_memory(self.vertex_buffer_memory.unwrap());

                            let i_ptr = device.map_memory(self.index_buffer_memory.unwrap(), 0, ind_size, vk::MemoryMapFlags::empty()).unwrap();
                            std::ptr::copy_nonoverlapping(combined_indices.as_ptr(), i_ptr.cast(), combined_indices.len());
                            device.unmap_memory(self.index_buffer_memory.unwrap());
                        }

                        self.cached_index_count = combined_indices.len() as u32;
                        self.mesh_dirty = false;
                    }

                    // UBO GUNCELLEMESI
                    let ubo = UniformBufferObject {
                        model: Matrix4::from_scale(1.0),
                        view: Matrix4::look_at_rh(cam_pos, cam_pos + cam_front, cam_up),
                        proj: {
                            let mut p = cgmath::perspective(cgmath::Deg(90.0), current_extent.width as f32 / current_extent.height as f32, 0.1, 100.0);
                            p[1][1] *= -1.0; 
                            p
                        },
                    };
                    
                    // Hesaplanan matrisi RAM'e yaz
                    let ubo_size = std::mem::size_of::<UniformBufferObject>() as u64;
                    let data_ptr = device.map_memory(self.uniform_buffers_memory[image_index as usize], 0, ubo_size, vk::MemoryMapFlags::empty()).unwrap();
                    std::ptr::copy_nonoverlapping(&ubo, data_ptr.cast(), 1);
                    device.unmap_memory(self.uniform_buffers_memory[image_index as usize]);
                    // ====================================================================================

                    // 3. Geçen kareden kalan komut defterini siliyoruz ve yeni kayıt için açıyoruz
                    device.reset_command_buffer(command_buffer, vk::CommandBufferResetFlags::empty()).unwrap();
                    let begin_info = vk::CommandBufferBeginInfo::default();
                    device.begin_command_buffer(command_buffer, &begin_info).unwrap();

                    // 4. Render Pass Taslağını Başlat
                    let clear_values = [
                        vk::ClearValue { color: vk::ClearColorValue { float32: [0.01, 0.01, 0.02, 1.0] } },
                        // YENİ: Z-Buffer'ı en uzak mesafe (1.0) ile temizle
                        vk::ClearValue { depth_stencil: vk::ClearDepthStencilValue { depth: 1.0, stencil: 0 } },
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

                    device.cmd_begin_render_pass(command_buffer, &render_pass_begin_info, vk::SubpassContents::INLINE);

                    // 5. BORU HATTINI VE BUFFER'LARI BAĞLA
                    device.cmd_bind_pipeline(command_buffer, vk::PipelineBindPoint::GRAPHICS, self.graphics_pipeline.unwrap());
                    device.cmd_bind_vertex_buffers(command_buffer, 0, &[self.vertex_buffer.unwrap()], &[0]);
                    // DIKKAT: Indekslerimiz artik devasa oldugu icin UINT16 degil UINT32 kullaniliyor
                    device.cmd_bind_index_buffer(command_buffer, self.index_buffer.unwrap(), 0, vk::IndexType::UINT32);
 
                    // YENİ: UBO setlerini bağla!
                    device.cmd_bind_descriptor_sets(
                        command_buffer,
                        vk::PipelineBindPoint::GRAPHICS,
                        self.pipeline_layout.unwrap(),
                        0,
                        &[self.descriptor_sets[image_index as usize]],
                        &[],
                    );

                    // Artik Instance (4096 kopya) yok. Tum dunyayi tek bir butun ag (mesh) olarak ciziyoruz!
                    device.cmd_draw_indexed(command_buffer, self.cached_index_count, 1, 0, 0, 0);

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
                    let graphics_queue = device.get_device_queue(self.graphics_queue_index.unwrap(), 0);
                    device.queue_submit(graphics_queue, &[submit_info], in_flight_fence).unwrap();

                    // 8. Ekrana Sun (Present)
                    let present_info = vk::PresentInfoKHR::default()
                        .wait_semaphores(std::slice::from_ref(&render_finished_sem))
                        .swapchains(std::slice::from_ref(&swapchain))
                        .image_indices(std::slice::from_ref(&image_index));

                    swapchain_loader.queue_present(graphics_queue, &present_info).unwrap();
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
    fn device_event(&mut self, _event_loop: &ActiveEventLoop, _device_id: winit::event::DeviceId, event: DeviceEvent) {
        if let DeviceEvent::MouseMotion { delta } = event {
            let x_offset = delta.0 as f32 * self.mouse_sensitivity;
            let y_offset = delta.1 as f32 * self.mouse_sensitivity;

            self.yaw -= x_offset;
            // Fareyi yukarı kaydırınca ekranın da yukarı gitmesi için eksi(-) kullanıyoruz
            self.pitch -= y_offset; 

            // Boynumuz kırılmasın diye yukarı/aşağı bakış açısını sınırla
            if self.pitch > 89.0 { self.pitch = 89.0; }
            if self.pitch < -89.0 { self.pitch = -89.0; }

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
        unsafe {
            // YENİ: Swapchain'den hemen ÖNCE Image View'ları siliyoruz
            if let Some(device) = &self.device {
                // YENİ: Pipeline ve Layout temizliği
                if let Some(pipeline) = &self.graphics_pipeline {
                    device.destroy_pipeline(*pipeline, None);
                    println!("Grafik Boru Hattı yıkıldı.");
                }
                if let Some(layout) = &self.pipeline_layout {
                    device.destroy_pipeline_layout(*layout, None);
                }
                // YENİ: VRAM'deki Vertex Buffer temizliği
                if let Some(buffer) = self.vertex_buffer { device.destroy_buffer(buffer, None); }
                if let Some(memory) = self.vertex_buffer_memory { device.free_memory(memory, None); println!("Vertex Buffer bellekten temizlendi."); }
                if let Some(buffer) = self.index_buffer { device.destroy_buffer(buffer, None); }
                if let Some(memory) = self.index_buffer_memory { device.free_memory(memory, None); println!("Index Buffer temizlendi."); }
                // YENİ: Senkronizasyon nesneleri temizleniyor
                if let Some(fence) = self.in_flight_fence { device.destroy_fence(fence, None); }
                if let Some(sem) = self.render_finished_semaphore { device.destroy_semaphore(sem, None); }
                if let Some(sem) = self.image_available_semaphore { device.destroy_semaphore(sem, None); }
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
                if let Some(pool) = self.descriptor_pool { device.destroy_descriptor_pool(pool, None); }
                if let Some(layout) = self.descriptor_set_layout { device.destroy_descriptor_set_layout(layout, None); }
                // Z-Buffer temizliği
                if let Some(view) = self.depth_image_view { device.destroy_image_view(view, None); }
                if let Some(image) = self.depth_image { device.destroy_image(image, None); }
                if let Some(memory) = self.depth_image_memory { device.free_memory(memory, None); }
                if let Some(sampler) = self.texture_sampler { device.destroy_sampler(sampler, None); }
                if let Some(view) = self.texture_image_view { device.destroy_image_view(view, None); }
                if let Some(image) = self.texture_image { device.destroy_image(image, None); }
                if let Some(memory) = self.texture_image_memory { device.free_memory(memory, None); }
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
            if let (Some(swapchain_loader), Some(swapchain)) = (&self.swapchain_loader, &self.swapchain) {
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

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let event_loop = EventLoop::new()?;
    event_loop.set_control_flow(ControlFlow::Poll);
    
    let mut app = VoxelEngineApp::default();
    event_loop.run_app(&mut app)?;

    Ok(())
}