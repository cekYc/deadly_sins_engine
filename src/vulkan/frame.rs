// ============================================================================
//  KARE KAYNAKLARI (frames in flight) + KALICI EŞLENMİŞ TAMPONLAR
// ----------------------------------------------------------------------------
//  CPU bir sonraki kareyi hazırlarken GPU bir önceki kareyi çizebilsin diye
//  her "uçuştaki kare" kendi komut tamponuna, senkronizasyon nesnelerine ve
//  her kare yeniden yazılan dinamik tamponlarına (UBO, yazı, model, dolaylı
//  çizim listesi, mesh yükleme alanı) sahiptir. Tamponlar oluşturulurken bir
//  kez eşlenir (map) — her karede map/unmap sürücü çağrısı yapılmaz.
// ============================================================================

use ash::vk;

use super::helpers::{create_buffer, try_create_buffer};

/// Aynı anda GPU'da işlenebilecek kare sayısı.
pub const MAX_FRAMES_IN_FLIGHT: usize = 2;

/// Kare başına mesh yükleme (staging) alanı.
pub const STAGING_BYTES_PER_FRAME: u64 = 16 << 20;
/// Kare başına en fazla dolaylı çizim komutu (opak / şeffaf ayrı).
pub const MAX_INDIRECT_DRAWS: u64 = 65_536;
pub const MAX_TEXT_VERTICES: u64 = 65_536;
pub const MAX_DYNAMIC_VERTICES: u64 = 65_536;
pub const MAX_DYNAMIC_INDICES: u64 = 98_304;
pub const MAX_MODEL_VERTICES: u64 = 32_768;
pub const MAX_MODEL_INDICES: u64 = 49_152;

/// Ana bellekte (host) yaşayan, oluşturulduğundan beri eşlenmiş tampon.
pub struct MappedBuffer {
    pub buffer: vk::Buffer,
    pub memory: vk::DeviceMemory,
    ptr: *mut u8,
    pub size: u64,
}

impl MappedBuffer {
    /// `prefer_device_local`: küçük dinamik tamponlar için GPU'nun hızlı okuyabildiği
    /// "CPU'dan yazılabilir VRAM" (ReBAR/BAR) tercih edilir; yoksa normal ana bellek.
    pub fn new(
        instance: &ash::Instance,
        device: &ash::Device,
        physical_device: vk::PhysicalDevice,
        size: u64,
        usage: vk::BufferUsageFlags,
        prefer_device_local: bool,
    ) -> Self {
        let host = vk::MemoryPropertyFlags::HOST_VISIBLE | vk::MemoryPropertyFlags::HOST_COHERENT;
        let created = if prefer_device_local {
            try_create_buffer(
                instance,
                device,
                physical_device,
                size,
                usage,
                host | vk::MemoryPropertyFlags::DEVICE_LOCAL,
            )
        } else {
            None
        };
        let (buffer, memory) = created.unwrap_or_else(|| {
            create_buffer(instance, device, physical_device, size, usage, host)
        });
        let ptr = unsafe {
            device
                .map_memory(memory, 0, vk::WHOLE_SIZE, vk::MemoryMapFlags::empty())
                .expect("Tampon belleği eşlenemedi!")
        } as *mut u8;
        Self { buffer, memory, ptr, size }
    }

    /// `data`yı `byte_offset`'ten itibaren yazar. Sığmayan kısım kırpılır;
    /// yazılan eleman sayısı döner.
    pub fn write<T: Copy>(&self, byte_offset: u64, data: &[T]) -> usize {
        let elem = std::mem::size_of::<T>() as u64;
        if elem == 0 || byte_offset >= self.size {
            return 0;
        }
        let fits = ((self.size - byte_offset) / elem) as usize;
        let count = data.len().min(fits);
        if count > 0 {
            unsafe {
                std::ptr::copy_nonoverlapping(
                    data.as_ptr() as *const u8,
                    self.ptr.add(byte_offset as usize),
                    count * elem as usize,
                );
            }
        }
        count
    }

    /// Tek bir değeri (UBO gibi) tamponun başına yazar.
    pub fn write_value<T: Copy>(&self, value: &T) {
        self.write(0, std::slice::from_ref(value));
    }

    pub unsafe fn destroy(&self, device: &ash::Device) {
        unsafe {
            device.unmap_memory(self.memory);
            device.destroy_buffer(self.buffer, None);
            device.free_memory(self.memory, None);
        }
    }
}

