use std::cell::OnceCell;

use crate::vulkan::types::Vertex;
use crate::blocks::{def, RenderType};
use crate::world::light::{self, compute_light, LightField, Neighborhood, SkyMask};

#[derive(Clone, Default)]
pub struct ChunkMesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub transparent_indices: Vec<u32>,
    /// Merkez chunk'ın hesaplanan ışığı (bit 8-15 biçiminde); blok verisine geri yazılır.
    pub light: Option<Vec<u8>>,
}

/// Bir küp yüzü (gerekirse birleştirilmiş şerit) ekler. `light` köşe başına
/// pişirilmiş ışıktır; köşe sırası FACES tablosundaki sırayla aynıdır.
pub fn worker_add_face(
    vertices: &mut Vec<Vertex>, indices: &mut Vec<u32>, transparent_indices: &mut Vec<u32>,
    block_type: u32, fx: f32, fy: f32, fz: f32, w: f32, face_id: u8,
    world_x: f32, world_y: f32, world_z: f32,
    water_above: bool,
    light: [[u8; 4]; 4],
    orient: u32,
) {
    // Doku no'su merkezi blok tablosundan yöne göre okunur (kütük ekseni,
    // sandık/fırın ön yüzü vb. — src/blocks.rs face_tex).
    let tex_id = crate::blocks::face_tex(block_type, orient, face_id) as f32;

    let base_u = tex_id * 100.0;
    let u_max = w;
    let v_max = 1.0;

    let start_idx = vertices.len() as u32;
    let gx = fx + world_x;
    let gy = fy + world_y;
    let gz = fz + world_z;

    let mut z_top = 1.0;
    let mut z_bot = 0.0;
    if !water_above {
        if block_type >= 100 && block_type <= 106 {
            let level = block_type - 100;
            z_top = (level as f32 + 2.0) / 9.0;
        } else if block_type == 6 {
            z_top = 0.9;
        } else if block_type == 44 || (block_type >= 48 && block_type <= 52) || block_type == 113 || block_type == 114 {
            z_top = 0.0625; // 1 pixel height
        } else if block_type >= 115 && block_type <= 117 {
            // Yarım basamak: yöne göre alt (varsayılan) veya üst yarım
            if orient == 1 { z_bot = 0.5; } else { z_top = 0.5; }
        }
    }

    let mut ix0 = 0.0;
    let mut ix1 = 0.0;
    let mut iy0 = 0.0;
    let mut iy1 = 0.0;

    let is_inset = block_type >= 28 && block_type <= 32;
    if is_inset {
        ix0 = 0.25; ix1 = 0.25; iy0 = 0.25; iy1 = 0.25;
    } else if block_type >= 118 && block_type <= 120 {
        // Dikey kalas: hücrenin yöne göre YARISINI kaplar (ortada asılı durmaz)
        // 0 = -Y, 1 = +Y, 2 = -X, 3 = +X yarısı
        match orient {
            1 => { iy0 = 0.5; }
            2 => { ix1 = 0.5; }
            3 => { ix0 = 0.5; }
            _ => { iy1 = 0.5; }
        }
    }

    let mut t_u0 = 0.0;
    let mut t_u1 = u_max;
    let mut t_v0 = 0.0;
    let mut t_v1 = v_max;

    if block_type >= 115 && block_type <= 117 && face_id >= 2 {
        // Yarım basamak yan yüzü: dokunun bloğun kapladığı dikey dilimi
        t_v0 = 1.0 - z_top;
        t_v1 = 1.0 - z_bot;
    } else if block_type >= 118 && block_type <= 120 {
        // Dikey kalas: daralan eksen boyunca akan dokular yarıya iner
        match orient {
            2 | 3 => {
                let (lo, hi) = if orient == 3 { (0.5, 1.0) } else { (0.0, 0.5) };
                if face_id <= 3 { t_u0 = lo; t_u1 = hi; } // üst/alt + ±Y yüzleri (u → x)
            }
            _ => {
                let (lo, hi) = if orient == 1 { (0.5, 1.0) } else { (0.0, 0.5) };
                if face_id == 0 || face_id == 1 { t_v0 = lo; t_v1 = hi; }      // v → y
                else if face_id == 4 || face_id == 5 { t_u0 = lo; t_u1 = hi; } // u → y
            }
        }
    }

    match face_id {
        0 => { // Top
            vertices.push(Vertex { pos: [gx + ix0, gy + iy0, gz + z_top], tex_coord: [base_u + t_u0, t_v0], light: light[0] });
            vertices.push(Vertex { pos: [gx + w - ix1, gy + iy0, gz + z_top], tex_coord: [base_u + t_u1, t_v0], light: light[1] });
            vertices.push(Vertex { pos: [gx + w - ix1, gy + 1.0 - iy1, gz + z_top], tex_coord: [base_u + t_u1, t_v1], light: light[2] });
            vertices.push(Vertex { pos: [gx + ix0, gy + 1.0 - iy1, gz + z_top], tex_coord: [base_u + t_u0, t_v1], light: light[3] });
        },
        1 => { // Bottom
            vertices.push(Vertex { pos: [gx + ix0, gy + 1.0 - iy1, gz + z_bot], tex_coord: [base_u + t_u0, t_v0], light: light[0] });
            vertices.push(Vertex { pos: [gx + w - ix1, gy + 1.0 - iy1, gz + z_bot], tex_coord: [base_u + t_u1, t_v0], light: light[1] });
            vertices.push(Vertex { pos: [gx + w - ix1, gy + iy0, gz + z_bot], tex_coord: [base_u + t_u1, t_v1], light: light[2] });
            vertices.push(Vertex { pos: [gx + ix0, gy + iy0, gz + z_bot], tex_coord: [base_u + t_u0, t_v1], light: light[3] });
        },
        2 => { // +Y
            vertices.push(Vertex { pos: [gx + ix0, gy + 1.0 - iy1, gz + z_top], tex_coord: [base_u + t_u0, t_v0], light: light[0] });
            vertices.push(Vertex { pos: [gx + w - ix1, gy + 1.0 - iy1, gz + z_top], tex_coord: [base_u + t_u1, t_v0], light: light[1] });
            vertices.push(Vertex { pos: [gx + w - ix1, gy + 1.0 - iy1, gz + z_bot], tex_coord: [base_u + t_u1, t_v1], light: light[2] });
            vertices.push(Vertex { pos: [gx + ix0, gy + 1.0 - iy1, gz + z_bot], tex_coord: [base_u + t_u0, t_v1], light: light[3] });
        },
        3 => { // -Y
            vertices.push(Vertex { pos: [gx + w - ix1, gy + iy0, gz + z_top], tex_coord: [base_u + t_u0, t_v0], light: light[0] });
            vertices.push(Vertex { pos: [gx + ix0, gy + iy0, gz + z_top], tex_coord: [base_u + t_u1, t_v0], light: light[1] });
            vertices.push(Vertex { pos: [gx + ix0, gy + iy0, gz + z_bot], tex_coord: [base_u + t_u1, t_v1], light: light[2] });
            vertices.push(Vertex { pos: [gx + w - ix1, gy + iy0, gz + z_bot], tex_coord: [base_u + t_u0, t_v1], light: light[3] });
        },
        4 => { // +X
            vertices.push(Vertex { pos: [gx + 1.0 - ix1, gy + w - iy1, gz + z_top], tex_coord: [base_u + t_u0, t_v0], light: light[0] });
            vertices.push(Vertex { pos: [gx + 1.0 - ix1, gy + iy0, gz + z_top], tex_coord: [base_u + t_u1, t_v0], light: light[1] });
            vertices.push(Vertex { pos: [gx + 1.0 - ix1, gy + iy0, gz + z_bot], tex_coord: [base_u + t_u1, t_v1], light: light[2] });
            vertices.push(Vertex { pos: [gx + 1.0 - ix1, gy + w - iy1, gz + z_bot], tex_coord: [base_u + t_u0, t_v1], light: light[3] });
        },
        5 => { // -X
            vertices.push(Vertex { pos: [gx + ix0, gy + iy0, gz + z_top], tex_coord: [base_u + t_u0, t_v0], light: light[0] });
            vertices.push(Vertex { pos: [gx + ix0, gy + w - iy1, gz + z_top], tex_coord: [base_u + t_u1, t_v0], light: light[1] });
            vertices.push(Vertex { pos: [gx + ix0, gy + w - iy1, gz + z_bot], tex_coord: [base_u + t_u1, t_v1], light: light[2] });
            vertices.push(Vertex { pos: [gx + ix0, gy + iy0, gz + z_bot], tex_coord: [base_u + t_u0, t_v1], light: light[3] });
        },
        _ => {}
    }
    let target_indices = if block_type == 6 || (block_type >= 100 && block_type <= 106) || block_type == 15 {
        transparent_indices
    } else {
        indices
    };

    // Köşe gölgesi yönsüz görünsün diye üçgen köşegeni karanlık köşelerden geçmez
    let b = |l: [u8; 4]| l[0] as u32 + l[1].max(l[2]).max(l[3]) as u32;
    let (v0, v1, v2, v3) = (b(light[0]), b(light[1]), b(light[2]), b(light[3]));
    if v0 + v2 < v1 + v3 {
        target_indices.extend_from_slice(&[start_idx + 1, start_idx + 2, start_idx + 3, start_idx + 3, start_idx, start_idx + 1]);
    } else {
        target_indices.extend_from_slice(&[start_idx, start_idx + 1, start_idx + 2, start_idx + 2, start_idx + 3, start_idx]);
    }
}

