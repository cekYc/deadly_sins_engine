// ============================================================================
//  MAĞARALAR, YERALTI GÖLLERİ, KAYAÇLAR VE CEVHERLER
// ----------------------------------------------------------------------------
//  * Tüneller ("spagetti"): iki bağımsız 3B gürültünün sıfır yüzeylerinin
//    kesiştiği eğriler boyunca açılır → birbirine bağlanan, kıvrılan tünel
//    ağı. Genişliği üçüncü bir düşük frekanslı gürültüyle değişir.
//  * Salonlar ("peynir"): derinde, tek bir gürültünün çok yüksek olduğu
//    yerlerde geniş boşluklar; derine inildikçe daha sık.
//  * Yarıklar: nadir bölgelerde yüzeyden 40 bloğa inen dar, derin çatlaklar.
//  * Göl ve lav cepleri: ızgaraya yerleşen kapalı mağara cepleri; suyun (ya da
//    derinde lavın) altı taş kabukla mühürlü, düz yüzeyli.
//  * Lav denizi: z ≤ -100'deki tüm mağara boşlukları lavla dolu.
//  * Kayaçlar: derinlerde koyu kayrak, granit ve andezit cepleri, kireçtaşı
//    katmanı. Cevherler derinliğe göre değişen sıklıkta damarlar halinde.
//  * Gürültüler 4 bloklık ızgarada hesaplanıp enterpole edilir; tek nokta
//    sorgusu (`is_carved_at`) chunk üretimiyle birebir aynı sonucu verir.
// ============================================================================

use noise::NoiseFn;

use crate::blocks::{ANDESITE_ID, GRANITE_ID, SLATE_ID};
use crate::world::terrain::feature_hash;
use crate::world::worldgen::{fbm2, fbm3, smoothstep, Biome, ChunkColumns, Column, WorldGen, GRID, SEA_LEVEL};

/// Bu yüksekliğin altındaki mağara boşlukları lavla dolar.
pub const LAVA_SEA_LEVEL: i32 = -100;

const SPREAD3_1OCT: f64 = 1.71;
const SPREAD3_2OCT: f64 = 2.32;

const AIR: u32 = 0;
const STONE: u32 = 2;
const WATER: u32 = 6;
const GLOWSTONE: u32 = 9;
const LIMESTONE: u32 = 13;
const COAL: u32 = 16;
const COPPER: u32 = 17;
const IRON: u32 = 18;
const OBSIDIAN: u32 = 19;
const BEDROCK: u32 = 53;
const LAVA: u32 = 138;

/// Mağara oyabilir mi (kayaç ve toprak türleri; su, lav, yapı değil)?
#[inline]
fn carvable(b: u32) -> bool {
    matches!(
        b,
        1 | 2 | 3 | 5 | 10 | 11 | 12 | 13 | 14 | 16 | 17 | 18 | 19 | 137 | 169 | 170 | 171 | 172 | 173 | 174
    )
}

/// Cevher ve kayaç ceplerinin yerleşebileceği ana kaya.
#[inline]
fn host_rock(b: u32) -> bool {
    matches!(b, STONE | LIMESTONE | GRANITE_ID | ANDESITE_ID | SLATE_ID)
}

/// Bir ızgara noktasındaki mağara gürültüleri: [tünel A, tünel B, genişlik, salon].
#[inline]
fn grid_values(wg: &WorldGen, gx: i32, gy: i32, gz: i32) -> [f64; 4] {
    let (x, y, z) = (gx as f64, gy as f64, gz as f64);
    [
        fbm3(&wg.cave_a, x / 58.0, y / 58.0, z / 40.0, 2) * SPREAD3_2OCT,
        fbm3(&wg.cave_b, x / 58.0 + 31.7, y / 58.0 - 17.3, z / 40.0 + 9.1, 2) * SPREAD3_2OCT,
        fbm3(&wg.cave_width, x / 150.0, y / 150.0, z / 90.0, 1) * SPREAD3_1OCT,
        fbm3(&wg.cheese, x / 96.0, y / 96.0, z / 52.0, 2) * SPREAD3_2OCT,
    ]
}

