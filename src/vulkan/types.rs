#[repr(C)]
#[derive(Clone, Debug, Copy)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub tex_coord: [f32; 2],
    /// Köşe ışığı (0-255): [gökyüzü, blok R, blok G, blok B]; yön gölgesi ve
    /// köşe gölgesi (AO) pişirilmiş. Gökyüzü kanalı gündüz/gece shader'da çarpılır.
    pub light: [u8; 4],
}

/// Güneş billboard'ı: doku koordinatı bu değerin altındaysa shader güneş rengi çizer.
pub const SUN_TEX_MARKER: f32 = -1000.0;

/// Eski tek sayılık ışık kodunu (gökyüzü·gölge + meşale·16; < 0 = tam parlak)
/// yeni dört kanala çevirir — dinamik nesnelerin (yere düşen eşya, çöken blok,
/// yaratık, makine parçası) mevcut hesapları için.
#[inline]
pub fn legacy_light(encoded: f32) -> [u8; 4] {
    if !(encoded >= 0.0) {
        return crate::world::light::FULLBRIGHT;
    }
    let torch = (encoded / 16.0).floor();
    let sky = encoded - torch * 16.0;
    crate::world::light::light_from_levels(sky.min(15.0), torch.min(15.0), 1.0)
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
