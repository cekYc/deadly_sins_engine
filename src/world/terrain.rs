use noise::NoiseFn;

use crate::world::worldgen::{chunk_columns, is_solid, world_gen, Biome, Column, DensityGrid, WorldGen, SEA_LEVEL};

// ---------------------------------------------------------------------------
// Deterministik özellik hash'i (ağaç/bitki/cevher/katman kayası yerleşimi).
// Eski `(x*31 ^ y*17) + seed` biçimi iki soruna yol açıyordu:
//  1. Desen çapraz çizgiler/sıralar halindeydi (zayıf karışım).
//  2. Seed yalnızca deseni kaydırıyordu — her dünyada aynı şekil görünüyordu.
// Bu fonksiyon seed'i her turda çarpım+kaydırma ile karıştırır (avalanche):
// seed'in 1 bit değişmesi bile tüm yerleşimi değiştirir.
#[inline]
pub fn feature_hash(seed: u32, x: i32, y: i32, z: i32, salt: u32) -> u32 {
    let mut h = seed.wrapping_add(0x9E37_79B9).wrapping_add(salt);
    h ^= x as u32;
    h = h.wrapping_mul(0x85EB_CA6B);
    h ^= h >> 13;
    h ^= y as u32;
    h = h.wrapping_mul(0xC2B2_AE35);
    h ^= h >> 13;
    h ^= z as u32;
    h = h.wrapping_mul(0x27D4_EB2F);
    h ^= h >> 16;
    h
}

// Ağaç adayı ızgarası: dünya TREE_CELL×TREE_CELL hücrelere bölünür; her hücrede
// hash ile jitter'lanmış EN FAZLA bir aday nokta olur. Böylece ağaçlar ne
// satır/sütun dizilir ne de dip dibe yığılır; hücre zarı (roll) biyom
// yoğunluğuyla karşılaştırılıp adayın gerçek ağaca dönüşmesine karar verilir.
pub const TREE_CELL: i32 = 5;

/// Bir hücrenin aday noktası: (global_x, global_y, zar 0..999).
pub fn tree_candidate(seed: u32, cell_x: i32, cell_y: i32) -> (i32, i32, u32) {
    let h = feature_hash(seed, cell_x, cell_y, 0, 0xA6C3);
    let gx = cell_x * TREE_CELL + (h % TREE_CELL as u32) as i32;
    let gy = cell_y * TREE_CELL + ((h >> 8) % TREE_CELL as u32) as i32;
    let roll = (h >> 16) % 1000;
    (gx, gy, roll)
}

/// Hücre başına ağaç zarı eşiği — en yoğun biyomun (kızıl orman) üst sınırı.
/// find_spawn temkinli tarama için de bunu kullanır.
pub const TREE_MAX_CHANCE: u32 = 420;

// ============================================================================
//  PROSEDÜREL YAPILAR (v0.2.4 "Keşif Çağı")
//  Yapılar ızgara hücrelerine deterministik yerleşir: her chunk, kendisiyle
//  kesişen yapıların yalnızca kendi sınırındaki bloklarını yazar — komşu
//  chunk'lar aynı hash'lerle aynı yapıyı üretir (dikişsiz).
// ============================================================================

/// Harita renk kodu: bir chunk sütununun kuşbakışı rengi (bkz. Biome::map_code).
/// 0 su, 1 sahil, 2 çayır, 3 orman, 4 çöl, 5 dağ/kar, 6 volkan, 7 kızıl orman,
/// 8 dev mantar ormanı, 9 tayga, 10 karlı tundra, 11 savan, 12 bataklık.
pub fn map_color(seed: u32, cx: i32, cy: i32) -> u8 {
    biome_at(seed, cx * 16 + 8, cy * 16 + 8).map_code()
}

pub const STRUCT_CELL: i32 = 96;  // yüzey yapıları (ev/kule/tapınak)
pub const MINE_CELL: i32 = 128;   // yeraltı yapıları (maden/mağara şehri)

/// Yüzey yapısı adayı: (origin_x, origin_y, tür: 0 ev, 1 kule, 2 tapınak).
pub fn surface_structure(seed: u32, cell_x: i32, cell_y: i32) -> Option<(i32, i32, u32)> {
    let h = feature_hash(seed, cell_x, cell_y, 0, 0x57C7);
    if h % 100 >= 28 { return None; } // hücrelerin ~%28'inde yapı
    let gx = cell_x * STRUCT_CELL + 16 + ((h >> 8) % (STRUCT_CELL as u32 - 32)) as i32;
    let gy = cell_y * STRUCT_CELL + 16 + ((h >> 16) % (STRUCT_CELL as u32 - 32)) as i32;
    Some((gx, gy, (h >> 24) % 3))
}

/// Yeraltı yapısı adayı: (origin_x, origin_y, z, tür: 0 maden, 1 mağara şehri).
pub fn underground_structure(seed: u32, cell_x: i32, cell_y: i32) -> Option<(i32, i32, i32, u32)> {
    let h = feature_hash(seed, cell_x, cell_y, 1, 0x0D1E);
    if h % 100 >= 40 { return None; }
    let gx = cell_x * MINE_CELL + 24 + ((h >> 8) % (MINE_CELL as u32 - 48)) as i32;
    let gy = cell_y * MINE_CELL + 24 + ((h >> 14) % (MINE_CELL as u32 - 48)) as i32;
    let gz = 14 + ((h >> 20) % 24) as i32; // z 14-37: maden derinliği
    let kind = if (h >> 28) % 4 == 0 { 1 } else { 0 }; // %25 mağara şehri
    Some((gx, gy, gz, kind))
}

/// Bu chunk'a düşen yapı bloklarını yaz. id 0 = oyuk (hava kaz).
/// Heat korunur, destek 15 verilir (yapılar çökmesin).
fn emit(data: &mut [u32; 4096], chunk: (i32, i32, i32), gx: i32, gy: i32, gz: i32, id: u32) {
    let lx = gx - chunk.0 * 16;
    let ly = gy - chunk.1 * 16;
    let lz = gz - chunk.2 * 16;
    if !(0..16).contains(&lx) || !(0..16).contains(&ly) || !(0..16).contains(&lz) {
        return;
    }
    let bi = ((lz * 256) + (ly * 16) + lx) as usize;
    let sup = if id != 0 { 15u32 << 24 } else { 0 };
    data[bi] = (data[bi] & 0x00FF_0000) | (id & 0xFF) | sup;
}

