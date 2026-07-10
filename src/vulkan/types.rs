#[repr(C)]
#[derive(Clone, Debug, Copy)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub tex_coord: [f32; 2],
    pub light: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct UniformBufferObject {
    pub model: cgmath::Matrix4<f32>,
    pub view: cgmath::Matrix4<f32>,
    pub proj: cgmath::Matrix4<f32>,
    pub screen_res: cgmath::Vector4<f32>,
    pub hit_block: cgmath::Vector4<f32>,
    pub sky_color: cgmath::Vector4<f32>,
    pub sun_intensity: cgmath::Vector4<f32>,
    pub inventory_slots: [cgmath::Vector4<f32>; 10], // Hotbar
    pub main_inventory: [cgmath::Vector4<f32>; 30], // 0..15 Left, 15..30 Right
    pub crafting_area: [cgmath::Vector4<f32>; 5], // 5 slots for crafting mat
    pub mouse_item: cgmath::Vector4<f32>, // Item currently dragged by the mouse
    pub player_stats: cgmath::Vector4<f32>,
    pub player_stats_2: cgmath::Vector4<f32>, // w = is_inventory_open
    pub chest_inventory: [cgmath::Vector4<f32>; 24], // 24 slots for chest
    /// Giyili zırh (v0.2.2): x=id, y=count, w=dayanıklılık oranı
    pub armor_slots: [cgmath::Vector4<f32>; 4],
    /// Fırın paneli (v0.2.2): [0]=girdi, [1]=yakıt, [2]=çıktı (x=id, y=count, z=ek, w=dur)
    /// [3] = (iç sıcaklık, pişme ilerleme 0-1, tutuşma 0-1, panel açık mı)
    pub furnace: [cgmath::Vector4<f32>; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct TextVertex {
    pub pos_uv: [f32; 4], // x, y, u, v
    pub color: [f32; 4],  // r, g, b, a
}
