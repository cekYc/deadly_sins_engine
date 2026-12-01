// ============================================================================
//  AĞAÇLAR VE BİTKİ ÖRTÜSÜ
// ----------------------------------------------------------------------------
//  * Ağaç adayları jitter'lı TREE_CELL ızgarasında; biyom yoğunluğu ve türü
//    belirler. Her ağacın şekli konumunun hash'inden çıkar → komşu chunk'lar
//    aynı ağacı aynı biçimde çizer (dikişsiz).
//  * Türler: meşe, ulu meşe (dallı), huş, uzun huş, ladin, uzun ladin, savan
//    ağacı (eğri gövde, yayvan tepe), bataklık meşesi (sarkık yapraklı),
//    kızıl ağaç, kırmızı/kahverengi dev mantar, çalı ve devrik kütük.
//  * Zemin örtüsü biyoma göre: çimen öbekleri, eğrelti, mantar, meyveli çalı,
//    öbek öbek çiçek tarlaları (gelincik, papatya, karahindiba, lavanta,
//    peygamber çiçeği), çölde kaktüs ve kuru çalı, su kıyısında sazlık.
// ============================================================================

use crate::blocks::{CACTUS_ID, CORNFLOWER_ID, DAISY_ID, DANDELION_ID, DEAD_BUSH_ID, LAVENDER_ID, POPPY_ID};
use crate::world::caves;
use crate::world::terrain::feature_hash;
use crate::world::worldgen::{Biome, ChunkColumns, Column, WorldGen, SEA_LEVEL};

/// Ağaç adayı ızgarası: dünya TREE_CELL×TREE_CELL hücrelere bölünür; her
/// hücrede hash ile jitter'lanmış en fazla bir aday nokta olur.
pub const TREE_CELL: i32 = 5;
/// Hücre başına ağaç zarı eşiğinin üst sınırı (en yoğun biyom).
pub const TREE_MAX_CHANCE: u32 = 400;
/// Bir ağacın gövdesinden en fazla kaç blok yana taşabildiği.
pub const TREE_REACH: i32 = 7;

const OAK_LOG: u32 = 4;
const OAK_LEAVES: u32 = 7;
const SPRUCE_LOG: u32 = 33;
const BIRCH_LOG: u32 = 34;
const BIRCH_LEAVES: u32 = 40;
const SPRUCE_LEAVES: u32 = 41;
const CRIMSON_LOG: u32 = 139;
const CRIMSON_LEAVES: u32 = 140;
const MUSHROOM_STEM: u32 = 142;
const RED_CAP: u32 = 143;
const BROWN_CAP: u32 = 144;