/// Ganimet sandığı: yön bit 3 = "içi ilk açılışta dolacak" bayrağı.
fn emit_loot_chest(data: &mut [u32; 4096], chunk: (i32, i32, i32), gx: i32, gy: i32, gz: i32) {
    emit(data, chunk, gx, gy, gz, 39);
    let lx = gx - chunk.0 * 16;
    let ly = gy - chunk.1 * 16;
    let lz = gz - chunk.2 * 16;
    if (0..16).contains(&lx) && (0..16).contains(&ly) && (0..16).contains(&lz) {
        let bi = ((lz * 256) + (ly * 16) + lx) as usize;
        data[bi] |= 8 << 28; // ganimet bayrağı (facing bitlerinin üstünde)
    }
}

/// Terk edilmiş ev: 7×7 kalas zemin, kırık taş duvarlar (hash ile yıkık), kapı boşluğu.
fn gen_house(data: &mut [u32; 4096], chunk: (i32, i32, i32), seed: u32, ox: i32, oy: i32, oz: i32) {
    for dy in -3..=3 {
        for dx in -3..=3 {
            emit(data, chunk, ox + dx, oy + dy, oz, 110); // zemin
            for dz in 1..=3 {
                let is_wall = dx.abs() == 3 || dy.abs() == 3;
                if is_wall {
                    // Kapı boşluğu (+X orta) + yıkık üst sıralar
                    let door = dx == 3 && dy.abs() <= 0 && dz <= 2;
                    let ruin = feature_hash(seed, ox + dx, oy + dy, oz + dz, 0x0EE5) % 100 < (dz as u32) * 18;
                    if !door && !ruin {
                        emit(data, chunk, ox + dx, oy + dy, oz + dz, 21);
                    } else {
                        emit(data, chunk, ox + dx, oy + dy, oz + dz, 0);
                    }
                } else {
                    emit(data, chunk, ox + dx, oy + dy, oz + dz, 0); // iç oyuk
                }
            }
        }
    }
    emit_loot_chest(data, chunk, ox - 2, oy - 2, oz + 1);
}

/// Kule: 5×5 yontulmuş taş, 9 blok yüksek, girişli, tepesinde sandık + ışık taşı.
fn gen_tower(data: &mut [u32; 4096], chunk: (i32, i32, i32), seed: u32, ox: i32, oy: i32, oz: i32) {
    for dz in 0..=9i32 {
        for dy in -2..=2i32 {
            for dx in -2..=2i32 {
                let is_wall = dx.abs() == 2 || dy.abs() == 2;
                if dz == 0 || dz == 7 {
                    emit(data, chunk, ox + dx, oy + dy, oz + dz, 22); // taban + üst platform
                } else if is_wall && dz <= 8 {
                    let door = dx == 2 && dy == 0 && dz <= 2;
                    // tepe mazgalları: hash ile diş diş
                    let crenel = dz == 8 && feature_hash(seed, ox + dx, oy + dy, dz, 0x70E4) % 2 == 0;
                    if !door && !crenel {
                        emit(data, chunk, ox + dx, oy + dy, oz + dz, 22);
                    } else {
                        emit(data, chunk, ox + dx, oy + dy, oz + dz, 0);
                    }
                } else if !is_wall {
                    emit(data, chunk, ox + dx, oy + dy, oz + dz, 0);
                }
            }
        }
    }
    emit_loot_chest(data, chunk, ox, oy + 1, oz + 8);
    emit(data, chunk, ox, oy, oz + 8, 9); // ışık taşı — kule geceleri parlar
}

/// Tapınak: 9×9 taş platform, sütunlu yontulmuş taş duvar, obsidyen köşeler, 2 sandık.
fn gen_temple(data: &mut [u32; 4096], chunk: (i32, i32, i32), seed: u32, ox: i32, oy: i32, oz: i32) {
    for dy in -4..=4 {
        for dx in -4..=4 {
            emit(data, chunk, ox + dx, oy + dy, oz, 2); // platform
            for dz in 1..=4 {
                let is_wall = dx.abs() == 4 || dy.abs() == 4;
                if is_wall {
                    let corner = dx.abs() == 4 && dy.abs() == 4;
                    let door = dx == 4 && dy.abs() <= 1 && dz <= 2;
                    let pillar = (dx.abs() == 4 && dy.rem_euclid(2) == 0) || (dy.abs() == 4 && dx.rem_euclid(2) == 0);
                    let ruin = feature_hash(seed, ox + dx, oy + dy, oz + dz, 0x7A91) % 100 < (dz as u32) * 10;
                    if corner && dz <= 4 {
                        emit(data, chunk, ox + dx, oy + dy, oz + dz, 19); // obsidyen köşe
                    } else if door || ruin || !pillar {
                        emit(data, chunk, ox + dx, oy + dy, oz + dz, 0);
                    } else {
                        emit(data, chunk, ox + dx, oy + dy, oz + dz, 22);
                    }
                } else {
                    emit(data, chunk, ox + dx, oy + dy, oz + dz, 0);
                }
            }
        }
    }
    emit_loot_chest(data, chunk, ox - 3, oy, oz + 1);
    emit_loot_chest(data, chunk, ox + 1, oy + 3, oz + 1);
}

