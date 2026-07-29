// Vulkan kurulumu: resumed (init) + recreate_swapchain — app/mod.rs'ten ayrildi.
use ash::vk;
use cgmath::InnerSpace; // Vektörleri normalize etmek için gerekli
use cgmath::{Point3, Vector3};
use noise::NoiseFn;
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use std::collections::HashSet;
use std::ffi::CString;
use std::sync::mpsc;
use std::time::Instant; // Dönüş hızı için zaman tutucu
 // Saf fare girdisi için!
use winit::{
    event_loop::ActiveEventLoop,
    window::Window,
};

use crate::game_state::GameState;

use crate::vulkan::allocator::MegabufferAllocator;
use crate::vulkan::helpers::{
    copy_buffer_to_image, create_buffer, create_image, create_shader_module,
    transition_image_layout,
};
use crate::vulkan::types::{UniformBufferObject, Vertex, TextVertex};
use crate::world::terrain::worker_generate_chunk;



use super::VoxelEngineApp;

impl VoxelEngineApp {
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

    pub(crate) fn run_resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_none() {
            let window_attributes = Window::default_attributes()
                .with_title("Project M - Alpha v0.2.3")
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
            let vert_shader_code = include_bytes!("../shaders/vert.spv");
            let frag_shader_code = include_bytes!("../shaders/frag.spv");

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
            let model_vert_code = include_bytes!("../shaders/model_vert.spv");
            let model_frag_code = include_bytes!("../shaders/model_frag.spv");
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
            let ui_vert_code = include_bytes!("../shaders/ui_vert.spv");
            let ui_frag_code = include_bytes!("../shaders/ui_frag.spv"); // Updated for background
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
            let text_vert_code = include_bytes!("../shaders/text_vert.spv");
            let text_frag_code = include_bytes!("../shaders/text_frag.spv");
            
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
            let image_bytes = include_bytes!("../../textures/block.png");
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
            let font_image_bytes = include_bytes!("../../textures/font.png");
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
            let skin_image_bytes = include_bytes!("../../textures/models.png");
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
                let max_text_vertices = 16384; // v0.2.4: harita overlay'i çok quad çizer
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
                    self.unloaded_chunk_cache.clear();
                    self.persistent_chunks.clear();
                    self.mechanical_graph =
                        crate::automation::mechanical::MechanicalGraph::new();
                    self.pipe_graph = crate::automation::pipe::PipeGraph::new();
                    self.electrical_graph =
                        crate::automation::electrical::ElectricalGraph::new();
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
                }
            }

            // 2. Eğer kayıtlı dünya yoksa veya merkez chunk (0,0,0)
            if !self.chunk_cache.contains_key(&(0, 0, 0)) {
                let start_data = worker_generate_chunk(0, 0, 0, self.world_seed);
                self.chunk_cache.insert((0, 0, 0), start_data);
            }
            self.activate_mechanical_chunk((0, 0, 0));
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
}