/// Bir hücrenin aday noktası: (global_x, global_y, zar 0..999).
pub fn tree_candidate(seed: u32, cell_x: i32, cell_y: i32) -> (i32, i32, u32) {
    let h = feature_hash(seed, cell_x, cell_y, 0, 0xA6C3);
    let gx = cell_x * TREE_CELL + (h % TREE_CELL as u32) as i32;
    let gy = cell_y * TREE_CELL + ((h >> 8) % TREE_CELL as u32) as i32;
    let roll = (h >> 16) % 1000;
    (gx, gy, roll)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TreeKind {
    Oak,
    BigOak,
    Birch,
    TallBirch,
    Spruce,
    TallSpruce,
    Acacia,
    SwampOak,
    Crimson,
    RedMushroom,
    BrownMushroom,
    Bush,
    FallenLog(u32),
}

/// Biyoma göre ağaç yoğunluğu (‰) ve tür seçimi.
pub fn tree_choice(seed: u32, biome: Biome, x: i32, y: i32, roll: u32, z: i32) -> Option<TreeKind> {
    let chance = match biome {
        Biome::Forest => 360,
        Biome::BirchForest => 340,
        Biome::Taiga => 330,
        Biome::SnowyTaiga => 250,
        Biome::Swamp => 150,
        Biome::Savanna => 50,
        Biome::Plains => 28,
        Biome::Mountains => 55,
        Biome::SnowyTundra => 6,
        Biome::CrimsonForest => 400,
        Biome::MushroomForest => 260,
        _ => 0,
    };
    if roll >= chance || (biome == Biome::Mountains && z > 130) {
        return None;
    }
    let sub = feature_hash(seed, x, y, 0, 0x7E11) % 100;
    let kind = match biome {
        Biome::Forest => match sub {
            0..=57 => TreeKind::Oak,
            58..=67 => TreeKind::BigOak,
            68..=89 => TreeKind::Birch,
            90..=95 => TreeKind::Bush,
            _ => TreeKind::FallenLog(OAK_LOG),
        },
        Biome::BirchForest => match sub {
            0..=59 => TreeKind::Birch,
            60..=89 => TreeKind::TallBirch,
            90..=94 => TreeKind::Oak,
            _ => TreeKind::FallenLog(BIRCH_LOG),
        },
        Biome::Taiga => match sub {
            0..=59 => TreeKind::Spruce,
            60..=87 => TreeKind::TallSpruce,
            88..=91 => TreeKind::Bush,
            _ => TreeKind::FallenLog(SPRUCE_LOG),
        },
        Biome::SnowyTaiga => {
            if sub < 70 {
                TreeKind::Spruce
            } else {
                TreeKind::TallSpruce
            }
        }
        Biome::Swamp => {
            if sub < 85 {
                TreeKind::SwampOak
            } else {
                TreeKind::Bush
            }
        }
        Biome::Savanna => match sub {
            0..=74 => TreeKind::Acacia,
            75..=84 => TreeKind::Oak,
            _ => TreeKind::Bush,
        },
        Biome::Plains => match sub {
            0..=59 => TreeKind::Oak,
            60..=84 => TreeKind::BigOak,
            _ => TreeKind::Bush,
        },
        Biome::Mountains => {
            if sub < 80 {
                TreeKind::Spruce
            } else {
                TreeKind::TallSpruce
            }
        }
        Biome::SnowyTundra => TreeKind::Spruce,
        Biome::CrimsonForest => TreeKind::Crimson,
        Biome::MushroomForest => {
            if sub < 50 {
                TreeKind::RedMushroom
            } else {
                TreeKind::BrownMushroom
            }
        }
        _ => return None,
    };
    Some(kind)
}

/// Chunk'a güvenli yazım: yalnızca kendi sınırları içine.
struct Writer<'a> {
    data: &'a mut [u32; 4096],
    ox: i32,
    oy: i32,
    oz: i32,
}

impl Writer<'_> {
    #[inline]
    fn index(&self, x: i32, y: i32, z: i32) -> Option<usize> {
        let (lx, ly, lz) = (x - self.ox, y - self.oy, z - self.oz);
        if (0..16).contains(&lx) && (0..16).contains(&ly) && (0..16).contains(&lz) {
            Some(((lz << 8) | (ly << 4) | lx) as usize)
        } else {
            None
        }
    }

    #[inline]
    fn get(&self, x: i32, y: i32, z: i32) -> Option<u32> {
        self.index(x, y, z).map(|i| self.data[i] & 0xFF)
    }

    /// Hücre boş mu (hava ya da bitki)?
    #[inline]
    fn open(b: u32) -> bool {
        b == 0 || matches!(crate::blocks::def(b).render, crate::blocks::RenderType::Cross { .. })
    }

    #[inline]
    fn set(&mut self, i: usize, id: u32, orient: u32) {
        self.data[i] = (self.data[i] & 0x00FF_0000) | id | (15 << 24) | (orient << 28);
    }

    /// Gövde/dal: boşluğu, bitkiyi ve yaprağı ezer; araziyi ezmez.
    fn log(&mut self, x: i32, y: i32, z: i32, id: u32, orient: u32) {
        if let Some(i) = self.index(x, y, z) {
            let b = self.data[i] & 0xFF;
            if Self::open(b) || matches!(b, OAK_LEAVES | BIRCH_LEAVES | SPRUCE_LEAVES | CRIMSON_LEAVES) {
                self.set(i, id, orient);
            }
        }
    }

    /// Yaprak/şapka: yalnızca boşluğa ve bitkinin yerine.
    fn leaf(&mut self, x: i32, y: i32, z: i32, id: u32) {
        if let Some(i) = self.index(x, y, z) {
            if Self::open(self.data[i] & 0xFF) {
                self.set(i, id, 0);
            }
        }
    }
}