/// Mesh yüklemesi: staging alanından megabuffer'a kopyalanacak bölge.
#[derive(Clone, Copy, Debug)]
pub struct PendingCopy {
    pub src_offset: u64,
    pub dst_offset: u64,
    pub size: u64,
}

/// Bir "uçuştaki kare"nin tüm kaynakları.
pub struct FrameData {
    pub command_buffer: vk::CommandBuffer,
    pub image_available: vk::Semaphore,
    pub in_flight: vk::Fence,
    pub descriptor_set: vk::DescriptorSet,
    pub uniform: MappedBuffer,
    pub text_vertices: MappedBuffer,
    pub sun_vertices: MappedBuffer,
    pub dynamic_vertices: MappedBuffer,
    pub dynamic_indices: MappedBuffer,
    pub model_vertices: MappedBuffer,
    pub model_indices: MappedBuffer,
    pub indirect_opaque: MappedBuffer,
    pub indirect_transparent: MappedBuffer,
    pub staging: MappedBuffer,
    /// Bu karede staging'e yazılan bayt sayısı.
    pub staging_used: u64,
    pub vertex_copies: Vec<vk::BufferCopy>,
    pub index_copies: Vec<vk::BufferCopy>,
}

impl FrameData {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        instance: &ash::Instance,
        device: &ash::Device,
        physical_device: vk::PhysicalDevice,
        command_buffer: vk::CommandBuffer,
        descriptor_set: vk::DescriptorSet,
        ubo_size: u64,
        vertex_size: u64,
        text_vertex_size: u64,
    ) -> Self {
        let semaphore_info = vk::SemaphoreCreateInfo::default();
        // Fence "sinyalli" başlar: ilk karede boşuna beklenmesin.
        let fence_info = vk::FenceCreateInfo::default().flags(vk::FenceCreateFlags::SIGNALED);
        let image_available = unsafe { device.create_semaphore(&semaphore_info, None).unwrap() };
        let in_flight = unsafe { device.create_fence(&fence_info, None).unwrap() };
        let draw_cmd = std::mem::size_of::<vk::DrawIndexedIndirectCommand>() as u64;

        let mk = |size: u64, usage: vk::BufferUsageFlags, fast: bool| {
            MappedBuffer::new(instance, device, physical_device, size, usage, fast)
        };
        Self {
            command_buffer,
            image_available,
            in_flight,
            descriptor_set,
            uniform: mk(ubo_size, vk::BufferUsageFlags::UNIFORM_BUFFER, true),
            text_vertices: mk(text_vertex_size * MAX_TEXT_VERTICES, vk::BufferUsageFlags::VERTEX_BUFFER, true),
            sun_vertices: mk(vertex_size * 6, vk::BufferUsageFlags::VERTEX_BUFFER, true),
            dynamic_vertices: mk(vertex_size * MAX_DYNAMIC_VERTICES, vk::BufferUsageFlags::VERTEX_BUFFER, true),
            dynamic_indices: mk(4 * MAX_DYNAMIC_INDICES, vk::BufferUsageFlags::INDEX_BUFFER, true),
            model_vertices: mk(vertex_size * MAX_MODEL_VERTICES, vk::BufferUsageFlags::VERTEX_BUFFER, true),
            model_indices: mk(4 * MAX_MODEL_INDICES, vk::BufferUsageFlags::INDEX_BUFFER, true),
            indirect_opaque: mk(draw_cmd * MAX_INDIRECT_DRAWS, vk::BufferUsageFlags::INDIRECT_BUFFER, true),
            indirect_transparent: mk(draw_cmd * MAX_INDIRECT_DRAWS, vk::BufferUsageFlags::INDIRECT_BUFFER, true),
            staging: mk(STAGING_BYTES_PER_FRAME, vk::BufferUsageFlags::TRANSFER_SRC, false),
            staging_used: 0,
            vertex_copies: Vec::new(),
            index_copies: Vec::new(),
        }
    }

    /// Staging alanında `bytes` kadar yer ayırır (16 bayt hizalı); sığmazsa None.
    pub fn reserve_staging(&mut self, bytes: u64) -> Option<u64> {
        let offset = (self.staging_used + 15) & !15;
        if offset + bytes > self.staging.size {
            return None;
        }
        self.staging_used = offset + bytes;
        Some(offset)
    }

    pub fn reset_uploads(&mut self) {
        self.staging_used = 0;
        self.vertex_copies.clear();
        self.index_copies.clear();
    }

    pub unsafe fn destroy(&self, device: &ash::Device) {
        unsafe {
            device.destroy_semaphore(self.image_available, None);
            device.destroy_fence(self.in_flight, None);
            self.uniform.destroy(device);
            self.text_vertices.destroy(device);
            self.sun_vertices.destroy(device);
            self.dynamic_vertices.destroy(device);
            self.dynamic_indices.destroy(device);
            self.model_vertices.destroy(device);
            self.model_indices.destroy(device);
            self.indirect_opaque.destroy(device);
            self.indirect_transparent.destroy(device);
            self.staging.destroy(device);
        }
    }
}

