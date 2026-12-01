// Vulkan kurulumu: resumed (init) + swapchain (yeniden) kurulumu — app/mod.rs'ten ayrildi.
use ash::vk;
use cgmath::InnerSpace; // Vektörleri normalize etmek için gerekli
use cgmath::{Point3, Vector3};
use noise::NoiseFn;
use raw_window_handle::{HasDisplayHandle, HasWindowHandle};
use std::collections::HashSet;
use std::ffi::CString;
use std::sync::mpsc;
use std::time::Instant;
use winit::{event_loop::ActiveEventLoop, window::Window};

use crate::game_state::GameState;

use crate::vulkan::allocator::MegabufferAllocator;
use crate::vulkan::frame::{FrameData, MAX_FRAMES_IN_FLIGHT};
use crate::vulkan::helpers::{
    copy_buffer_to_image, create_buffer, create_image, create_shader_module,
    largest_device_local_heap, transition_image_layout, try_create_buffer,
};
use crate::vulkan::texture::create_block_array_texture;
use crate::vulkan::types::{TextVertex, UniformBufferObject, Vertex};
use crate::world::terrain::worker_generate_chunk;

use super::VoxelEngineApp;

/// VSync ayarına göre sunum modu seçer.
/// * VSync açık  → FIFO (her sürücüde vardır, ekran yenileme hızına kilitli).
/// * VSync kapalı → IMMEDIATE (hiç beklemez, FPS sınırsız), yoksa MAILBOX
///   (yırtılmasız ama yine sınırsız), o da yoksa FIFO_RELAXED / FIFO.
pub(crate) fn choose_present_mode(modes: &[vk::PresentModeKHR], vsync: bool) -> vk::PresentModeKHR {
    if vsync {
        return vk::PresentModeKHR::FIFO;
    }
    [
        vk::PresentModeKHR::IMMEDIATE,
        vk::PresentModeKHR::MAILBOX,
        vk::PresentModeKHR::FIFO_RELAXED,
    ]
    .into_iter()
    .find(|m| modes.contains(m))
    .unwrap_or(vk::PresentModeKHR::FIFO)
}

pub(crate) fn present_mode_name(mode: vk::PresentModeKHR) -> &'static str {
    match mode {
        vk::PresentModeKHR::IMMEDIATE => "IMMEDIATE",
        vk::PresentModeKHR::MAILBOX => "MAILBOX",
        vk::PresentModeKHR::FIFO_RELAXED => "FIFO_RELAXED",
        vk::PresentModeKHR::FIFO => "FIFO (VSync)",
        _ => "?",
    }
}

const MAIN_FUNCTION: &std::ffi::CStr = c"main";

impl VoxelEngineApp {
    /// Swapchain'e bağlı görüntü-başı nesneleri siler (swapchain'in kendisi hariç).
    pub(crate) fn destroy_swapchain_objects(&mut self) {
        let Some(device) = &self.device else { return };
        unsafe {
            for &framebuffer in &self.framebuffers {
                device.destroy_framebuffer(framebuffer, None);
            }
            self.framebuffers.clear();
            if let Some(view) = self.depth_image_view.take() {
                device.destroy_image_view(view, None);
            }
            if let Some(image) = self.depth_image.take() {
                device.destroy_image(image, None);
            }
            if let Some(mem) = self.depth_image_memory.take() {
                device.free_memory(mem, None);
            }
            for &view in &self.swapchain_image_views {
                device.destroy_image_view(view, None);
            }
            self.swapchain_image_views.clear();
            for &sem in &self.render_finished_semaphores {
                device.destroy_semaphore(sem, None);
            }
            self.render_finished_semaphores.clear();
            self.images_in_flight.clear();
        }
    }