/// Sütun başına (2B) mağara bilgisi.
#[derive(Clone, Copy)]
struct ColumnCave {
    top: i32,
    /// Bu yükseklikten yukarısı su yakınında mühürlü (oyulmaz).
    seal_above: i32,
    /// Yüzeye açılan tünel girişlerine izin verilen bölge.
    entrance: bool,
    /// Yarık: (yarı genişlik eşiği, merkezden uzaklık) — yoksa None.
    ravine: Option<(f64, f64)>,
}

fn column_cave(wg: &WorldGen, col: &Column, min_near_surface: f32, x: i32, y: i32, top: i32) -> ColumnCave {
    let fx = x as f64;
    let fy = y as f64;
    // Deniz/nehir/göl kıyısında tavan kalın kalsın: su mağaraya akmasın
    let seal_above = if min_near_surface < SEA_LEVEL as f32 + 2.5 || col.river > 0.02 {
        (min_near_surface.floor() as i32).min(top) - 7
    } else {
        i32::MAX
    };
    let entrance = fbm2(&wg.entrance, fx, fy, 2, 1.0 / 90.0) * 1.69 > 0.45;
    let gate = fbm2(&wg.ravine_gate, fx, fy, 1, 1.0 / 700.0) * 1.71;
    let ravine = if gate > 0.78 && top > SEA_LEVEL + 3 && col.biome != Biome::Volcano {
        let rv = (fbm2(&wg.ravine, fx, fy, 2, 1.0 / 300.0) * 1.69).abs();
        let half = 0.018 * ((gate - 0.78) / 0.2).min(1.0);
        Some((half, rv))
    } else {
        None
    };
    ColumnCave { top, seal_above, entrance, ravine }
}

/// Bir hücre mağara boşluğu mu? `v`: enterpolasyonlu ızgara değerleri.
#[inline]
fn carved(cc: &ColumnCave, z: i32, v: &[f64; 4]) -> bool {
    let depth = cc.top - z;
    if depth < 0 || z >= cc.seal_above || z <= -126 {
        return false;
    }
    // Yarık: yüzeyden ~44 blok derine, aşağı doğru daralan çatlak
    if let Some((half, rv)) = cc.ravine {
        if depth <= 44 && rv < half * (1.0 - depth as f64 / 48.0) {
            return true;
        }
    }
    // Tüneller: yüzeye yalnızca giriş bölgelerinde açılır
    if depth >= 5 || cc.entrance {
        let t = 0.072 + 0.06 * smoothstep(-0.2, 0.7, v[2]);
        if v[0].abs() < t && v[1].abs() < t {
            return true;
        }
    }
    // Salonlar: derinde, aşağı indikçe daha sık
    if depth >= 14 && z > -116 {
        let bias = smoothstep(24.0, -70.0, z as f64) * 0.16;
        if v[3] > 1.06 - bias {
            return true;
        }
    }
    false
}

/// Chunk'ın mağara ızgarası (x, y'de 5; z'de 5 nokta).
struct CaveGrid {
    samples: Vec<[f64; 4]>,
}

impl CaveGrid {
    fn new(wg: &WorldGen, cx: i32, cy: i32, cz: i32) -> Self {
        let mut samples = Vec::with_capacity(125);
        for gz in 0..5 {
            for gy in 0..5 {
                for gx in 0..5 {
                    samples.push(grid_values(wg, cx * 16 + gx * GRID, cy * 16 + gy * GRID, cz * 16 + gz * GRID));
                }
            }
        }
        CaveGrid { samples }
    }

    #[inline]
    fn values(&self, lx: i32, ly: i32, lz: i32) -> [f64; 4] {
        let (gx, ox) = (lx / GRID, lx % GRID);
        let (gy, oy) = (ly / GRID, ly % GRID);
        let (gz, oz) = (lz / GRID, lz % GRID);
        let at = |dx: i32, dy: i32, dz: i32| &self.samples[(((gz + dz) * 5 + gy + dy) * 5 + gx + dx) as usize];
        let corners = [
            at(0, 0, 0),
            at(1, 0, 0),
            at(0, 1, 0),
            at(1, 1, 0),
            at(0, 0, 1),
            at(1, 0, 1),
            at(0, 1, 1),
            at(1, 1, 1),
        ];
        let mut out = [0.0; 4];
        for (k, o) in out.iter_mut().enumerate() {
            let s = [
                corners[0][k],
                corners[1][k],
                corners[2][k],
                corners[3][k],
                corners[4][k],
                corners[5][k],
                corners[6][k],
                corners[7][k],
            ];
            *o = trilerp_raw(&s, ox, oy, oz);
        }
        out
    }
}

