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
    pub inventory_slots: [cgmath::Vector4<f32>; 10],
    pub player_stats: cgmath::Vector4<f32>,
    pub player_stats_2: cgmath::Vector4<f32>,
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct TextVertex {
    pub pos_uv: [f32; 4], // x, y, u, v
    pub color: [f32; 4],  // r, g, b, a
}