/// Hash'li küçük düzensizlik (−0.5..0.5).
#[inline]
fn jitter(seed: u32, x: i32, y: i32, z: i32, salt: u32) -> f64 {
    (feature_hash(seed, x, y, z, salt) % 1000) as f64 / 1000.0 - 0.5
}

/// Elipsoit yaprak kümesi; kenarları hash'le düzensiz.
#[allow(clippy::too_many_arguments)]
fn blob(w: &mut Writer, seed: u32, cx: f64, cy: f64, cz: f64, rx: f64, ry: f64, rz: f64, id: u32, ragged: f64) {
    let (x0, x1) = ((cx - rx).floor() as i32, (cx + rx).ceil() as i32);
    let (y0, y1) = ((cy - ry).floor() as i32, (cy + ry).ceil() as i32);
    let (z0, z1) = ((cz - rz).floor() as i32, (cz + rz).ceil() as i32);
    for z in z0..=z1 {
        for y in y0..=y1 {
            for x in x0..=x1 {
                let q = ((x as f64 - cx) / rx).powi(2) + ((y as f64 - cy) / ry).powi(2) + ((z as f64 - cz) / rz).powi(2);
                if q <= 1.0 + jitter(seed, x, y, z, 0xB10B) * ragged {
                    w.leaf(x, y, z, id);
                }
            }
        }
    }
}

/// Dal: (x0,y0,z0)'dan (x1,y1,z1)'e kütük dizisi (yatay ağırlıklıysa yatay yönlü).
fn branch(w: &mut Writer, from: (f64, f64, f64), to: (f64, f64, f64), id: u32) {
    let (dx, dy, dz) = (to.0 - from.0, to.1 - from.1, to.2 - from.2);
    let steps = dx.abs().max(dy.abs()).max(dz.abs()).ceil().max(1.0) as i32;
    let orient = if dz.abs() >= dx.abs().max(dy.abs()) {
        0
    } else if dx.abs() >= dy.abs() {
        1
    } else {
        2
    };
    for s in 0..=steps {
        let t = s as f64 / steps as f64;
        let (x, y, z) = (from.0 + dx * t, from.1 + dy * t, from.2 + dz * t);
        w.log(x.round() as i32, y.round() as i32, z.round() as i32, id, orient);
    }
}

