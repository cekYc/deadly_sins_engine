// ============================================================================
//  BLOK DOKU DİZİSİ (2D array + mipmap)
// ----------------------------------------------------------------------------
//  Dünya çiziminde atlas yerine her hücrenin ayrı bir katman olduğu doku dizisi
//  kullanılır. Böylece:
//   * mipmap'ler hücreler arasında taşmaz (atlas kanaması yok),
//   * REPEAT adresleme ile greedy-mesh yüzleri fract() olmadan döşenir
//     (türev süreksizliği / dikiş yok),
//   * uzaktaki yüzeyler mipmap + anizotropik süzme ile titremez ve doku önbelleği
//     daha verimli kullanılır (GPU tarafında da hız kazancı).
//  Mipmap'ler CPU'da, sRGB-doğru ve alfa-ağırlıklı (renk sızması yok) üretilir.
// ============================================================================

use ash::vk;

use super::helpers::{create_buffer, find_memory_type};

pub struct ArrayTexture {
    pub image: vk::Image,
    pub memory: vk::DeviceMemory,
    pub view: vk::ImageView,
    pub sampler: vk::Sampler,
    pub layers: u32,
    pub mip_levels: u32,
}

impl ArrayTexture {
    pub unsafe fn destroy(&self, device: &ash::Device) {
        unsafe {
            device.destroy_sampler(self.sampler, None);
            device.destroy_image_view(self.view, None);
            device.destroy_image(self.image, None);
            device.free_memory(self.memory, None);
        }
    }
}

fn srgb_to_linear_table() -> [f32; 256] {
    let mut t = [0.0f32; 256];
    for (i, v) in t.iter_mut().enumerate() {
        let c = i as f32 / 255.0;
        *v = if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
    }
    t
}

fn linear_to_srgb(v: f32) -> u8 {
    let v = v.clamp(0.0, 1.0);
    let s = if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
    (s * 255.0 + 0.5) as u8
}

/// Bir RGBA8 (sRGB) görüntünün yarı çözünürlüklü mip seviyesini üretir.
pub fn downsample_rgba(src: &[u8], w: u32, h: u32, lut: &[f32; 256]) -> Vec<u8> {
    let nw = (w / 2).max(1);
    let nh = (h / 2).max(1);
    let mut out = vec![0u8; (nw * nh * 4) as usize];
    for y in 0..nh {
        for x in 0..nw {
            let mut rgb = [0.0f32; 3];
            let mut alpha = 0.0f32;
            let mut plain = [0.0f32; 3];
            let mut n = 0.0f32;
            for dy in 0..2 {
                for dx in 0..2 {
                    let sx = (x * 2 + dx).min(w - 1);
                    let sy = (y * 2 + dy).min(h - 1);
                    let i = ((sy * w + sx) * 4) as usize;
                    let a = src[i + 3] as f32 / 255.0;
                    for c in 0..3 {
                        let lin = lut[src[i + c] as usize];
                        rgb[c] += lin * a;
                        plain[c] += lin;
                    }
                    alpha += a;
                    n += 1.0;
                }
            }
            let o = ((y * nw + x) * 4) as usize;
            for c in 0..3 {
                // Alfa ağırlıklı ortalama: saydam piksellerin (anlamsız) rengi sızmasın
                let v = if alpha > 1e-4 { rgb[c] / alpha } else { plain[c] / n };
                out[o + c] = linear_to_srgb(v);
            }
            out[o + 3] = ((alpha / n) * 255.0 + 0.5) as u8;
        }
    }
    out
}