/// `trilerp` ile aynı sıra, ama sonuç sıkıştırılmaz (mağara alanları ±1'i aşabilir).
#[inline]
fn trilerp_raw(s: &[f64; 8], ox: i32, oy: i32, oz: i32) -> f64 {
    let fx = ox as f64 / GRID as f64;
    let fy = oy as f64 / GRID as f64;
    let fz = oz as f64 / GRID as f64;
    let l = |a: f64, b: f64, t: f64| a + (b - a) * t;
    let x00 = l(s[0], s[1], fx);
    let x10 = l(s[2], s[3], fx);
    let x01 = l(s[4], s[5], fx);
    let x11 = l(s[6], s[7], fx);
    l(l(x00, x10, fy), l(x01, x11, fy), fz)
}

/// Tek bir nokta mağara boşluğu mu? (chunk üretimiyle birebir aynı; bitki ve
/// ağaç zemin kontrolü için)
pub fn is_carved_at(wg: &WorldGen, col: &Column, min_near_surface: f32, x: i32, y: i32, z: i32, top: i32) -> bool {
    let cc = column_cave(wg, col, min_near_surface, x, y, top);
    let (gx, gy, gz) = (x.div_euclid(GRID) * GRID, y.div_euclid(GRID) * GRID, z.div_euclid(GRID) * GRID);
    let mut corners = [[0.0f64; 4]; 8];
    for (i, c) in corners.iter_mut().enumerate() {
        let (dx, dy, dz) = ((i & 1) as i32, ((i >> 1) & 1) as i32, ((i >> 2) & 1) as i32);
        *c = grid_values(wg, gx + dx * GRID, gy + dy * GRID, gz + dz * GRID);
    }
    let mut v = [0.0; 4];
    for (k, o) in v.iter_mut().enumerate() {
        let s = [
            corners[0][k],
            corners[1][k],
            corners[2][k],
            corners[3][k],
            corners[4][k],
            corners[5][k],
            corners[6][k],
            corners[7][k],
        ];
        *o = trilerp_raw(&s, x - gx, y - gy, z - gz);
    }
    carved(&cc, z, &v)
}

/// Bir sütunun 3×3 komşuluğundaki en alçak yüzey (tek sütun sorguları için).
pub fn min_near_surface(wg: &WorldGen, x: i32, y: i32) -> f32 {
    let mut m = f32::MAX;
    for oy in -1..=1 {
        for ox in -1..=1 {
            m = m.min(wg.column_raw(x + ox, y + oy).surface);
        }
    }
    m
}

#[inline]
fn idx(lx: i32, ly: i32, lz: i32) -> usize {
    ((lz << 8) | (ly << 4) | lx) as usize
}

#[inline]
fn set_block(data: &mut [u32; 4096], i: usize, id: u32) {
    let support = if id != AIR { 15u32 << 24 } else { 0 };
    data[i] = (data[i] & 0x00FF_0000) | id | support;
}

// ---------------------------------------------------------------------------
//  Kayaçlar ve cevherler
// ---------------------------------------------------------------------------

/// Derinliğe göre üçgen dağılım: [alt, tepe, üst] aralığında 0..1.
#[inline]
fn triangle(z: f64, lo: f64, peak: f64, hi: f64) -> f64 {
    if z <= lo || z >= hi {
        0.0
    } else if z <= peak {
        (z - lo) / (peak - lo)
    } else {
        (hi - z) / (hi - peak)
    }
}

/// Bir cevher/kayaç türünün yerleşim kuralı.
struct Deposit {
    id: u32,
    salt: u32,
    /// 16³ hücre başına en fazla deneme (derinlik dağılımı tepesinde).
    attempts: f64,
    lo: f64,
    peak: f64,
    hi: f64,
    radius: (f64, f64),
    /// Damar yoğunluğu (yarıçap içindeki hücrelerin doluluk oranı).
    fill: u32,
}