    /// Swapchain + görüntü görünümleri + derinlik tamponu + framebuffer'lar +
    /// görüntü-başı semaforlar. Eski swapchain varsa yerine geçer.
    /// Pencere küçültülmüşse (boyut 0) false döner.
    fn create_swapchain_objects(&mut self) -> bool {
        let (width, height) = match &self.window {
            Some(w) => {
                let size = w.inner_size();
                (size.width, size.height)
            }
            None => return false,
        };
        let device = self.device.as_ref().unwrap().clone();
        let instance = self.instance.as_ref().unwrap();
        let surface_loader = self.surface_loader.as_ref().unwrap();
        let surface = self.surface.unwrap();
        let physical_device = self.physical_device.unwrap();
        let swapchain_loader = self.swapchain_loader.as_ref().unwrap();

        unsafe {
            let caps = match surface_loader.get_physical_device_surface_capabilities(physical_device, surface) {
                Ok(c) => c,
                Err(_) => return false,
            };
            let extent = if caps.current_extent.width != u32::MAX {
                caps.current_extent
            } else {
                vk::Extent2D {
                    width: width.clamp(caps.min_image_extent.width, caps.max_image_extent.width),
                    height: height.clamp(caps.min_image_extent.height, caps.max_image_extent.height),
                }
            };
            if extent.width == 0 || extent.height == 0 {
                return false;
            }

            let modes = surface_loader
                .get_physical_device_surface_present_modes(physical_device, surface)
                .unwrap_or_default();
            let present_mode = choose_present_mode(&modes, self.settings.vsync);

            let mut image_count = caps.min_image_count + 1;
            if caps.max_image_count > 0 && image_count > caps.max_image_count {
                image_count = caps.max_image_count;
            }

            let composite_alpha = [
                vk::CompositeAlphaFlagsKHR::OPAQUE,
                vk::CompositeAlphaFlagsKHR::INHERIT,
                vk::CompositeAlphaFlagsKHR::PRE_MULTIPLIED,
                vk::CompositeAlphaFlagsKHR::POST_MULTIPLIED,
            ]
            .into_iter()
            .find(|f| caps.supported_composite_alpha.contains(*f))
            .unwrap_or(vk::CompositeAlphaFlagsKHR::OPAQUE);

            let old_swapchain = self.swapchain.unwrap_or(vk::SwapchainKHR::null());
            let create_info = vk::SwapchainCreateInfoKHR::default()
                .surface(surface)
                .min_image_count(image_count)
                .image_format(self.surface_format.format)
                .image_color_space(self.surface_format.color_space)
                .image_extent(extent)
                .image_array_layers(1)
                .image_usage(vk::ImageUsageFlags::COLOR_ATTACHMENT)
                .image_sharing_mode(vk::SharingMode::EXCLUSIVE)
                .pre_transform(caps.current_transform)
                .composite_alpha(composite_alpha)
                .present_mode(present_mode)
                .clipped(true)
                .old_swapchain(old_swapchain);

            let swapchain = swapchain_loader
                .create_swapchain(&create_info, None)
                .expect("Swapchain oluşturulamadı!");
            if old_swapchain != vk::SwapchainKHR::null() {
                swapchain_loader.destroy_swapchain(old_swapchain, None);
            }

            let images = swapchain_loader.get_swapchain_images(swapchain).unwrap();
            let mut views = Vec::with_capacity(images.len());
            for &image in &images {
                let info = vk::ImageViewCreateInfo::default()
                    .image(image)
                    .view_type(vk::ImageViewType::TYPE_2D)
                    .format(self.surface_format.format)
                    .subresource_range(vk::ImageSubresourceRange {
                        aspect_mask: vk::ImageAspectFlags::COLOR,
                        base_mip_level: 0,
                        level_count: 1,
                        base_array_layer: 0,
                        layer_count: 1,
                    });
                views.push(device.create_image_view(&info, None).expect("Image View oluşturulamadı!"));
            }

            let (depth_image, depth_memory) = create_image(
                instance,
                &device,
                physical_device,
                extent.width,
                extent.height,
                vk::Format::D32_SFLOAT,
                vk::ImageUsageFlags::DEPTH_STENCIL_ATTACHMENT,
            );
            let depth_view = device
                .create_image_view(
                    &vk::ImageViewCreateInfo::default()
                        .image(depth_image)
                        .view_type(vk::ImageViewType::TYPE_2D)
                        .format(vk::Format::D32_SFLOAT)
                        .subresource_range(vk::ImageSubresourceRange {
                            aspect_mask: vk::ImageAspectFlags::DEPTH,
                            base_mip_level: 0,
                            level_count: 1,
                            base_array_layer: 0,
                            layer_count: 1,
                        }),
                    None,
                )
                .unwrap();

            let mut framebuffers = Vec::with_capacity(views.len());
            for &view in &views {
                let attachments = [view, depth_view];
                let info = vk::FramebufferCreateInfo::default()
                    .render_pass(self.render_pass.unwrap())
                    .attachments(&attachments)
                    .width(extent.width)
                    .height(extent.height)
                    .layers(1);
                framebuffers.push(device.create_framebuffer(&info, None).expect("Framebuffer oluşturulamadı!"));
            }

            let semaphore_info = vk::SemaphoreCreateInfo::default();
            let render_finished: Vec<vk::Semaphore> = (0..images.len())
                .map(|_| device.create_semaphore(&semaphore_info, None).unwrap())
                .collect();

            self.swapchain = Some(swapchain);
            self.swapchain_extent = Some(extent);
            self.images_in_flight = vec![vk::Fence::null(); images.len()];
            self.swapchain_images = images;
            self.swapchain_image_views = views;
            self.depth_image = Some(depth_image);
            self.depth_image_memory = Some(depth_memory);
            self.depth_image_view = Some(depth_view);
            self.framebuffers = framebuffers;
            self.render_finished_semaphores = render_finished;
            self.present_mode = present_mode;
        }
        println!(
            "Swapchain hazır: {}x{}, {} görüntü, sunum modu {}",
            self.swapchain_extent.unwrap().width,
            self.swapchain_extent.unwrap().height,
            self.swapchain_images.len(),
            present_mode_name(self.present_mode)
        );
        true
    }

    /// Pencere boyutu / VSync değişince swapchain'i yeniden kurar. Görüntü sayısı
    /// değişse bile güvenlidir: kare-başı kaynaklar swapchain'e değil uçuştaki
    /// kare sayısına bağlıdır.
    pub fn recreate_swapchain(&mut self) {
        let minimized = self
            .window
            .as_ref()
            .map_or(true, |w| {
                let s = w.inner_size();
                s.width == 0 || s.height == 0
            });
        if minimized {
            self.window_resized = true; // tekrar denensin
            return;
        }
        if let Some(device) = &self.device {
            unsafe {
                let _ = device.device_wait_idle();
            }
        }
        self.destroy_swapchain_objects();
        if !self.create_swapchain_objects() {
            self.window_resized = true;
        }
    }

    pub(crate) fn run_resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let window_attributes = Window::default_attributes()
            .with_title("Project M - Alpha v0.2.3")
            .with_inner_size(winit::dpi::LogicalSize::new(1280.0, 720.0));

        let window = event_loop
            .create_window(window_attributes)
            .expect("Pencere oluşturulamadı!");

        // === VULKAN BAŞLANGIÇ ===
        let entry = unsafe {
            ash::Entry::load().expect("Vulkan kütüphanesi yüklenemedi! Sürücüler güncel mi?")
        };

        let app_name = CString::new("Voxel Engine").unwrap();
        let engine_name = CString::new("No Engine").unwrap();
        let app_info = vk::ApplicationInfo::default()
            .application_name(&app_name)
            .application_version(vk::make_api_version(0, 1, 0, 0))
            .engine_name(&engine_name)
            .engine_version(vk::make_api_version(0, 1, 0, 0))
            .api_version(vk::API_VERSION_1_3);

        let display_handle = event_loop
            .display_handle()
            .expect("Display handle alınamadı!")
            .as_raw();
        let required_extensions = ash_window::enumerate_required_extensions(display_handle)
            .expect("Gerekli Vulkan eklentileri bulunamadı!");

