use crate::vulkan::types::Vertex;
use crate::blocks::{def, RenderType};

#[derive(Clone, Default)]
pub struct ChunkMesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub transparent_indices: Vec<u32>,
}

pub fn worker_add_face(
    vertices: &mut Vec<Vertex>, indices: &mut Vec<u32>, transparent_indices: &mut Vec<u32>,
    block_type: u32, fx: f32, fy: f32, fz: f32, w: f32, face_id: u8,
    world_x: f32, world_y: f32, world_z: f32,
    water_above: bool,
    face_light: (f32, f32),
    orient: u32,
) {
    // Doku no'su merkezi blok tablosundan yöne göre okunur (kütük ekseni,
    // sandık/fırın ön yüzü vb. — src/blocks.rs face_tex).
    let tex_id = crate::blocks::face_tex(block_type, orient, face_id) as f32;

    let base_u = tex_id * 100.0;
    let u_max = w;
    let v_max = 1.0;

    let dir_shade = match face_id {
        0 => 1.0, 2 | 3 => 0.8, 4 | 5 => 0.6, 1 => 0.4, _ => 1.0,
    };

    let sl = face_light.0 * dir_shade;
    let tl = face_light.1 * dir_shade;
    let light = sl + (tl * 16.0);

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
            vertices.push(Vertex { pos: [gx + ix0, gy + iy0, gz + z_top], tex_coord: [base_u + t_u0, t_v0], light });
            vertices.push(Vertex { pos: [gx + w - ix1, gy + iy0, gz + z_top], tex_coord: [base_u + t_u1, t_v0], light });
            vertices.push(Vertex { pos: [gx + w - ix1, gy + 1.0 - iy1, gz + z_top], tex_coord: [base_u + t_u1, t_v1], light });
            vertices.push(Vertex { pos: [gx + ix0, gy + 1.0 - iy1, gz + z_top], tex_coord: [base_u + t_u0, t_v1], light });
        },
        1 => { // Bottom
            vertices.push(Vertex { pos: [gx + ix0, gy + 1.0 - iy1, gz + z_bot], tex_coord: [base_u + t_u0, t_v0], light });
            vertices.push(Vertex { pos: [gx + w - ix1, gy + 1.0 - iy1, gz + z_bot], tex_coord: [base_u + t_u1, t_v0], light });
            vertices.push(Vertex { pos: [gx + w - ix1, gy + iy0, gz + z_bot], tex_coord: [base_u + t_u1, t_v1], light });
            vertices.push(Vertex { pos: [gx + ix0, gy + iy0, gz + z_bot], tex_coord: [base_u + t_u0, t_v1], light });
        },
        2 => { // +Y
            vertices.push(Vertex { pos: [gx + ix0, gy + 1.0 - iy1, gz + z_top], tex_coord: [base_u + t_u0, t_v0], light });
            vertices.push(Vertex { pos: [gx + w - ix1, gy + 1.0 - iy1, gz + z_top], tex_coord: [base_u + t_u1, t_v0], light });
            vertices.push(Vertex { pos: [gx + w - ix1, gy + 1.0 - iy1, gz + z_bot], tex_coord: [base_u + t_u1, t_v1], light });
            vertices.push(Vertex { pos: [gx + ix0, gy + 1.0 - iy1, gz + z_bot], tex_coord: [base_u + t_u0, t_v1], light });
        },
        3 => { // -Y
            vertices.push(Vertex { pos: [gx + w - ix1, gy + iy0, gz + z_top], tex_coord: [base_u + t_u0, t_v0], light });
            vertices.push(Vertex { pos: [gx + ix0, gy + iy0, gz + z_top], tex_coord: [base_u + t_u1, t_v0], light });
            vertices.push(Vertex { pos: [gx + ix0, gy + iy0, gz + z_bot], tex_coord: [base_u + t_u1, t_v1], light });
            vertices.push(Vertex { pos: [gx + w - ix1, gy + iy0, gz + z_bot], tex_coord: [base_u + t_u0, t_v1], light });
        },
        4 => { // +X
            vertices.push(Vertex { pos: [gx + 1.0 - ix1, gy + w - iy1, gz + z_top], tex_coord: [base_u + t_u0, t_v0], light });
            vertices.push(Vertex { pos: [gx + 1.0 - ix1, gy + iy0, gz + z_top], tex_coord: [base_u + t_u1, t_v0], light });
            vertices.push(Vertex { pos: [gx + 1.0 - ix1, gy + iy0, gz + z_bot], tex_coord: [base_u + t_u1, t_v1], light });
            vertices.push(Vertex { pos: [gx + 1.0 - ix1, gy + w - iy1, gz + z_bot], tex_coord: [base_u + t_u0, t_v1], light });
        },
        5 => { // -X
            vertices.push(Vertex { pos: [gx + ix0, gy + iy0, gz + z_top], tex_coord: [base_u + t_u0, t_v0], light });
            vertices.push(Vertex { pos: [gx + ix0, gy + w - iy1, gz + z_top], tex_coord: [base_u + t_u1, t_v0], light });
            vertices.push(Vertex { pos: [gx + ix0, gy + w - iy1, gz + z_bot], tex_coord: [base_u + t_u1, t_v1], light });
            vertices.push(Vertex { pos: [gx + ix0, gy + iy0, gz + z_bot], tex_coord: [base_u + t_u0, t_v1], light });
        },
        _ => {}
    }
    let target_indices = if block_type == 6 || (block_type >= 100 && block_type <= 106) || block_type == 15 {
        transparent_indices
    } else {
        indices
    };

    target_indices.push(start_idx);
    target_indices.push(start_idx + 1);
    target_indices.push(start_idx + 2);
    target_indices.push(start_idx + 2);
    target_indices.push(start_idx + 3);
    target_indices.push(start_idx);
}