const DEPOSITS: [Deposit; 6] = [
    // Kayaç cepleri (önce; cevherler onların içine de düşebilir)
    Deposit { id: GRANITE_ID, salt: 0x6A71, attempts: 0.9, lo: -90.0, peak: 30.0, hi: 120.0, radius: (3.0, 5.5), fill: 92 },
    Deposit { id: ANDESITE_ID, salt: 0x6A72, attempts: 0.9, lo: -90.0, peak: 10.0, hi: 120.0, radius: (3.0, 5.5), fill: 92 },
    // Cevherler: derinliğe göre
    Deposit { id: COAL, salt: 0x0C0A, attempts: 7.0, lo: -8.0, peak: 70.0, hi: 160.0, radius: (1.5, 2.4), fill: 62 },
    Deposit { id: COPPER, salt: 0x0C0B, attempts: 5.0, lo: -48.0, peak: 30.0, hi: 104.0, radius: (1.3, 2.1), fill: 58 },
    Deposit { id: IRON, salt: 0x0C0C, attempts: 4.6, lo: -112.0, peak: -24.0, hi: 64.0, radius: (1.2, 1.9), fill: 58 },
    Deposit { id: OBSIDIAN, salt: 0x0C0D, attempts: 2.2, lo: -128.0, peak: -112.0, hi: -60.0, radius: (1.0, 1.6), fill: 55 },
];

/// Koyu kayrak sınırı (bunun altındaki taş kayraktır), dalgalı.
#[inline]
fn slate_top(wg: &WorldGen, x: i32, y: i32) -> i32 {
    (-6.0 + fbm2(&wg.strata, x as f64 + 4000.0, y as f64, 2, 1.0 / 70.0) * 1.69 * 6.0).floor() as i32
}