        let create_info = vk::InstanceCreateInfo::default()
            .application_info(&app_info)
            .enabled_extension_names(required_extensions);
        let instance = unsafe {
            entry
                .create_instance(&create_info, None)
                .expect("Vulkan Instance oluşturulamadı!")
        };
        println!("Vulkan Instance başarıyla ayağa kalktı! Sürücüyle el sıkışıldı.");

        // === VULKAN SURFACE (YÜZEY) ===
        let display_handle = window.display_handle().expect("Display handle alınamadı!").as_raw();
        let window_handle = window.window_handle().expect("Window handle alınamadı!").as_raw();
        let surface = unsafe {
            ash_window::create_surface(&entry, &instance, display_handle, window_handle, None)
                .expect("Vulkan Surface oluşturulamadı!")
        };
        let surface_loader = ash::khr::surface::Instance::new(&entry, &instance);

        // === DONANIM SEÇİMİ ===
        // Pencereye çizebilen (grafik + sunum destekli kuyruğu olan) cihazlar arasından
        // harici (discrete) GPU önceliklidir.
        let physical_devices = unsafe {
            instance
                .enumerate_physical_devices()
                .expect("Fiziksel cihazlar bulunamadı!")
        };
        let mut best: Option<(vk::PhysicalDevice, u32, u32)> = None; // (cihaz, kuyruk, puan)
        println!("\nSistemdeki Ekran Kartları Taranıyor...");
        for &pd in &physical_devices {
            let props = unsafe { instance.get_physical_device_properties(pd) };
            let name = unsafe { std::ffi::CStr::from_ptr(props.device_name.as_ptr()) }
                .to_str()
                .unwrap_or("Bilinmeyen Cihaz");
            println!("- Bulunan: {} (Tip: {:?})", name, props.device_type);
            let families = unsafe { instance.get_physical_device_queue_family_properties(pd) };
            let queue = families.iter().enumerate().find_map(|(i, f)| {
                let present = unsafe {
                    surface_loader
                        .get_physical_device_surface_support(pd, i as u32, surface)
                        .unwrap_or(false)
                };
                (f.queue_flags.contains(vk::QueueFlags::GRAPHICS) && present).then_some(i as u32)
            });
            let Some(queue) = queue else { continue };
            let score = match props.device_type {
                vk::PhysicalDeviceType::DISCRETE_GPU => 3,
                vk::PhysicalDeviceType::INTEGRATED_GPU => 2,
                vk::PhysicalDeviceType::VIRTUAL_GPU => 1,
                _ => 0,
            };
            if best.map_or(true, |(_, _, s)| score > s) {
                best = Some((pd, queue, score));
            }
        }
        let (chosen_device, graphics_queue_index, _) =
            best.expect("Pencereye çizebilen Vulkan destekli bir ekran kartı bulunamadı!");

        let chosen_properties = unsafe { instance.get_physical_device_properties(chosen_device) };
        let chosen_name = unsafe { std::ffi::CStr::from_ptr(chosen_properties.device_name.as_ptr()) }
            .to_str()
            .unwrap_or("?")
            .to_string();
        println!(">>> Motor İçin Seçilen Donanım: {}\n", chosen_name);

        // === MANTIKSAL CİHAZ ===
        let supported = unsafe { instance.get_physical_device_features(chosen_device) };
        let multi_draw_indirect = supported.multi_draw_indirect == vk::TRUE;
        let anisotropy = supported.sampler_anisotropy == vk::TRUE;
        let features = vk::PhysicalDeviceFeatures::default()
            .multi_draw_indirect(multi_draw_indirect)
            .sampler_anisotropy(anisotropy);

        let queue_priorities = [1.0];
        let queue_create_infos = [vk::DeviceQueueCreateInfo::default()
            .queue_family_index(graphics_queue_index)
            .queue_priorities(&queue_priorities)];
        let device_extension_names_raw = [ash::khr::swapchain::NAME.as_ptr()];
        let device_create_info = vk::DeviceCreateInfo::default()
            .queue_create_infos(&queue_create_infos)
            .enabled_extension_names(&device_extension_names_raw)
            .enabled_features(&features);
        let device = unsafe {
            instance
                .create_device(chosen_device, &device_create_info, None)
                .expect("Mantıksal cihaz oluşturulamadı!")
        };
        let graphics_queue = unsafe { device.get_device_queue(graphics_queue_index, 0) };
        println!(
            "Mantıksal Cihaz hazır (multi-draw-indirect: {}, anizotropik süzme: {})",
            multi_draw_indirect, anisotropy
        );

        // === SWAPCHAIN BİÇİMİ ===
        let surface_formats = unsafe {
            surface_loader
                .get_physical_device_surface_formats(chosen_device, surface)
                .expect("Surface formatları alınamadı!")
        };
        let surface_format = surface_formats
            .iter()
            .copied()
            .find(|f| {
                f.format == vk::Format::B8G8R8A8_SRGB && f.color_space == vk::ColorSpaceKHR::SRGB_NONLINEAR
            })
            .or_else(|| {
                surface_formats.iter().copied().find(|f| {
                    f.format == vk::Format::R8G8B8A8_SRGB && f.color_space == vk::ColorSpaceKHR::SRGB_NONLINEAR
                })
            })
            .unwrap_or(surface_formats[0]);
        let swapchain_loader = ash::khr::swapchain::Device::new(&instance, &device);