/// Atlası (cols × rows hücre) mip'li bir 2D doku dizisine çevirip GPU'ya yükler.
#[allow(clippy::too_many_arguments)]
pub fn create_block_array_texture(
    instance: &ash::Instance,
    device: &ash::Device,
    physical_device: vk::PhysicalDevice,
    command_pool: vk::CommandPool,
    queue: vk::Queue,
    atlas: &[u8],
    atlas_w: u32,
    atlas_h: u32,
    cols: u32,
    rows: u32,
    max_anisotropy: Option<f32>,
) -> ArrayTexture {
    let tile = atlas_w / cols;
    assert_eq!(tile, atlas_h / rows, "atlas hücreleri kare olmalı");
    let layers = cols * rows;
    let mip_levels = 32 - tile.leading_zeros(); // 32px → 6 seviye (32..1)
    let lut = srgb_to_linear_table();

    // Her katmanın mip zinciri
    let mut chains: Vec<Vec<Vec<u8>>> = Vec::with_capacity(layers as usize);
    for layer in 0..layers {
        let cx = (layer % cols) * tile;
        let cy = (layer / cols) * tile;
        let mut base = vec![0u8; (tile * tile * 4) as usize];
        for y in 0..tile {
            let src = (((cy + y) * atlas_w + cx) * 4) as usize;
            let dst = (y * tile * 4) as usize;
            base[dst..dst + (tile * 4) as usize].copy_from_slice(&atlas[src..src + (tile * 4) as usize]);
        }
        let mut chain = vec![base];
        let mut size = tile;
        for _ in 1..mip_levels {
            let next = downsample_rgba(chain.last().unwrap(), size, size, &lut);
            size = (size / 2).max(1);
            chain.push(next);
        }
        chains.push(chain);
    }

    // Staging: seviye-öncelikli (her seviyede tüm katmanlar ardışık)
    let mut level_offsets = Vec::with_capacity(mip_levels as usize);
    let mut total = 0u64;
    for level in 0..mip_levels {
        level_offsets.push(total);
        let s = (tile >> level).max(1) as u64;
        total += s * s * 4 * layers as u64;
    }
    let (staging, staging_memory) = create_buffer(
        instance,
        device,
        physical_device,
        total,
        vk::BufferUsageFlags::TRANSFER_SRC,
        vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT,
    );
    unsafe {
        let ptr = device
            .map_memory(staging_memory, 0, total, vk::MemoryMapFlags::empty())
            .unwrap() as *mut u8;
        for level in 0..mip_levels as usize {
            let mut offset = level_offsets[level] as usize;
            for chain in &chains {
                let data = &chain[level];
                std::ptr::copy_nonoverlapping(data.as_ptr(), ptr.add(offset), data.len());
                offset += data.len();
            }
        }
        device.unmap_memory(staging_memory);
    }

    let format = vk::Format::R8G8B8A8_SRGB;
    let image_info = vk::ImageCreateInfo::default()
        .image_type(vk::ImageType::TYPE_2D)
        .extent(vk::Extent3D { width: tile, height: tile, depth: 1 })
        .mip_levels(mip_levels)
        .array_layers(layers)
        .format(format)
        .tiling(vk::ImageTiling::OPTIMAL)
        .initial_layout(vk::ImageLayout::UNDEFINED)
        .usage(vk::ImageUsageFlags::TRANSFER_DST | vk::ImageUsageFlags::SAMPLED)
        .sharing_mode(vk::SharingMode::EXCLUSIVE)
        .samples(vk::SampleCountFlags::TYPE_1);
    let image = unsafe { device.create_image(&image_info, None).expect("Doku dizisi oluşturulamadı!") };
    let reqs = unsafe { device.get_image_memory_requirements(image) };
    let alloc = vk::MemoryAllocateInfo::default().allocation_size(reqs.size).memory_type_index(
        find_memory_type(instance, physical_device, reqs.memory_type_bits, vk::MemoryPropertyFlags::DEVICE_LOCAL),
    );
    let memory = unsafe { device.allocate_memory(&alloc, None).expect("Doku dizisi belleği ayrılamadı!") };
    unsafe { device.bind_image_memory(image, memory, 0).unwrap() };

    let range = vk::ImageSubresourceRange {
        aspect_mask: vk::ImageAspectFlags::COLOR,
        base_mip_level: 0,
        level_count: mip_levels,
        base_array_layer: 0,
        layer_count: layers,
    };

    one_time_submit(device, command_pool, queue, |cb| unsafe {
        let to_dst = vk::ImageMemoryBarrier::default()
            .old_layout(vk::ImageLayout::UNDEFINED)
            .new_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .image(image)
            .subresource_range(range)
            .src_access_mask(vk::AccessFlags::empty())
            .dst_access_mask(vk::AccessFlags::TRANSFER_WRITE);
        device.cmd_pipeline_barrier(
            cb,
            vk::PipelineStageFlags::TOP_OF_PIPE,
            vk::PipelineStageFlags::TRANSFER,
            vk::DependencyFlags::empty(),
            &[],
            &[],
            &[to_dst],
        );
        let regions: Vec<vk::BufferImageCopy> = (0..mip_levels)
            .map(|level| {
                let s = (tile >> level).max(1);
                vk::BufferImageCopy::default()
                    .buffer_offset(level_offsets[level as usize])
                    .image_subresource(vk::ImageSubresourceLayers {
                        aspect_mask: vk::ImageAspectFlags::COLOR,
                        mip_level: level,
                        base_array_layer: 0,
                        layer_count: layers,
                    })
                    .image_extent(vk::Extent3D { width: s, height: s, depth: 1 })
            })
            .collect();
        device.cmd_copy_buffer_to_image(cb, staging, image, vk::ImageLayout::TRANSFER_DST_OPTIMAL, &regions);
        let to_read = vk::ImageMemoryBarrier::default()
            .old_layout(vk::ImageLayout::TRANSFER_DST_OPTIMAL)
            .new_layout(vk::ImageLayout::SHADER_READ_ONLY_OPTIMAL)
            .src_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .dst_queue_family_index(vk::QUEUE_FAMILY_IGNORED)
            .image(image)
            .subresource_range(range)
            .src_access_mask(vk::AccessFlags::TRANSFER_WRITE)
            .dst_access_mask(vk::AccessFlags::SHADER_READ);
        device.cmd_pipeline_barrier(
            cb,
            vk::PipelineStageFlags::TRANSFER,
            vk::PipelineStageFlags::FRAGMENT_SHADER,
            vk::DependencyFlags::empty(),
            &[],
            &[],
            &[to_read],
        );
    });

    unsafe {
        device.destroy_buffer(staging, None);
        device.free_memory(staging_memory, None);
    }

    let view_info = vk::ImageViewCreateInfo::default()
        .image(image)
        .view_type(vk::ImageViewType::TYPE_2D_ARRAY)
        .format(format)
        .subresource_range(range);
    let view = unsafe { device.create_image_view(&view_info, None).expect("Doku dizisi görünümü oluşturulamadı!") };

    // Yakında keskin pikseller (NEAREST), uzakta yumuşak mip geçişleri + anizotropi
    let mut sampler_info = vk::SamplerCreateInfo::default()
        .mag_filter(vk::Filter::NEAREST)
        .min_filter(vk::Filter::LINEAR)
        .mipmap_mode(vk::SamplerMipmapMode::LINEAR)
        .address_mode_u(vk::SamplerAddressMode::REPEAT)
        .address_mode_v(vk::SamplerAddressMode::REPEAT)
        .address_mode_w(vk::SamplerAddressMode::CLAMP_TO_EDGE)
        .min_lod(0.0)
        .max_lod(mip_levels as f32)
        .mip_lod_bias(0.0)
        .unnormalized_coordinates(false)
        .compare_enable(false);
    if let Some(aniso) = max_anisotropy {
        sampler_info = sampler_info.anisotropy_enable(true).max_anisotropy(aniso);
    }
    let sampler = unsafe { device.create_sampler(&sampler_info, None).expect("Dizi örnekleyici oluşturulamadı!") };

    ArrayTexture { image, memory, view, sampler, layers, mip_levels }
}