/// Ana kaya katmanları + kayaç cepleri + cevher damarları.
pub fn place_rocks_and_ores(wg: &WorldGen, seed: u32, chunk: (i32, i32, i32), data: &mut [u32; 4096]) {
    let (cx, cy, cz) = chunk;
    let z0 = cz * 16;
    // Katmanlar: kayrak (derin), kireçtaşı bandı
    for ly in 0..16 {
        for lx in 0..16 {
            let (x, y) = (cx * 16 + lx, cy * 16 + ly);
            let st = slate_top(wg, x, y);
            for lz in 0..16 {
                let z = z0 + lz;
                let i = idx(lx, ly, lz);
                if data[i] & 0xFF != STONE {
                    continue;
                }
                if z < st - 2 || (z <= st + 2 && feature_hash(seed, x, y, z, 0x51A7) % 5 < (st + 3 - z) as u32) {
                    set_block(data, i, SLATE_ID);
                } else if z > 40 && z < 60 {
                    let lime = wg.strata.get([x as f64 * 0.02, y as f64 * 0.02, z as f64 * 0.2]);
                    if lime > 0.4 {
                        set_block(data, i, LIMESTONE);
                    }
                }
            }
        }
    }
    // Cepler ve damarlar: 16³ hücrelerde hash'li denemeler; komşu hücrelerin
    // sınırı aşan damarları da bu chunk'a yazılır (dikişsiz)
    for d in DEPOSITS.iter() {
        let max_r = d.radius.1.ceil() as i32 + 1;
        for oz in -1..=1 {
            for oy in -1..=1 {
                for ox in -1..=1 {
                    let (hx, hy, hz) = (cx + ox, cy + oy, cz + oz);
                    let center_z = (hz * 16 + 8) as f64;
                    let expected = d.attempts * triangle(center_z, d.lo, d.peak, d.hi);
                    if expected <= 0.0 {
                        continue;
                    }
                    let base = feature_hash(seed, hx, hy, hz, d.salt);
                    let mut count = expected.floor() as u32;
                    if ((base % 1000) as f64) < (expected - expected.floor()) * 1000.0 {
                        count += 1;
                    }
                    for k in 0..count {
                        let h = feature_hash(seed, hx, hy, hz, d.salt.wrapping_add(k * 0x9E37 + 1));
                        let px = hx * 16 + (h & 15) as i32;
                        let py = hy * 16 + ((h >> 4) & 15) as i32;
                        let pz = hz * 16 + ((h >> 8) & 15) as i32;
                        // Derinlik dağılımı hücre içinde de geçerli olsun
                        if triangle(pz as f64, d.lo, d.peak, d.hi) <= 0.0 {
                            continue;
                        }
                        // Chunk'la kesişmiyorsa atla
                        if px + max_r < cx * 16 || px - max_r > cx * 16 + 15 || py + max_r < cy * 16 || py - max_r > cy * 16 + 15
                            || pz + max_r < z0 || pz - max_r > z0 + 15
                        {
                            continue;
                        }
                        let r = d.radius.0 + (d.radius.1 - d.radius.0) * ((h >> 16) & 255) as f64 / 255.0;
                        // Hafif yassı/uzun damar: eksen başına ölçek
                        let sx = 0.75 + ((h >> 24) & 3) as f64 * 0.17;
                        let sy = 0.75 + ((h >> 26) & 3) as f64 * 0.17;
                        let sz = 0.7 + ((h >> 28) & 3) as f64 * 0.12;
                        let ri = r.ceil() as i32 + 1;
                        for dz in -ri..=ri {
                            let z = pz + dz;
                            if z < z0 || z > z0 + 15 {
                                continue;
                            }
                            for dy in -ri..=ri {
                                let y = py + dy;
                                if y < cy * 16 || y > cy * 16 + 15 {
                                    continue;
                                }
                                for dx in -ri..=ri {
                                    let x = px + dx;
                                    if x < cx * 16 || x > cx * 16 + 15 {
                                        continue;
                                    }
                                    let q = (dx as f64 / sx).powi(2) + (dy as f64 / sy).powi(2) + (dz as f64 / sz).powi(2);
                                    if q > r * r {
                                        continue;
                                    }
                                    if feature_hash(seed, x, y, z, d.salt ^ 0x5EED) % 100 >= d.fill {
                                        continue;
                                    }
                                    let i = idx(x - cx * 16, y - cy * 16, z - z0);
                                    if host_rock(data[i] & 0xFF) {
                                        set_block(data, i, d.id);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
//  Göl ve lav cepleri
// ---------------------------------------------------------------------------

const POCKET_CELL: i32 = 80;
/// Göl çanağını saran taş kabuğun kalınlığı (blok).
const SHELL: f64 = 1.7;

/// Izgara hücresinin cebi: (merkez x, y, z, yatay yarıçaplar, kubbe ve çanak
/// yüksekliği, lav mı).
#[derive(Clone, Copy, Debug)]
struct Pocket {
    x: i32,
    y: i32,
    z: i32,
    rx: f64,
    ry: f64,
    up: f64,
    down: f64,
    lava: bool,
}

fn pocket(seed: u32, cell_x: i32, cell_y: i32) -> Option<Pocket> {
    let h = feature_hash(seed, cell_x, cell_y, 7, 0x1A4E);
    if h % 100 >= 34 {
        return None;
    }
    let h2 = feature_hash(seed, cell_x, cell_y, 8, 0x1A4F);
    let x = cell_x * POCKET_CELL + 20 + ((h >> 8) % (POCKET_CELL as u32 - 40)) as i32;
    let y = cell_y * POCKET_CELL + 20 + ((h >> 16) % (POCKET_CELL as u32 - 40)) as i32;
    let z = -92 + (h2 % 112) as i32; // -92 .. 19
    Some(Pocket {
        x,
        y,
        z,
        rx: 7.0 + ((h2 >> 8) % 8) as f64,
        ry: 7.0 + ((h2 >> 12) % 8) as f64,
        up: 4.0 + ((h2 >> 16) % 4) as f64,
        down: 3.0 + ((h2 >> 20) % 3) as f64,
        lava: z < -62 && (h2 >> 24) % 2 == 0,
    })
}

/// Ceplerin bu chunk'a düşen kısmı: kubbe hava, çanak su/lav, çanağın altı ve
/// yanları taş kabuk (tünel geçse bile sıvı mağaraya taşmaz).
fn carve_pockets(wg: &WorldGen, seed: u32, chunk: (i32, i32, i32), data: &mut [u32; 4096]) {
    let (cx, cy, cz) = chunk;
    let z0 = cz * 16;
    let margin = 22;
    for py in (cy * 16 - margin).div_euclid(POCKET_CELL)..=(cy * 16 + 15 + margin).div_euclid(POCKET_CELL) {
        for px in (cx * 16 - margin).div_euclid(POCKET_CELL)..=(cx * 16 + 15 + margin).div_euclid(POCKET_CELL) {
            let Some(p) = pocket(seed, px, py) else { continue };
            if p.z + p.up as i32 + 2 < z0 || p.z - p.down as i32 - 3 > z0 + 15 {
                continue;
            }
            // Yüzeye yakınsa kurulmaz (merkez sütunun arazi tepesine göre)
            let col = wg.column_raw(p.x, p.y);
            if p.z + p.up as i32 + 8 > wg.top_solid(&col, p.x, p.y) || col.surface < SEA_LEVEL as f32 + 2.0 {
                continue;
            }
            let shell_rock = if p.z < 0 { SLATE_ID } else { STONE };
            let fluid = if p.lava { LAVA } else { WATER };
            let rx = p.rx + SHELL + 1.0;
            let ry = p.ry + SHELL + 1.0;
            for lz in 0..16 {
                let z = z0 + lz;
                let dz = (z - p.z) as f64;
                if dz > p.up + 1.0 || dz < -(p.down + SHELL + 1.0) {
                    continue;
                }
                for ly in 0..16 {
                    let dy = (cy * 16 + ly - p.y) as f64;
                    if dy.abs() > ry {
                        continue;
                    }
                    for lx in 0..16 {
                        let dx = (cx * 16 + lx - p.x) as f64;
                        if dx.abs() > rx {
                            continue;
                        }
                        let horiz = (dx / p.rx).powi(2) + (dy / p.ry).powi(2);
                        let i = idx(lx, ly, lz);
                        let b = data[i] & 0xFF;
                        if b == BEDROCK {
                            continue;
                        }
                        if dz > 0.0 {
                            // Kubbe: elipsoidin üst yarısı hava
                            if horiz + (dz / p.up).powi(2) <= 1.0 {
                                set_block(data, i, AIR);
                            }
                        } else {
                            let inside = horiz + (dz / p.down).powi(2) <= 1.0;
                            // Kabuk: her yönde ~1.6 blok kalın (genişletilmiş elipsoid)
                            let shell = (dx / (p.rx + SHELL)).powi(2)
                                + (dy / (p.ry + SHELL)).powi(2)
                                + (dz / (p.down + SHELL)).powi(2)
                                <= 1.0;
                            if inside {
                                set_block(data, i, fluid);
                            } else if shell && (b == AIR || b == WATER || b == LAVA) {
                                // Tünel çanağın kabuğuna değmişse mühürle
                                set_block(data, i, shell_rock);
                            }
                        }
                    }
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------
//  Oyma
// ---------------------------------------------------------------------------

/// Tüneller, salonlar, yarıklar, göl/lav cepleri ve lav denizi.
pub fn carve(wg: &WorldGen, seed: u32, cols: &ChunkColumns, tops: &[i32; 256], chunk: (i32, i32, i32), data: &mut [u32; 4096]) {
    let (cx, cy, cz) = chunk;
    let z0 = cz * 16;
    // Tamamen havadaki chunk'larda oyulacak bir şey yok
    let max_top = tops.iter().copied().max().unwrap_or(i32::MIN);
    if z0 > max_top {
        return;
    }
    let grid = CaveGrid::new(wg, cx, cy, cz);
    for ly in 0..16 {
        for lx in 0..16 {
            let k = (ly * 16 + lx) as usize;
            let top = tops[k];
            if z0 > top {
                continue;
            }
            let (x, y) = (cx * 16 + lx, cy * 16 + ly);
            let cc = column_cave(wg, cols.at(lx, ly), cols.min_near_surface[k], x, y, top);
            for lz in 0..16 {
                let z = z0 + lz;
                if z > top {
                    break;
                }
                let i = idx(lx, ly, lz);
                let b = data[i] & 0xFF;
                if !carvable(b) {
                    continue;
                }
                if carved(&cc, z, &grid.values(lx, ly, lz)) {
                    set_block(data, i, if z <= LAVA_SEA_LEVEL { LAVA } else { AIR });
                }
            }
        }
    }
    carve_pockets(wg, seed, chunk, data);
}

/// Mağara süsleri: derin mağara tavanlarında seyrek ışık taşı.
pub fn decorate(seed: u32, chunk: (i32, i32, i32), tops: &[i32; 256], data: &mut [u32; 4096]) {
    let (cx, cy, cz) = chunk;
    let z0 = cz * 16;
    for ly in 0..16 {
        for lx in 0..16 {
            let top = tops[(ly * 16 + lx) as usize];
            for lz in 0..15 {
                let z = z0 + lz;
                if z > 8 || z > top - 12 {
                    break;
                }
                let i = idx(lx, ly, lz);
                let above = idx(lx, ly, lz + 1);
                if data[i] & 0xFF != AIR || !host_rock(data[above] & 0xFF) {
                    continue;
                }
                let (x, y) = (cx * 16 + lx, cy * 16 + ly);
                if feature_hash(seed, x, y, z, 0x6105) % 1000 < 3 {
                    set_block(data, above, GLOWSTONE);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::worldgen::{chunk_columns, world_gen};

    #[test]
    fn single_point_queries_match_chunk_carving_grid() {
        let wg = world_gen(4242);
        let cols = chunk_columns(&wg, 2, -3);
        let tops = cols.tops(&wg);
        let grid = CaveGrid::new(&wg, 2, -3, 2);
        let mut checked = 0;
        for (lx, ly, lz) in [(0, 0, 0), (3, 7, 5), (15, 15, 15), (8, 2, 11), (11, 13, 1)] {
            let k = (ly * 16 + lx) as usize;
            let (x, y, z) = (2 * 16 + lx, -3 * 16 + ly, 32 + lz);
            let col = cols.at(lx, ly);
            let cc = column_cave(&wg, col, cols.min_near_surface[k], x, y, tops[k]);
            let a = carved(&cc, z, &grid.values(lx, ly, lz));
            let b = is_carved_at(&wg, col, cols.min_near_surface[k], x, y, z, tops[k]);
            assert_eq!(a, b, "({x},{y},{z})");
            checked += 1;
        }
        assert_eq!(checked, 5);
    }

    /// Yeraltında makul bir mağara hacmi ve cevher dağılımı.
    #[test]
    fn underground_has_caves_and_depth_dependent_ores() {
        let seed = 31337;
        let mut air = 0usize;
        let mut total = 0usize;
        let mut ores = std::collections::HashMap::<u32, Vec<i32>>::new();
        for cxy in 0..9 {
            let (cx, cy) = (cxy % 3 + 40, cxy / 3 - 20);
            for cz in -7..3 {
                let data = crate::world::terrain::worker_generate_chunk(cx, cy, cz, seed);
                let tops = crate::world::terrain::column_tops(cx, cy, seed);
                for (i, &raw) in data.iter().enumerate() {
                    let b = raw & 0xFF;
                    let z = cz * 16 + (i >> 8) as i32;
                    if z >= tops[i & 255] as i32 - 8 || z <= LAVA_SEA_LEVEL {
                        continue;
                    }
                    total += 1;
                    if b == AIR {
                        air += 1;
                    }
                    if matches!(b, COAL | COPPER | IRON | OBSIDIAN) {
                        ores.entry(b).or_default().push(z);
                    }
                }
            }
        }
        let frac = air as f64 / total as f64;
        println!("mağara oranı %{:.2}", frac * 100.0);
        for (b, zs) in &ores {
            let mean = zs.iter().sum::<i32>() as f64 / zs.len() as f64;
            println!("cevher {b}: {} blok, ortalama z {mean:.0}", zs.len());
        }
        assert!(frac > 0.015 && frac < 0.14, "mağara oranı %{:.1}", frac * 100.0);
        let mean = |b: u32| {
            let zs = &ores[&b];
            zs.iter().sum::<i32>() as f64 / zs.len() as f64
        };
        assert!(ores.get(&COAL).is_some_and(|v| v.len() > 200));
        assert!(ores.get(&IRON).is_some_and(|v| v.len() > 50));
        assert!(mean(COAL) > mean(IRON), "kömür demirden sığda olmalı");
    }

    /// Görsel kontrol için ilginç noktalar: geniş salon, yüzey girişi, cep, yarık.
    #[test]
    #[ignore]
    fn print_cave_spots() {
        let seed: u32 = std::env::var("SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(12345);
        let wg = world_gen(seed);
        let (mut cavern, mut entrance, mut ravine) = (None, None, None);
        'search: for r in 0..30i32 {
            for cy in -r..=r {
                for cx in -r..=r {
                    if cx.abs() != r && cy.abs() != r {
                        continue;
                    }
                    let cols = chunk_columns(&wg, cx, cy);
                    let tops = cols.tops(&wg);
                    for k in (0..256).step_by(37) {
                        let (lx, ly) = ((k % 16) as i32, (k / 16) as i32);
                        let (x, y) = (cx * 16 + lx, cy * 16 + ly);
                        let col = cols.at(lx, ly);
                        let near = cols.min_near_surface[k];
                        let top = tops[k];
                        let cc = column_cave(&wg, col, near, x, y, top);
                        if ravine.is_none() && cc.ravine.is_some_and(|(h, rv)| rv < h * 0.5) {
                            ravine = Some((x, y, top));
                        }
                        if entrance.is_none() && top > SEA_LEVEL + 4 && is_carved_at(&wg, col, near, x, y, top - 1, top)
                            && is_carved_at(&wg, col, near, x, y, top - 6, top)
                        {
                            entrance = Some((x, y, top));
                        }
                        if cavern.is_none() {
                            for z in (-60..0).step_by(3) {
                                let open = (0..5).all(|d| is_carved_at(&wg, col, near, x, y, z + d, top))
                                    && is_carved_at(&wg, col, near, x + 4, y, z + 2, top)
                                    && is_carved_at(&wg, col, near, x - 4, y, z + 2, top);
                                if open {
                                    cavern = Some((x, y, z + 2));
                                    break;
                                }
                            }
                        }
                    }
                    if cavern.is_some() && entrance.is_some() && ravine.is_some() {
                        break 'search;
                    }
                }
            }
        }
        println!("CAVE salon {cavern:?}");
        println!("CAVE giriş {entrance:?}");
        println!("CAVE yarık {ravine:?}");
        for cy in -8..8 {
            for cx in -8..8 {
                if let Some(p) = pocket(seed, cx, cy) {
                    let col = wg.column_raw(p.x, p.y);
                    if p.z + p.up as i32 + 8 <= wg.top_solid(&col, p.x, p.y) && col.surface >= SEA_LEVEL as f32 + 2.0 {
                        println!("CAVE cep {:?}", p);
                    }
                }
            }
        }
    }

    #[test]
    fn deep_caves_hold_a_lava_sea() {
        let seed = 99;
        let mut lava = 0;
        for cxy in 0..16 {
            let data = crate::world::terrain::worker_generate_chunk(cxy % 4, cxy / 4, -7, seed);
            for (i, &raw) in data.iter().enumerate() {
                let z = -112 + (i >> 8) as i32;
                let b = raw & 0xFF;
                if b == AIR {
                    assert!(z > LAVA_SEA_LEVEL, "lav denizinin altında hava kalmamalı (z={z})");
                }
                if b == LAVA {
                    lava += 1;
                }
            }
        }
        assert!(lava > 0, "derinde lav denizi olmalı");
    }

    #[test]
    fn pockets_are_sealed_below_the_fluid_surface() {
        // Bir göl cebi bul ve çanağın kenarında sıvının yanında hava olmadığını doğrula
        let seed = 4242;
        let wg = world_gen(seed);
        let mut tested = 0;
        'outer: for cy in -6..6 {
            for cx in -6..6 {
                let Some(p) = pocket(seed, cx, cy) else { continue };
                let col = wg.column_raw(p.x, p.y);
                if p.z + p.up as i32 + 8 > wg.top_solid(&col, p.x, p.y) || col.surface < SEA_LEVEL as f32 + 2.0 {
                    continue;
                }
                let (ccx, ccy, ccz) = (p.x.div_euclid(16), p.y.div_euclid(16), p.z.div_euclid(16));
                let data = crate::world::terrain::worker_generate_chunk(ccx, ccy, ccz, seed);
                let fluid = if p.lava { LAVA } else { WATER };
                for i in 0..4096usize {
                    let (lx, ly, lz) = ((i & 15) as i32, ((i >> 4) & 15) as i32, (i >> 8) as i32);
                    if data[i] & 0xFF != fluid || lz == 15 {
                        continue;
                    }
                    // Sıvının yanında (aynı seviyede ya da altında) hava olmamalı
                    for (dx, dy, dz) in [(1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, -1)] {
                        let (nx, ny, nz) = (lx + dx, ly + dy, lz + dz);
                        if !(0..16).contains(&nx) || !(0..16).contains(&ny) || !(0..16).contains(&nz) {
                            continue;
                        }
                        let nb = data[idx(nx, ny, nz)] & 0xFF;
                        assert!(nb != AIR, "cep sıvısı mağaraya taşıyor: ({},{},{})", ccx * 16 + nx, ccy * 16 + ny, ccz * 16 + nz);
                    }
                }
                tested += 1;
                if tested >= 3 {
                    break 'outer;
                }
            }
        }
        assert!(tested > 0, "test edilecek cep bulunamadı");
    }
}