/// Terk edilmiş maden: ahşap destekli tünel (2 yüksek), uçta ve ortada sandık.
fn gen_mine(data: &mut [u32; 4096], chunk: (i32, i32, i32), seed: u32, ox: i32, oy: i32, oz: i32) {
    let h = feature_hash(seed, ox, oy, oz, 0x0A11);
    let along_x = h % 2 == 0;
    let len = 24 + (h >> 4) as i32 % 12;
    for i in 0..len {
        let (cx, cy) = if along_x { (ox + i, oy) } else { (ox, oy + i) };
        // koridor oyuğu (3 geniş × 3 yüksek ortası, kenarlar 2 yüksek)
        for side in -1..=1 {
            let (wx, wy) = if along_x { (cx, cy + side) } else { (cx + side, cy) };
            emit(data, chunk, wx, wy, oz, 0);
            emit(data, chunk, wx, wy, oz + 1, 0);
            if side == 0 { emit(data, chunk, wx, wy, oz + 2, 0); }
        }
        // zemin döşemesi + her 4 blokta ahşap destek çerçevesi
        emit(data, chunk, cx, cy, oz - 1, 110);
        if i % 4 == 0 {
            let (px1, py1, px2, py2) = if along_x { (cx, cy - 1, cx, cy + 1) } else { (cx - 1, cy, cx + 1, cy) };
            emit(data, chunk, px1, py1, oz, 4);
            emit(data, chunk, px1, py1, oz + 1, 4);
            emit(data, chunk, px2, py2, oz, 4);
            emit(data, chunk, px2, py2, oz + 1, 4);
            emit(data, chunk, cx, cy, oz + 2, 110); // tavan kirişi
        }
    }
    let (ex, ey) = if along_x { (ox + len - 2, oy) } else { (ox, oy + len - 2) };
    let (mx, my) = if along_x { (ox + len / 2, oy + 1) } else { (ox + 1, oy + len / 2) };
    emit_loot_chest(data, chunk, ex, ey, oz);
    emit_loot_chest(data, chunk, mx, my, oz);
}

/// Mağara şehri: taş içine oyulmuş 3 oda + koridorlar, ışık taşları ve sandıklar.
fn gen_cave_city(data: &mut [u32; 4096], chunk: (i32, i32, i32), seed: u32, ox: i32, oy: i32, oz: i32) {
    let rooms = [(0i32, 0i32, 5i32, 4i32), (14, 3, 4, 3), (-13, -4, 4, 3)];
    for (ri, &(rx, ry, rw, rh)) in rooms.iter().enumerate() {
        let cx = ox + rx;
        let cy = oy + ry;
        for dy in -rw..=rw {
            for dx in -rw..=rw {
                emit(data, chunk, cx + dx, cy + dy, oz - 1, 22); // döşeme
                for dz in 0..rh {
                    emit(data, chunk, cx + dx, cy + dy, oz + dz, 0); // oyuk
                }
            }
        }
        emit(data, chunk, cx, cy, oz + rh - 1, 9); // tavan ışık taşı
        let ch = feature_hash(seed, cx, cy, ri as i32, 0xC17);
        emit_loot_chest(data, chunk, cx + (ch % 3) as i32 - 1, cy + rw - 1, oz);
    }
    // Koridorlar: merkezden yan odalara (x ekseni boyunca, 2 yüksek)
    for i in 5..=14 {
        for dz in 0..2 {
            emit(data, chunk, ox + i, oy + 3, oz + dz, 0);
            emit(data, chunk, ox - i + 1, oy - 4, oz + dz, 0);
        }
        if i <= 13 {
            emit(data, chunk, ox + i, oy + 3, oz - 1, 22);
            emit(data, chunk, ox - i + 1, oy - 4, oz - 1, 22);
        }
    }
}


// ============================================================================
//  CHUNK ÜRETİMİ (dünya üreticisi: src/world/worldgen.rs)
// ============================================================================

/// Yüzey katmanları için chunk tepesinin üstünde bakılan blok sayısı (en kalın
/// dolgu katmanı + 1).
const LOOKAHEAD: i32 = 9;

const STONE: u32 = 2;
const DIRT: u32 = 3;
const GRASS: u32 = 1;
const SAND: u32 = 5;
const WATER: u32 = 6;
const GRAVEL: u32 = 10;
const CLAY: u32 = 11;
const MUD: u32 = 12;
const SNOW: u32 = 14;
const ICE: u32 = 15;
const BASALT: u32 = 137;
const LAVA: u32 = 138;
const BEDROCK: u32 = 53;

/// Bir noktanın biyomu (F3 paneli, harita).
pub fn biome_at(seed: u32, x: i32, y: i32) -> Biome {
    world_gen(seed).column_raw(x, y).biome
}

// Yükseklik örnekleyici: sütunun arazi tepesi (en üst dolu blok; ağaç ve yapı
// hariç). Doğma noktası arama, yapı yerleşimi ve testler kullanır.
pub fn make_height_fn(seed: u32) -> impl Fn(i32, i32) -> i32 {
    let wg = world_gen(seed);
    move |gx, gy| {
        let c = wg.column_raw(gx, gy);
        wg.top_solid(&c, gx, gy)
    }
}

/// Üreticinin bir chunk sütunundaki her sütun için en üst katı bloğunun z'si.
/// Işık motoru, yüklü olmayan yüksekliklerin gökyüzünü kapatıp kapatmadığını
/// buradan tahmin eder.
pub fn column_tops(chunk_x: i32, chunk_y: i32, seed: u32) -> [i16; 256] {
    let wg = world_gen(seed);
    let tops = chunk_columns(&wg, chunk_x, chunk_y).tops(&wg);
    let mut out = [0i16; 256];
    for (o, &t) in out.iter_mut().zip(tops.iter()) {
        *o = t.clamp(-128, 383) as i16;
    }
    out
}

/// Kara yüzeyi biyoma göre: (üst blok, dolgu bloğu, dolgu kalınlığı).
fn land_layers(wg: &WorldGen, col: &Column, x: i32, y: i32, z: i32) -> (u32, u32, i32) {
    let steep = col.slope > 1.7;
    let snow_line = col.snowline() + wg.patch(x, y, 2.0) as f32 * 4.0;
    let snowy = z as f32 > snow_line;
    let (top, filler, depth) = match col.biome {
        Biome::Beach | Biome::River | Biome::Ocean | Biome::FrozenOcean | Biome::FrozenRiver => (SAND, SAND, 3),
        Biome::SnowyBeach => (SNOW, GRAVEL, 2),
        Biome::Desert => return (SAND, SAND, 3),
        Biome::Savanna => (crate::blocks::DRY_GRASS_ID, DIRT, 3),
        Biome::Taiga => {
            let p = wg.patch(x, y, 4.0);
            (if p > -0.15 { crate::blocks::PODZOL_ID } else { GRASS }, DIRT, 3)
        }
        Biome::SnowyTaiga | Biome::SnowyTundra => (SNOW, DIRT, 3),
        Biome::SnowyPeaks => (SNOW, STONE, 1),
        Biome::Mountains => {
            if z > 118 || steep {
                let gravel = wg.patch(x, y, 3.0) > 0.5;
                (if gravel { GRAVEL } else { STONE }, STONE, 1)
            } else {
                (GRASS, DIRT, 3)
            }
        }
        Biome::Volcano => (BASALT, BASALT, 5),
        Biome::Swamp => {
            let p = wg.patch(x, y, 1.0);
            (if p > 0.45 { MUD } else { GRASS }, DIRT, 3)
        }
        Biome::Plains | Biome::Forest | Biome::BirchForest | Biome::CrimsonForest | Biome::MushroomForest => {
            (GRASS, DIRT, 3)
        }
    };
    // Sarp yamaç: çıplak kaya (kar sınırının üstünde yine karla örtülü)
    let (top, filler, depth) = if steep && !matches!(col.biome, Biome::Volcano | Biome::SnowyPeaks) {
        (if wg.patch(x, y, 5.0) > 0.6 { GRAVEL } else { STONE }, STONE, 1)
    } else {
        (top, filler, depth)
    };
    if snowy && !matches!(col.biome, Biome::Volcano) {
        return (SNOW, if filler == SAND { SAND } else { filler }, depth);
    }
    (top, filler, depth)
}