/// Yerel (0..1) kare koordinatını hücre merkezi etrafında yöne çevirir.
/// Facing yönleri: 0 = +Y ön (varsayılan), 1 = -Y, 2 = +X, 3 = -X.
/// Açık sandık gövdesi ve dönen kapak bu dönüşümle oyuncuya bakar.
#[inline]
pub fn rot_xy(x: f32, y: f32, orient: u32) -> (f32, f32) {
    match orient {
        1 => (1.0 - x, 1.0 - y),
        2 => (y, 1.0 - x),
        3 => (1.0 - y, x),
        _ => (x, y),
    }
}

pub fn worker_add_cross_quad(
    vertices: &mut Vec<Vertex>, indices: &mut Vec<u32>,
    block_type: u32, fx: f32, fy: f32, fz: f32,
    world_x: f32, world_y: f32, world_z: f32,
    light: [u8; 4],
    orient: u32,
) {
    // Bitki dokusu ve boyutları merkezi blok tablosundan (src/blocks.rs) okunur.
    // Ekinlerde doku, büyüme evresine (orient bitleri) göre kayar.
    let d = def(block_type);
    let tex_id = crate::blocks::cross_tex(block_type, orient) as f32;

    let base_u = tex_id * 100.0;
    let u_max = 1.0;
    let v_max = 1.0;

    let start_idx = vertices.len() as u32;
    let gx = fx + world_x;
    let gy = fy + world_y;
    let gz = fz + world_z;

    // Blok tipine göre boyut (height = yükseklik, inset = yatay daralma): tablodan.
    let (height, inset) = match d.render {
        RenderType::Cross { height, inset } => (height, inset),
        _ => (1.0, 0.0),
    };

    let x0 = gx + inset;
    let x1 = gx + 1.0 - inset;
    let y0 = gy + inset;
    let y1 = gy + 1.0 - inset;
    let z_top = gz + height;

    // First diagonal: (0,0) to (1,1)
    vertices.push(Vertex { pos: [x0, y0, z_top], tex_coord: [base_u + 0.0, 0.0], light });
    vertices.push(Vertex { pos: [x1, y1, z_top], tex_coord: [base_u + u_max, 0.0], light });
    vertices.push(Vertex { pos: [x1, y1, gz], tex_coord: [base_u + u_max, v_max], light });
    vertices.push(Vertex { pos: [x0, y0, gz], tex_coord: [base_u + 0.0, v_max], light });

    // Second diagonal: (0,1) to (1,0)
    vertices.push(Vertex { pos: [x0, y1, z_top], tex_coord: [base_u + 0.0, 0.0], light });
    vertices.push(Vertex { pos: [x1, y0, z_top], tex_coord: [base_u + u_max, 0.0], light });
    vertices.push(Vertex { pos: [x1, y0, gz], tex_coord: [base_u + u_max, v_max], light });
    vertices.push(Vertex { pos: [x0, y1, gz], tex_coord: [base_u + 0.0, v_max], light });

    indices.push(start_idx);
    indices.push(start_idx + 1);
    indices.push(start_idx + 2);
    indices.push(start_idx + 2);
    indices.push(start_idx + 3);
    indices.push(start_idx);

    indices.push(start_idx);
    indices.push(start_idx + 3);
    indices.push(start_idx + 2);
    indices.push(start_idx + 2);
    indices.push(start_idx + 1);
    indices.push(start_idx);

    let s2 = start_idx + 4;
    indices.push(s2);
    indices.push(s2 + 1);
    indices.push(s2 + 2);
    indices.push(s2 + 2);
    indices.push(s2 + 3);
    indices.push(s2);

    indices.push(s2);
    indices.push(s2 + 3);
    indices.push(s2 + 2);
    indices.push(s2 + 2);
    indices.push(s2 + 1);
    indices.push(s2);
}


