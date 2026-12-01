// ============================================================================
//  DÜNYA ÜRETİCİSİ — arazi şekli, iklim ve biyomlar
// ----------------------------------------------------------------------------
//  * Sütun (2B) alanları: kıtasallık (okyanus ↔ iç kara), erozyon (düzlük ↔
//    dağlık), sırt gürültüsü (keskin dağ sırtları), ayrıntı tepeleri, nehir
//    ağı, sıcaklık, nem ve "tuhaflık" (özel biyomlar). Kıyılar ve biyom
//    sınırları alan bükmeyle doğal kıvrımlı.
//  * Yüzey yüksekliği bu alanlardan sürekli bir fonksiyonla çıkar; biyoma özgü
//    şekil değişiklikleri (çöl kumulları, bataklık düzlüğü, volkan konisi)
//    yumuşak ağırlıklarla karışır → biyom sınırında basamak yok.
//  * 3B yoğunluk: yüzey + genliği dağlıkta büyüyen 3B gürültü → sarp yamaçlar,
//    sarkan kayalar ve doğal kemerler. Gürültü 4 bloklık ızgarada hesaplanıp
//    üç doğrusal enterpolasyonla doldurulur (hızlı ve chunk'lar arası dikişsiz).
//  * Biyom: sıcaklık × nem tablosu + yükseklik (kar sınırı, dağlar) + kıyı,
//    nehir ve özel bölgeler.
// ============================================================================

use noise::{NoiseFn, Perlin};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

/// Deniz (ve nehir) su seviyesi: bu z'ye kadar boşluklar suyla dolar.
pub const SEA_LEVEL: i32 = 64;
/// 3B yoğunluk gürültüsünün ızgara aralığı (blok).
pub const GRID: i32 = 4;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum Biome {
    Ocean,
    FrozenOcean,
    River,
    FrozenRiver,
    Beach,
    SnowyBeach,
    Plains,
    Forest,
    BirchForest,
    Taiga,
    SnowyTaiga,
    SnowyTundra,
    Savanna,
    Desert,
    Swamp,
    Mountains,
    SnowyPeaks,
    CrimsonForest,
    MushroomForest,
    Volcano,
}

impl Biome {
    pub const ALL: [Biome; 20] = [
        Biome::Ocean,
        Biome::FrozenOcean,
        Biome::River,
        Biome::FrozenRiver,
        Biome::Beach,
        Biome::SnowyBeach,
        Biome::Plains,
        Biome::Forest,
        Biome::BirchForest,
        Biome::Taiga,
        Biome::SnowyTaiga,
        Biome::SnowyTundra,
        Biome::Savanna,
        Biome::Desert,
        Biome::Swamp,
        Biome::Mountains,
        Biome::SnowyPeaks,
        Biome::CrimsonForest,
        Biome::MushroomForest,
        Biome::Volcano,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Biome::Ocean => "Okyanus",
            Biome::FrozenOcean => "Donmuş Okyanus",
            Biome::River => "Nehir",
            Biome::FrozenRiver => "Donmuş Nehir",
            Biome::Beach => "Sahil",
            Biome::SnowyBeach => "Karlı Sahil",
            Biome::Plains => "Çayır",
            Biome::Forest => "Orman",
            Biome::BirchForest => "Huş Ormanı",
            Biome::Taiga => "Tayga",
            Biome::SnowyTaiga => "Karlı Tayga",
            Biome::SnowyTundra => "Karlı Tundra",
            Biome::Savanna => "Savan",
            Biome::Desert => "Çöl",
            Biome::Swamp => "Bataklık",
            Biome::Mountains => "Dağlar",
            Biome::SnowyPeaks => "Karlı Zirveler",
            Biome::CrimsonForest => "Kızıl Orman",
            Biome::MushroomForest => "Dev Mantar Ormanı",
            Biome::Volcano => "Volkan",
        }
    }

    /// Harita (ve rüzgâr) renk kodu: 0 su, 1 sahil, 2 çayır, 3 orman, 4 çöl,
    /// 5 dağ/kar, 6 volkan, 7 kızıl orman, 8 mantar, 9 tayga, 10 karlı tundra,
    /// 11 savan, 12 bataklık.
    pub fn map_code(self) -> u8 {
        match self {
            Biome::Ocean | Biome::FrozenOcean | Biome::River | Biome::FrozenRiver => 0,
            Biome::Beach | Biome::SnowyBeach => 1,
            Biome::Plains => 2,
            Biome::Forest | Biome::BirchForest => 3,
            Biome::Desert => 4,
            Biome::Mountains | Biome::SnowyPeaks => 5,
            Biome::Volcano => 6,
            Biome::CrimsonForest => 7,
            Biome::MushroomForest => 8,
            Biome::Taiga | Biome::SnowyTaiga => 9,
            Biome::SnowyTundra => 10,
            Biome::Savanna => 11,
            Biome::Swamp => 12,
        }
    }

    /// Su yüzeyi donar, kara yüzeyi karla örtülür.
    pub fn is_frozen(self) -> bool {
        matches!(
            self,
            Biome::FrozenOcean
                | Biome::FrozenRiver
                | Biome::SnowyBeach
                | Biome::SnowyTaiga
                | Biome::SnowyTundra
                | Biome::SnowyPeaks
        )
    }
}

