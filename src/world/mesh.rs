use crate::vulkan::types::Vertex;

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
    face_light: (f32, f32)
) {
    let tex_id = match block_type {
        1 => match face_id { 0 => 0, 1 => 2, _ => 3 }, // Çimen (Grass Dirt)
        2 => 1, // Taş (Stone)
        3 => 2, // Toprak (Dirt)
        4 => match face_id { 0 | 1 => 5, _ => 4 }, // Meşe Kütüğü
        5 => 6, // Kum (Sand)
        6 | 100..=106 => 7, // Su (Water)
        7 => 8, // Meşe Yaprağı
        8 => 9, // Cam (Glass)
        9 => 10, // Işık Taşı (Glowstone)
        10 => 11, // Çakıl (Gravel)
        11 => 12, // Kil (Clay)
        12 => 13, // Çamur (Mud)
        13 => 14, // Kireçtaşı (Limestone)
        14 => 15, // Kar (Snow)
        15 => 16, // Buz (Ice)
        16 => 17, // Kömür Cevheri (Coal Ore)
        17 => 18, // Bakır Cevheri (Copper Ore)
        18 => 19, // Demir Cevheri (Iron Ore)
        19 => 20, // Obsidyen (Obsidian)
        20 => 21, // Kerpiç Tuğla (Adobe Brick)
        21 => 22, // Kırık Taş (Cobblestone)
        22 => 23, // Yontulmuş Taş (Carved Stone)
        23 => 24, // Meşe Kalas (Oak Planks)
        24 => 25, // Çam Kalas (Pine Planks)
        25 => 26, // Huş Kalas (Birch Planks)
        26 => 27, // Çimen Bitkisi (Grass Plant)
        27 => 28, // Eğrelti Otu (Fern)
        28 => match face_id { 0 => 29, _ => 30 }, // Çalı (Bush)
        29 => match face_id { 0 => 31, _ => 32 }, // Meyveli Çalı
        30 => match face_id { 0 => 33, 1 => 35, _ => 34 }, // Kırmızı Mantar
        31 => match face_id { 0 => 36, 1 => 38, _ => 37 }, // Kahverengi Mantar
        32 => match face_id { 0 | 1 => 40, _ => 39 }, // Sazlık (Reeds)
        33 => match face_id { 0 | 1 => 42, _ => 41 }, // Çam Kütüğü
        34 => match face_id { 0 | 1 => 44, _ => 43 }, // Huş Kütüğü
        35 => match face_id { 0 | 1 => 45, _ => 46 }, // Saman Balyası
        36 => match face_id { 0 => 47, 1 => 49, _ => 48 }, // Kamp Ateşi
        37 => match face_id { 2 => 50, 0 | 1 => 52, _ => 51 }, // Kil Fırın
        38 => match face_id { 2 => 53, 0 | 1 => 55, _ => 54 }, // Kurutma Askısı
        39 => match face_id { 2 => 56, 0 | 1 => 58, _ => 57 }, // Sandık
        40 => 59, // Huş Yaprağı
        41 => 60, // Çam Yaprağı
        42 => 61, // Elma
        43 | 48 | 49 => 69, // Çakmak Taşı ve Keskin Çakmak Taşı
        44 => 70, // Çakıl Taşı
        45 | 50 | 51 | 52 => 71, // Çubuk ve kılıç taslakları
        46 => 72, // Bitki Halatı
        47 => 73, // Çakmak Taşı Kılıcı
        110 => 24, 111 => 25, 112 => 26,
        113 => 74, 114 => 75,
        115 => 24, 116 => 25, 117 => 26,
        118 => 24, 119 => 25, 120 => 26,
        _ => 0, // Varsayılan
    } as f32;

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
    let mut v_start = 0.0;
    if !water_above {
        if block_type >= 100 && block_type <= 106 {
            let level = block_type - 100;
            z_top = (level as f32 + 2.0) / 9.0;
        } else if block_type == 6 {
            z_top = 0.9;
        } else if block_type == 44 || (block_type >= 48 && block_type <= 52) || block_type == 113 || block_type == 114 {
            z_top = 0.0625; // 1 pixel height
        } else if block_type >= 115 && block_type <= 117 {
            z_top = 0.5; // Slab height
            v_start = 0.5;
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
        iy0 = 0.25; iy1 = 0.25; // Vertical Slab (half on Y axis)
    }

    let mut t_u0 = 0.0;
    let mut t_u1 = u_max;
    let mut t_v0 = v_start;
    let mut t_v1 = v_max;

    if block_type >= 118 && block_type <= 120 {
        if face_id == 0 || face_id == 1 {
            t_v0 = 0.25;
            t_v1 = 0.75;
        } else if face_id == 4 || face_id == 5 {
            t_u0 = 0.25;
            t_u1 = 0.75;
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
            vertices.push(Vertex { pos: [gx + ix0, gy + 1.0 - iy1, gz], tex_coord: [base_u + t_u0, t_v0], light });
            vertices.push(Vertex { pos: [gx + w - ix1, gy + 1.0 - iy1, gz], tex_coord: [base_u + t_u1, t_v0], light });
            vertices.push(Vertex { pos: [gx + w - ix1, gy + iy0, gz], tex_coord: [base_u + t_u1, t_v1], light });
            vertices.push(Vertex { pos: [gx + ix0, gy + iy0, gz], tex_coord: [base_u + t_u0, t_v1], light });
        },
        2 => { // +Y
            vertices.push(Vertex { pos: [gx + ix0, gy + 1.0 - iy1, gz + z_top], tex_coord: [base_u + t_u0, t_v0], light });
            vertices.push(Vertex { pos: [gx + w - ix1, gy + 1.0 - iy1, gz + z_top], tex_coord: [base_u + t_u1, t_v0], light });
            vertices.push(Vertex { pos: [gx + w - ix1, gy + 1.0 - iy1, gz], tex_coord: [base_u + t_u1, t_v1], light });
            vertices.push(Vertex { pos: [gx + ix0, gy + 1.0 - iy1, gz], tex_coord: [base_u + t_u0, t_v1], light });
        },
        3 => { // -Y
            vertices.push(Vertex { pos: [gx + w - ix1, gy + iy0, gz + z_top], tex_coord: [base_u + t_u0, t_v0], light });
            vertices.push(Vertex { pos: [gx + ix0, gy + iy0, gz + z_top], tex_coord: [base_u + t_u1, t_v0], light });
            vertices.push(Vertex { pos: [gx + ix0, gy + iy0, gz], tex_coord: [base_u + t_u1, t_v1], light });
            vertices.push(Vertex { pos: [gx + w - ix1, gy + iy0, gz], tex_coord: [base_u + t_u0, t_v1], light });
        },
        4 => { // +X
            vertices.push(Vertex { pos: [gx + 1.0 - ix1, gy + w - iy1, gz + z_top], tex_coord: [base_u + t_u0, t_v0], light });
            vertices.push(Vertex { pos: [gx + 1.0 - ix1, gy + iy0, gz + z_top], tex_coord: [base_u + t_u1, t_v0], light });
            vertices.push(Vertex { pos: [gx + 1.0 - ix1, gy + iy0, gz], tex_coord: [base_u + t_u1, t_v1], light });
            vertices.push(Vertex { pos: [gx + 1.0 - ix1, gy + w - iy1, gz], tex_coord: [base_u + t_u0, t_v1], light });
        },
        5 => { // -X
            vertices.push(Vertex { pos: [gx + ix0, gy + iy0, gz + z_top], tex_coord: [base_u + t_u0, t_v0], light });
            vertices.push(Vertex { pos: [gx + ix0, gy + w - iy1, gz + z_top], tex_coord: [base_u + t_u1, t_v0], light });
            vertices.push(Vertex { pos: [gx + ix0, gy + w - iy1, gz], tex_coord: [base_u + t_u1, t_v1], light });
            vertices.push(Vertex { pos: [gx + ix0, gy + iy0, gz], tex_coord: [base_u + t_u0, t_v1], light });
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

pub fn worker_add_cross_quad(
    vertices: &mut Vec<Vertex>, indices: &mut Vec<u32>,
    block_type: u32, fx: f32, fy: f32, fz: f32,
    world_x: f32, world_y: f32, world_z: f32,
    face_light: (f32, f32)
) {
    let tex_id = match block_type {
        26 => 27, // Uzun Çimen
        27 => 28, // Eğrelti Otu
        _ => 0,
    } as f32;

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

    // First diagonal: (0,0,0) to (1,1,1)
    vertices.push(Vertex { pos: [gx, gy, gz + 1.0], tex_coord: [base_u + 0.0, 0.0], light });
    vertices.push(Vertex { pos: [gx + 1.0, gy + 1.0, gz + 1.0], tex_coord: [base_u + u_max, 0.0], light });
    vertices.push(Vertex { pos: [gx + 1.0, gy + 1.0, gz], tex_coord: [base_u + u_max, v_max], light });
    vertices.push(Vertex { pos: [gx, gy, gz], tex_coord: [base_u + 0.0, v_max], light });

    // Second diagonal: (0,1,0) to (1,0,1)
    vertices.push(Vertex { pos: [gx, gy + 1.0, gz + 1.0], tex_coord: [base_u + 0.0, 0.0], light });
    vertices.push(Vertex { pos: [gx + 1.0, gy, gz + 1.0], tex_coord: [base_u + u_max, 0.0], light });
    vertices.push(Vertex { pos: [gx + 1.0, gy, gz], tex_coord: [base_u + u_max, v_max], light });
    vertices.push(Vertex { pos: [gx, gy + 1.0, gz], tex_coord: [base_u + 0.0, v_max], light });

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
    
    // Şeffaf olan (arkasını gösteren) bloklar listesi
    // 6..=106 (Su), 7, 40, 41 (Yapraklar), 8 (Cam), 15 (Buz), 26..=32 (Çimen, Eğrelti, Çalılar, Mantarlar, Sazlık), 36 (Kamp ateşi), 38 (Kurutma askısı), 42 (Elma), 44, 48..=52 (Craft Itemleri)
    if block == neighbor && (block == 15 || block == 8 || block == 7 || block == 40 || block == 41) { return false; } 
    if neighbor == 8 || neighbor == 7 || neighbor == 40 || neighbor == 41 || neighbor == 15 || (neighbor >= 26 && neighbor <= 32) || neighbor == 36 || neighbor == 38 || neighbor == 42 || neighbor == 44 || (neighbor >= 47 && neighbor <= 52) || neighbor == 113 || neighbor == 114 || (neighbor >= 115 && neighbor <= 120) { return true; }
    
    let is_block_water = block == 6 || (block >= 100 && block <= 106);
    let is_neighbor_water = neighbor == 6 || (neighbor >= 100 && neighbor <= 106);

    if !is_block_water && is_neighbor_water { return true; }
    
    if is_block_water && is_neighbor_water {
        let block_level = if block == 6 { 7 } else { block - 100 };
        let neighbor_level = if neighbor == 6 { 7 } else { neighbor - 100 };
        if block_level > neighbor_level { return true; }
    }
    
    false
}

#[inline]
fn is_inset_block(b: u32) -> bool {
    (b >= 28 && b <= 32) || b == 44 || (b >= 47 && b <= 52) || (b >= 113 && b <= 120)
}

pub fn worker_build_chunk_mesh(
    chunk_x: i32, chunk_y: i32, chunk_z: i32,
    center: [u32; 4096],
    nx: Option<[u32; 4096]>, px: Option<[u32; 4096]>,
    ny: Option<[u32; 4096]>, py: Option<[u32; 4096]>,
    nz: Option<[u32; 4096]>, pz: Option<[u32; 4096]>,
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

    for z in 0..16 {
        for y in 0..16 {
            let mut x = 0;
            while x < 16 {
                let b = worker_get_block_type(x, y, z, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref);
                if b != 0 && b != 26 && b != 27 && (is_transparent_to(b, worker_get_block_type(x, y, z + 1, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref)) || (b >= 115 && b <= 117) || (b >= 44 && b <= 52) || b == 113 || b == 114) {
                    let mut w = 1;
                    let wa = is_water_fn(b) && water_above_fn(x, y, z);
                    let face_light = get_light_level(x, y, z + 1);
                    if !is_inset_block(b) && b != 7 && b != 40 && b != 41 {
                        while x + w < 16 && worker_get_block_type(x + w, y, z, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref) == b && (is_transparent_to(b, worker_get_block_type(x + w, y, z + 1, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref)) || (b >= 115 && b <= 117) || (b >= 44 && b <= 52) || b == 113 || b == 114) && (!is_water_fn(b) || wa == water_above_fn(x + w, y, z)) { w += 1; }
                    }
                    worker_add_face(&mut vertices, &mut indices, &mut transparent_indices, b, x as f32, y as f32, z as f32, w as f32, 0, world_x, world_y, world_z, wa, face_light);
                    x += w;
                } else { x += 1; }
            }

            let mut x = 0;
            while x < 16 {
                let b = worker_get_block_type(x, y, z, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref);
                if b != 0 && b != 26 && b != 27 && is_transparent_to(b, worker_get_block_type(x, y, z - 1, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref)) {
                    let mut w = 1;
                    let wa = is_water_fn(b) && water_above_fn(x, y, z);
                    let face_light = get_light_level(x, y, z - 1);
                    if !is_inset_block(b) && b != 7 && b != 40 && b != 41 {
                        while x + w < 16 && worker_get_block_type(x + w, y, z, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref) == b && is_transparent_to(b, worker_get_block_type(x + w, y, z - 1, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref)) && (!is_water_fn(b) || wa == water_above_fn(x + w, y, z)) { w += 1; }
                    }
                    worker_add_face(&mut vertices, &mut indices, &mut transparent_indices, b, x as f32, y as f32, z as f32, w as f32, 1, world_x, world_y, world_z, wa, face_light);
                    x += w;
                } else { x += 1; }
            }

            let mut x = 0;
            while x < 16 {
                let b = worker_get_block_type(x, y, z, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref);
                if b != 0 && b != 26 && b != 27 && (is_transparent_to(b, worker_get_block_type(x, y + 1, z, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref)) || (b >= 118 && b <= 120) || (b >= 28 && b <= 32)) {
                    let mut w = 1;
                    let wa = is_water_fn(b) && water_above_fn(x, y, z);
                    let face_light = get_light_level(x, y + 1, z);
                    if !is_inset_block(b) && b != 7 && b != 40 && b != 41 {
                        while x + w < 16 && worker_get_block_type(x + w, y, z, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref) == b && (is_transparent_to(b, worker_get_block_type(x + w, y + 1, z, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref)) || (b >= 118 && b <= 120) || (b >= 28 && b <= 32)) && (!is_water_fn(b) || wa == water_above_fn(x + w, y, z)) { w += 1; }
                    }
                    worker_add_face(&mut vertices, &mut indices, &mut transparent_indices, b, x as f32, y as f32, z as f32, w as f32, 2, world_x, world_y, world_z, wa, face_light);
                    x += w;
                } else { x += 1; }
            }

            let mut x = 0;
            while x < 16 {
                let b = worker_get_block_type(x, y, z, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref);
                if b != 0 && b != 26 && b != 27 && (is_transparent_to(b, worker_get_block_type(x, y - 1, z, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref)) || (b >= 118 && b <= 120) || (b >= 28 && b <= 32)) {
                    let mut w = 1;
                    let wa = is_water_fn(b) && water_above_fn(x, y, z);
                    let face_light = get_light_level(x, y - 1, z);
                    if !is_inset_block(b) && b != 7 && b != 40 && b != 41 {
                        while x + w < 16 && worker_get_block_type(x + w, y, z, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref) == b && (is_transparent_to(b, worker_get_block_type(x + w, y - 1, z, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref)) || (b >= 118 && b <= 120) || (b >= 28 && b <= 32)) && (!is_water_fn(b) || wa == water_above_fn(x + w, y, z)) { w += 1; }
                    }
                    worker_add_face(&mut vertices, &mut indices, &mut transparent_indices, b, x as f32, y as f32, z as f32, w as f32, 3, world_x, world_y, world_z, wa, face_light);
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
                if b != 0 && b != 26 && b != 27 && (is_transparent_to(b, worker_get_block_type(x + 1, y, z, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref)) || (b >= 28 && b <= 32)) {
                    let mut w = 1;
                    let wa = is_water_fn(b) && water_above_fn(x, y, z);
                    let face_light = get_light_level(x + 1, y, z);
                    if !is_inset_block(b) && b != 7 && b != 40 && b != 41 {
                        while y + w < 16 && worker_get_block_type(x, y + w, z, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref) == b && (is_transparent_to(b, worker_get_block_type(x + 1, y + w, z, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref)) || (b >= 28 && b <= 32)) && (!is_water_fn(b) || wa == water_above_fn(x, y + w, z)) { w += 1; }
                    }
                    worker_add_face(&mut vertices, &mut indices, &mut transparent_indices, b as u32, x as f32, y as f32, z as f32, w as f32, 4, world_x, world_y, world_z, wa, face_light);
                    y += w;
                } else { y += 1; }
            }

            let mut y = 0;
            while y < 16 {
                let b = worker_get_block_type(x, y, z, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref);
                if b != 0 && b != 26 && b != 27 && (is_transparent_to(b, worker_get_block_type(x - 1, y, z, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref)) || (b >= 28 && b <= 32)) {
                    let mut w = 1;
                    let wa = is_water_fn(b) && water_above_fn(x, y, z);
                    let face_light = get_light_level(x - 1, y, z);
                    if !is_inset_block(b) && b != 7 && b != 40 && b != 41 {
                        while y + w < 16 && worker_get_block_type(x, y + w, z, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref) == b && (is_transparent_to(b, worker_get_block_type(x - 1, y + w, z, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref)) || (b >= 28 && b <= 32)) && (!is_water_fn(b) || wa == water_above_fn(x, y + w, z)) { w += 1; }
                    }
                    worker_add_face(&mut vertices, &mut indices, &mut transparent_indices, b as u32, x as f32, y as f32, z as f32, w as f32, 5, world_x, world_y, world_z, wa, face_light);
                    y += w;
                } else { y += 1; }
            }
        }
    }

    for z in 0..16 {
        for y in 0..16 {
            for x in 0..16 {
                let b = worker_get_block_type(x, y, z, &center, nx_ref, px_ref, ny_ref, py_ref, nz_ref, pz_ref);
                if b == 26 || b == 27 {
                    let face_light = get_light_level(x, y, z);
                    worker_add_cross_quad(&mut vertices, &mut indices, b as u32, x as f32, y as f32, z as f32, world_x, world_y, world_z, face_light);
                }
            }
        }
    }

    ChunkMesh { vertices, indices, transparent_indices }
}
