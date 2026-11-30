use ash::vk;
use std::io::Cursor;

pub fn transition_image_layout(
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

pub fn copy_buffer(
    device: &ash::Device,
    command_pool: vk::CommandPool,
    submit_queue: vk::Queue,
    src_buffer: vk::Buffer,
    dst_buffer: vk::Buffer,
    size: vk::DeviceSize,
) {
    let alloc_info = vk::CommandBufferAllocateInfo::default()
        .level(vk::CommandBufferLevel::PRIMARY)
        .command_pool(command_pool)
        .command_buffer_count(1);

    let command_buffer = unsafe { device.allocate_command_buffers(&alloc_info).unwrap()[0] };
    let begin_info = vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);

    unsafe {
        device.begin_command_buffer(command_buffer, &begin_info).unwrap();
        let copy_region = vk::BufferCopy::default().size(size);
        device.cmd_copy_buffer(command_buffer, src_buffer, dst_buffer, &[copy_region]);
        device.end_command_buffer(command_buffer).unwrap();

        let submit_info = vk::SubmitInfo::default().command_buffers(std::slice::from_ref(&command_buffer));
        device.queue_submit(submit_queue, &[submit_info], vk::Fence::null()).unwrap();
        device.queue_wait_idle(submit_queue).unwrap();
        device.free_command_buffers(command_pool, &[command_buffer]);
    }
}

pub fn copy_buffer_to_image(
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

        device.cmd_copy_buffer_to_image(
            command_buffer,
            buffer,
            image,
            vk::ImageLayout::TRANSFER_DST_OPTIMAL,
            &[region],
        );

        device.end_command_buffer(command_buffer).unwrap();

        let submit_info = vk::SubmitInfo::default().command_buffers(std::slice::from_ref(&command_buffer));
        device.queue_submit(submit_queue, &[submit_info], vk::Fence::null()).unwrap();
        device.queue_wait_idle(submit_queue).unwrap();
        device.free_command_buffers(command_pool, &[command_buffer]);
    }
}

pub fn find_memory_type_opt(
    instance: &ash::Instance,
    physical_device: vk::PhysicalDevice,
    type_filter: u32,
    properties: vk::MemoryPropertyFlags,
) -> Option<u32> {
    let mem_properties = unsafe { instance.get_physical_device_memory_properties(physical_device) };
    (0..mem_properties.memory_type_count).find(|&i| {
        (type_filter & (1 << i)) != 0
            && (mem_properties.memory_types[i as usize].property_flags & properties) == properties
    })
}

pub fn find_memory_type(
    instance: &ash::Instance,
    physical_device: vk::PhysicalDevice,
    type_filter: u32,
    properties: vk::MemoryPropertyFlags,
) -> u32 {
    find_memory_type_opt(instance, physical_device, type_filter, properties)
        .expect("Uygun bellek türü bulunamadı!")
}

/// En büyük DEVICE_LOCAL bellek yığınının boyutu (bayt).
pub fn largest_device_local_heap(instance: &ash::Instance, physical_device: vk::PhysicalDevice) -> u64 {
    let props = unsafe { instance.get_physical_device_memory_properties(physical_device) };
    (0..props.memory_heap_count as usize)
        .filter(|&i| props.memory_heaps[i].flags.contains(vk::MemoryHeapFlags::DEVICE_LOCAL))
        .map(|i| props.memory_heaps[i].size)
        .max()
        .unwrap_or(0)
}

/// Bellek türü yoksa veya tahsis başarısız olursa (yığın doluysa) None döner.
pub fn try_create_buffer(
    instance: &ash::Instance,
    device: &ash::Device,
    physical_device: vk::PhysicalDevice,
    size: vk::DeviceSize,
    usage: vk::BufferUsageFlags,
    properties: vk::MemoryPropertyFlags,
) -> Option<(vk::Buffer, vk::DeviceMemory)> {
    let buffer_info = vk::BufferCreateInfo::default()
        .size(size)
        .usage(usage)
        .sharing_mode(vk::SharingMode::EXCLUSIVE);
    let buffer = unsafe { device.create_buffer(&buffer_info, None).ok()? };
    let mem_requirements = unsafe { device.get_buffer_memory_requirements(buffer) };
    let Some(memory_type_index) =
        find_memory_type_opt(instance, physical_device, mem_requirements.memory_type_bits, properties)
    else {
        unsafe { device.destroy_buffer(buffer, None) };
        return None;
    };
    let alloc_info = vk::MemoryAllocateInfo::default()
        .allocation_size(mem_requirements.size)
        .memory_type_index(memory_type_index);
    let memory = match unsafe { device.allocate_memory(&alloc_info, None) } {
        Ok(memory) => memory,
        Err(_) => {
            unsafe { device.destroy_buffer(buffer, None) };
            return None;
        }
    };
    if unsafe { device.bind_buffer_memory(buffer, memory, 0) }.is_err() {
        unsafe {
            device.destroy_buffer(buffer, None);
            device.free_memory(memory, None);
        }
        return None;
    }
    Some((buffer, memory))
}

pub fn create_buffer(
    instance: &ash::Instance,
    device: &ash::Device,
    physical_device: vk::PhysicalDevice,
    size: vk::DeviceSize,
    usage: vk::BufferUsageFlags,
    properties: vk::MemoryPropertyFlags,
) -> (vk::Buffer, vk::DeviceMemory) {
    let buffer_info = vk::BufferCreateInfo::default()
        .size(size)
        .usage(usage)
        .sharing_mode(vk::SharingMode::EXCLUSIVE);

    let buffer = unsafe { device.create_buffer(&buffer_info, None).expect("Buffer oluşturulamadı!") };
    let mem_requirements = unsafe { device.get_buffer_memory_requirements(buffer) };
    let memory_type_index = find_memory_type(instance, physical_device, mem_requirements.memory_type_bits, properties);

    let alloc_info = vk::MemoryAllocateInfo::default()
        .allocation_size(mem_requirements.size)
        .memory_type_index(memory_type_index);

    let buffer_memory = unsafe { device.allocate_memory(&alloc_info, None).expect("Bellek tahsis edilemedi!") };
    unsafe { device.bind_buffer_memory(buffer, buffer_memory, 0).expect("Bellek buffer'a bağlanamadı!") };

    (buffer, buffer_memory)
}

pub fn create_image(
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

pub fn create_shader_module(device: &ash::Device, code: &[u8]) -> vk::ShaderModule {
    let mut cursor = Cursor::new(code);
    let code_u32 = ash::util::read_spv(&mut cursor).expect("SPIR-V kodları okunamadı!");
    
    let create_info = vk::ShaderModuleCreateInfo::default().code(&code_u32);
    unsafe {
        device.create_shader_module(&create_info, None)
            .expect("Shader Modülü oluşturulamadı!")
    }
}