// ============================================================================
//  GÖRÜŞ KONİSİ (FRUSTUM) ELEMESİ
// ============================================================================

/// Görüş-izdüşüm matrisinden çıkarılan yan düzlemler (sol, sağ, alt, üst).
/// Yakın/uzak düzlem gerekmez: kamera daima koninin içinde, uzak düzlem ise
/// görüş mesafesinin çok ötesinde.
pub struct Frustum {
    planes: [[f32; 4]; 4],
}

impl Frustum {
    pub fn from_view_proj(m: &cgmath::Matrix4<f32>) -> Self {
        // cgmath sütun-öncelikli: m[sütun][satır]
        let row = |r: usize| [m[0][r], m[1][r], m[2][r], m[3][r]];
        let r0 = row(0);
        let r1 = row(1);
        let r3 = row(3);
        let add = |a: [f32; 4], b: [f32; 4]| [a[0] + b[0], a[1] + b[1], a[2] + b[2], a[3] + b[3]];
        let sub = |a: [f32; 4], b: [f32; 4]| [a[0] - b[0], a[1] - b[1], a[2] - b[2], a[3] - b[3]];
        let mut planes = [add(r3, r0), sub(r3, r0), add(r3, r1), sub(r3, r1)];
        for p in &mut planes {
            let len = (p[0] * p[0] + p[1] * p[1] + p[2] * p[2]).sqrt();
            if len > 1e-6 {
                for v in p.iter_mut() {
                    *v /= len;
                }
            }
        }
        Self { planes }
    }

    /// Eksen hizalı kutu konide (en azından kısmen) mi?
    pub fn intersects_aabb(&self, min: [f32; 3], max: [f32; 3]) -> bool {
        for p in &self.planes {
            // Düzlem normaline en uzak köşe ("pozitif köşe")
            let x = if p[0] >= 0.0 { max[0] } else { min[0] };
            let y = if p[1] >= 0.0 { max[1] } else { min[1] };
            let z = if p[2] >= 0.0 { max[2] } else { min[2] };
            if p[0] * x + p[1] * y + p[2] * z + p[3] < 0.0 {
                return false;
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cgmath::{Matrix4, Point3, Vector3};

    fn camera() -> Frustum {
        let view = Matrix4::look_at_rh(
            Point3::new(0.0, 0.0, 0.0),
            Point3::new(1.0, 0.0, 0.0),
            Vector3::new(0.0, 0.0, 1.0),
        );
        let mut proj = cgmath::perspective(cgmath::Deg(90.0), 16.0 / 9.0, 0.01, 1000.0);
        proj[1][1] *= -1.0;
        Frustum::from_view_proj(&(proj * view))
    }

    #[test]
    fn chunk_in_front_is_visible_and_behind_is_culled() {
        let f = camera();
        assert!(f.intersects_aabb([32.0, -8.0, -8.0], [48.0, 8.0, 8.0]));
        assert!(!f.intersects_aabb([-48.0, -8.0, -8.0], [-32.0, 8.0, 8.0]));
        // Kameranın bulunduğu chunk daima görünür
        assert!(f.intersects_aabb([-8.0, -8.0, -8.0], [8.0, 8.0, 8.0]));
        // Yanlarda, görüş açısının dışında
        assert!(!f.intersects_aabb([10.0, 200.0, -8.0], [26.0, 216.0, 8.0]));
        // Yukarıda/aşağıda, dikey açının dışında
        assert!(!f.intersects_aabb([10.0, -8.0, 300.0], [26.0, 8.0, 316.0]));
    }
}