#[inline]
fn is_transparent_to(block: u32, neighbor: u32) -> bool {
    if neighbor == 0 { return true; }

    // Aynı tip cam/buz/yaprak komşuları arasında yüz çizme (dikiş oluşmasın)
    if block == neighbor && (block == 15 || block == 8 || block == 7 || block == 40 || block == 41) { return false; }

    // Su komşuları kendi seviye mantığıyla ele alınır
    let is_block_water = block == 6 || (block >= 100 && block <= 106);
    let is_neighbor_water = neighbor == 6 || (neighbor >= 100 && neighbor <= 106);
    if is_neighbor_water {
        if !is_block_water { return true; }
        let block_level = if block == 6 { 7 } else { block - 100 };
        let neighbor_level = if neighbor == 6 { 7 } else { neighbor - 100 };
        return block_level > neighbor_level;
    }

    // Diğer her şey için şeffaflık merkezi blok tablosundan okunur.
    def(neighbor).transparent
}

#[inline]
fn is_inset_block(b: u32) -> bool {
    b == 44 || (b >= 47 && b <= 52) || (b >= 113 && b <= 120)
}

// Yönlenebilen bloklar greedy birleştirmeye giremez: birleşen şeridin tek bir
// doku/geometri seti var, farklı yönler tek yüzde temsil edilemez.
#[inline]
fn is_orientable(b: u32) -> bool {
    !matches!(crate::blocks::orient_kind(b), crate::blocks::OrientKind::None)
}

// Çapraz billboard (X şeklinde iki kesişen quad) olarak çizilen bitkiler.
// Hangi blokların bitki olduğu merkezi blok tablosundaki render tipinden gelir.
#[inline]
fn is_cross_quad(b: u32) -> bool {
    matches!(def(b).render, RenderType::Cross { .. })
}

// Normal küp döngülerinin DIŞINDA, özel geometriyle çizilen hücreler
// (bitki billboard'ları + ince panel kapılar + dinamik mekanik parçalar).
#[inline]
fn is_custom_draw(b: u32) -> bool {
    matches!(def(b).render, RenderType::Dynamic) || is_cross_quad(b) || crate::blocks::is_door(b)
}