/// Bir sütunun (x, y) üretim bilgisi.
#[derive(Clone, Copy, Debug)]
pub struct Column {
    /// 3B gürültüden önceki yüzey yüksekliği.
    pub surface: f32,
    /// 3B yoğunluk gürültüsünün genliği (blok): düzlükte ~1, dağda ~15.
    pub rugged: f32,
    /// Deniz seviyesindeki sıcaklık (~-1 soğuk .. 1 sıcak; sınırda hafif titreşimli).
    pub temp: f32,
    /// Nem (~-1 kuru .. 1 yağışlı).
    pub humid: f32,
    pub continental: f32,
    /// Dağlık ağırlığı 0..1.
    pub mountain: f32,
    /// Nehir yatağı 0..1 (1 = nehrin ortası).
    pub river: f32,
    /// Özel bölge kanalı (volkan / kızıl orman / dev mantar).
    pub weird: f32,
    /// Yüzey eğimi (komşu sütunlarla yükseklik farkı, blok/blok).
    pub slope: f32,
    /// Yüzey biyomu.
    pub biome: Biome,
}

impl Column {
    /// Yükseklikle soğuyan sıcaklık (kar sınırı, ısı).
    #[inline]
    pub fn temp_at(&self, z: i32) -> f32 {
        self.temp - ((z as f32 - 92.0).max(0.0) / 110.0)
    }

    /// Bu yükseklikteki su yüzeyi donar mı?
    #[inline]
    pub fn freezes_at(&self, z: i32) -> bool {
        self.biome.is_frozen() || self.temp_at(z) < -0.62
    }

    /// Bu yükseklikten yukarısında yüzey karla örtülür.
    #[inline]
    pub fn snowline(&self) -> f32 {
        if self.biome.is_frozen() {
            return f32::MIN;
        }
        134.0 + self.temp * 34.0
    }

    /// Yoğunluğun 3B gürültüye bakmadan belli olduğu bant: bunun üstü kesin
    /// boşluk, altı kesin dolu.
    #[inline]
    pub fn band(&self) -> (i32, i32) {
        let lo = (self.surface - self.rugged).floor() as i32 - 1;
        let hi = (self.surface + self.rugged).ceil() as i32 + 1;
        (lo, hi)
    }
}

#[inline]
pub fn smoothstep(e0: f64, e1: f64, x: f64) -> f64 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/// Normalize edilmiş çok oktavlı gürültü (~[-1, 1], dağılımı ölçekle ayarlanır).
#[inline]
pub fn fbm2(noise: &Perlin, x: f64, y: f64, octaves: u32, freq: f64) -> f64 {
    let mut sum = 0.0;
    let mut amp = 1.0;
    let mut norm = 0.0;
    let mut f = freq;
    for _ in 0..octaves {
        sum += noise.get([x * f, y * f]) * amp;
        norm += amp;
        amp *= 0.5;
        f *= 2.0;
    }
    sum / norm
}

#[inline]
pub fn fbm3(noise: &Perlin, x: f64, y: f64, z: f64, octaves: u32) -> f64 {
    let mut sum = 0.0;
    let mut amp = 1.0;
    let mut norm = 0.0;
    let mut f = 1.0;
    for _ in 0..octaves {
        sum += noise.get([x * f, y * f, z * f]) * amp;
        norm += amp;
        amp *= 0.5;
        f *= 2.0;
    }
    sum / norm
}

/// Parçalı doğrusal eğri.
fn spline(x: f64, pts: &[(f64, f64)]) -> f64 {
    if x <= pts[0].0 {
        return pts[0].1;
    }
    for w in pts.windows(2) {
        let (x0, y0) = w[0];
        let (x1, y1) = w[1];
        if x <= x1 {
            return lerp(y0, y1, (x - x0) / (x1 - x0));
        }
    }
    pts[pts.len() - 1].1
}

/// Kıtasallık → taban yüksekliği.
const CONTINENT_SPLINE: [(f64, f64); 9] = [
    (-1.0, 34.0),
    (-0.55, 41.0),
    (-0.3, 52.0),
    (-0.12, 60.5),
    (-0.02, 64.5),
    (0.06, 67.5),
    (0.25, 72.0),
    (0.55, 82.0),
    (1.0, 98.0),
];

// Ham fbm değerlerini, %5–%95 yüzdelikleri ±0.9 olacak şekilde yayan çarpanlar
// (ölçüm: worldgen::tests::print_noise_quantiles). Yayılmış alanda %25/%75
// yüzdelikleri ~±0.37; 2 oktavlı alanda %99 ≈ 1.19, %99.5 ≈ 1.29.
const SPREAD_2OCT: f64 = 1.69;
const SPREAD_3OCT: f64 = 1.915;
const SPREAD_4OCT: f64 = 2.1;
/// Kara oranını artıran kıtasallık kayması (~%58 kara).
const CONTINENT_BIAS: f64 = 0.1;
/// Özel bölge eşikleri (tuhaflık alanı, yayılmış): orman türleri ~%3, volkan ~%0.6.
pub const WEIRD_SPECIAL: f64 = 1.0;
pub const WEIRD_VOLCANO: f64 = 1.26;
pub const WEIRD_CRATER: f64 = 1.44;
/// Nehir: yatak ~8, vadi ~70 blok genişliğinde.
const RIVER_CHANNEL: f64 = 0.016;
const RIVER_VALLEY: f64 = 0.15;