/// Dolu bir hücrenin bloğu. `depth`: üstündeki ilk boşluktan beri kaçıncı
/// dolu blok (0 = yüzey), `water_above`: o boşluk su mu.
fn solid_block(wg: &WorldGen, col: &Column, x: i32, y: i32, z: i32, depth: i32, water_above: bool) -> u32 {
    if depth > 8 {
        return STONE;
    }
    if water_above {
        // Deniz, nehir ve göl tabanı
        if depth > 3 {
            return if col.biome == Biome::Desert && depth <= 7 { crate::blocks::SANDSTONE_ID } else { STONE };
        }
        let p = wg.patch(x, y, 1.0);
        return match col.biome {
            Biome::Swamp => {
                if depth == 0 {
                    if p > 0.2 { CLAY } else { MUD }
                } else {
                    DIRT
                }
            }
            Biome::River | Biome::FrozenRiver => {
                if p > 0.45 {
                    CLAY
                } else if p < -0.35 {
                    GRAVEL
                } else {
                    SAND
                }
            }
            Biome::FrozenOcean | Biome::SnowyBeach | Biome::SnowyTundra | Biome::SnowyTaiga => {
                if p > 0.3 { CLAY } else { GRAVEL }
            }
            Biome::Volcano => BASALT,
            _ if z < 48 => {
                if p > 0.35 { CLAY } else { GRAVEL }
            }
            _ => {
                if p > 0.55 {
                    CLAY
                } else if p < -0.45 {
                    GRAVEL
                } else {
                    SAND
                }
            }
        };
    }
    if col.biome == Biome::Volcano && depth <= 1 {
        // Krater gölü ve yüzey lav havuzları
        let crater = col.weird as f64 > crate::world::worldgen::WEIRD_CRATER;
        if crater || (wg.patch(x, y, 6.0) > 0.62 && col.slope < 1.2) {
            return LAVA;
        }
    }
    let (top, filler, filler_depth) = land_layers(wg, col, x, y, z);
    if depth == 0 {
        top
    } else if depth <= filler_depth {
        filler
    } else if col.biome == Biome::Desert && depth <= 7 {
        crate::blocks::SANDSTONE_ID
    } else {
        STONE
    }
}

/// Mağara bu hücreyi oyuyor mu? (yüzeye açılan girişler dahil)
fn cave_carves(wg: &WorldGen, col: &Column, x: i32, y: i32, z: i32, top: i32) -> bool {
    let cave_depth = top - z;
    if cave_depth < 0 {
        return false;
    }
    let cv = wg.cave.get([x as f64 * 0.05, y as f64 * 0.05, z as f64 * 0.05]);
    if col.surface < 67.0 {
        cave_depth >= 6 && cv > 0.3
    } else {
        (cave_depth >= 3 && cv > 0.3) || (cv > 0.5 && col.biome != Biome::Volcano)
    }
}

/// Ağaç yoğunluğu (‰) ve türü (gövde bloğu) — biyoma göre.
fn tree_kind(seed: u32, biome: Biome, gx: i32, gy: i32) -> (u32, u32) {
    let sub = feature_hash(seed, gx, gy, 0, 0x7E11) % 100;
    match biome {
        Biome::Forest => (340, if sub < 72 { 4 } else if sub < 94 { 34 } else { 33 }),
        Biome::BirchForest => (330, if sub < 86 { 34 } else { 4 }),
        Biome::Taiga => (300, if sub < 92 { 33 } else { 34 }),
        Biome::SnowyTaiga => (230, 33),
        Biome::Plains => (35, if sub < 85 { 4 } else { 34 }),
        Biome::Savanna => (40, 4),
        Biome::Swamp => (140, 4),
        Biome::Mountains => (60, 33),
        Biome::SnowyTundra => (6, 33),
        Biome::CrimsonForest => (420, 139),
        Biome::MushroomForest => (300, 142),
        _ => (0, 0),
    }
}