        // === RENDER PASS ===
        let color_attachment = vk::AttachmentDescription::default()
            .format(surface_format.format)
            .samples(vk::SampleCountFlags::TYPE_1)
            .load_op(vk::AttachmentLoadOp::CLEAR)
            .store_op(vk::AttachmentStoreOp::STORE)
            .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
            .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
            .initial_layout(vk::ImageLayout::UNDEFINED)
            .final_layout(vk::ImageLayout::PRESENT_SRC_KHR);
        let depth_attachment = vk::AttachmentDescription::default()
            .format(vk::Format::D32_SFLOAT)
            .samples(vk::SampleCountFlags::TYPE_1)
            .load_op(vk::AttachmentLoadOp::CLEAR)
            .store_op(vk::AttachmentStoreOp::DONT_CARE)
            .stencil_load_op(vk::AttachmentLoadOp::DONT_CARE)
            .stencil_store_op(vk::AttachmentStoreOp::DONT_CARE)
            .initial_layout(vk::ImageLayout::UNDEFINED)
            .final_layout(vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL);
        let color_attachment_ref = vk::AttachmentReference::default()
            .attachment(0)
            .layout(vk::ImageLayout::COLOR_ATTACHMENT_OPTIMAL);
        let depth_attachment_ref = vk::AttachmentReference::default()
            .attachment(1)
            .layout(vk::ImageLayout::DEPTH_STENCIL_ATTACHMENT_OPTIMAL);
        let color_attachments = [color_attachment_ref];
        let subpass = vk::SubpassDescription::default()
            .pipeline_bind_point(vk::PipelineBindPoint::GRAPHICS)
            .color_attachments(&color_attachments)
            .depth_stencil_attachment(&depth_attachment_ref);
        // Hem renk hem derinlik eki önceki karenin işi bitmeden yazılmasın
        // (iki kare uçuşta olduğundan derinlik tamponu için de gerekli).
        let dependency = vk::SubpassDependency::default()
            .src_subpass(vk::SUBPASS_EXTERNAL)
            .dst_subpass(0)
            .src_stage_mask(
                vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
                    | vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS
                    | vk::PipelineStageFlags::LATE_FRAGMENT_TESTS,
            )
            .src_access_mask(vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE)
            .dst_stage_mask(
                vk::PipelineStageFlags::COLOR_ATTACHMENT_OUTPUT
                    | vk::PipelineStageFlags::EARLY_FRAGMENT_TESTS
                    | vk::PipelineStageFlags::LATE_FRAGMENT_TESTS,
            )
            .dst_access_mask(
                vk::AccessFlags::COLOR_ATTACHMENT_WRITE
                    | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_WRITE
                    | vk::AccessFlags::DEPTH_STENCIL_ATTACHMENT_READ,
            );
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