pub struct WorldGen {
    pub seed: u32,
    continental: Perlin,
    erosion: Perlin,
    ridges: Perlin,
    detail: Perlin,
    temperature: Perlin,
    humidity: Perlin,
    weird: Perlin,
    river: Perlin,
    warp_a: Perlin,
    warp_b: Perlin,
    jitter: Perlin,
    dunes: Perlin,
    density: Perlin,
    patches: Perlin,
    /// Mağara ve kayaç katmanı gürültüleri (caves.rs).
    pub cave: Perlin,
    pub strata: Perlin,
    pub cave_a: Perlin,
    pub cave_b: Perlin,
    pub cave_width: Perlin,
    pub cheese: Perlin,
    pub entrance: Perlin,
    pub ravine: Perlin,
    pub ravine_gate: Perlin,
}

impl WorldGen {
    pub fn new(seed: u32) -> Self {
        let p = |k: u32| Perlin::new(seed.wrapping_mul(0x9E37_79B1).wrapping_add(k.wrapping_mul(0x85EB_CA6B)));
        WorldGen {
            seed,
            continental: p(1),
            erosion: p(2),
            ridges: p(3),
            detail: p(4),
            temperature: p(5),
            humidity: p(6),
            weird: p(7),
            river: p(8),
            warp_a: p(9),
            warp_b: p(10),
            jitter: p(11),
            dunes: p(12),
            density: p(13),
            patches: p(14),
            cave: p(15),
            strata: p(16),
            cave_a: p(17),
            cave_b: p(18),
            cave_width: p(19),
            cheese: p(20),
            entrance: p(21),
            ravine: p(22),
            ravine_gate: p(23),
        }
    }

    /// Yüzey yamaları (çakıl, kil, çamur, çam toprağı öbekleri) için ince
    /// gürültü, ~[-1, 1].
    #[inline]
    pub fn patch(&self, x: i32, y: i32, salt: f64) -> f64 {
        fbm2(&self.patches, x as f64 + salt * 1031.0, y as f64 - salt * 733.0, 2, 1.0 / 11.0) * SPREAD_2OCT
    }