pub fn worker_generate_chunk(chunk_x: i32, chunk_y: i32, chunk_z: i32, seed: u32) -> [u32; 4096] {
    let wg = world_gen(seed);
    let cols = chunk_columns(&wg, chunk_x, chunk_y);
    let tops = cols.tops(&wg);
    let z0 = chunk_z * 16;
    let look_top = z0 + 15 + LOOKAHEAD;
    let mut data = [0u32; 4096];

    // 3B gürültü yalnızca bir sütunun belirsiz bandı bu aralığa değiyorsa gerekir
    let (mut band_lo, mut band_hi) = (i32::MAX, i32::MIN);
    for c in &cols.cols {
        let (lo, hi) = c.band();
        band_lo = band_lo.min(lo);
        band_hi = band_hi.max(hi);
    }
    let grid = (band_hi >= z0 && band_lo <= look_top).then(|| DensityGrid::new(&wg, chunk_x, chunk_y, z0, look_top));

    // === ARAZİ: yoğunluk + biyom yüzey katmanları + su ===
    for ly in 0..16i32 {
        for lx in 0..16i32 {
            let col = cols.at(lx, ly);
            let (gx, gy) = (chunk_x * 16 + lx, chunk_y * 16 + ly);
            let top = tops[(ly * 16 + lx) as usize];
            let (lo, hi) = col.band();
            let solid = |z: i32| -> bool {
                if z >= hi {
                    false
                } else if z <= lo {
                    true
                } else {
                    let g = grid.as_ref().expect("bant chunk'a değiyorsa ızgara var");
                    is_solid(col, z, g.noise(lx, ly, z))
                }
            };
            // Yukarıdan aşağı: üstteki ilk boşluktan beri kaçıncı dolu blok
            let mut depth: i32 = -1;
            let mut water_above = look_top < SEA_LEVEL;
            for z in (z0..=look_top).rev() {
                let s = solid(z);
                if s {
                    depth = if depth >= 0 { depth + 1 } else if z == look_top { LOOKAHEAD + 1 } else { 0 };
                } else {
                    depth = -1;
                    water_above = z <= SEA_LEVEL;
                }
                if z > z0 + 15 {
                    continue;
                }
                let block = if s {
                    solid_block(&wg, col, gx, gy, z, depth, water_above)
                } else if z <= SEA_LEVEL {
                    if z == SEA_LEVEL && col.biome != Biome::Swamp && col.freezes_at(SEA_LEVEL) { ICE } else { WATER }
                } else {
                    0
                };
                // Isı: yükseklikle soğur, derinlerde magma ısıtır (128 = 20 °C)
                let heat = (col.temp_at(z) as f64 * 0.75 + (top - z).max(0) as f64 * 0.01).clamp(-1.0, 1.0);
                let heat_val = ((heat * 127.0) + 128.0) as u32;
                let support = if block != 0 { 15u32 } else { 0 };
                let idx = (((z - z0) << 8) | (ly << 4) | lx) as usize;
                data[idx] = block | (heat_val << 16) | (support << 24);
            }
        }
    }

    // === KAYAÇ KATMANLARI, CEVHERLER VE MAĞARALAR ===
    for ly in 0..16i32 {
        for lx in 0..16i32 {
            let (gx, gy) = (chunk_x * 16 + lx, chunk_y * 16 + ly);
            let col = cols.at(lx, ly);
            let top = tops[(ly * 16 + lx) as usize];
            for lz in 0..16i32 {
                let gz = z0 + lz;
                let idx = ((lz << 8) | (ly << 4) | lx) as usize;
                let mut b = data[idx] & 0xFF;
                if b == 0 || b == WATER || b == ICE || b == LAVA {
                    continue;
                }
                if b == STONE {
                    if gz > 40 && gz < 60 {
                        let lime = wg.strata.get([gx as f64 * 0.02, gy as f64 * 0.02, gz as f64 * 0.2]);
                        if lime > 0.4 {
                            b = 13; // kireçtaşı
                        }
                    }
                    if gz < top - 2 {
                        let ore = feature_hash(seed, gx, gy, gz, 0x04E5) % 1000;
                        if ore < 4 && gz < 24 {
                            b = 19; // obsidyen (derin)
                        } else if ore < 12 {
                            b = 18; // demir
                        } else if ore < 26 {
                            b = 17; // bakır
                        } else if ore < 56 {
                            b = 16; // kömür
                        }
                    }
                }
                // Mağaralar: yüzeyin altında; su altında taban kalın kalır
                if cave_carves(&wg, col, gx, gy, gz, top) {
                    b = 0;
                }
                let keep = data[idx] & 0x00FF_0000;
                let support = if b != 0 { 15u32 << 24 } else { 0 };
                data[idx] = b | keep | support;
            }
        }
    }

    // === DÜNYA TABANI: kırılmaz lonsdaleit, üstünde pürüzlü geçiş ===
    const WORLD_BOTTOM: i32 = -128;
    if z0 <= WORLD_BOTTOM + 3 {
        for lz in 0..16i32 {
            let gz = z0 + lz;
            if gz > WORLD_BOTTOM + 3 {
                break;
            }
            for ly in 0..16i32 {
                for lx in 0..16i32 {
                    let (gx, gy) = (chunk_x * 16 + lx, chunk_y * 16 + ly);
                    let chance = match gz - WORLD_BOTTOM {
                        0 => 100,
                        1 => 70,
                        2 => 40,
                        _ => 15,
                    };
                    if gz <= WORLD_BOTTOM || feature_hash(seed, gx, gy, gz, 0x0BED) % 100 < chance {
                        let idx = ((lz << 8) | (ly << 4) | lx) as usize;
                        data[idx] = (data[idx] & 0x00FF_0000) | BEDROCK | (15 << 24);
                    }
                }
            }
        }
    }

    // === YÜZEY BİTKİLERİ (arazi tepesinin bir üstü) ===
    for ly in 0..16i32 {
        for lx in 0..16i32 {
            let col = cols.at(lx, ly);
            let top = tops[(ly * 16 + lx) as usize];
            let pz = top + 1;
            if pz < z0 || pz > z0 + 15 || pz <= SEA_LEVEL || col.slope > 1.4 {
                continue;
            }
            let (gx, gy) = (chunk_x * 16 + lx, chunk_y * 16 + ly);
            let ground = solid_block(&wg, col, gx, gy, top, 0, false);
            if !crate::blocks::is_grass_block(ground) || cave_carves(&wg, col, gx, gy, top, top) {
                continue;
            }
            let idx = (((pz - z0) << 8) | (ly << 4) | lx) as usize;
            if data[idx] & 0xFF != 0 {
                continue;
            }
            let patch = wg.patch(gx, gy, 7.0) * 0.5 + 0.5;
            let base = match col.biome {
                Biome::Plains | Biome::Savanna => 260.0,
                Biome::Forest | Biome::BirchForest | Biome::Swamp => 200.0,
                Biome::Taiga => 120.0,
                _ => 90.0,
            };
            let density = (patch.clamp(0.0, 1.0).powf(1.5) * base) as u32;
            if feature_hash(seed, gx, gy, 0, 0xF10A) % 1000 >= density {
                continue;
            }
            let kind = feature_hash(seed, gx, gy, 1, 0xF10B) % 100;
            let plant = if kind >= 95 {
                44 // çakıl taşı
            } else {
                match col.biome {
                    Biome::Forest | Biome::BirchForest | Biome::Swamp | Biome::Taiga | Biome::MushroomForest => {
                        if kind < 24 {
                            27 // eğrelti
                        } else if kind < 32 {
                            30 // kırmızı mantar
                        } else if kind < 40 {
                            31 // kahverengi mantar
                        } else if kind < 56 && col.biome != Biome::Taiga {
                            29 // meyveli çalı
                        } else if col.biome == Biome::Swamp && kind < 66 {
                            32 // sazlık
                        } else {
                            26 // uzun çimen
                        }
                    }
                    Biome::Savanna => {
                        if kind < 80 { 26 } else { 28 }
                    }
                    _ => {
                        if kind < 72 { 26 } else { 28 }
                    }
                }
            };
            data[idx] = (data[idx] & 0x00FF_0000) | plant;
        }
    }

    // === AĞAÇLAR: jitter'lı TREE_CELL ızgarasındaki adaylar (kanopi komşu
    // chunk'a taşabildiği için -5..+20 penceresi) ===
    let mut trees: Vec<(i32, i32, i32, u32)> = Vec::new();
    let (win_x0, win_x1) = (chunk_x * 16 - 5, chunk_x * 16 + 20);
    let (win_y0, win_y1) = (chunk_y * 16 - 5, chunk_y * 16 + 20);
    for cell_y in win_y0.div_euclid(TREE_CELL)..=win_y1.div_euclid(TREE_CELL) {
        for cell_x in win_x0.div_euclid(TREE_CELL)..=win_x1.div_euclid(TREE_CELL) {
            let (tgx, tgy, roll) = tree_candidate(seed, cell_x, cell_y);
            let (tx, ty) = (tgx - chunk_x * 16, tgy - chunk_y * 16);
            if !(-5..=20).contains(&tx) || !(-5..=20).contains(&ty) {
                continue;
            }
            let inside = (0..16).contains(&tx) && (0..16).contains(&ty);
            let raw = if inside { *cols.at(tx, ty) } else { wg.column_raw(tgx, tgy) };
            let (chance, kind) = tree_kind(seed, raw.biome, tgx, tgy);
            if roll >= chance {
                continue;
            }
            let col = if inside { raw } else { wg.column(tgx, tgy) };
            if col.slope > 1.4 {
                continue;
            }
            let tz = if inside { tops[(ty * 16 + tx) as usize] } else { wg.top_solid(&col, tgx, tgy) };
            if tz <= SEA_LEVEL || tz > 150 {
                continue;
            }
            let ground = solid_block(&wg, &col, tgx, tgy, tz, 0, false);
            if (!crate::blocks::is_grass_block(ground) && ground != SNOW) || cave_carves(&wg, &col, tgx, tgy, tz, tz) {
                continue;
            }
            // Kanopi bu chunk'ın z aralığına değmiyorsa atla
            if tz + 12 < z0 || tz > z0 + 15 {
                continue;
            }
            trees.push((tx, ty, tz, kind));
        }
    }
    draw_trees(&mut data, chunk_x, chunk_y, chunk_z, seed, &trees);

    // === PROSEDÜREL YAPILAR: chunk'la kesişenleri uygula ===
    let height_at = |x: i32, y: i32| -> i32 {
        let c = wg.column_raw(x, y);
        wg.top_solid(&c, x, y)
    };
    let chunk = (chunk_x, chunk_y, chunk_z);
    // Yüzey yapıları (en geniş yapı yarıçapı ~5 → ±12 pay)
    let sx0 = (chunk_x * 16 - 12).div_euclid(STRUCT_CELL);
    let sx1 = (chunk_x * 16 + 28).div_euclid(STRUCT_CELL);
    let sy0 = (chunk_y * 16 - 12).div_euclid(STRUCT_CELL);
    let sy1 = (chunk_y * 16 + 28).div_euclid(STRUCT_CELL);
    for scy in sy0..=sy1 {
        for scx in sx0..=sx1 {
            if let Some((gx, gy, kind)) = surface_structure(seed, scx, scy) {
                if let Some(ez) = structure_ground(gx, gy, &height_at) {
                    match kind {
                        0 => gen_house(&mut data, chunk, seed, gx, gy, ez + 1),
                        1 => gen_tower(&mut data, chunk, seed, gx, gy, ez + 1),
                        _ => gen_temple(&mut data, chunk, seed, gx, gy, ez + 1),
                    }
                }
            }
        }
    }
    // Yeraltı yapıları (maden tüneli 36'ya kadar uzar → ±40 pay)
    let ux0 = (chunk_x * 16 - 40).div_euclid(MINE_CELL);
    let ux1 = (chunk_x * 16 + 56).div_euclid(MINE_CELL);
    let uy0 = (chunk_y * 16 - 40).div_euclid(MINE_CELL);
    let uy1 = (chunk_y * 16 + 56).div_euclid(MINE_CELL);
    for scy in uy0..=uy1 {
        for scx in ux0..=ux1 {
            if let Some((gx, gy, gz, kind)) = underground_structure(seed, scx, scy) {
                if gz > height_at(gx, gy) - 8 {
                    continue; // yüzeye çok yakınsa kurulmaz
                }
                match kind {
                    0 => gen_mine(&mut data, chunk, seed, gx, gy, gz),
                    _ => gen_cave_city(&mut data, chunk, seed, gx, gy, gz),
                }
            }
        }
    }

    // İlk ışık tahmini: arazi tepesinin üstü gündüz ışığı. Asıl ışık chunk
    // örülürken ışık motorunca hesaplanıp buraya yazılır (app/lighting.rs).
    for ly in 0..16i32 {
        for lx in 0..16i32 {
            let top = tops[(ly * 16 + lx) as usize];
            for lz in 0..16i32 {
                if z0 + lz <= top {
                    continue;
                }
                let idx = ((lz << 8) | (ly << 4) | lx) as usize;
                if crate::blocks::light_transparent(data[idx] & 0xFF) {
                    data[idx] = (data[idx] & 0xFFFF_F0FF) | (15 << 8);
                }
            }
        }
    }

    data
}

