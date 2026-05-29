    pub fn recreate_swapchain(&mut self) {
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
            let image_count = if surface_capabilities.max_image_count > 0 && min_image_count > surface_capabilities.max_image_count {
                surface_capabilities.max_image_count
            } else {
                min_image_count
            };

            let swapchain_create_info = vk::SwapchainCreateInfoKHR::default()
                .surface(surface)
                .min_image_count(image_count)
                .image_format(vk::Format::B8G8R8A8_UNORM)
                .image_color_space(vk::ColorSpaceKHR::SRGB_NONLINEAR)
                .image_extent(extent)
                .image_array_layers(1)
                .image_usage(vk::ImageUsageFlags::COLOR_ATTACHMENT)
                .image_sharing_mode(vk::SharingMode::EXCLUSIVE)
                .pre_transform(surface_capabilities.current_transform)
                .composite_alpha(vk::CompositeAlphaFlagsKHR::OPAQUE)
                .present_mode(vk::PresentModeKHR::MAILBOX)
                .clipped(true)
                .old_swapchain(self.swapchain.unwrap());

            let new_swapchain = swapchain_loader
                .create_swapchain(&swapchain_create_info, None)
                .expect("Yeni Swapchain oluşturulamadı!");

            swapchain_loader.destroy_swapchain(self.swapchain.unwrap(), None);
            self.swapchain = Some(new_swapchain);
            self.swapchain_extent = Some(extent);

            self.swapchain_images = swapchain_loader.get_swapchain_images(new_swapchain).unwrap();
            
            for &image in &self.swapchain_images {
                let create_info = vk::ImageViewCreateInfo::default()
                    .image(image)
                    .view_type(vk::ImageViewType::TYPE_2D)
                    .format(vk::Format::B8G8R8A8_UNORM)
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
                physical_device,
                device,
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
            let depth_image_view = device.create_image_view(&depth_image_view_info, None).unwrap();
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