/// Kapı: yön nibble'ına göre (kenar + açık + menteşe) ince panel kutu çizer.
/// Büyük yüzler tam kapı dokusunu, kenarlar ince dilim gösterir. Panelin iki
/// yüzü de çizilir (çift taraflı) — kapı her yönden görünür.
pub fn worker_add_door(
    vertices: &mut Vec<Vertex>, indices: &mut Vec<u32>,
    block_type: u32, orient: u32,
    fx: f32, fy: f32, fz: f32,
    world_x: f32, world_y: f32, world_z: f32,
    levels: [f32; 4],
) {
    let tex = def(block_type).faces[0] as f32;
    let base_u = tex * 100.0;
    let gx = fx + world_x;
    let gy = fy + world_y;
    let gz = fz + world_z;
    let (x0, y0, x1, y1) = crate::blocks::door_panel_bounds(orient);
    let ax0 = gx + x0;
    let ax1 = gx + x1;
    let ay0 = gy + y0;
    let ay1 = gy + y1;
    let z0 = gz;
    let z1 = gz + 1.0;

    // Çift taraflı quad (arka yüz elenmesin diye ters sarım da eklenir)
    let quad = |vertices: &mut Vec<Vertex>, indices: &mut Vec<u32>, p: [[f32; 3]; 4], u0: f32, u1: f32, v0: f32, v1: f32, shade: f32| {
        let light = crate::world::light::bake(levels, shade);
        let s = vertices.len() as u32;
        vertices.push(Vertex { pos: p[0], tex_coord: [base_u + u0, v0], light });
        vertices.push(Vertex { pos: p[1], tex_coord: [base_u + u1, v0], light });
        vertices.push(Vertex { pos: p[2], tex_coord: [base_u + u1, v1], light });
        vertices.push(Vertex { pos: p[3], tex_coord: [base_u + u0, v1], light });
        indices.extend_from_slice(&[s, s + 1, s + 2, s + 2, s + 3, s]);
        indices.extend_from_slice(&[s, s + 3, s + 2, s + 2, s + 1, s]);
    };

    let t = crate::blocks::DOOR_THICKNESS;
    let thin_y = (y1 - y0) < (x1 - x0);
    // Doku, DÜNYA uzayında tutarlı eşlenir: u=0 her zaman MENTEŞE (pivot)
    // ucundadır ve her iki büyük yüz de aynı dünya yönünde okur. Böylece
    // gerçek bir kapı gibi, dışarıdan solda görünen menteşe içeriden
    // bakınca sağda görünür (ayna-kopya görünmez).
    let ((pvx, pvy), _, _) = crate::blocks::door_hinge(orient);
    if thin_y {
        // Panel X boyunca uzanır: ±Y yüzleri tam doku, ±X kenarları dilim
        // u eşlemesi: menteşe hangi x ucundaysa u=0 orada (her iki yüzde de)
        let (u_lo, u_hi) = if pvx < 0.5 { (0.0, 1.0) } else { (1.0, 0.0) };
        quad(vertices, indices, [[ax0, ay1, z1], [ax1, ay1, z1], [ax1, ay1, z0], [ax0, ay1, z0]], u_lo, u_hi, 0.0, 1.0, 0.85);
        quad(vertices, indices, [[ax0, ay0, z1], [ax1, ay0, z1], [ax1, ay0, z0], [ax0, ay0, z0]], u_lo, u_hi, 0.0, 1.0, 0.85);
        quad(vertices, indices, [[ax1, ay1, z1], [ax1, ay0, z1], [ax1, ay0, z0], [ax1, ay1, z0]], 0.0, t, 0.0, 1.0, 0.6);
        quad(vertices, indices, [[ax0, ay0, z1], [ax0, ay1, z1], [ax0, ay1, z0], [ax0, ay0, z0]], 0.0, t, 0.0, 1.0, 0.6);
        quad(vertices, indices, [[ax0, ay0, z1], [ax1, ay0, z1], [ax1, ay1, z1], [ax0, ay1, z1]], 0.0, 1.0, 0.0, t, 1.0);
        quad(vertices, indices, [[ax0, ay1, z0], [ax1, ay1, z0], [ax1, ay0, z0], [ax0, ay0, z0]], 0.0, 1.0, 0.0, t, 0.4);
    } else {
        // Panel Y boyunca uzanır: ±X yüzleri tam doku, ±Y kenarları dilim
        let (u_lo, u_hi) = if pvy < 0.5 { (0.0, 1.0) } else { (1.0, 0.0) };
        quad(vertices, indices, [[ax1, ay0, z1], [ax1, ay1, z1], [ax1, ay1, z0], [ax1, ay0, z0]], u_lo, u_hi, 0.0, 1.0, 0.85);
        quad(vertices, indices, [[ax0, ay0, z1], [ax0, ay1, z1], [ax0, ay1, z0], [ax0, ay0, z0]], u_lo, u_hi, 0.0, 1.0, 0.85);
        quad(vertices, indices, [[ax0, ay1, z1], [ax1, ay1, z1], [ax1, ay1, z0], [ax0, ay1, z0]], 0.0, t, 0.0, 1.0, 0.6);
        quad(vertices, indices, [[ax1, ay0, z1], [ax0, ay0, z1], [ax0, ay0, z0], [ax1, ay0, z0]], 0.0, t, 0.0, 1.0, 0.6);
        quad(vertices, indices, [[ax0, ay0, z1], [ax1, ay0, z1], [ax1, ay1, z1], [ax0, ay1, z1]], 0.0, t, 0.0, 1.0, 1.0);
        quad(vertices, indices, [[ax0, ay1, z0], [ax1, ay1, z0], [ax1, ay0, z0], [ax0, ay0, z0]], 0.0, t, 0.0, 1.0, 0.4);
    }
}