        // === DESCRIPTOR SET LAYOUT ===
        // 0: UBO, 1: blok atlası (arayüz ikonları), 2: font, 3: model skin,
        // 4: mip'li blok doku dizisi (dünya)
        let sampler_binding = |binding: u32| {
            vk::DescriptorSetLayoutBinding::default()
                .binding(binding)
                .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::FRAGMENT)
        };
        let bindings = [
            vk::DescriptorSetLayoutBinding::default()
                .binding(0)
                .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
                .descriptor_count(1)
                .stage_flags(vk::ShaderStageFlags::VERTEX | vk::ShaderStageFlags::FRAGMENT),
            sampler_binding(1),
            sampler_binding(2),
            sampler_binding(3),
            sampler_binding(4),
            sampler_binding(5),
        ];
        let layout_info = vk::DescriptorSetLayoutCreateInfo::default().bindings(&bindings);
        let descriptor_set_layout = unsafe {
            device
                .create_descriptor_set_layout(&layout_info, None)
                .expect("Descriptor Set Layout oluşturulamadı!")
        };

        // === GRAPHICS PIPELINE'LAR ===
        let vert_shader_module = create_shader_module(&device, include_bytes!("../shaders/vert.spv"));
        let frag_shader_module = create_shader_module(&device, include_bytes!("../shaders/frag.spv"));
        let shader_stages = [
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::VERTEX)
                .module(vert_shader_module)
                .name(MAIN_FUNCTION),
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::FRAGMENT)
                .module(frag_shader_module)
                .name(MAIN_FUNCTION),
        ];

        let binding_descriptions = [vk::VertexInputBindingDescription::default()
            .binding(0)
            .stride(std::mem::size_of::<Vertex>() as u32)
            .input_rate(vk::VertexInputRate::VERTEX)];
        let attribute_descriptions = [
            vk::VertexInputAttributeDescription::default()
                .binding(0)
                .location(0)
                .format(vk::Format::R32G32B32_SFLOAT)
                .offset(0),
            vk::VertexInputAttributeDescription::default()
                .binding(0)
                .location(1)
                .format(vk::Format::R32G32_SFLOAT)
                .offset(12),
            vk::VertexInputAttributeDescription::default()
                .binding(0)
                .location(2)
                .format(vk::Format::R32_SFLOAT)
                .offset(20),
        ];
        let vertex_input_info = vk::PipelineVertexInputStateCreateInfo::default()
            .vertex_binding_descriptions(&binding_descriptions)
            .vertex_attribute_descriptions(&attribute_descriptions);
        let input_assembly = vk::PipelineInputAssemblyStateCreateInfo::default()
            .topology(vk::PrimitiveTopology::TRIANGLE_LIST)
            .primitive_restart_enable(false);
        let viewport_state = vk::PipelineViewportStateCreateInfo::default()
            .viewport_count(1)
            .scissor_count(1);
        let dynamic_states = [vk::DynamicState::VIEWPORT, vk::DynamicState::SCISSOR];
        let dynamic_state_info = vk::PipelineDynamicStateCreateInfo::default().dynamic_states(&dynamic_states);
        let rasterizer = vk::PipelineRasterizationStateCreateInfo::default()
            .depth_clamp_enable(false)
            .rasterizer_discard_enable(false)
            .polygon_mode(vk::PolygonMode::FILL)
            .line_width(1.0)
            .cull_mode(vk::CullModeFlags::BACK)
            .front_face(vk::FrontFace::COUNTER_CLOCKWISE)
            .depth_bias_enable(false);
        let multisampling = vk::PipelineMultisampleStateCreateInfo::default()
            .sample_shading_enable(false)
            .rasterization_samples(vk::SampleCountFlags::TYPE_1);
        let color_blend_attachment = vk::PipelineColorBlendAttachmentState::default()
            .color_write_mask(vk::ColorComponentFlags::RGBA)
            .blend_enable(false);
        let opaque_attachments = [color_blend_attachment];
        let color_blending = vk::PipelineColorBlendStateCreateInfo::default()
            .logic_op_enable(false)
            .attachments(&opaque_attachments);
        let depth_stencil = vk::PipelineDepthStencilStateCreateInfo::default()
            .depth_test_enable(true)
            .depth_write_enable(true)
            .depth_compare_op(vk::CompareOp::LESS)
            .depth_bounds_test_enable(false)
            .stencil_test_enable(false);

        let set_layouts = [descriptor_set_layout];
        let pipeline_layout_info = vk::PipelineLayoutCreateInfo::default().set_layouts(&set_layouts);
        let pipeline_layout = unsafe {
            device
                .create_pipeline_layout(&pipeline_layout_info, None)
                .expect("Pipeline Layout oluşturulamadı!")
        };

        let make_pipeline = |stages: &[vk::PipelineShaderStageCreateInfo],
                             vertex_input: &vk::PipelineVertexInputStateCreateInfo,
                             raster: &vk::PipelineRasterizationStateCreateInfo,
                             blend: &vk::PipelineColorBlendStateCreateInfo,
                             depth: &vk::PipelineDepthStencilStateCreateInfo,
                             what: &str| {
            let info = vk::GraphicsPipelineCreateInfo::default()
                .stages(stages)
                .vertex_input_state(vertex_input)
                .input_assembly_state(&input_assembly)
                .viewport_state(&viewport_state)
                .rasterization_state(raster)
                .multisample_state(&multisampling)
                .color_blend_state(blend)
                .depth_stencil_state(depth)
                .dynamic_state(&dynamic_state_info)
                .layout(pipeline_layout)
                .render_pass(render_pass)
                .subpass(0);
            unsafe {
                device
                    .create_graphics_pipelines(vk::PipelineCache::null(), &[info], None)
                    .unwrap_or_else(|_| panic!("{what} Pipeline oluşturulamadı!"))[0]
            }
        };

        let opaque_pipeline = make_pipeline(
            &shader_stages,
            &vertex_input_info,
            &rasterizer,
            &color_blending,
            &depth_stencil,
            "Opaque",
        );

        // Model (kutu-yaratık / oyuncu) — opaque ile aynı durum, farklı shader'lar
        let model_vert_module = create_shader_module(&device, include_bytes!("../shaders/model_vert.spv"));
        let model_frag_module = create_shader_module(&device, include_bytes!("../shaders/model_frag.spv"));
        let model_shader_stages = [
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::VERTEX)
                .module(model_vert_module)
                .name(MAIN_FUNCTION),
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::FRAGMENT)
                .module(model_frag_module)
                .name(MAIN_FUNCTION),
        ];
        let model_pipeline = make_pipeline(
            &model_shader_stages,
            &vertex_input_info,
            &rasterizer,
            &color_blending,
            &depth_stencil,
            "Model",
        );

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
        let transparent_pipeline = make_pipeline(
            &shader_stages,
            &vertex_input_info,
            &rasterizer,
            &transparent_color_blending,
            &transparent_depth,
            "Transparent",
        );

        // UI (tam ekran üçgen, vertex buffer yok)
        let ui_vert_module = create_shader_module(&device, include_bytes!("../shaders/ui_vert.spv"));
        let ui_frag_module = create_shader_module(&device, include_bytes!("../shaders/ui_frag.spv"));
        let ui_shader_stages = [
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::VERTEX)
                .module(ui_vert_module)
                .name(MAIN_FUNCTION),
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::FRAGMENT)
                .module(ui_frag_module)
                .name(MAIN_FUNCTION),
        ];
        let empty_vertex_input = vk::PipelineVertexInputStateCreateInfo::default();
        let mut ui_depth = depth_stencil;
        ui_depth.depth_test_enable = vk::FALSE;
        ui_depth.depth_write_enable = vk::FALSE;
        let ui_pipeline = make_pipeline(
            &ui_shader_stages,
            &empty_vertex_input,
            &rasterizer,
            &transparent_color_blending,
            &ui_depth,
            "UI",
        );

        // Yazı (text) — ekran-uzayı quad'lar, alfa karışımı, çift yüz
        let text_vert_module = create_shader_module(&device, include_bytes!("../shaders/text_vert.spv"));
        let text_frag_module = create_shader_module(&device, include_bytes!("../shaders/text_frag.spv"));
        let text_shader_stages = [
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::VERTEX)
                .module(text_vert_module)
                .name(MAIN_FUNCTION),
            vk::PipelineShaderStageCreateInfo::default()
                .stage(vk::ShaderStageFlags::FRAGMENT)
                .module(text_frag_module)
                .name(MAIN_FUNCTION),
        ];
        let text_binding_descriptions = [vk::VertexInputBindingDescription::default()
            .binding(0)
            .stride(std::mem::size_of::<TextVertex>() as u32)
            .input_rate(vk::VertexInputRate::VERTEX)];
        let text_attribute_descriptions = [
            vk::VertexInputAttributeDescription::default()
                .binding(0)
                .location(0)
                .format(vk::Format::R32G32B32A32_SFLOAT)
                .offset(0),
            vk::VertexInputAttributeDescription::default()
                .binding(0)
                .location(1)
                .format(vk::Format::R32G32B32A32_SFLOAT)
                .offset(16),
            vk::VertexInputAttributeDescription::default()
                .binding(0)
                .location(2)
                .format(vk::Format::R32G32B32A32_SFLOAT)
                .offset(32),
        ];
        let text_vertex_input = vk::PipelineVertexInputStateCreateInfo::default()
            .vertex_binding_descriptions(&text_binding_descriptions)
            .vertex_attribute_descriptions(&text_attribute_descriptions);
        let mut text_rasterizer = rasterizer;
        text_rasterizer.cull_mode = vk::CullModeFlags::NONE;
        let text_pipeline = make_pipeline(
            &text_shader_stages,
            &text_vertex_input,
            &text_rasterizer,
            &transparent_color_blending,
            &ui_depth,
            "Text",
        );

        unsafe {
            for module in [
                vert_shader_module,
                frag_shader_module,
                model_vert_module,
                model_frag_module,
                ui_vert_module,
                ui_frag_module,
                text_vert_module,
                text_frag_module,
            ] {
                device.destroy_shader_module(module, None);
            }
        }
        println!("Grafik Boru Hattı (Graphics Pipeline) ve Makine Kodları başarıyla GPU'ya işlendi!");

        // === KOMUT HAVUZU ===
        let pool_info = vk::CommandPoolCreateInfo::default()
            .queue_family_index(graphics_queue_index)
            .flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER);
        let command_pool = unsafe {
            device
                .create_command_pool(&pool_info, None)
                .expect("Komut Havuzu oluşturulamadı!")
        };

        // === MEGABUFFER (chunk mesh'leri) — GPU-yerel bellek ===
        // Mesh verisi her karede GPU tarafından okunur; ana bellekte (PCIe üzerinden)
        // durması harici ekran kartlarında ciddi FPS kaybıydı. Artık VRAM'de duruyor
        // ve kare-başı staging alanından kopyalanarak güncelleniyor. Boyut, ekran
        // kartının belleğine göre ayarlanır.
        let heap = largest_device_local_heap(&instance, chosen_device);
        // 384 MB köşe tamponu en yüksek görüş mesafesinde (24 chunk) bile yeter
        let mut vertex_bytes: u64 = (heap / 5).clamp(48 << 20, 384 << 20);
        let usage_v = vk::BufferUsageFlags::VERTEX_BUFFER | vk::BufferUsageFlags::TRANSFER_DST;
        let usage_i = vk::BufferUsageFlags::INDEX_BUFFER | vk::BufferUsageFlags::TRANSFER_DST;
        let megabuffers = loop {
            // Dörtgen başına 4 köşe (96 B) + 6 indeks (24 B) → indeks ≈ köşe / 4
            let index_bytes = vertex_bytes / 3;
            let v = try_create_buffer(&instance, &device, chosen_device, vertex_bytes, usage_v, vk::MemoryPropertyFlags::DEVICE_LOCAL);
            let i = try_create_buffer(&instance, &device, chosen_device, index_bytes, usage_i, vk::MemoryPropertyFlags::DEVICE_LOCAL);
            match (v, i) {
                (Some(v), Some(i)) => break (v, i, vertex_bytes, index_bytes),
                (v, i) => unsafe {
                    for (b, m) in [v, i].into_iter().flatten() {
                        device.destroy_buffer(b, None);
                        device.free_memory(m, None);
                    }
                },
            }
            if vertex_bytes <= 32 << 20 {
                // Son çare: ana bellekte (eski davranış)
                let host = vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT;
                let v = create_buffer(&instance, &device, chosen_device, vertex_bytes, usage_v, host);
                let i = create_buffer(&instance, &device, chosen_device, vertex_bytes / 3, usage_i, host);
                break (v, i, vertex_bytes, vertex_bytes / 3);
            }
            vertex_bytes /= 2;
        };
        let ((vertex_megabuffer, vertex_megabuffer_memory), (index_megabuffer, index_megabuffer_memory), vertex_bytes, index_bytes) =
            megabuffers;
        // Ayırıcı bayt ofsetleriyle çalışır; köşe hizası korunsun diye boyutu köşe boyutunun katına indir
        let vsize = std::mem::size_of::<Vertex>() as u64;
        self.vertex_allocator = Some(MegabufferAllocator::new(((vertex_bytes / vsize) * vsize) as u32));
        self.index_allocator = Some(MegabufferAllocator::new(((index_bytes / 4) * 4) as u32));
        println!(
            "Megabuffer hazır: {} MB köşe + {} MB indeks (GPU-yerel)",
            vertex_bytes >> 20,
            index_bytes >> 20
        );

        // === DOKULAR ===
        let upload_rgba = |bytes: &[u8], what: &str| -> (vk::Image, vk::DeviceMemory, u32, u32, Vec<u8>) {
            let img = image::load_from_memory(bytes)
                .unwrap_or_else(|_| panic!("{what} dokusu okunamadı!"))
                .to_rgba8();
            let (w, h) = img.dimensions();
            let pixels = img.into_raw();
            let size = (w * h * 4) as u64;
            let (staging, staging_memory) = create_buffer(
                &instance,
                &device,
                chosen_device,
                size,
                vk::BufferUsageFlags::TRANSFER_SRC,
                vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
            );
            unsafe {
                let ptr = device.map_memory(staging_memory, 0, size, vk::MemoryMapFlags::empty()).unwrap();
                std::ptr::copy_nonoverlapping(pixels.as_ptr(), ptr.cast(), pixels.len());
                device.unmap_memory(staging_memory);
            }
            let (image, memory) = create_image(
                &instance,
                &device,
                chosen_device,
                w,
                h,
                vk::Format::R8G8B8A8_SRGB,
                vk::ImageUsageFlags::TRANSFER_DST | vk::ImageUsageFlags::SAMPLED,
            );
            transition_image_layout(&device, command_pool, graphics_queue, image, vk::Format::R8G8B8A8_SRGB, vk::ImageLayout::UNDEFINED, vk::ImageLayout::TRANSFER_DST_OPTIMAL);
            copy_buffer_to_image(&device, command_pool, graphics_queue, staging, image, w, h);
            transition_image_layout(&device, command_pool, graphics_queue, image, vk::Format::R8G8B8A8_SRGB, vk::ImageLayout::TRANSFER_DST_OPTIMAL, vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL);
            unsafe {
                device.destroy_buffer(staging, None);
                device.free_memory(staging_memory, None);
            }
            (image, memory, w, h, pixels)
        };
        let make_view = |image: vk::Image| unsafe {
            device
                .create_image_view(
                    &vk::ImageViewCreateInfo::default()
                        .image(image)
                        .view_type(vk::ImageViewType::TYPE_2D)
                        .format(vk::Format::R8G8B8A8_SRGB)
                        .subresource_range(vk::ImageSubresourceRange {
                            aspect_mask: vk::ImageAspectFlags::COLOR,
                            base_mip_level: 0,
                            level_count: 1,
                            base_array_layer: 0,
                            layer_count: 1,
                        }),
                    None,
                )
                .unwrap()
        };
        // Keskin piksel örnekleyici (arayüz ikonları, font, model skin)
        let nearest_sampler_info = vk::SamplerCreateInfo::default()
            .mag_filter(vk::Filter::NEAREST)
            .min_filter(vk::Filter::NEAREST)
            .address_mode_u(vk::SamplerAddressMode::REPEAT)
            .address_mode_v(vk::SamplerAddressMode::REPEAT)
            .address_mode_w(vk::SamplerAddressMode::REPEAT)
            .anisotropy_enable(false)
            .unnormalized_coordinates(false)
            .compare_enable(false)
            .mipmap_mode(vk::SamplerMipmapMode::NEAREST);

        // Blok atlası: arayüz (binding 1) için 2D, dünya (binding 4) için mip'li dizi
        let (texture_image, texture_image_memory, atlas_w, atlas_h, atlas_pixels) =
            upload_rgba(include_bytes!("../../textures/block.png"), "block.png");
        let texture_image_view = make_view(texture_image);
        let texture_sampler = unsafe { device.create_sampler(&nearest_sampler_info, None).unwrap() };
        let max_aniso = anisotropy.then(|| chosen_properties.limits.max_sampler_anisotropy.min(8.0));
        let block_array = create_block_array_texture(
            &instance,
            &device,
            chosen_device,
            command_pool,
            graphics_queue,
            &atlas_pixels,
            atlas_w,
            atlas_h,
            16,
            16,
            max_aniso,
        );
        println!(
            "Blok dokuları hazır: {}x{} atlas, {} katman x {} mip seviyesi",
            atlas_w, atlas_h, block_array.layers, block_array.mip_levels
        );

        let (font_image, font_image_memory, _, _, _) =
            upload_rgba(include_bytes!("../../textures/font.png"), "font.png");
        let font_image_view = make_view(font_image);
        // Font glifleri yumuşak kenarlı çizilmiştir: küçültürken/büyütürken doğrusal süzme
        // daha okunaklı (kırık piksel yok).
        let linear_sampler_info = vk::SamplerCreateInfo::default()
            .mag_filter(vk::Filter::LINEAR)
            .min_filter(vk::Filter::LINEAR)
            .address_mode_u(vk::SamplerAddressMode::CLAMP_TO_EDGE)
            .address_mode_v(vk::SamplerAddressMode::CLAMP_TO_EDGE)
            .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE)
            .anisotropy_enable(false)
            .unnormalized_coordinates(false)
            .compare_enable(false)
            .mipmap_mode(vk::SamplerMipmapMode::NEAREST);
        let font_sampler = unsafe { device.create_sampler(&linear_sampler_info, None).unwrap() };
        // Arayüz ikonları (binding 5): aynı blok atlası, doğrusal örnekleyiciyle;
        // text.frag tam sayı olmayan büyütmede "keskin çift-doğrusal" örnekler.
        let ui_atlas_sampler = unsafe { device.create_sampler(&linear_sampler_info, None).unwrap() };

        let (skin_image, skin_image_memory, _, _, _) =
            upload_rgba(include_bytes!("../../textures/models.png"), "models.png");
        let skin_image_view = make_view(skin_image);
        let skin_sampler = unsafe { device.create_sampler(&nearest_sampler_info, None).unwrap() };

        // === DESCRIPTOR HAVUZU + KARE KAYNAKLARI ===
        let frames_n = MAX_FRAMES_IN_FLIGHT as u32;
        let pool_sizes = [
            vk::DescriptorPoolSize::default()
                .ty(vk::DescriptorType::UNIFORM_BUFFER)
                .descriptor_count(frames_n),
            vk::DescriptorPoolSize::default()
                .ty(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                .descriptor_count(frames_n * 5),
        ];
        let descriptor_pool = unsafe {
            device
                .create_descriptor_pool(
                    &vk::DescriptorPoolCreateInfo::default().pool_sizes(&pool_sizes).max_sets(frames_n),
                    None,
                )
                .expect("Descriptor Havuzu yaratılamadı!")
        };
        let layouts = vec![descriptor_set_layout; MAX_FRAMES_IN_FLIGHT];
        let descriptor_sets = unsafe {
            device
                .allocate_descriptor_sets(
                    &vk::DescriptorSetAllocateInfo::default()
                        .descriptor_pool(descriptor_pool)
                        .set_layouts(&layouts),
                )
                .expect("Descriptor Setleri yaratılamadı!")
        };
        let command_buffers = unsafe {
            device
                .allocate_command_buffers(
                    &vk::CommandBufferAllocateInfo::default()
                        .command_pool(command_pool)
                        .level(vk::CommandBufferLevel::PRIMARY)
                        .command_buffer_count(frames_n),
                )
                .expect("Komut Arabelleği oluşturulamadı!")
        };

        let ubo_size = std::mem::size_of::<UniformBufferObject>() as u64;
        let mut frames = Vec::with_capacity(MAX_FRAMES_IN_FLIGHT);
        for i in 0..MAX_FRAMES_IN_FLIGHT {
            let frame = FrameData::new(
                &instance,
                &device,
                chosen_device,
                command_buffers[i],
                descriptor_sets[i],
                ubo_size,
                std::mem::size_of::<Vertex>() as u64,
                std::mem::size_of::<TextVertex>() as u64,
            );
            let buffer_infos = [vk::DescriptorBufferInfo::default()
                .buffer(frame.uniform.buffer)
                .offset(0)
                .range(ubo_size)];
            let image_info = |view: vk::ImageView, sampler: vk::Sampler| {
                [vk::DescriptorImageInfo::default()
                    .image_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
                    .image_view(view)
                    .sampler(sampler)]
            };
            let atlas_info = image_info(texture_image_view, texture_sampler);
            let font_info = image_info(font_image_view, font_sampler);
            let skin_info = image_info(skin_image_view, skin_sampler);
            let array_info = image_info(block_array.view, block_array.sampler);
            let ui_atlas_info = image_info(texture_image_view, ui_atlas_sampler);
            fn write<'a>(set: vk::DescriptorSet, binding: u32, infos: &'a [vk::DescriptorImageInfo; 1]) -> vk::WriteDescriptorSet<'a> {
                vk::WriteDescriptorSet::default()
                    .dst_set(set)
                    .dst_binding(binding)
                    .dst_array_element(0)
                    .descriptor_type(vk::DescriptorType::COMBINED_IMAGE_SAMPLER)
                    .image_info(infos)
            }
            let writes = [
                vk::WriteDescriptorSet::default()
                    .dst_set(descriptor_sets[i])
                    .dst_binding(0)
                    .dst_array_element(0)
                    .descriptor_type(vk::DescriptorType::UNIFORM_BUFFER)
                    .buffer_info(&buffer_infos),
                write(descriptor_sets[i], 1, &atlas_info),
                write(descriptor_sets[i], 2, &font_info),
                write(descriptor_sets[i], 3, &skin_info),
                write(descriptor_sets[i], 4, &array_info),
                write(descriptor_sets[i], 5, &ui_atlas_info),
            ];
            unsafe { device.update_descriptor_sets(&writes, &[]) };
            frames.push(frame);
        }
        println!("{} uçuştaki kare için kaynaklar hazır.", MAX_FRAMES_IN_FLIGHT);

        // === DURUM KAYDI ===
        self.window = Some(window);
        self.entry = Some(entry);
        self.instance = Some(instance);
        self.physical_device = Some(chosen_device);
        self.device = Some(device);
        self.graphics_queue_index = Some(graphics_queue_index);
        self.graphics_queue = Some(graphics_queue);
        self.multi_draw_indirect = multi_draw_indirect;
        self.surface_loader = Some(surface_loader);
        self.surface = Some(surface);
        self.surface_format = surface_format;
        self.swapchain_loader = Some(swapchain_loader);
        self.render_pass = Some(render_pass);
        self.pipeline_layout = Some(pipeline_layout);
        self.opaque_pipeline = Some(opaque_pipeline);
        self.transparent_pipeline = Some(transparent_pipeline);
        self.ui_pipeline = Some(ui_pipeline);
        self.text_pipeline = Some(text_pipeline);
        self.model_pipeline = Some(model_pipeline);
        self.command_pool = Some(command_pool);
        self.vertex_megabuffer = Some(vertex_megabuffer);
        self.vertex_megabuffer_memory = Some(vertex_megabuffer_memory);
        self.index_megabuffer = Some(index_megabuffer);
        self.index_megabuffer_memory = Some(index_megabuffer_memory);
        self.texture_image = Some(texture_image);
        self.texture_image_memory = Some(texture_image_memory);
        self.texture_image_view = Some(texture_image_view);
        self.texture_sampler = Some(texture_sampler);
        self.block_array = Some(block_array);
        self.font_image = Some(font_image);
        self.font_image_memory = Some(font_image_memory);
        self.font_image_view = Some(font_image_view);
        self.font_sampler = Some(font_sampler);
        self.ui_atlas_sampler = Some(ui_atlas_sampler);
        self.model_skin_image = Some(skin_image);
        self.model_skin_image_memory = Some(skin_image_memory);
        self.model_skin_image_view = Some(skin_image_view);
        self.model_skin_sampler = Some(skin_sampler);
        self.descriptor_set_layout = Some(descriptor_set_layout);
        self.descriptor_pool = Some(descriptor_pool);
        self.frames = frames;
        self.current_frame = 0;

        // Swapchain (pencere boyutuna ve VSync ayarına göre)
        if !self.create_swapchain_objects() {
            self.window_resized = true;
        }

        // Fareyi pencerenin içine kilitle ve gizle (Gerçek FPS modu)
        if let Some(window) = &self.window {
            if self.game_state == GameState::Playing {
                let _ = window.set_cursor_grab(winit::window::CursorGrabMode::Confined);
                window.set_cursor_visible(false);
            } else {
                let _ = window.set_cursor_grab(winit::window::CursorGrabMode::None);
                window.set_cursor_visible(true);
            }
        }

        // Ayarlardaki müzik/efekt seviyesini ses motoruna uygula
        self.apply_audio_settings();

        self.camera_up = Some(Vector3::new(0.0, 0.0, 1.0)); // Z ekseni yukarı
        self.yaw = -135.0;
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
        self.mouse_sensitivity = 0.1;
        self.movement_speed = 5.0;

        // === DÜNYAYI YÜKLE (VEYA BAŞLANGIÇ CHUNK'INI ÜRET) ===
        self.current_chunk = (0, 0, 0);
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
            }
        }

        if !self.chunk_cache.contains_key(&(0, 0, 0)) {
            let start_data = worker_generate_chunk(0, 0, 0, self.world_seed);
            self.chunk_cache.insert((0, 0, 0), start_data);
        }
        self.activate_mechanical_chunk((0, 0, 0));
        self.current_chunk_data = *self.chunk_cache.get(&(0, 0, 0)).unwrap();

        let spawn_x = 8.0_f32;
        let spawn_y = 8.0_f32;
        let perlin = noise::Perlin::new(1);
        let base_noise = perlin.get([spawn_x as f64 * 0.008, spawn_y as f64 * 0.008]);
        let detail_noise = perlin.get([spawn_x as f64 * 0.03, spawn_y as f64 * 0.03]);
        let expected_z = (base_noise * 50.0 + detail_noise * 15.0).floor() as f32 + 80.0;
        if self.camera_pos.is_none() {
            self.camera_pos = Some(Point3::new(spawn_x, spawn_y, expected_z + 8.0));
        }
        self.start_time = Some(Instant::now());
    }
}