/// Yüzey yapısının zemin yüksekliği: kuru ve yeterince düz değilse `None`.
pub fn structure_ground(gx: i32, gy: i32, height_at: &impl Fn(i32, i32) -> i32) -> Option<i32> {
    let ez = height_at(gx, gy);
    if ez < 68 || ez > 130 {
        return None; // denizde/sarp zirvede kurulmaz
    }
    // Araziye uyum: çevre yükseklik farkı büyükse (yamaç) vazgeç
    let spread = (height_at(gx + 4, gy) - ez)
        .abs()
        .max((height_at(gx - 4, gy) - ez).abs())
        .max((height_at(gx, gy + 4) - ez).abs())
        .max((height_at(gx, gy - 4) - ez).abs());
    (spread <= 4).then_some(ez)
}

/// Ağaçları çizer (tx, ty chunk-yerel; tz gövdenin bastığı zemin).
fn draw_trees(data: &mut [u32; 4096], chunk_x: i32, chunk_y: i32, chunk_z: i32, seed: u32, trees: &[(i32, i32, i32, u32)]) {
    for &(tx, ty, tz, tree_type) in trees {
        let trunk_height = match tree_type {
            33 => 8,  // Çam
            34 => 7,  // Huş
            139 => 7, // Kızıl Kütük
            142 => 5, // Dev Mantar sapı
            _ => 5,   // Meşe
        };

        // Gövde
        for h in 1..=trunk_height {
            let global_z = tz + h;
            if global_z >= chunk_z * 16 && global_z < (chunk_z + 1) * 16 && (0..16).contains(&tx) && (0..16).contains(&ty) {
                let local_z = global_z - chunk_z * 16;
                let block_index = (local_z * 256) + (ty * 16) + tx;
                let current = data[block_index as usize];
                data[block_index as usize] = (current & 0xF0FF_FF00) | (tree_type & 0xFF) | (15 << 24);
            }
        }

        // DEV MANTAR ŞAPKASI: yaprak yerine iki katlı blok şapka
        if tree_type == 142 {
            let gtx = chunk_x * 16 + tx;
            let gty = chunk_y * 16 + ty;
            let cap = if feature_hash(seed, gtx, gty, 0, 0x0CAB) % 2 == 0 { 143 } else { 144 };
            for (dz, radius) in [(trunk_height + 1, 2i32), (trunk_height + 2, 1i32)] {
                let lz = tz + dz;
                if lz >= chunk_z * 16 && lz < (chunk_z + 1) * 16 {
                    let local_z = lz - chunk_z * 16;
                    for ly in ty - radius..=ty + radius {
                        for lx in tx - radius..=tx + radius {
                            if radius > 1 && (lx - tx).abs() == radius && (ly - ty).abs() == radius {
                                continue;
                            }
                            if (0..16).contains(&lx) && (0..16).contains(&ly) {
                                let bi = (local_z * 256) + (ly * 16) + lx;
                                if data[bi as usize] & 0xFF == 0 {
                                    data[bi as usize] = (data[bi as usize] & 0xF0FF_FF00) | cap | (15 << 24);
                                }
                            }
                        }
                    }
                }
            }
            continue;
        }

        // Yapraklar
        let leaf_start_z = tz + 3;
        let leaf_end_z = tz + trunk_height + 2;
        for lz in leaf_start_z..=leaf_end_z {
            if lz < chunk_z * 16 || lz >= (chunk_z + 1) * 16 {
                continue;
            }
            let local_z = lz - chunk_z * 16;
            let mut radius = 2;
            if tree_type == 33 {
                radius = 1 + (leaf_end_z - lz) / 2; // çam: konik
            } else if lz >= leaf_end_z - 1 {
                radius = 1;
            }
            for ly in ty - radius..=ty + radius {
                for lx in tx - radius..=tx + radius {
                    if lx == tx && ly == ty && lz <= tz + trunk_height {
                        continue; // gövde
                    }
                    if tree_type != 33 {
                        if (lx - tx).abs() == radius && (ly - ty).abs() == radius && (lz >= leaf_end_z - 1 || lz == leaf_start_z) {
                            continue;
                        }
                    } else if (lx - tx).abs() == radius && (ly - ty).abs() == radius && radius > 1 {
                        continue;
                    }
                    if (0..16).contains(&lx) && (0..16).contains(&ly) {
                        let leaf_type = match tree_type {
                            33 => 41,   // Çam Yaprağı
                            34 => 40,   // Huş Yaprağı
                            139 => 140, // Kızıl Yaprak
                            _ => 7,     // Meşe Yaprağı
                        };
                        let block_index = (local_z * 256) + (ly * 16) + lx;
                        let current = data[block_index as usize];
                        if current & 0xFF == 0 {
                            data[block_index as usize] = (current & 0xF0FF_FF00) | leaf_type | (15 << 24);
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

    /// Aynı seed aynı chunk'ı üretmeli (kayıtlı dünyaya dönüş tutarlılığı).
    #[test]
    fn chunk_gen_deterministic() {
        let a = worker_generate_chunk(0, 0, 4, 12345);
        let b = worker_generate_chunk(0, 0, 4, 12345);
        assert!(a.iter().eq(b.iter()), "aynı seed farklı chunk üretti");
    }

    /// Farklı seed'ler bambaşka bir dünya üretmeli.
    #[test]
    fn chunk_gen_seed_sensitive() {
        let h1 = make_height_fn(12345);
        let h2 = make_height_fn(12346);
        let diff = (0..64).filter(|&i| h1(i * 40, -i * 23) != h2(i * 40, -i * 23)).count();
        assert!(diff > 40, "seed+1 neredeyse aynı yükseklikleri üretti ({diff}/64)");
    }

    /// feature_hash: seed'in 1 birim değişmesi çıktıyı hep değiştirmeli (avalanche).
    #[test]
    fn feature_hash_avalanche() {
        let mut changed = 0;
        for i in 0..100 {
            if feature_hash(7, i, -i, 3, 1) != feature_hash(8, i, -i, 3, 1) {
                changed += 1;
            }
        }
        assert!(changed >= 99, "seed değişimi hash'i etkilemedi ({changed}/100)");
    }

    /// Ağaç adayı kendi ızgara hücresinin içinde kalmalı (jitter taşmasın).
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

    /// Chunk'ın arazisi üretici tepesiyle tutarlı: tepe dolu, üstü (bitki ve
    /// ağaç dışında) dolu değil; deniz seviyesinin altındaki boşluklar su.
    #[test]
    fn chunk_terrain_matches_column_tops() {
        let seed = 424242;
        let wg = world_gen(seed);
        for (cx, cy) in [(0, 0), (5, -3), (-9, 12), (20, 20)] {
            let tops = column_tops(cx, cy, seed);
            for i in [0usize, 37, 128, 255] {
                let t = tops[i] as i32;
                let cz = t.div_euclid(16);
                let data = worker_generate_chunk(cx, cy, cz, seed);
                let (lx, ly) = ((i % 16) as i32, (i / 16) as i32);
                let (gx, gy) = (cx * 16 + lx, cy * 16 + ly);
                let b = data[(((t - cz * 16) << 8) | (ly << 4) | lx) as usize] & 0xFF;
                let carved = cave_carves(&wg, &wg.column(gx, gy), gx, gy, t, t);
                assert!(carved || (b != 0 && b != WATER), "tepe ({cx},{cy}) #{i} z={t} dolu olmalı, blok {b}");
            }
        }
    }

    /// Komşu chunk'lar sınırda dikişsiz: aynı sütunun iki katmanı aynı yüzeyi verir.
    #[test]
    fn vertical_neighbours_agree_on_the_surface() {
        let seed = 777;
        let tops = column_tops(3, 3, seed);
        for i in (0..256).step_by(17) {
            let t = tops[i] as i32;
            let (lx, ly) = ((i % 16) as i32, (i / 16) as i32);
            let cz = (t + 1).div_euclid(16);
            let above = worker_generate_chunk(3, 3, cz, seed);
            let zl = t + 1 - cz * 16;
            let b = above[((zl << 8) | (ly << 4) | lx) as usize] & 0xFF;
            // Tepe + 1: hava, su, buz, bitki ya da ağaç gövdesi/yaprağı
            assert!(!matches!(b, 1 | 3 | 5 | 10 | 11 | 12 | 13 | 137 | 169 | 170 | 171), "tepenin üstü dolu: {b}");
        }
    }

    #[test]
    fn biome_surfaces_use_their_own_blocks() {
        // Her biyom için bir sütun bul, tepe bloğunu kontrol et
        let seed = 12345;
        let wg = world_gen(seed);
        let mut seen = std::collections::HashSet::new();
        for j in 0..90 {
            for i in 0..90 {
                let (x, y) = (i * 47 - 2100, j * 47 - 2100);
                let c = wg.column(x, y);
                if seen.contains(&c.biome) || c.slope > 1.0 {
                    continue;
                }
                let t = wg.top_solid(&c, x, y);
                if t <= SEA_LEVEL || (t as f32) > c.snowline() - 6.0 {
                    continue;
                }
                let b = solid_block(&wg, &c, x, y, t, 0, false);
                let ok = match c.biome {
                    Biome::Desert | Biome::Beach => b == SAND,
                    Biome::Savanna => b == crate::blocks::DRY_GRASS_ID,
                    Biome::Taiga => b == crate::blocks::PODZOL_ID || b == GRASS,
                    Biome::SnowyTaiga | Biome::SnowyTundra => b == SNOW,
                    Biome::Plains | Biome::Forest | Biome::BirchForest => b == GRASS,
                    _ => true,
                };
                assert!(ok, "{} yüzeyi beklenmedik blok: {b}", c.biome.name());
                seen.insert(c.biome);
            }
        }
        assert!(seen.len() >= 8, "yeterince biyom görülmedi: {}", seen.len());
    }
}

#[cfg(test)]
mod perf_tests {
    use super::*;

    /// Üretim hızı: tipik bir görüş alanındaki chunk'lar (yüzey çevresi ağırlıklı).
    #[test]
    fn chunk_generation_is_fast_enough() {
        let seed = 31337;
        let start = std::time::Instant::now();
        let mut n = 0;
        for cy in -3..3 {
            for cx in -3..3 {
                for cz in 2..8 {
                    std::hint::black_box(worker_generate_chunk(cx + 100, cy - 50, cz, seed));
                    n += 1;
                }
            }
        }
        let per = start.elapsed().as_secs_f64() * 1000.0 / n as f64;
        println!("chunk başına {per:.3} ms ({n} chunk)");
        assert!(per < 6.0, "chunk üretimi yavaş: {per:.2} ms");
    }
}

#[cfg(test)]
mod discovery_tests {
    use super::*;

    /// Yapılar deterministik yerleşmeli: aynı seed'de bulunan bir yüzey
    /// yapısının taban bloğu, chunk üretiminde beklenen malzemeyi içermeli.
    #[test]
    fn structures_are_deterministic_and_grounded() {
        let seed = 4242u32;
        let hf = make_height_fn(seed);
        let mut found = false;
        'outer: for cy in -12..12 {
            for cx in -12..12 {
                if let Some((gx, gy, kind)) = surface_structure(seed, cx, cy) {
                    let Some(ez) = structure_ground(gx, gy, &hf) else { continue };
                    let (ccx, ccy, ccz) = (gx.div_euclid(16), gy.div_euclid(16), (ez + 1).div_euclid(16));
                    let data = worker_generate_chunk(ccx, ccy, ccz, seed);
                    let idx = (((ez + 1).rem_euclid(16) * 256) + (gy.rem_euclid(16) * 16) + gx.rem_euclid(16)) as usize;
                    let b = data[idx] & 0xFF;
                    let expected = match kind {
                        0 => 110,
                        1 => 22,
                        _ => 2,
                    };
                    assert_eq!(b, expected, "yapı tabanı bekleneni içermeli (tür {kind})");
                    found = true;
                    break 'outer;
                }
            }
        }
        assert!(found, "576 hücrede en az bir uygun yüzey yapısı bulunmalıydı");
    }

    /// Harita rengi deterministik ve su/kara ayrımı tutarlı olmalı.
    #[test]
    fn map_color_consistent() {
        let seed = 4242u32;
        let hf = make_height_fn(seed);
        let mut saw_water = false;
        let mut saw_land = false;
        for cy in -20..20 {
            for cx in -20..20 {
                let c = map_color(seed, cx, cy);
                assert_eq!(c, map_color(seed, cx, cy), "harita rengi deterministik olmalı");
                let ez = hf(cx * 16 + 8, cy * 16 + 8);
                if ez < 58 {
                    assert_eq!(c, 0, "derin su haritada su");
                    saw_water = true;
                } else if ez >= 70 {
                    assert_ne!(c, 0, "yüksek kara haritada su değil");
                    saw_land = true;
                }
            }
        }
        assert!(saw_water && saw_land, "haritada hem su hem kara görülmeli");
    }
}