// Açık sandık modeli: som küp yerine üstü açık oyuk kutu çizer.
// Dış duvarlar (ön=56, yan=57, alt=58) + iç taban ve iç duvarlar (iç yüz tex 85), ÜST YOK.
// Dönen kapak ayrıca dinamik mesh'te (app.rs build_chest_anim_mesh) çizilir.
pub fn worker_add_open_chest(
    vertices: &mut Vec<Vertex>, indices: &mut Vec<u32>,
    fx: f32, fy: f32, fz: f32,
    world_x: f32, world_y: f32, world_z: f32,
    levels: [f32; 4],
    orient: u32,
) {
    let gx = fx + world_x;
    let gy = fy + world_y;
    let gz = fz + world_z;

    // quad: v0 = üst köşelerin doku V'si, v1 = alt köşelerin doku V'si
    let quad = |vertices: &mut Vec<Vertex>, indices: &mut Vec<u32>, p: [[f32; 3]; 4], tex: f32, v0: f32, v1: f32, shade: f32| {
        let base_u = tex * 100.0;
        let light = crate::world::light::bake(levels, shade);
        let s = vertices.len() as u32;
        vertices.push(Vertex { pos: p[0], tex_coord: [base_u, v0], light });
        vertices.push(Vertex { pos: p[1], tex_coord: [base_u + 1.0, v0], light });
        vertices.push(Vertex { pos: p[2], tex_coord: [base_u + 1.0, v1], light });
        vertices.push(Vertex { pos: p[3], tex_coord: [base_u, v1], light });
        indices.extend_from_slice(&[s, s + 1, s + 2, s + 2, s + 3, s]);
    };

    // Gövde, sandık dokusunun ALT %69'unu kullanır (kapak üst %31'i kullanır).
    let h = 0.69;       // gövde yüksekliği = doku bölme noktası
    let split = 0.31;   // gövdenin en üstündeki doku V değeri
    let zf = 0.06;      // iç taban yüksekliği
    // Yerleştirme yönüne göre döndür (ön yüz oyuncuya bakar)
    let p = |x: f32, y: f32, z: f32| {
        let (rx, ry) = rot_xy(x, y, orient);
        [gx + rx, gy + ry, gz + z]
    };

    // DIŞ DUVARLAR (V: split..1.0 = dokunun alt/gövde kısmı). worker_add_face CCW sarımı.
    quad(vertices, indices, [p(0.0, 1.0, h), p(1.0, 1.0, h), p(1.0, 1.0, 0.0), p(0.0, 1.0, 0.0)], 56.0, split, 1.0, 0.85); // ön +Y
    quad(vertices, indices, [p(1.0, 0.0, h), p(0.0, 0.0, h), p(0.0, 0.0, 0.0), p(1.0, 0.0, 0.0)], 57.0, split, 1.0, 0.85); // arka -Y
    quad(vertices, indices, [p(1.0, 1.0, h), p(1.0, 0.0, h), p(1.0, 0.0, 0.0), p(1.0, 1.0, 0.0)], 57.0, split, 1.0, 0.6); // +X
    quad(vertices, indices, [p(0.0, 0.0, h), p(0.0, 1.0, h), p(0.0, 1.0, 0.0), p(0.0, 0.0, 0.0)], 57.0, split, 1.0, 0.6); // -X
    quad(vertices, indices, [p(0.0, 1.0, 0.0), p(1.0, 1.0, 0.0), p(1.0, 0.0, 0.0), p(0.0, 0.0, 0.0)], 58.0, 0.0, 1.0, 0.4); // alt (dış)

    // İÇ YÜZLER (tex 85, içe bakar) — duvarların iç tarafı (sıfır kalınlık, xray boşluğu yok) + taban
    quad(vertices, indices, [p(1.0, 1.0, h), p(0.0, 1.0, h), p(0.0, 1.0, 0.0), p(1.0, 1.0, 0.0)], 85.0, 0.0, 1.0, 0.6); // iç ön (-Y bakar)
    quad(vertices, indices, [p(0.0, 0.0, h), p(1.0, 0.0, h), p(1.0, 0.0, 0.0), p(0.0, 0.0, 0.0)], 85.0, 0.0, 1.0, 0.6); // iç arka (+Y bakar)
    quad(vertices, indices, [p(1.0, 0.0, h), p(1.0, 1.0, h), p(1.0, 1.0, 0.0), p(1.0, 0.0, 0.0)], 85.0, 0.0, 1.0, 0.55); // iç +X (-X bakar)
    quad(vertices, indices, [p(0.0, 1.0, h), p(0.0, 0.0, h), p(0.0, 0.0, 0.0), p(0.0, 1.0, 0.0)], 85.0, 0.0, 1.0, 0.55); // iç -X (+X bakar)
    quad(vertices, indices, [p(0.0, 0.0, zf), p(1.0, 0.0, zf), p(1.0, 1.0, zf), p(0.0, 1.0, zf)], 85.0, 0.0, 1.0, 0.9); // iç taban (yukarı)
}

/// Örücü girdisi: 3×3×3 chunk komşuluğu, gökyüzü maskesi ve animasyon durumu.
pub struct MeshInput {
    pub chunk: (i32, i32, i32),
    pub nb: Neighborhood,
    pub sky: SkyMask,
    pub open_chest_local: Option<(i32, i32, i32)>,
    /// Animasyondaki kapının ALT hücresi (üstüyle birlikte statik mesh'te gizlenir)
    pub door_anim_local: Option<(i32, i32, i32)>,
    /// Görünür yüz olmasa da ışığı hesapla (bloksuz chunk'lar: içindeki dinamik
    /// nesneler blok verisindeki ışığı okur).
    pub force_light: bool,
}

/// Yüz tanımı: normal, iki teğet ekseni ve worker_add_face'in köşe sırasıyla
/// her köşenin teğet yönleri (±1).
struct FaceDef {
    normal: (i32, i32, i32),
    t1: (i32, i32, i32),
    t2: (i32, i32, i32),
    corners: [(i32, i32); 4],
    shade: f32,
}