/// Bir ağacı çizer. (x, y): gövde sütunu, z: zemin bloğu.
fn draw_tree(w: &mut Writer, seed: u32, kind: TreeKind, x: i32, y: i32, z: i32) {
    let h = feature_hash(seed, x, y, z, 0x7EE5);
    let r = |shift: u32, n: u32| ((h >> shift) % n) as i32;
    let (fx, fy) = (x as f64, y as f64);
    match kind {
        TreeKind::Oak => {
            let height = 4 + r(0, 3);
            for k in 1..=height {
                w.log(x, y, z + k, OAK_LOG, 0);
            }
            let top = (z + height) as f64;
            blob(w, seed, fx, fy, top - 0.5, 2.6, 2.6, 2.0, OAK_LEAVES, 0.35);
            blob(w, seed, fx, fy, top + 1.2, 1.4, 1.4, 1.0, OAK_LEAVES, 0.3);
        }
        TreeKind::BigOak => {
            let height = 7 + r(0, 4);
            for k in 1..=height {
                w.log(x, y, z + k, OAK_LOG, 0);
            }
            let top = (z + height) as f64;
            blob(w, seed, fx, fy, top + 0.5, 3.0, 3.0, 2.3, OAK_LEAVES, 0.4);
            let branches = 2 + r(4, 3);
            let a0 = (h >> 8) as f64 / 255.0 * std::f64::consts::TAU;
            for b in 0..branches {
                let a = a0 + b as f64 * std::f64::consts::TAU / branches as f64 + jitter(seed, x, y, b, 0xB2A) * 0.6;
                let start_z = z as f64 + height as f64 * (0.5 + 0.12 * b as f64).min(0.85);
                let len = 3.0 + (feature_hash(seed, x, y, b, 0xB2B) % 3) as f64;
                let end = (fx + a.cos() * len, fy + a.sin() * len, start_z + 1.5 + len * 0.4);
                branch(w, (fx, fy, start_z), end, OAK_LOG);
                blob(w, seed, end.0, end.1, end.2 + 0.6, 2.4, 2.4, 1.7, OAK_LEAVES, 0.4);
            }
        }
        TreeKind::Birch | TreeKind::TallBirch => {
            let height = if kind == TreeKind::Birch { 5 + r(0, 3) } else { 8 + r(0, 3) };
            for k in 1..=height {
                w.log(x, y, z + k, BIRCH_LOG, 0);
            }
            let top = (z + height) as f64;
            blob(w, seed, fx, fy, top - 1.0, 2.0, 2.0, 2.4, BIRCH_LEAVES, 0.35);
            blob(w, seed, fx, fy, top + 0.8, 1.2, 1.2, 1.2, BIRCH_LEAVES, 0.2);
        }
        TreeKind::Spruce | TreeKind::TallSpruce => {
            let tall = kind == TreeKind::TallSpruce;
            let height = if tall { 11 + r(0, 5) } else { 7 + r(0, 4) };
            for k in 1..=height {
                w.log(x, y, z + k, SPRUCE_LOG, 0);
            }
            // Katmanlı koni: alttan geniş, halkalar dönüşümlü dar/geniş
            let start = if tall { 4 + r(4, 2) } else { 2 + r(4, 2) };
            let max_r = if tall { 3.3 } else { 2.7 };
            let layers = height + 1 - start;
            for k in 0..=layers {
                let lz = z + start + k;
                let t = k as f64 / layers.max(1) as f64;
                let mut radius = max_r * (1.0 - t) + 0.6;
                if k % 2 == 1 {
                    radius -= 0.9;
                }
                let ri = radius.ceil() as i32;
                for dy in -ri..=ri {
                    for dx in -ri..=ri {
                        let d = ((dx * dx + dy * dy) as f64).sqrt();
                        if d <= radius + jitter(seed, x + dx, y + dy, lz, 0x5E5) * 0.5 && (dx, dy) != (0, 0) {
                            w.leaf(x + dx, y + dy, lz, SPRUCE_LEAVES);
                        }
                    }
                }
            }
            w.leaf(x, y, z + height + 1, SPRUCE_LEAVES);
            w.leaf(x, y, z + height + 2, SPRUCE_LEAVES);
        }
        TreeKind::Acacia => {
            // Eğri gövde: önce dik, sonra bir yöne yatarak
            let up = 2 + r(0, 2);
            let lean = 2 + r(2, 2);
            let dir = r(4, 4);
            let (sx, sy) = [(1, 0), (-1, 0), (0, 1), (0, -1)][dir as usize];
            for k in 1..=up {
                w.log(x, y, z + k, OAK_LOG, 0);
            }
            let (mut cx, mut cy, mut cz) = (x, y, z + up);
            for _ in 0..lean {
                cx += sx;
                cy += sy;
                cz += 1;
                w.log(cx, cy, cz, OAK_LOG, 0);
            }
            cz += 1;
            w.log(cx, cy, cz, OAK_LOG, 0);
            // Yayvan, ince tepe + küçük üst kat
            blob(w, seed, cx as f64, cy as f64, cz as f64 + 0.6, 3.6, 3.6, 0.9, OAK_LEAVES, 0.45);
            blob(w, seed, cx as f64, cy as f64, cz as f64 + 1.6, 2.0, 2.0, 0.7, OAK_LEAVES, 0.3);
        }
        TreeKind::SwampOak => {
            let height = 4 + r(0, 3);
            for k in 1..=height {
                w.log(x, y, z + k, OAK_LOG, 0);
            }
            let top = (z + height) as f64;
            blob(w, seed, fx, fy, top, 3.3, 3.3, 1.5, OAK_LEAVES, 0.4);
            // Kenarlardan sarkan yapraklar
            for k in 0..10u32 {
                let a = (feature_hash(seed, x, y, k as i32, 0x5A6) % 628) as f64 / 100.0;
                let (hx, hy) = ((fx + a.cos() * 3.2).round() as i32, (fy + a.sin() * 3.2).round() as i32);
                let len = 1 + (feature_hash(seed, x, y, k as i32, 0x5A7) % 3) as i32;
                for d in 0..len {
                    w.leaf(hx, hy, z + height - d, OAK_LEAVES);
                }
            }
        }
        TreeKind::Crimson => {
            let height = 6 + r(0, 3);
            for k in 1..=height {
                w.log(x, y, z + k, CRIMSON_LOG, 0);
            }
            let top = (z + height) as f64;
            blob(w, seed, fx, fy, top, 3.2, 3.2, 2.0, CRIMSON_LEAVES, 0.45);
            for k in 0..8u32 {
                let a = (feature_hash(seed, x, y, k as i32, 0xC21) % 628) as f64 / 100.0;
                let (hx, hy) = ((fx + a.cos() * 2.6).round() as i32, (fy + a.sin() * 2.6).round() as i32);
                let len = 1 + (feature_hash(seed, x, y, k as i32, 0xC22) % 3) as i32;
                for d in 0..len {
                    w.leaf(hx, hy, z + height - 2 - d, CRIMSON_LEAVES);
                }
            }
        }
        TreeKind::RedMushroom => {
            let height = 5 + r(0, 4);
            for k in 1..=height {
                w.log(x, y, z + k, MUSHROOM_STEM, 0);
            }
            // Kubbe şapka: yarım küre kabuğu + saçak
            let top = z + height;
            let rad = 3.0;
            for dz in -1..=3i32 {
                for dy in -3..=3i32 {
                    for dx in -3..=3i32 {
                        let d = ((dx * dx + dy * dy + (dz.max(0) * dz.max(0))) as f64).sqrt();
                        let shell = if dz < 0 { d >= rad - 0.5 && d <= rad + 0.3 } else { d >= rad - 1.0 && d <= rad + 0.3 };
                        if shell {
                            w.leaf(x + dx, y + dy, top + dz, RED_CAP);
                        }
                    }
                }
            }
        }
        TreeKind::BrownMushroom => {
            let height = 4 + r(0, 3);
            for k in 1..=height {
                w.log(x, y, z + k, MUSHROOM_STEM, 0);
            }
            let rad = 3 + r(2, 2);
            for dy in -rad..=rad {
                for dx in -rad..=rad {
                    if dx.abs() == rad && dy.abs() == rad {
                        continue; // köşeler kırpık
                    }
                    w.leaf(x + dx, y + dy, z + height + 1, BROWN_CAP);
                }
            }
        }
        TreeKind::Bush => {
            w.log(x, y, z + 1, OAK_LOG, 0);
            blob(w, seed, fx, fy, z as f64 + 1.4, 1.6, 1.6, 1.2, OAK_LEAVES, 0.4);
        }
        TreeKind::FallenLog(id) => {
            let len = 3 + r(0, 3);
            let along_x = r(3, 2) == 0;
            let orient = if along_x { 1 } else { 2 };
            for k in 0..len {
                let (lx, ly) = if along_x { (x + k, y) } else { (x, y + k) };
                w.log(lx, ly, z + 1, id, orient);
            }
        }
    }
}