    /// Bir sütunun yüzey yüksekliği ve iklimi (eğim hariç; bkz. `column`).
    pub fn column_raw(&self, x: i32, y: i32) -> Column {
        let fx = x as f64;
        let fy = y as f64;
        // Alan bükme: kıyılar ve biyom sınırları kıvrımlı olsun
        let wx = fx + fbm2(&self.warp_a, fx, fy, 2, 1.0 / 340.0) * SPREAD_2OCT * 72.0;
        let wy = fy + fbm2(&self.warp_b, fx, fy, 2, 1.0 / 340.0) * SPREAD_2OCT * 72.0;

        let continental =
            (fbm2(&self.continental, wx, wy, 4, 1.0 / 1150.0) * SPREAD_4OCT + CONTINENT_BIAS).clamp(-1.0, 1.0);
        let erosion = (fbm2(&self.erosion, wx, wy, 3, 1.0 / 760.0) * SPREAD_3OCT).clamp(-1.0, 1.0);
        let ridge_raw = fbm2(&self.ridges, fx, fy, 4, 1.0 / 390.0) * SPREAD_4OCT;
        let ridge = (1.0 - ridge_raw.abs()).clamp(0.0, 1.0).powf(2.0);
        let detail = fbm2(&self.detail, fx, fy, 4, 1.0 / 92.0) * SPREAD_4OCT;
        let temp_base = (fbm2(&self.temperature, wx, wy, 3, 1.0 / 1500.0) * SPREAD_3OCT).clamp(-1.0, 1.0);
        let humid_base =
            (fbm2(&self.humidity, wx + 7919.0, wy - 7919.0, 3, 1.0 / 1050.0) * SPREAD_3OCT).clamp(-1.0, 1.0);
        let weird = fbm2(&self.weird, fx, fy, 2, 1.0 / 520.0) * SPREAD_2OCT;
        // Biyom sınırını süsleyen ince titreşim (düz çizgi sınır olmasın)
        let jit = fbm2(&self.jitter, fx, fy, 2, 1.0 / 26.0) * SPREAD_2OCT;
        let temp = temp_base + jit * 0.045;
        let humid = humid_base - jit * 0.045;

        // Kara ağırlığı: okyanusta 0, iç karada 1
        let land = smoothstep(-0.07, 0.12, continental);
        let mut h = spline(continental, &CONTINENT_SPLINE);

        // Dağlar (düşük erozyon) ve tepeler (orta erozyon)
        let mountain = smoothstep(-0.45, -0.85, erosion) * land;
        let hills = smoothstep(0.45, -0.1, erosion) * land;
        h += detail * (2.2 + 7.5 * hills + 5.0 * mountain);
        h += mountain * (10.0 + 96.0 * ridge);

        // Nehirler: alan bükmeli tek bir gürültünün sıfır çizgisi; vadi geniş,
        // yatak dar. Yalnızca karada; denize yaklaştıkça zaten deniz seviyesinde.
        let rwx = fx + fbm2(&self.warp_b, fx + 311.0, fy - 911.0, 2, 1.0 / 210.0) * SPREAD_2OCT * 36.0;
        let rwy = fy + fbm2(&self.warp_a, fx - 523.0, fy + 127.0, 2, 1.0 / 210.0) * SPREAD_2OCT * 36.0;
        let rv = (fbm2(&self.river, rwx, rwy, 3, 1.0 / 780.0) * SPREAD_3OCT).abs();
        let river_land = smoothstep(-0.03, 0.08, continental);
        let channel = smoothstep(RIVER_CHANNEL, RIVER_CHANNEL * 0.35, rv) * river_land;
        let valley = smoothstep(RIVER_VALLEY, RIVER_CHANNEL, rv) * river_land;
        if h > 64.0 {
            h -= (h - 64.0) * valley * 0.6;
        }
        let bed = 59.0 + 4.5 * (rv / RIVER_CHANNEL).min(1.0);
        h = lerp(h, h.min(bed), channel);

        // Özel bölgeler: volkan konisi ve krateri
        if weird > WEIRD_VOLCANO {
            let k = ((weird - WEIRD_VOLCANO) / (WEIRD_CRATER - WEIRD_VOLCANO)).min(1.0);
            h += k.powf(1.35) * 52.0 * land;
            if weird > WEIRD_CRATER {
                h -= ((weird - WEIRD_CRATER) / 0.12).min(1.0) * 15.0 * land;
            }
        }

        // Bataklık: ılıman, nemli alçak arazi neredeyse deniz seviyesine yassılır
        let swamp_w = smoothstep(0.32, 0.48, humid_base)
            * smoothstep(-0.28, -0.12, temp_base)
            * smoothstep(0.42, 0.28, temp_base)
            * smoothstep(80.0, 70.0, h)
            * land
            * (1.0 - valley);
        h = lerp(h, 63.4 + detail * 0.9, swamp_w);

        // Çöl kumulları
        let desert_w = smoothstep(0.42, 0.6, temp_base) * smoothstep(0.32, 0.14, humid_base) * land * (1.0 - mountain);
        if desert_w > 0.0 {
            let d = fbm2(&self.dunes, fx * 1.0 + fy * 0.35, fy * 0.8, 2, 1.0 / 30.0) * SPREAD_2OCT;
            let dune = (1.0 - d.abs()).clamp(0.0, 1.0).powf(3.0) * 6.5;
            h += desert_w * dune * (1.0 - channel);
        }

        // 3B gürültü genliği: dağda sarp yamaç ve sarkan kaya, düzlükte hafif
        let near_water = smoothstep(62.0, 72.0, h);
        let rugged = (1.1 + 3.0 * hills + 15.0 * mountain) * near_water * (1.0 - valley * 0.9) * (1.0 - swamp_w)
            * (1.0 - desert_w * 0.7);

        let biome = self.pick_biome(h, temp, humid, continental, mountain, channel, weird, land, swamp_w);
        Column {
            surface: h as f32,
            rugged: rugged as f32,
            temp: temp as f32,
            humid: humid as f32,
            continental: continental as f32,
            mountain: mountain as f32,
            river: channel as f32,
            weird: weird as f32,
            slope: 0.0,
            biome,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn pick_biome(
        &self,
        h: f64,
        temp: f64,
        humid: f64,
        continental: f64,
        mountain: f64,
        channel: f64,
        weird: f64,
        land: f64,
        swamp_w: f64,
    ) -> Biome {
        let t_alt = temp - (h - 92.0).max(0.0) / 110.0;
        if channel > 0.35 && h < 64.5 {
            return if t_alt < -0.62 { Biome::FrozenRiver } else { Biome::River };
        }
        if h < 61.5 {
            return if temp < -0.68 { Biome::FrozenOcean } else { Biome::Ocean };
        }
        if h < 65.6 && continental < 0.08 && mountain < 0.25 {
            return if temp < -0.62 { Biome::SnowyBeach } else { Biome::Beach };
        }
        if land > 0.5 && h >= 66.0 {
            if weird > WEIRD_VOLCANO {
                return Biome::Volcano;
            }
            if weird > WEIRD_SPECIAL {
                return if temp >= 0.0 { Biome::CrimsonForest } else { Biome::MushroomForest };
            }
        }
        if mountain > 0.4 && h > 104.0 {
            return if t_alt < -0.55 { Biome::SnowyPeaks } else { Biome::Mountains };
        }
        if temp < -0.62 {
            if humid > -0.05 { Biome::SnowyTaiga } else { Biome::SnowyTundra }
        } else if temp < -0.25 {
            if humid > -0.2 { Biome::Taiga } else { Biome::Plains }
        } else if temp < 0.3 {
            if swamp_w > 0.5 {
                Biome::Swamp
            } else if humid > 0.34 {
                Biome::BirchForest
            } else if humid > 0.04 {
                Biome::Forest
            } else {
                Biome::Plains
            }
        } else if temp < 0.58 {
            if humid > 0.24 { Biome::Forest } else { Biome::Savanna }
        } else if humid > 0.36 {
            Biome::Savanna
        } else {
            Biome::Desert
        }
    }

    /// Sütun bilgisi (eğim dahil).
    pub fn column(&self, x: i32, y: i32) -> Column {
        let mut c = self.column_raw(x, y);
        let sx0 = self.column_raw(x - 1, y).surface;
        let sx1 = self.column_raw(x + 1, y).surface;
        let sy0 = self.column_raw(x, y - 1).surface;
        let sy1 = self.column_raw(x, y + 1).surface;
        c.slope = ((sx1 - sx0).abs().max((sy1 - sy0).abs())) * 0.5;
        c
    }

    /// 3B yoğunluk gürültüsü, ızgara noktasında (x, y, z ızgara aralığının katları).
    #[inline]
    fn grid_noise(&self, gx: i32, gy: i32, gz: i32) -> f64 {
        fbm3(&self.density, gx as f64 / 44.0, gy as f64 / 44.0, gz as f64 / 30.0, 3) * SPREAD_3OCT
    }

    /// Tek bir noktada (enterpolasyonlu) 3B gürültü — chunk üretimiyle birebir aynı.
    pub fn density_noise(&self, x: i32, y: i32, z: i32) -> f64 {
        let (gx, gy, gz) = (x.div_euclid(GRID) * GRID, y.div_euclid(GRID) * GRID, z.div_euclid(GRID) * GRID);
        let mut s = [0.0f64; 8];
        for (i, v) in s.iter_mut().enumerate() {
            let (dx, dy, dz) = ((i & 1) as i32, ((i >> 1) & 1) as i32, ((i >> 2) & 1) as i32);
            *v = self.grid_noise(gx + dx * GRID, gy + dy * GRID, gz + dz * GRID);
        }
        trilerp(&s, x - gx, y - gy, z - gz)
    }

    /// Tek bir sütunun arazi tepesi (en üst dolu blok; ağaç/yapı hariç).
    /// Izgara hücresi başına 8 örnek bir kez hesaplanır (chunk üretimiyle
    /// birebir aynı enterpolasyon).
    pub fn top_solid(&self, col: &Column, x: i32, y: i32) -> i32 {
        let (lo, hi) = col.band();
        let gx = x.div_euclid(GRID) * GRID;
        let gy = y.div_euclid(GRID) * GRID;
        let (ox, oy) = (x - gx, y - gy);
        let mut cell_z = i32::MIN;
        let mut s = [0.0f64; 8];
        // `hi` her zaman boşluk
        let mut z = hi - 1;
        while z > lo {
            let gz = z.div_euclid(GRID) * GRID;
            if gz != cell_z {
                for (i, v) in s.iter_mut().enumerate() {
                    let (dx, dy, dz) = ((i & 1) as i32, ((i >> 1) & 1) as i32, ((i >> 2) & 1) as i32);
                    *v = self.grid_noise(gx + dx * GRID, gy + dy * GRID, gz + dz * GRID);
                }
                cell_z = gz;
            }
            if is_solid(col, z, trilerp(&s, ox, oy, z - gz)) {
                return z;
            }
            z -= 1;
        }
        lo
    }
}

/// Yoğunluk testi: yüzeyin altı dolu, 3B gürültü yüzeyi oynatır (sarp yamaç,
/// sarkan kaya). `noise` enterpolasyonlu ızgara gürültüsü.
#[inline]
pub fn is_solid(col: &Column, z: i32, noise: f64) -> bool {
    (col.surface as f64 - z as f64) + col.rugged as f64 * noise > 0.0
}

/// Bir chunk'ın 3B yoğunluk gürültüsü ızgarası: x, y'de 5 nokta (0..16),
/// z'de chunk tabanının 4 altından `z_levels` nokta.
pub struct DensityGrid {
    z_base: i32,
    z_levels: i32,
    samples: Vec<f64>,
}

impl DensityGrid {
    pub fn new(wg: &WorldGen, cx: i32, cy: i32, z_from: i32, z_to: i32) -> Self {
        let z_base = z_from.div_euclid(GRID) * GRID;
        let z_levels = (z_to - z_base).div_euclid(GRID) + 2;
        let mut samples = Vec::with_capacity((25 * z_levels) as usize);
        for gz in 0..z_levels {
            for gy in 0..5 {
                for gx in 0..5 {
                    samples.push(wg.grid_noise(cx * 16 + gx * GRID, cy * 16 + gy * GRID, z_base + gz * GRID));
                }
            }
        }
        DensityGrid { z_base, z_levels, samples }
    }

    /// Chunk içi (lx, ly) ve dünya z'sinde enterpolasyonlu gürültü.
    #[inline]
    pub fn noise(&self, lx: i32, ly: i32, z: i32) -> f64 {
        let (gx, ox) = (lx / GRID, lx % GRID);
        let (gy, oy) = (ly / GRID, ly % GRID);
        let rz = z - self.z_base;
        let (gz, oz) = (rz.div_euclid(GRID), rz.rem_euclid(GRID));
        debug_assert!(gz >= 0 && gz + 1 < self.z_levels);
        let at = |dx: i32, dy: i32, dz: i32| self.samples[(((gz + dz) * 5 + gy + dy) * 5 + gx + dx) as usize];
        let s = [
            at(0, 0, 0),
            at(1, 0, 0),
            at(0, 1, 0),
            at(1, 1, 0),
            at(0, 0, 1),
            at(1, 0, 1),
            at(0, 1, 1),
            at(1, 1, 1),
        ];
        trilerp(&s, ox, oy, oz)
    }
}

/// Izgara köşelerindeki 8 örnekten (i: bit0 x, bit1 y, bit2 z) üç doğrusal
/// enterpolasyon; ox/oy/oz ızgara hücresi içindeki konum (0..GRID).
#[inline]
pub fn trilerp(s: &[f64; 8], ox: i32, oy: i32, oz: i32) -> f64 {
    let fx = ox as f64 / GRID as f64;
    let fy = oy as f64 / GRID as f64;
    let fz = oz as f64 / GRID as f64;
    let x00 = lerp(s[0], s[1], fx);
    let x10 = lerp(s[2], s[3], fx);
    let x01 = lerp(s[4], s[5], fx);
    let x11 = lerp(s[6], s[7], fx);
    let y0 = lerp(x00, x10, fy);
    let y1 = lerp(x01, x11, fy);
    lerp(y0, y1, fz).clamp(-1.0, 1.0)
}

/// Bir chunk sütununun (16×16) sütun bilgileri + arazi tepeleri. Aynı sütundaki
/// chunk katmanları bunu paylaşır (iş parçacığı başına önbellek).
pub struct ChunkColumns {
    pub cx: i32,
    pub cy: i32,
    pub cols: Vec<Column>,
    /// Sütunun 3×3 komşuluğundaki en alçak yüzey (su kıyısında mağara mühürü).
    pub min_near_surface: Vec<f32>,
    tops: RefCell<Option<[i32; 256]>>,
}

impl ChunkColumns {
    fn build(wg: &WorldGen, cx: i32, cy: i32) -> Self {
        // 18×18 ham sütun (eğim için 1 blok kenar)
        let mut raw = Vec::with_capacity(18 * 18);
        for ly in -1..17 {
            for lx in -1..17 {
                raw.push(wg.column_raw(cx * 16 + lx, cy * 16 + ly));
            }
        }
        let at = |lx: i32, ly: i32| &raw[((ly + 1) * 18 + lx + 1) as usize];
        let mut cols = Vec::with_capacity(256);
        let mut min_near_surface = Vec::with_capacity(256);
        for ly in 0..16 {
            for lx in 0..16 {
                let mut c = *at(lx, ly);
                let dx = (at(lx + 1, ly).surface - at(lx - 1, ly).surface).abs();
                let dy = (at(lx, ly + 1).surface - at(lx, ly - 1).surface).abs();
                c.slope = dx.max(dy) * 0.5;
                cols.push(c);
                let mut m = f32::MAX;
                for oy in -1..=1 {
                    for ox in -1..=1 {
                        m = m.min(at(lx + ox, ly + oy).surface);
                    }
                }
                min_near_surface.push(m);
            }
        }
        ChunkColumns { cx, cy, cols, min_near_surface, tops: RefCell::new(None) }
    }

    #[inline]
    pub fn at(&self, lx: i32, ly: i32) -> &Column {
        &self.cols[(ly * 16 + lx) as usize]
    }

    /// Sütun başına arazi tepesi (en üst dolu blok).
    pub fn tops(&self, wg: &WorldGen) -> [i32; 256] {
        if let Some(t) = *self.tops.borrow() {
            return t;
        }
        let mut t = [0i32; 256];
        for ly in 0..16 {
            for lx in 0..16 {
                t[(ly * 16 + lx) as usize] = wg.top_solid(self.at(lx, ly), self.cx * 16 + lx, self.cy * 16 + ly);
            }
        }
        *self.tops.borrow_mut() = Some(t);
        t
    }
}

#[derive(Default)]
struct GenCache {
    generator: Option<Rc<WorldGen>>,
    columns: HashMap<(i32, i32), Rc<ChunkColumns>>,
}

thread_local! {
    static CACHE: RefCell<GenCache> = RefCell::new(GenCache::default());
}

/// İş parçacığına özel üretici (aynı tohum için tekrar kurulmaz).
pub fn world_gen(seed: u32) -> Rc<WorldGen> {
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if let Some(g) = &c.generator {
            if g.seed == seed {
                return g.clone();
            }
        }
        let g = Rc::new(WorldGen::new(seed));
        c.generator = Some(g.clone());
        c.columns.clear();
        g
    })
}