const FACES: [FaceDef; 6] = [
    // 0: üst (+Z)
    FaceDef { normal: (0, 0, 1), t1: (1, 0, 0), t2: (0, 1, 0), corners: [(-1, -1), (1, -1), (1, 1), (-1, 1)], shade: 1.0 },
    // 1: alt (-Z)
    FaceDef { normal: (0, 0, -1), t1: (1, 0, 0), t2: (0, 1, 0), corners: [(-1, 1), (1, 1), (1, -1), (-1, -1)], shade: 0.5 },
    // 2: +Y
    FaceDef { normal: (0, 1, 0), t1: (1, 0, 0), t2: (0, 0, 1), corners: [(-1, 1), (1, 1), (1, -1), (-1, -1)], shade: 0.8 },
    // 3: -Y
    FaceDef { normal: (0, -1, 0), t1: (1, 0, 0), t2: (0, 0, 1), corners: [(1, 1), (-1, 1), (-1, -1), (1, -1)], shade: 0.8 },
    // 4: +X
    FaceDef { normal: (1, 0, 0), t1: (0, 1, 0), t2: (0, 0, 1), corners: [(1, 1), (-1, 1), (-1, -1), (1, -1)], shade: 0.65 },
    // 5: -X
    FaceDef { normal: (-1, 0, 0), t1: (0, 1, 0), t2: (0, 0, 1), corners: [(-1, 1), (1, 1), (1, -1), (-1, -1)], shade: 0.65 },
];

/// Köşe gölgesi (0 = iki yan da dolu ... 3 = açık) çarpanları.
const AO_FACTOR: [f32; 4] = [0.48, 0.66, 0.83, 1.0];

#[inline]
fn is_water(b: u32) -> bool {
    b == 6 || (100..=106).contains(&b)
}

/// Yumuşak ışık + köşe gölgesi uygulanacak tam küp mü? (Su, yarım blok ve
/// ince/oyuk bloklar düz ışık alır.)
#[inline]
fn smooth_lit(b: u32) -> bool {
    !is_water(b) && !is_inset_block(b) && !(115..=117).contains(&b) && !(28..=32).contains(&b)
}

struct Mesher<'a> {
    input: &'a MeshInput,
    light: OnceCell<LightField>,
}

impl<'a> Mesher<'a> {
    #[inline]
    fn raw(&self, x: i32, y: i32, z: i32) -> u32 {
        self.input.nb.get(x, y, z)
    }

    #[inline]
    fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        self.raw(x, y, z) & 0xFF
    }

    #[inline]
    fn orient(&self, x: i32, y: i32, z: i32) -> u32 {
        (self.raw(x, y, z) >> 28) & 0xF
    }

    /// Işık ancak ilk görünür yüzde hesaplanır (tamamen kapalı chunk'ta hiç).
    #[inline]
    fn field(&self) -> &LightField {
        self.light.get_or_init(|| compute_light(&self.input.nb, &self.input.sky))
    }

    #[inline]
    fn levels(&self, x: i32, y: i32, z: i32) -> [f32; 4] {
        let l = self.field().get(x, y, z);
        [l[0] as f32, l[1] as f32, l[2] as f32, l[3] as f32]
    }

    /// Köşe gölgesine katılan dolu blok mu?
    #[inline]
    fn occludes(&self, x: i32, y: i32, z: i32) -> bool {
        light::opacity(self.raw(x, y, z)) >= light::OPAQUE
    }

    /// Yüzün dört köşesinin pişirilmiş ışığı (FACES köşe sırasıyla).
    fn face_light(&self, x: i32, y: i32, z: i32, face: usize, block: u32) -> [[u8; 4]; 4] {
        let f = &FACES[face];
        let (ox, oy, oz) = (x + f.normal.0, y + f.normal.1, z + f.normal.2);
        if !smooth_lit(block) {
            let l = light::bake(self.levels(ox, oy, oz), f.shade);
            return [l; 4];
        }
        let center = self.levels(ox, oy, oz);
        let mut out = [[0u8; 4]; 4];
        for (k, &(s1, s2)) in f.corners.iter().enumerate() {
            let e1 = (ox + f.t1.0 * s1, oy + f.t1.1 * s1, oz + f.t1.2 * s1);
            let e2 = (ox + f.t2.0 * s2, oy + f.t2.1 * s2, oz + f.t2.2 * s2);
            let cc = (e1.0 + f.t2.0 * s2, e1.1 + f.t2.1 * s2, e1.2 + f.t2.2 * s2);
            let o1 = self.occludes(e1.0, e1.1, e1.2);
            let o2 = self.occludes(e2.0, e2.1, e2.2);
            // iki yan da doluysa çapraz köşe görünmez (ışık sızmasın)
            let oc = (o1 && o2) || self.occludes(cc.0, cc.1, cc.2);
            let ao = if o1 && o2 { 0 } else { 3 - (o1 as usize + o2 as usize + oc as usize) };
            let mut sum = center;
            let mut n = 1.0;
            for (occ, p) in [(o1, e1), (o2, e2), (oc, cc)] {
                if !occ {
                    let l = self.levels(p.0, p.1, p.2);
                    for c in 0..4 {
                        sum[c] += l[c];
                    }
                    n += 1.0;
                }
            }
            let avg = [sum[0] / n, sum[1] / n, sum[2] / n, sum[3] / n];
            out[k] = light::bake(avg, f.shade * AO_FACTOR[ao]);
        }
        out
    }

    /// Yüz görünür mü? (Eski örücüyle aynı kurallar: yarım basamak, oyuk ve
    /// ince bloklar komşusuna bakmadan çizilir.)
    fn face_visible(&self, x: i32, y: i32, z: i32, face: usize, b: u32) -> bool {
        let f = &FACES[face];
        let n = self.block(x + f.normal.0, y + f.normal.1, z + f.normal.2);
        let open = is_transparent_to(b, n);
        match face {
            0 => open || (115..=117).contains(&b) || (44..=52).contains(&b) || b == 113 || b == 114,
            1 => open,
            2 | 3 => open || (118..=120).contains(&b) || (28..=32).contains(&b),
            _ => open || (28..=32).contains(&b),
        }
    }

    fn can_merge(b: u32) -> bool {
        !is_inset_block(b) && b != 7 && b != 40 && b != 41 && !is_orientable(b)
    }
}