/// Bir sütunun (chunk içi ya da dışı) zemin bilgisi: (sütun, arazi tepesi,
/// 3×3 komşulukta en alçak yüzey).
fn ground_info(wg: &WorldGen, cols: &ChunkColumns, tops: &[i32; 256], chunk: (i32, i32), x: i32, y: i32) -> (Column, i32, f32) {
    let (lx, ly) = (x - chunk.0 * 16, y - chunk.1 * 16);
    if (0..16).contains(&lx) && (0..16).contains(&ly) {
        let k = (ly * 16 + lx) as usize;
        (*cols.at(lx, ly), tops[k], cols.min_near_surface[k])
    } else {
        let col = wg.column(x, y);
        let top = wg.top_solid(&col, x, y);
        (col, top, caves::min_near_surface(wg, x, y))
    }
}

/// Zemin bloğu, ağaç ve bitkinin üstünde biteceği türden mi?
#[inline]
fn fertile(ground: u32) -> bool {
    crate::blocks::is_grass_block(ground) || ground == 14
}

/// Chunk'a düşen ağaçları çizer (komşu hücrelerdekiler dahil).
pub fn place_trees(
    wg: &WorldGen,
    seed: u32,
    cols: &ChunkColumns,
    tops: &[i32; 256],
    chunk: (i32, i32, i32),
    data: &mut [u32; 4096],
    surface_block: &dyn Fn(&Column, i32, i32, i32) -> u32,
) {
    let (cx, cy, cz) = chunk;
    let z0 = cz * 16;
    let (wx0, wx1) = (cx * 16 - TREE_REACH, cx * 16 + 15 + TREE_REACH);
    let (wy0, wy1) = (cy * 16 - TREE_REACH, cy * 16 + 15 + TREE_REACH);
    let mut w = Writer { data, ox: cx * 16, oy: cy * 16, oz: z0 };
    for cell_y in wy0.div_euclid(TREE_CELL)..=wy1.div_euclid(TREE_CELL) {
        for cell_x in wx0.div_euclid(TREE_CELL)..=wx1.div_euclid(TREE_CELL) {
            let (tx, ty, roll) = tree_candidate(seed, cell_x, cell_y);
            if tx < wx0 || tx > wx1 || ty < wy0 || ty > wy1 || roll >= TREE_MAX_CHANCE {
                continue;
            }
            // Ucuz ön eleme: biyom ve zar (sütun ham bilgisiyle)
            let raw_biome = wg.column_raw(tx, ty).biome;
            if tree_choice(seed, raw_biome, tx, ty, roll, 0).is_none() {
                continue;
            }
            let (col, top, near) = ground_info(wg, cols, tops, (cx, cy), tx, ty);
            // Ağaç bu chunk'ın z aralığına değmiyorsa atla (en yüksek ağaç ~18)
            if top + 20 < z0 || top > z0 + 14 {
                continue;
            }
            let Some(kind) = tree_choice(seed, col.biome, tx, ty, roll, top) else { continue };
            if top <= SEA_LEVEL || col.slope > 1.4 {
                continue;
            }
            if !fertile(surface_block(&col, tx, ty, top)) || caves::is_carved_at(wg, &col, near, tx, ty, top, top) {
                continue;
            }
            draw_tree(&mut w, seed, kind, tx, ty, top);
        }
    }
}