pub fn worker_get_block(
    x: i32, y: i32, z: i32,
    center: &[u32; 4096],
    nx: Option<&[u32; 4096]>, px: Option<&[u32; 4096]>,
    ny: Option<&[u32; 4096]>, py: Option<&[u32; 4096]>,
    nz: Option<&[u32; 4096]>, pz: Option<&[u32; 4096]>,
) -> u32 {
    let mut data_ref = center;
    let mut lx = x;
    let mut ly = y;
    let mut lz = z;

    if lx < 0 { lx = 15; data_ref = match nx { Some(d) => d, None => return 0 }; }
    else if lx > 15 { lx = 0; data_ref = match px { Some(d) => d, None => return 0 }; }

    if ly < 0 { ly = 15; data_ref = match ny { Some(d) => d, None => return 0 }; }
    else if ly > 15 { ly = 0; data_ref = match py { Some(d) => d, None => return 0 }; }

    if lz < 0 { lz = 15; data_ref = match nz { Some(d) => d, None => return 0 }; }
    else if lz > 15 { lz = 0; data_ref = match pz { Some(d) => d, None => return 0 }; }

    let idx = (lz * 256) + (ly * 16) + lx;
    data_ref[idx as usize]
}

pub fn worker_get_block_type(
    x: i32, y: i32, z: i32,
    center: &[u32; 4096],
    nx: Option<&[u32; 4096]>, px: Option<&[u32; 4096]>,
    ny: Option<&[u32; 4096]>, py: Option<&[u32; 4096]>,
    nz: Option<&[u32; 4096]>, pz: Option<&[u32; 4096]>,
) -> u32 {
    let raw = worker_get_block(x, y, z, center, nx, px, ny, py, nz, pz);
    (raw & 0xFF) as u32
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
    face_light: (f32, f32),
    orient: u32,
) {
    // Bitki dokusu ve boyutları merkezi blok tablosundan (src/blocks.rs) okunur.
    // Ekinlerde doku, büyüme evresine (orient bitleri) göre kayar.
    let d = def(block_type);
    let tex_id = crate::blocks::cross_tex(block_type, orient) as f32;

    let base_u = tex_id * 100.0;
    let u_max = 1.0;
    let v_max = 1.0;
    let sl = face_light.0;
    let tl = face_light.1;
    let light = sl + (tl * 16.0);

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
    face_light: (f32, f32),
) {
    let tex = def(block_type).faces[0] as f32;
    let base_u = tex * 100.0;
    let (sl, tl) = face_light;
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
        let light = (sl * shade) + tl * 16.0;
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
    face_light: (f32, f32),
    orient: u32,
) {
    let gx = fx + world_x;
    let gy = fy + world_y;
    let gz = fz + world_z;
    let (sl, tl) = face_light;

    // quad: v0 = üst köşelerin doku V'si, v1 = alt köşelerin doku V'si
    let quad = |vertices: &mut Vec<Vertex>, indices: &mut Vec<u32>, p: [[f32; 3]; 4], tex: f32, v0: f32, v1: f32, shade: f32| {
        let base_u = tex * 100.0;
        let light = (sl * shade).min(15.0) + tl * 16.0;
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

pub fn worker_build_chunk_mesh(
    chunk_x: i32, chunk_y: i32, chunk_z: i32,
    center: [u32; 4096],
    nx: Option<[u32; 4096]>, px: Option<[u32; 4096]>,
    ny: Option<[u32; 4096]>, py: Option<[u32; 4096]>,
    nz: Option<[u32; 4096]>, pz: Option<[u32; 4096]>,
    open_chest_local: Option<(i32, i32, i32)>,
    door_anim_local: Option<(i32, i32, i32)>, // animasyondaki kapının ALT hücresi (üstüyle birlikte gizlenir)
) -> ChunkMesh {
    let mut vertices = Vec::new();
    let mut indices = Vec::new();
    let mut transparent_indices = Vec::new();

    let world_x = (chunk_x * 16) as f32;
    let world_y = (chunk_y * 16) as f32;
    let world_z = (chunk_z * 16) as f32;

    let nx_ref = nx.as_ref(); let px_ref = px.as_ref();
    let ny_ref = ny.as_ref(); let py_ref = py.as_ref();
    let nz_ref = nz.as_ref(); let pz_ref = pz.as_ref();

    let is_water_fn = |b: u32| -> bool { b == 6 || (b >= 100 && b <= 106) };
    let water_above_fn = |x: i32, y: i32, z: i32| -> bool {
        let above = worker_get_block_type(x, y, z + 1, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref);
        is_water_fn(above)
    };

    let get_light_level = |lx: i32, ly: i32, lz: i32| -> (f32, f32) {
        let raw = worker_get_block(lx, ly, lz, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref);
        let sunlight = ((raw >> 8) & 0xF) as f32;
        let torchlight = ((raw >> 12) & 0xF) as f32;
        (sunlight, torchlight)
    };

    // Blok yönü (bit 28-31): kütük ekseni, sandık ön yüzü, basamak yarımı...
    let get_orient = |lx: i32, ly: i32, lz: i32| -> u32 {
        (worker_get_block(lx, ly, lz, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref) >> 28) & 0xF
    };

    // Açık sandık: bu hücre normal küp döngülerinden hariç tutulur, ayrı oyuk model çizilir.
    let is_open_chest = |x: i32, y: i32, z: i32| -> bool { open_chest_local == Some((x, y, z)) };

    for z in 0..16 {
        for y in 0..16 {
            let mut x = 0;
            while x < 16 {
                let b = worker_get_block_type(x, y, z, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref);
                if b != 0 && !is_custom_draw(b) && !is_open_chest(x, y, z) &&(is_transparent_to(b, worker_get_block_type(x, y, z + 1, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref)) || (b >= 115 && b <= 117) || (b >= 44 && b <= 52) || b == 113 || b == 114) {
                    let mut w = 1;
                    let wa = is_water_fn(b) && water_above_fn(x, y, z);
                    let face_light = get_light_level(x, y, z + 1);
                    if !is_inset_block(b) && b != 7 && b != 40 && b != 41 && !is_orientable(b) {
                        while x + w < 16 && worker_get_block_type(x + w, y, z, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref) == b && (is_transparent_to(b, worker_get_block_type(x + w, y, z + 1, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref)) || (b >= 115 && b <= 117) || (b >= 44 && b <= 52) || b == 113 || b == 114) && (!is_water_fn(b) || wa == water_above_fn(x + w, y, z)) && get_light_level(x + w, y, z + 1) == face_light { w += 1; }
                    }
                    worker_add_face(&mut vertices, &mut indices, &mut transparent_indices, b, x as f32, y as f32, z as f32, w as f32, 0, world_x, world_y, world_z, wa, face_light, get_orient(x, y, z));
                    x += w;
                } else { x += 1; }
            }

            let mut x = 0;
            while x < 16 {
                let b = worker_get_block_type(x, y, z, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref);
                if b != 0 && !is_custom_draw(b) && !is_open_chest(x, y, z) &&is_transparent_to(b, worker_get_block_type(x, y, z - 1, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref)) {
                    let mut w = 1;
                    let wa = is_water_fn(b) && water_above_fn(x, y, z);
                    let face_light = get_light_level(x, y, z - 1);
                    if !is_inset_block(b) && b != 7 && b != 40 && b != 41 && !is_orientable(b) {
                        while x + w < 16 && worker_get_block_type(x + w, y, z, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref) == b && is_transparent_to(b, worker_get_block_type(x + w, y, z - 1, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref)) && (!is_water_fn(b) || wa == water_above_fn(x + w, y, z)) && get_light_level(x + w, y, z - 1) == face_light { w += 1; }
                    }
                    worker_add_face(&mut vertices, &mut indices, &mut transparent_indices, b, x as f32, y as f32, z as f32, w as f32, 1, world_x, world_y, world_z, wa, face_light, get_orient(x, y, z));
                    x += w;
                } else { x += 1; }
            }

            let mut x = 0;
            while x < 16 {
                let b = worker_get_block_type(x, y, z, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref);
                if b != 0 && !is_custom_draw(b) && !is_open_chest(x, y, z) &&(is_transparent_to(b, worker_get_block_type(x, y + 1, z, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref)) || (b >= 118 && b <= 120) || (b >= 28 && b <= 32)) {
                    let mut w = 1;
                    let wa = is_water_fn(b) && water_above_fn(x, y, z);
                    let face_light = get_light_level(x, y + 1, z);
                    if !is_inset_block(b) && b != 7 && b != 40 && b != 41 && !is_orientable(b) {
                        while x + w < 16 && worker_get_block_type(x + w, y, z, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref) == b && (is_transparent_to(b, worker_get_block_type(x + w, y + 1, z, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref)) || (b >= 118 && b <= 120) || (b >= 28 && b <= 32)) && (!is_water_fn(b) || wa == water_above_fn(x + w, y, z)) && get_light_level(x + w, y + 1, z) == face_light { w += 1; }
                    }
                    worker_add_face(&mut vertices, &mut indices, &mut transparent_indices, b, x as f32, y as f32, z as f32, w as f32, 2, world_x, world_y, world_z, wa, face_light, get_orient(x, y, z));
                    x += w;
                } else { x += 1; }
            }

            let mut x = 0;
            while x < 16 {
                let b = worker_get_block_type(x, y, z, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref);
                if b != 0 && !is_custom_draw(b) && !is_open_chest(x, y, z) &&(is_transparent_to(b, worker_get_block_type(x, y - 1, z, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref)) || (b >= 118 && b <= 120) || (b >= 28 && b <= 32)) {
                    let mut w = 1;
                    let wa = is_water_fn(b) && water_above_fn(x, y, z);
                    let face_light = get_light_level(x, y - 1, z);
                    if !is_inset_block(b) && b != 7 && b != 40 && b != 41 && !is_orientable(b) {
                        while x + w < 16 && worker_get_block_type(x + w, y, z, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref) == b && (is_transparent_to(b, worker_get_block_type(x + w, y - 1, z, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref)) || (b >= 118 && b <= 120) || (b >= 28 && b <= 32)) && (!is_water_fn(b) || wa == water_above_fn(x + w, y, z)) && get_light_level(x + w, y - 1, z) == face_light { w += 1; }
                    }
                    worker_add_face(&mut vertices, &mut indices, &mut transparent_indices, b, x as f32, y as f32, z as f32, w as f32, 3, world_x, world_y, world_z, wa, face_light, get_orient(x, y, z));
                    x += w;
                } else { x += 1; }
            }
        }
    }

    for z in 0..16 {
        for x in 0..16 {
            let mut y = 0;
            while y < 16 {
                let b = worker_get_block_type(x, y, z, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref);
                if b != 0 && !is_custom_draw(b) && !is_open_chest(x, y, z) &&(is_transparent_to(b, worker_get_block_type(x + 1, y, z, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref)) || (b >= 28 && b <= 32)) {
                    let mut w = 1;
                    let wa = is_water_fn(b) && water_above_fn(x, y, z);
                    let face_light = get_light_level(x + 1, y, z);
                    if !is_inset_block(b) && b != 7 && b != 40 && b != 41 && !is_orientable(b) {
                        while y + w < 16 && worker_get_block_type(x, y + w, z, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref) == b && (is_transparent_to(b, worker_get_block_type(x + 1, y + w, z, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref)) || (b >= 28 && b <= 32)) && (!is_water_fn(b) || wa == water_above_fn(x, y + w, z)) && get_light_level(x + 1, y + w, z) == face_light { w += 1; }
                    }
                    worker_add_face(&mut vertices, &mut indices, &mut transparent_indices, b as u32, x as f32, y as f32, z as f32, w as f32, 4, world_x, world_y, world_z, wa, face_light, get_orient(x, y, z));
                    y += w;
                } else { y += 1; }
            }

            let mut y = 0;
            while y < 16 {
                let b = worker_get_block_type(x, y, z, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref);
                if b != 0 && !is_custom_draw(b) && !is_open_chest(x, y, z) &&(is_transparent_to(b, worker_get_block_type(x - 1, y, z, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref)) || (b >= 28 && b <= 32)) {
                    let mut w = 1;
                    let wa = is_water_fn(b) && water_above_fn(x, y, z);
                    let face_light = get_light_level(x - 1, y, z);
                    if !is_inset_block(b) && b != 7 && b != 40 && b != 41 && !is_orientable(b) {
                        while y + w < 16 && worker_get_block_type(x, y + w, z, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref) == b && (is_transparent_to(b, worker_get_block_type(x - 1, y + w, z, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref)) || (b >= 28 && b <= 32)) && (!is_water_fn(b) || wa == water_above_fn(x, y + w, z)) && get_light_level(x - 1, y + w, z) == face_light { w += 1; }
                    }
                    worker_add_face(&mut vertices, &mut indices, &mut transparent_indices, b as u32, x as f32, y as f32, z as f32, w as f32, 5, world_x, world_y, world_z, wa, face_light, get_orient(x, y, z));
                    y += w;
                } else { y += 1; }
            }
        }
    }

    for z in 0..16 {
        for y in 0..16 {
            for x in 0..16 {
                let b = worker_get_block_type(x, y, z, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref);
                if is_cross_quad(b) {
                    let face_light = get_light_level(x, y, z);
                    worker_add_cross_quad(&mut vertices, &mut indices, b as u32, x as f32, y as f32, z as f32, world_x, world_y, world_z, face_light, get_orient(x, y, z));
                } else if crate::blocks::is_door(b) {
                    // Animasyondaki kapı statik mesh'te gizlenir (dinamik panelde döner)
                    let hidden = match door_anim_local {
                        Some((dx, dy, dz)) => x == dx && y == dy && (z == dz || z == dz + 1),
                        None => false,
                    };
                    if !hidden {
                        let face_light = get_light_level(x, y, z);
                        worker_add_door(&mut vertices, &mut indices, b, get_orient(x, y, z), x as f32, y as f32, z as f32, world_x, world_y, world_z, face_light);
                    }
                }
            }
        }
    }

    // AÇIK SANDIK: üstü açık oyuk model (kapağı app.rs dinamik mesh'inde döner)
    if let Some((clx, cly, clz)) = open_chest_local {
        if (0..16).contains(&clx) && (0..16).contains(&cly) && (0..16).contains(&clz)
            && worker_get_block_type(clx, cly, clz, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref) == 39
        {
            // Işığı som sandık hücresinden değil, üstündeki hava hücresinden örnekle (yoksa kapkara olur)
            let face_light = get_light_level(clx, cly, clz + 1);
            worker_add_open_chest(&mut vertices, &mut indices, clx as f32, cly as f32, clz as f32, world_x, world_y, world_z, face_light, get_orient(clx, cly, clz) & 3);
        }
    }

    ChunkMesh { vertices, indices, transparent_indices }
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

    #[test]
    fn mechanical_sources_and_blades_are_reserved_for_dynamic_draw() {
        assert!(is_custom_draw(crate::blocks::WATER_WHEEL_ID));
        assert!(is_custom_draw(crate::blocks::WINDMILL_HUB_ID));
        assert!(is_custom_draw(crate::blocks::WINDMILL_BLADE_ID));
        assert!(!is_custom_draw(2));
    }
}