/// Chunk sütununun sütun bilgileri (önbellekli).
pub fn chunk_columns(wg: &Rc<WorldGen>, cx: i32, cy: i32) -> Rc<ChunkColumns> {
    CACHE.with(|c| {
        let mut c = c.borrow_mut();
        if let Some(cols) = c.columns.get(&(cx, cy)) {
            return cols.clone();
        }
        if c.columns.len() >= 192 {
            c.columns.clear();
        }
        let cols = Rc::new(ChunkColumns::build(wg, cx, cy));
        c.columns.insert((cx, cy), cols.clone());
        cols
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Ölçüm: 3B fbm yüzdelikleri (mağara eşikleri için).
    #[test]
    #[ignore]
    fn print_noise3_quantiles() {
        let g = WorldGen::new(777);
        for oct in [1u32, 2] {
            let mut v = Vec::new();
            for i in 0..60_000 {
                let (x, y, z) = ((i % 40) as f64 * 3.7, ((i / 40) % 40) as f64 * 4.1, (i / 1600) as f64 * 2.9);
                v.push(fbm3(&g.cave_a, x, y, z, oct));
            }
            v.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let q = |p: f64| v[((v.len() - 1) as f64 * p) as usize];
            println!(
                "3d {oct}oct: q05 {:.3} q25 {:.3} q50 {:.3} q75 {:.3} q95 {:.3} q98 {:.3} q99 {:.3}",
                q(0.05), q(0.25), q(0.5), q(0.75), q(0.95), q(0.98), q(0.99)
            );
        }
    }

    /// Ölçüm: ham fbm alanlarının yüzdelikleri (eşik seçimi için).
    #[test]
    #[ignore]
    fn print_noise_quantiles() {
        let g = WorldGen::new(777);
        let mut f: Vec<(&str, Vec<f64>)> = vec![("2oct", vec![]), ("3oct", vec![]), ("4oct", vec![])];
        for i in 0..90_000 {
            let x = (i % 300) as f64 * 97.0 - 15000.0;
            let y = (i / 300) as f64 * 89.0 - 15000.0;
            f[0].1.push(fbm2(&g.weird, x, y, 2, 1.0 / 520.0));
            f[1].1.push(fbm2(&g.temperature, x, y, 3, 1.0 / 820.0));
            f[2].1.push(fbm2(&g.continental, x, y, 4, 1.0 / 1150.0));
        }
        for (name, mut v) in f {
            v.sort_by(|a, b| a.partial_cmp(b).unwrap());
            let q = |p: f64| v[((v.len() - 1) as f64 * p) as usize];
            println!(
                "{name}: q01 {:.3} q05 {:.3} q25 {:.3} q50 {:.3} q75 {:.3} q95 {:.3} q98 {:.3} q99 {:.3} q995 {:.3} max {:.3}",
                q(0.01), q(0.05), q(0.25), q(0.5), q(0.75), q(0.95), q(0.98), q(0.99), q(0.995), v[v.len() - 1]
            );
        }
    }

    /// Kuşbakışı biyom + gölgeli yükseklik haritası (WORLDGEN_MAP=dosya.png
    /// SEED=n ile elle çalıştırılır).
    #[test]
    #[ignore]
    fn render_biome_map() {
        let path = std::env::var("WORLDGEN_MAP").unwrap_or_else(|_| "biome_map.png".into());
        let seed: u32 = std::env::var("SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(12345);
        let scale: i32 = std::env::var("SCALE").ok().and_then(|s| s.parse().ok()).unwrap_or(4);
        let size = 1024i32;
        let g = WorldGen::new(seed);
        let mut img = image::RgbImage::new(size as u32, size as u32);
        let mut prev_row: Vec<f32> = vec![0.0; size as usize];
        for py in 0..size {
            for px in 0..size {
                let x = (px - size / 2) * scale;
                let y = (size / 2 - py) * scale;
                let c = g.column_raw(x, y);
                let col: [f32; 3] = match c.biome {
                    Biome::Ocean => [0.16, 0.33, 0.70],
                    Biome::FrozenOcean => [0.55, 0.68, 0.86],
                    Biome::River => [0.22, 0.45, 0.85],
                    Biome::FrozenRiver => [0.65, 0.78, 0.92],
                    Biome::Beach => [0.86, 0.80, 0.55],
                    Biome::SnowyBeach => [0.85, 0.86, 0.85],
                    Biome::Plains => [0.48, 0.72, 0.33],
                    Biome::Forest => [0.20, 0.50, 0.20],
                    Biome::BirchForest => [0.36, 0.62, 0.33],
                    Biome::Taiga => [0.20, 0.42, 0.36],
                    Biome::SnowyTaiga => [0.62, 0.74, 0.72],
                    Biome::SnowyTundra => [0.92, 0.94, 0.97],
                    Biome::Savanna => [0.70, 0.68, 0.32],
                    Biome::Desert => [0.92, 0.82, 0.52],
                    Biome::Swamp => [0.30, 0.40, 0.25],
                    Biome::Mountains => [0.55, 0.54, 0.52],
                    Biome::SnowyPeaks => [0.97, 0.97, 1.0],
                    Biome::CrimsonForest => [0.70, 0.16, 0.20],
                    Biome::MushroomForest => [0.62, 0.42, 0.58],
                    Biome::Volcano => [0.30, 0.10, 0.08],
                };
                // Kuzeybatıdan gölge: üst satırla yükseklik farkı
                let h = c.surface;
                let shade = if py > 0 { ((h - prev_row[px as usize]) * 0.06).clamp(-0.25, 0.25) } else { 0.0 };
                prev_row[px as usize] = h;
                let k = if h >= 64.0 { 1.0 + shade } else { 0.75 + (h - 40.0).max(0.0) / 96.0 };
                let px_col = image::Rgb([
                    (col[0] * k * 255.0).clamp(0.0, 255.0) as u8,
                    (col[1] * k * 255.0).clamp(0.0, 255.0) as u8,
                    (col[2] * k * 255.0).clamp(0.0, 255.0) as u8,
                ]);
                img.put_pixel(px as u32, py as u32, px_col);
            }
        }
        // Merkez işareti (doğma bölgesi)
        for d in -6..=6 {
            img.put_pixel((size / 2 + d) as u32, (size / 2) as u32, image::Rgb([255, 0, 0]));
            img.put_pixel((size / 2) as u32, (size / 2 + d) as u32, image::Rgb([255, 0, 0]));
        }
        img.save(&path).unwrap();
        println!("harita: {path}");
    }

    /// Her biyomun orijine en yakın (düz) noktası: görsel kontrol için.
    #[test]
    #[ignore]
    fn print_biome_locations() {
        let seed: u32 = std::env::var("SEED").ok().and_then(|s| s.parse().ok()).unwrap_or(12345);
        let g = WorldGen::new(seed);
        let mut best: HashMap<Biome, (i32, i32, i32, f32)> = HashMap::new();
        for r in (0..1600).step_by(16) {
            let steps = (r / 8).max(1);
            for k in 0..steps {
                let a = k as f64 / steps as f64 * std::f64::consts::TAU;
                let (x, y) = ((r as f64 * a.cos()) as i32, (r as f64 * a.sin()) as i32);
                let c = g.column(x, y);
                best.entry(c.biome).or_insert_with(|| (x, y, g.top_solid(&c, x, y), c.slope));
            }
        }
        let mut v: Vec<_> = best.into_iter().collect();
        v.sort_by_key(|(_, (x, y, _, _))| x.abs() + y.abs());
        for (b, (x, y, z, sl)) in v {
            println!("BIOME {:<18} x={x} y={y} z={z} eğim={sl:.2}", b.name());
        }
    }

    #[test]
    fn biomes_cover_a_varied_world() {
        let g = WorldGen::new(12345);
        let mut counts: HashMap<Biome, usize> = HashMap::new();
        let mut land = 0;
        let n = 120;
        for j in 0..n {
            for i in 0..n {
                let c = g.column_raw(i * 61 - 3600, j * 61 - 3600);
                *counts.entry(c.biome).or_default() += 1;
                if c.surface >= 64.0 {
                    land += 1;
                }
            }
        }
        let total = (n * n) as f64;
        let mut list: Vec<_> = counts.iter().map(|(b, c)| (b.name(), *c as f64 / total * 100.0)).collect();
        list.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap());
        println!("kara %{:.1}: {:?}", land as f64 / total * 100.0, list);
        let land_frac = land as f64 / total;
        assert!(land_frac > 0.45 && land_frac < 0.85, "kara oranı %{:.0}", land_frac * 100.0);
        for b in [
            Biome::Ocean,
            Biome::Plains,
            Biome::Forest,
            Biome::Taiga,
            Biome::Desert,
            Biome::Savanna,
            Biome::Mountains,
            Biome::River,
            Biome::Beach,
        ] {
            assert!(counts.get(&b).copied().unwrap_or(0) > 0, "{} hiç yok", b.name());
        }
    }

    #[test]
    fn density_noise_matches_grid_interpolation() {
        let g = WorldGen::new(5);
        // Izgara noktasında enterpolasyon örneğin kendisi
        assert!((g.density_noise(8, -12, 20) - g.grid_noise(8, -12, 20).clamp(-1.0, 1.0)).abs() < 1e-12);
        // Hücre içinde komşu ızgara değerleri arasında
        let v = g.density_noise(9, -11, 21);
        assert!(v.is_finite() && v.abs() < 2.0);
    }

    #[test]
    fn chunk_density_grid_matches_single_point_queries() {
        let g = WorldGen::new(31);
        let grid = DensityGrid::new(&g, -3, 7, 60, 90);
        for (lx, ly, z) in [(0, 0, 60), (5, 9, 61), (15, 15, 89), (7, 3, 75), (12, 0, 88)] {
            let a = grid.noise(lx, ly, z);
            let b = g.density_noise(-3 * 16 + lx, 7 * 16 + ly, z);
            assert_eq!(a.to_bits(), b.to_bits(), "ızgara ile tek nokta farklı ({lx},{ly},{z})");
        }
    }

    #[test]
    fn top_solid_is_within_the_band_and_consistent() {
        let g = WorldGen::new(99);
        for i in 0..200 {
            let (x, y) = (i * 37 - 3000, i * 53 - 4000);
            let c = g.column(x, y);
            let t = g.top_solid(&c, x, y);
            let (lo, hi) = c.band();
            assert!(t >= lo && t <= hi, "tepe bant dışında");
            // Tepenin üstü boş, kendisi dolu
            assert!(is_solid(&c, t, g.density_noise(x, y, t)) || t == lo);
            assert!(!is_solid(&c, t + 1, g.density_noise(x, y, t + 1)));
        }
    }
}