/// Zemin örtüsü: arazi tepesinin bir üstündeki bitkiler (yalnızca bu chunk).
pub fn place_ground_cover(
    wg: &WorldGen,
    seed: u32,
    cols: &ChunkColumns,
    tops: &[i32; 256],
    chunk: (i32, i32, i32),
    data: &mut [u32; 4096],
    surface_block: &dyn Fn(&Column, i32, i32, i32) -> u32,
) {
    let (cx, cy, cz) = chunk;
    let z0 = cz * 16;
    let mut w = Writer { data, ox: cx * 16, oy: cy * 16, oz: z0 };
    for ly in 0..16 {
        for lx in 0..16 {
            let k = (ly * 16 + lx) as usize;
            let top = tops[k];
            let pz = top + 1;
            if pz < z0 || pz > z0 + 15 || pz <= SEA_LEVEL {
                continue;
            }
            let col = cols.at(lx, ly);
            if col.slope > 1.5 {
                continue;
            }
            let (x, y) = (cx * 16 + lx, cy * 16 + ly);
            if w.get(x, y, pz) != Some(0) {
                continue;
            }
            let ground = surface_block(col, x, y, top);
            if caves::is_carved_at(wg, col, cols.min_near_surface[k], x, y, top, top) {
                continue;
            }
            let roll = feature_hash(seed, x, y, 0, 0xF10A) % 1000;
            let kind = feature_hash(seed, x, y, 1, 0xF10B) % 100;
            // Öbekler: çimen/çiçek tarlaları düşük frekanslı alanla kümelenir
            let patch = wg.patch(x, y, 7.0) * 0.5 + 0.5;
            let flower_field = wg.patch(x, y, 9.0);
            let near_water = col.river > 0.15 || cols.min_near_surface[k] < SEA_LEVEL as f32 + 0.5;
            let plant: Option<(u32, i32)> = if ground == 5 {
                // Kum: çölde kaktüs ve kuru çalı, kıyıda sazlık
                match col.biome {
                    Biome::Desert => {
                        if roll < 7 {
                            Some((CACTUS_ID, 1 + (kind % 3) as i32))
                        } else if roll < 22 {
                            Some((DEAD_BUSH_ID, 1))
                        } else {
                            None
                        }
                    }
                    _ if near_water && roll < 90 => Some((32, 1 + (kind % 3 == 0) as i32)),
                    _ => None,
                }
            } else if fertile(ground) && ground != 14 {
                match col.biome {
                    Biome::Plains | Biome::Savanna | Biome::Mountains | Biome::BirchForest | Biome::Forest => {
                        let grass_density = match col.biome {
                            Biome::Plains => 0.42,
                            Biome::Savanna => 0.5,
                            Biome::Mountains => 0.18,
                            Biome::BirchForest => 0.28,
                            _ => 0.22,
                        };
                        let flowers_here = flower_field > 0.42 && col.biome != Biome::Savanna;
                        let grass_cut = (patch.powf(1.3) * grass_density * 1000.0) as u32;
                        if flowers_here && roll < 300 {
                            // Tek türden çiçek öbeği (tür bölgeye göre)
                            let sel = ((wg.patch(x, y, 11.0) + 1.0) * 2.5) as u32;
                            let flower = match (sel, col.temp > 0.15) {
                                (0, _) => POPPY_ID,
                                (1, _) => DAISY_ID,
                                (2, _) => DANDELION_ID,
                                (3, true) => LAVENDER_ID,
                                _ => CORNFLOWER_ID,
                            };
                            Some((flower, 1))
                        } else if roll < grass_cut {
                            Some((if col.biome == Biome::Savanna && kind < 12 { 28 } else { 26 }, 1))
                        } else if col.biome == Biome::Savanna && roll >= 985 {
                            Some((DEAD_BUSH_ID, 1))
                        } else if matches!(col.biome, Biome::Forest | Biome::BirchForest) && (960..990).contains(&roll) {
                            Some((match kind % 4 {
                                0 => 27,
                                1 => 29,
                                2 => 30,
                                _ => 31,
                            }, 1))
                        } else if roll >= 995 {
                            Some((44, 1)) // çakıl taşı
                        } else {
                            None
                        }
                    }
                    Biome::Taiga => {
                        if roll < 160 {
                            Some((27, 1)) // eğrelti
                        } else if roll < 230 {
                            Some((26, 1))
                        } else if roll < 250 {
                            Some((29, 1)) // meyveli çalı
                        } else if roll < 270 {
                            Some((if kind < 50 { 31 } else { 30 }, 1))
                        } else {
                            None
                        }
                    }
                    Biome::Swamp => {
                        if near_water && roll < 160 {
                            Some((32, 1 + (kind % 2) as i32)) // sazlık
                        } else if roll < 300 {
                            Some((26, 1))
                        } else if roll < 340 {
                            Some((if kind < 50 { 30 } else { 31 }, 1))
                        } else if roll < 360 {
                            Some((CORNFLOWER_ID, 1))
                        } else {
                            None
                        }
                    }
                    Biome::CrimsonForest => {
                        if roll < 90 {
                            Some((30, 1))
                        } else if roll < 200 {
                            Some((27, 1))
                        } else {
                            None
                        }
                    }
                    Biome::MushroomForest => {
                        if roll < 260 {
                            Some((if kind < 55 { 31 } else { 30 }, 1))
                        } else {
                            None
                        }
                    }
                    Biome::River | Biome::Beach => {
                        if near_water && roll < 120 {
                            Some((32, 1 + (kind % 3 == 0) as i32))
                        } else if roll < 200 {
                            Some((26, 1))
                        } else {
                            None
                        }
                    }
                    _ => {
                        if roll < 120 {
                            Some((26, 1))
                        } else {
                            None
                        }
                    }
                }
            } else if ground == 14 && matches!(col.biome, Biome::SnowyTundra | Biome::SnowyTaiga) && roll < 8 {
                Some((DEAD_BUSH_ID, 1))
            } else {
                None
            };
            if let Some((id, height)) = plant {
                for d in 0..height {
                    if w.get(x, y, pz + d) == Some(0) {
                        if let Some(i) = w.index(x, y, pz + d) {
                            w.set(i, id, 0);
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tree_candidate_stays_in_cell() {
        for cy in -10..10 {
            for cx in -10..10 {
                let (gx, gy, roll) = tree_candidate(99, cx, cy);
                assert!(gx >= cx * TREE_CELL && gx < (cx + 1) * TREE_CELL, "x taştı");
                assert!(gy >= cy * TREE_CELL && gy < (cy + 1) * TREE_CELL, "y taştı");
                assert!(roll < 1000);
            }
        }
    }

    /// Her ağaç türü yanlara en fazla TREE_REACH taşar (komşu chunk penceresi yeter).
    #[test]
    fn every_tree_kind_fits_in_its_reach() {
        let kinds = [
            TreeKind::Oak,
            TreeKind::BigOak,
            TreeKind::Birch,
            TreeKind::TallBirch,
            TreeKind::Spruce,
            TreeKind::TallSpruce,
            TreeKind::Acacia,
            TreeKind::SwampOak,
            TreeKind::Crimson,
            TreeKind::RedMushroom,
            TreeKind::BrownMushroom,
            TreeKind::Bush,
            TreeKind::FallenLog(OAK_LOG),
        ];
        for kind in kinds {
            for s in 0..40u32 {
                // 3×3×2 chunk'lık tuvale (merkez sütun 24,24, zemin 8) çiz
                let mut placed = Vec::new();
                for cz in 0..2 {
                    for cy in 0..3 {
                        for cx in 0..3 {
                            let mut data = [0u32; 4096];
                            let mut w = Writer { data: &mut data, ox: cx * 16, oy: cy * 16, oz: cz * 16 };
                            draw_tree(&mut w, s * 7919, kind, 24, 24, 8);
                            for (i, &b) in data.iter().enumerate() {
                                if b & 0xFF != 0 {
                                    let (x, y, z) = (cx * 16 + (i & 15) as i32, cy * 16 + ((i >> 4) & 15) as i32, cz * 16 + (i >> 8) as i32);
                                    placed.push((x, y, z));
                                }
                            }
                        }
                    }
                }
                assert!(!placed.is_empty(), "{kind:?} hiçbir şey çizmedi");
                for (x, y, z) in placed {
                    assert!((x - 24).abs() <= TREE_REACH && (y - 24).abs() <= TREE_REACH, "{kind:?} taştı: ({x},{y})");
                    assert!(z > 8 && z <= 8 + 20, "{kind:?} yükseklik dışı: {z}");
                }
            }
        }
    }

    #[test]
    fn biomes_get_their_own_trees() {
        let seed = 5;
        let mut seen = std::collections::HashMap::<Biome, Vec<TreeKind>>::new();
        for i in 0..4000 {
            for b in [Biome::Taiga, Biome::Savanna, Biome::BirchForest, Biome::MushroomForest] {
                if let Some(k) = tree_choice(seed, b, i, -i, 0, 70) {
                    seen.entry(b).or_default().push(k);
                }
            }
        }
        assert!(seen[&Biome::Taiga].iter().all(|k| matches!(k, TreeKind::Spruce | TreeKind::TallSpruce | TreeKind::Bush | TreeKind::FallenLog(_))));
        assert!(seen[&Biome::Savanna].contains(&TreeKind::Acacia));
        assert!(seen[&Biome::BirchForest].contains(&TreeKind::TallBirch));
        assert!(seen[&Biome::MushroomForest].contains(&TreeKind::RedMushroom));
        assert!(tree_choice(seed, Biome::Desert, 1, 1, 0, 70).is_none());
        assert!(tree_choice(seed, Biome::Mountains, 1, 1, 0, 140).is_none(), "ağaç sınırının üstünde ağaç yok");
    }
}