/// Tek seferlik komut tamponu kaydedip gönderir ve bitmesini bekler.
pub fn one_time_submit<F: FnOnce(vk::CommandBuffer)>(
    device: &ash::Device,
    command_pool: vk::CommandPool,
    queue: vk::Queue,
    record: F,
) {
    let alloc_info = vk::CommandBufferAllocateInfo::default()
        .level(vk::CommandBufferLevel::PRIMARY)
        .command_pool(command_pool)
        .command_buffer_count(1);
    unsafe {
        let cb = device.allocate_command_buffers(&alloc_info).unwrap()[0];
        let begin = vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT);
        device.begin_command_buffer(cb, &begin).unwrap();
        record(cb);
        device.end_command_buffer(cb).unwrap();
        let submit = vk::SubmitInfo::default().command_buffers(std::slice::from_ref(&cb));
        device.queue_submit(queue, &[submit], vk::Fence::null()).unwrap();
        device.queue_wait_idle(queue).unwrap();
        device.free_command_buffers(command_pool, &[cb]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn downsample_ignores_transparent_color() {
        let lut = srgb_to_linear_table();
        // 2x2: bir opak kırmızı, üç saydam yeşil → renk kırmızı kalmalı, alfa %25
        let src = [
            255, 0, 0, 255, 0, 255, 0, 0, //
            0, 255, 0, 0, 0, 255, 0, 0,
        ];
        let out = downsample_rgba(&src, 2, 2, &lut);
        assert_eq!(out.len(), 4);
        assert_eq!(&out[0..3], &[255, 0, 0]);
        assert!((out[3] as i32 - 64).abs() <= 1);
    }

    #[test]
    fn downsample_is_srgb_correct() {
        let lut = srgb_to_linear_table();
        // siyah-beyaz dama → doğrusal ortalama 0.5 → sRGB ~188 (naif ortalama 128 olurdu)
        let src = [0, 0, 0, 255, 255, 255, 255, 255, 255, 255, 255, 255, 0, 0, 0, 255];
        let out = downsample_rgba(&src, 2, 2, &lut);
        assert!((out[0] as i32 - 188).abs() <= 1, "got {}", out[0]);
    }
}