pub fn worker_build_chunk_mesh(input: &MeshInput) -> ChunkMesh {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let mut transparent_indices = Vec::new();

    let (chunk_x, chunk_y, chunk_z) = input.chunk;
    let world_x = (chunk_x * 16) as f32;
    let world_y = (chunk_y * 16) as f32;
    let world_z = (chunk_z * 16) as f32;
    let m = Mesher { input, light: OnceCell::new() };
    let open_chest_local = input.open_chest_local;
    let is_open_chest = |x: i32, y: i32, z: i32| -> bool { open_chest_local == Some((x, y, z)) };
    let water_above = |x: i32, y: i32, z: i32| -> bool { is_water(m.block(x, y, z + 1)) };

    // Küp yüzleri: 0-3 yüzleri x boyunca, 4-5 yüzleri y boyunca birleştirilir.
    for face in 0..6usize {
        let along_y = face >= 4;
        for z in 0..16 {
            for row in 0..16 {
                let mut i = 0;
                while i < 16 {
                    let (x, y) = if along_y { (row, i) } else { (i, row) };
                    let b = m.block(x, y, z);
                    if b == 0 || is_custom_draw(b) || is_open_chest(x, y, z) || !m.face_visible(x, y, z, face, b) {
                        i += 1;
                        continue;
                    }
                    let wa = is_water(b) && water_above(x, y, z);
                    let light = m.face_light(x, y, z, face, b);
                    let uniform = light.iter().all(|l| *l == light[0]);
                    let mut w = 1;
                    if uniform && Mesher::can_merge(b) {
                        while i + w < 16 {
                            let (nx, ny) = if along_y { (row, i + w) } else { (i + w, row) };
                            if m.block(nx, ny, z) != b
                                || is_open_chest(nx, ny, z)
                                || !m.face_visible(nx, ny, z, face, b)
                                || (is_water(b) && wa != water_above(nx, ny, z))
                                || m.face_light(nx, ny, z, face, b) != light
                            {
                                break;
                            }
                            w += 1;
                        }
                    }
                    worker_add_face(
                        &mut vertices, &mut indices, &mut transparent_indices,
                        b, x as f32, y as f32, z as f32, w as f32, face as u8,
                        world_x, world_y, world_z, wa, light, m.orient(x, y, z),
                    );
                    i += w;
                }
            }
        }
    }

    // Özel çizimler: bitkiler (çapraz quad) ve kapılar
    for z in 0..16 {
        for y in 0..16 {
            for x in 0..16 {
                let b = m.block(x, y, z);
                if is_cross_quad(b) {
                    let light = light::bake(m.levels(x, y, z), 1.0);
                    worker_add_cross_quad(&mut vertices, &mut indices, b, x as f32, y as f32, z as f32, world_x, world_y, world_z, light, m.orient(x, y, z));
                } else if crate::blocks::is_door(b) {
                    // Animasyondaki kapı statik mesh'te gizlenir (dinamik panelde döner)
                    let hidden = match input.door_anim_local {
                        Some((dx, dy, dz)) => x == dx && y == dy && (z == dz || z == dz + 1),
                        None => false,
                    };
                    if !hidden {
                        worker_add_door(&mut vertices, &mut indices, b, m.orient(x, y, z), x as f32, y as f32, z as f32, world_x, world_y, world_z, m.levels(x, y, z));
                    }
                }
            }
        }
    }

    // AÇIK SANDIK: üstü açık oyuk model (kapağı dinamik mesh'te döner)
    if let Some((clx, cly, clz)) = open_chest_local {
        if (0..16).contains(&clx) && (0..16).contains(&cly) && (0..16).contains(&clz) && m.block(clx, cly, clz) == 39 {
            // Işığı som sandık hücresinden değil, üstündeki hava hücresinden örnekle
            worker_add_open_chest(&mut vertices, &mut indices, clx as f32, cly as f32, clz as f32, world_x, world_y, world_z, m.levels(clx, cly, clz + 1), m.orient(clx, cly, clz) & 3);
        }
    }

    // Işık hesaplandıysa merkez chunk'ın ışığı blok verisine geri yazılmak üzere döner
    let light = if input.force_light {
        Some(m.field().packed_center())
    } else {
        m.light.get().map(|f| f.packed_center())
    };
    ChunkMesh { vertices, indices, transparent_indices, light }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shafts_are_reserved_for_dynamic_draw() {
        assert!(is_custom_draw(crate::blocks::WOODEN_SHAFT_ID));
        assert!(is_custom_draw(crate::blocks::IRON_SHAFT_ID));
        assert!(!is_custom_draw(2));
    }

    #[test]
    fn gears_are_reserved_for_dynamic_draw() {
        assert!(is_custom_draw(crate::blocks::SMALL_WOODEN_GEAR_ID));
        assert!(is_custom_draw(crate::blocks::LARGE_WOODEN_GEAR_ID));
        assert!(is_custom_draw(crate::blocks::IRON_GEAR_ID));
        assert!(!is_custom_draw(2));
    }

    /// 27 chunk'ı tek bir desenle doldurur (yerel koordinatlar chunk içi).
    fn input_with(sky_open: bool, f: impl Fn(i32, i32, i32, i32, i32, i32) -> u32) -> MeshInput {
        let mut nb = Neighborhood::new();
        for dz in -1..=1 {
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let mut c = [0u32; 4096];
                    for z in 0..16 {
                        for y in 0..16 {
                            for x in 0..16 {
                                c[(z * 256 + y * 16 + x) as usize] = f(dx, dy, dz, x, y, z);
                            }
                        }
                    }
                    nb.set(dx, dy, dz, &c);
                }
            }
        }
        let sky = if sky_open { SkyMask::all_open() } else { SkyMask::all_closed() };
        MeshInput { chunk: (0, 0, 0), nb, sky, open_chest_local: None, door_anim_local: None, force_light: false }
    }

    /// Orta katmanda z=0'da taş zemin, gerisi hava.
    fn floor_world(dx: i32, dy: i32, dz: i32, x: i32, y: i32, z: i32) -> u32 {
        let _ = (dx, dy, x, y);
        if dz == 0 && z == 0 { 2 } else { 0 }
    }

    fn top_vertices(mesh: &ChunkMesh, z: f32) -> Vec<&Vertex> {
        mesh.vertices.iter().filter(|v| (v.pos[2] - z).abs() < 1e-4).collect()
    }

    #[test]
    fn open_floor_is_fully_daylit_and_merged() {
        let mesh = worker_build_chunk_mesh(&input_with(true, floor_world));
        let top = top_vertices(&mesh, 1.0);
        // 16 sıra × 1 birleşik dörtgen × 4 köşe
        assert_eq!(top.len(), 64, "üst yüzler sıra başına tek dörtgene birleşmeli");
        assert!(top.iter().all(|v| v.light[0] == 255), "açık gökyüzünde tam gündüz ışığı");
        let light = mesh.light.as_ref().expect("görünür yüz var → ışık hesaplandı");
        assert_eq!(light[(1 << 8) | (3 << 4) | 3] & 0x0F, 15, "zeminin üstündeki hava gündüz ışığı alır");
    }

    #[test]
    fn a_block_on_the_floor_darkens_the_corners_next_to_it() {
        let mesh = worker_build_chunk_mesh(&input_with(true, |dx, dy, dz, x, y, z| {
            if dz == 0 && (z == 0 || (dx, dy, x, y, z) == (0, 0, 8, 8, 1)) { 2 } else { 0 }
        }));
        let top = top_vertices(&mesh, 1.0);
        let at = |x: f32, y: f32| top.iter().filter(move |v| (v.pos[0] - x).abs() < 1e-4 && (v.pos[1] - y).abs() < 1e-4);
        // Bloğun dibindeki köşe (8,8) köşe gölgesi alır, uzaktaki köşe almaz
        assert!(at(8.0, 8.0).all(|v| v.light[0] < 230), "blok dibindeki köşe gölgeli");
        assert!(at(8.0, 8.0).count() > 0);
        assert!(at(2.0, 2.0).all(|v| v.light[0] == 255));
        // Bloğun +X yan yüzü yön gölgesi alır (üst yüzden daha karanlık; üst
        // yüzün aynı konumdaki köşeleri 255 kalır)
        let side: Vec<_> = mesh.vertices.iter().filter(|v| (v.pos[0] - 9.0).abs() < 1e-4 && v.pos[2] > 1.5).collect();
        assert!(side.iter().any(|v| v.light[0] == 255), "bloğun üst yüzü");
        assert!(side.iter().any(|v| v.light[0] > 120 && v.light[0] < 200), "yan yüz gölgeli: {:?}", side.iter().map(|v| v.light[0]).collect::<Vec<_>>());
    }

    #[test]
    fn glowstone_room_is_lit_warm_without_sky() {
        // Her yer taş; merkez chunk'ta 6×6×4'lük oda ve ortasında ışık taşı
        let mesh = worker_build_chunk_mesh(&input_with(false, |dx, dy, dz, x, y, z| {
            let room = (dx, dy, dz) == (0, 0, 0) && (5..11).contains(&x) && (5..11).contains(&y) && (4..8).contains(&z);
            if (dx, dy, dz, x, y, z) == (0, 0, 0, 8, 8, 4) {
                9
            } else if room {
                0
            } else {
                2
            }
        }));
        assert!(!mesh.vertices.is_empty());
        let floor = top_vertices(&mesh, 4.0);
        assert!(!floor.is_empty());
        for v in &floor {
            assert_eq!(v.light[0], 0, "kapalı odada gökyüzü ışığı yok");
            assert!(v.light[1] > 0 && v.light[1] >= v.light[2] && v.light[2] >= v.light[3], "sıcak renkli ışık: {:?}", v.light);
        }
    }

    #[test]
    fn buried_chunk_needs_no_light() {
        let mesh = worker_build_chunk_mesh(&input_with(false, |_, _, _, _, _, _| 2));
        assert!(mesh.vertices.is_empty());
        assert!(mesh.light.is_none(), "görünür yüz yoksa ışık hesaplanmaz");
        let mut forced = input_with(false, |_, _, _, _, _, _| 2);
        forced.force_light = true;
        assert!(worker_build_chunk_mesh(&forced).light.is_some());
    }

    #[test]
    fn mechanical_sources_and_blades_are_reserved_for_dynamic_draw() {
        assert!(is_custom_draw(crate::blocks::WATER_WHEEL_ID));
        assert!(is_custom_draw(crate::blocks::WINDMILL_HUB_ID));
        assert!(is_custom_draw(crate::blocks::WINDMILL_BLADE_ID));
        assert!(!is_custom_draw(2));
    }
}
