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
    /// Hotbar (x=id, y=adet, z=seçili mi, w=dayanıklılık). Dünya/model shader'ları
    /// bloğu bu alana kadar bildirir; düzen onlarla uyumlu kalmalı.
    pub inventory_slots: [cgmath::Vector4<f32>; 10],
    pub player_stats: cgmath::Vector4<f32>, // x=can, y=oksijen, z=açlık, w=hasar parlaması
    pub player_stats_2: cgmath::Vector4<f32>, // x=vücut sıcaklığı, z=oyun durumu, w=envanter açık mı
    // Envanter/sandık/fırın panelleri artık CPU'da arayüz köşeleri olarak çizilir
    // (src/app/inventory_ui.rs); UBO'da yalnızca HUD göstergelerinin verisi kalır.
}

/// Ekran-uzayı arayüz köşesi (yazı, panel, ikon). `params.x` çizim modunu seçer
/// (src/shaders/text.frag):
/// * 0 — font glifi (uv: font atlası)
/// * 1 — blok atlası ikonu (uv: atlas; yz: hücre başlangıcı, w: hücre boyu — keskin çift-doğrusal örnekleme)
/// * 2 — düz renk
/// * 3 — yuvarlatılmış dikdörtgen (uv: merkeze göre piksel; yz: yarı boyut; w: yarıçap + 1000 × kenar kalınlığı)
/// * 4 — yumuşak gölge (uv/yz aynı; w: yumuşaklık)
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct TextVertex {
    pub pos_uv: [f32; 4], // x, y, u, v
    pub color: [f32; 4],  // r, g, b, a
    pub params: [f32; 4], // mod, ...
}
