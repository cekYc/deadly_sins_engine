// ============================================================================
//  IŞIK MOTORU (v0.3)
// ----------------------------------------------------------------------------
//  Işık artık dünyada kalıcı olarak "yayılıp" saklanmıyor; bir chunk örülürken
//  merkez chunk + çevresindeki 26 chunk'tan (48×48×48 blok) işçi iş parçacığında
//  baştan hesaplanıyor:
//
//  * Gökyüzü ışığı: sütun gökyüzünü görüyorsa (yukarıdaki yüklü chunk'lar ya da
//    dünya üreticisi söyler) 15 olarak aşağı iner; yaprak ve su her blokta biraz
//    söndürür, katı blok keser. Sonra her yöne bloktan bloğa 1 azalarak yayılır
//    (ağaç altı, yamaç altı ve mağara ağızları doğal olarak gölgelenir).
//  * Blok ışığı RENKLİ (R, G, B ayrı kanallar): ışık taşı sıcak beyaz, lav
//    turuncu, kamp ateşi kızıl-sarı, yanan elektrik lambası sarı.
//  * Bölge chunk'tan 16 blok taştığı için 15 blok menzilli tüm kaynaklar
//    görülür: komşu chunk'lar sınır hücrelerinde aynı sonucu bulur (dikiş yok).
//
//  Çıktı: merkez chunk + 1 blok kenar (18³) için ışık; örücü bunu köşe başına
//  yumuşak ışık ve köşe gölgesi (AO) için kullanır. Merkez chunk'ın ışığı ayrıca
//  blok verisine (bit 8-11 gökyüzü, 12-15 blok ışığı) geri yazılır; yere düşen
//  eşyalar, yaratıklar gibi dinamik nesneler oradan okur.
// ============================================================================

/// Bölge kenarı (3 chunk).
pub const REGION: usize = 48;
const R3: usize = REGION * REGION * REGION;

/// Örücünün kullandığı ışık alanı: merkez chunk + 1 blok kenar.
pub const FIELD: usize = 18;

/// Tam opak (ışığı keser).
pub const OPAQUE: u8 = 15;

/// Bloğun ışık geçirgenliği: 0 = tamamen geçirir (hava, cam, bitki), 1 = biraz
/// söndürür (yaprak, su, buz), 15 = keser.
#[inline]
pub fn opacity(raw: u32) -> u8 {
    let id = raw & 0xFF;
    match id {
        0 => 0,
        6 | 100..=106 => 1, // su
        7 | 40 | 41 | 140 => 1, // yapraklar
        15 => 1, // buz
        _ => {
            if crate::blocks::def(id).transparent {
                0
            } else {
                OPAQUE
            }
        }
    }
}

/// Bloğun yaydığı ışık (R, G, B; 0-15).
#[inline]
pub fn emission(raw: u32) -> [u8; 3] {
    let id = raw & 0xFF;
    match id {
        9 => [15, 14, 11],  // ışık taşı: sıcak beyaz
        138 => [15, 8, 3],  // lav: turuncu
        36 => [14, 10, 5],  // kamp ateşi
        _ if id == crate::blocks::ELECTRIC_LAMP_ID && (raw >> 28) & 1 == 1 => [15, 13, 8], // yanan lamba
        _ => [0, 0, 0],
    }
}

/// Işığı etkileyen özellik sınıfı (değişince komşu chunk'ların ışığı yenilenir).
#[inline]
pub fn light_class(raw: u32) -> u8 {
    let e = emission(raw);
    let emits = (e[0] | e[1] | e[2]) != 0;
    match (opacity(raw), emits) {
        (_, true) => 3 + ((raw & 0xFF) as u8 % 61), // her ışık kaynağı ayrı
        (0, false) => 0,
        (OPAQUE, false) => 2,
        _ => 1,
    }
}

/// 3×3×3 chunk komşuluğu; merkez chunk (0,0,0). Eksik chunk'lar işaretlenir.
pub struct Neighborhood {
    data: Vec<u32>,
    present: u32,
}

impl Default for Neighborhood {
    fn default() -> Self {
        Self::new()
    }
}

impl Neighborhood {
    pub fn new() -> Self {
        Self { data: vec![0; 27 * 4096], present: 0 }
    }

    #[inline]
    pub fn slot(dx: i32, dy: i32, dz: i32) -> usize {
        ((dz + 1) * 9 + (dy + 1) * 3 + (dx + 1)) as usize
    }

    pub fn set(&mut self, dx: i32, dy: i32, dz: i32, chunk: &[u32; 4096]) {
        let s = Self::slot(dx, dy, dz);
        self.data[s * 4096..(s + 1) * 4096].copy_from_slice(chunk);
        self.present |= 1 << s;
    }

    #[inline]
    pub fn has(&self, dx: i32, dy: i32, dz: i32) -> bool {
        self.present & (1 << Self::slot(dx, dy, dz)) != 0
    }

    /// Merkez chunk'a göre yerel koordinat (-16..32). Eksik chunk → None.
    #[inline]
    pub fn raw(&self, x: i32, y: i32, z: i32) -> Option<u32> {
        let (cx, cy, cz) = (x >> 4, y >> 4, z >> 4);
        if !(-1..=1).contains(&cx) || !(-1..=1).contains(&cy) || !(-1..=1).contains(&cz) {
            return None;
        }
        let s = Self::slot(cx, cy, cz);
        if self.present & (1 << s) == 0 {
            return None;
        }
        Some(self.data[s * 4096 + (((z & 15) << 8) | ((y & 15) << 4) | (x & 15)) as usize])
    }

    /// Örücü için ham blok verisi: eksik chunk hava sayılır.
    #[inline]
    pub fn get(&self, x: i32, y: i32, z: i32) -> u32 {
        self.raw(x, y, z).unwrap_or(0)
    }

    #[inline]
    pub fn block(&self, x: i32, y: i32, z: i32) -> u32 {
        self.get(x, y, z) & 0xFF
    }

    pub fn center(&self) -> &[u32] {
        let s = Self::slot(0, 0, 0);
        &self.data[s * 4096..(s + 1) * 4096]
    }
}

/// Bölgenin tepesinde (z = 48) gökyüzünü gören sütunlar: bit (y * 48 + x).
#[derive(Clone)]
pub struct SkyMask(pub [u64; 36]);

impl SkyMask {
    pub fn all_open() -> Self {
        SkyMask([u64::MAX; 36])
    }

    pub fn all_closed() -> Self {
        SkyMask([0; 36])
    }

    #[inline]
    pub fn get(&self, x: usize, y: usize) -> bool {
        let i = y * REGION + x;
        self.0[i >> 6] & (1 << (i & 63)) != 0
    }

    #[inline]
    pub fn set(&mut self, x: usize, y: usize, open: bool) {
        let i = y * REGION + x;
        if open {
            self.0[i >> 6] |= 1 << (i & 63);
        } else {
            self.0[i >> 6] &= !(1 << (i & 63));
        }
    }
}

/// Merkez chunk + 1 blok kenar için ışık: (gökyüzü, R, G, B) 0-15.
pub struct LightField {
    cells: Vec<[u8; 4]>,
}

impl LightField {
    /// Yerel koordinat -1..=16.
    #[inline]
    pub fn get(&self, x: i32, y: i32, z: i32) -> [u8; 4] {
        let (x, y, z) = ((x + 1) as usize, (y + 1) as usize, (z + 1) as usize);
        self.cells[(z * FIELD + y) * FIELD + x]
    }

    /// Tamamı aynı ışıkta alan (testler ve boş durumlar için).
    pub fn uniform(light: [u8; 4]) -> Self {
        LightField { cells: vec![light; FIELD * FIELD * FIELD] }
    }

    /// Merkez chunk'ın ışığı, blok verisinin bit 8-15'ine yazılacak biçimde:
    /// alt 4 bit gökyüzü, üst 4 bit en parlak blok ışığı kanalı.
    pub fn packed_center(&self) -> Vec<u8> {
        let mut out = vec![0u8; 4096];
        for z in 0..16 {
            for y in 0..16 {
                for x in 0..16 {
                    let l = self.get(x, y, z);
                    let block = l[1].max(l[2]).max(l[3]);
                    out[((z << 8) | (y << 4) | x) as usize] = (l[0] & 15) | (block << 4);
                }
            }
        }
        out
    }
}

// Bölge, her yönde 1 hücre opak dolgu ile 50³ dizide tutulur: komşu
// adımlarında sınır denetimi gerekmez (dolgu hücreleri ışığı hep keser).
const P: usize = REGION + 2;
const P2: usize = P * P;
const P3: usize = P * P * P;
const NEIGHBOURS: [isize; 6] = [1, -1, P as isize, -(P as isize), P2 as isize, -(P2 as isize)];

#[inline]
fn pidx(x: usize, y: usize, z: usize) -> usize {
    ((z + 1) * P + (y + 1)) * P + (x + 1)
}

/// Seviye kovalı yayılım (Dijkstra benzeri): her hücre son seviyesinde bir kez
/// işlenir. `buckets[l]` = seviyesi l olan, komşularına ışık verecek hücreler.
fn spread(level: &mut [u8], opa: &[u8], buckets: &mut [Vec<u32>; 16]) {
    for l in (2..16usize).rev() {
        let mut bucket = std::mem::take(&mut buckets[l]);
        for &i in &bucket {
            let i = i as usize;
            if level[i] as usize != l {
                continue; // daha parlak bir yoldan güncellendi
            }
            for d in NEIGHBOURS {
                let n = (i as isize + d) as usize;
                let o = opa[n];
                if o >= OPAQUE {
                    continue;
                }
                let nl = (l as u8).saturating_sub(1 + o);
                if nl > level[n] {
                    level[n] = nl;
                    if nl >= 2 {
                        buckets[nl as usize].push(n as u32);
                    }
                }
            }
        }
        bucket.clear();
        buckets[l] = bucket; // ayrılmış belleği yeniden kullan
    }
}

/// Komşuluk + gökyüzü maskesinden ışık alanını hesaplar.
pub fn compute_light(nb: &Neighborhood, sky: &SkyMask) -> LightField {
    // 1) Opaklık ve ışık kaynakları. Eksik chunk: üst katmanda hava (gökyüzü
    //    ışığı inebilsin), diğerlerinde opak (bilinmeyen yerden ışık sızmasın).
    let mut opa = vec![OPAQUE; P3];
    let mut emitters: Vec<(u32, [u8; 3])> = Vec::new();
    for dz in -1..=1 {
        for dy in -1..=1 {
            for dx in -1..=1 {
                let s = Neighborhood::slot(dx, dy, dz);
                let base_x = ((dx + 1) * 16) as usize;
                let base_y = ((dy + 1) * 16) as usize;
                let base_z = ((dz + 1) * 16) as usize;
                if nb.present & (1 << s) == 0 {
                    if dz == 1 {
                        for z in 0..16 {
                            for y in 0..16 {
                                let row = pidx(base_x, base_y + y, base_z + z);
                                opa[row..row + 16].fill(0);
                            }
                        }
                    }
                    continue;
                }
                let chunk = &nb.data[s * 4096..(s + 1) * 4096];
                for z in 0..16 {
                    for y in 0..16 {
                        let row = pidx(base_x, base_y + y, base_z + z);
                        let src = (z << 8) | (y << 4);
                        for x in 0..16 {
                            let raw = chunk[src | x];
                            if raw & 0xFF == 0 {
                                opa[row + x] = 0;
                                continue;
                            }
                            opa[row + x] = opacity(raw);
                            let e = emission(raw);
                            if (e[0] | e[1] | e[2]) != 0 {
                                emitters.push(((row + x) as u32, e));
                            }
                        }
                    }
                }
            }
        }
    }

    let mut buckets: [Vec<u32>; 16] = Default::default();

    // 2) Gökyüzü ışığı: açık sütunlarda tepeden aşağı (hava/camda kayıpsız)
    let mut sky_l = vec![0u8; P3];
    let mut lit: Vec<u32> = Vec::with_capacity(R3 / 2);
    for y in 0..REGION {
        for x in 0..REGION {
            if !sky.get(x, y) {
                continue;
            }
            let mut l = 15u8;
            for z in (0..REGION).rev() {
                let i = pidx(x, y, z);
                let o = opa[i];
                if o >= OPAQUE {
                    break;
                }
                l = l.saturating_sub(o);
                if l == 0 {
                    break;
                }
                sky_l[i] = l;
                lit.push(i as u32);
            }
        }
    }
    // Yalnızca yatayda daha karanlık bir komşuya ışık verebilecek hücreler
    // yayılıma girer (açık arazinin içi kuyruğa hiç girmez)
    for &i in &lit {
        let i = i as usize;
        let l = sky_l[i];
        if l < 2 {
            continue;
        }
        let feeds = |n: usize| {
            let o = opa[n];
            o < OPAQUE && l.saturating_sub(1 + o) > sky_l[n]
        };
        if feeds(i + 1) || feeds(i - 1) || feeds(i + P) || feeds(i - P) || feeds(i - P2) {
            buckets[l as usize].push(i as u32);
        }
    }
    spread(&mut sky_l, &opa, &mut buckets);

    // 3) Renkli blok ışığı: her kanal ayrı yayılır
    let mut chans: [Vec<u8>; 3] = [Vec::new(), Vec::new(), Vec::new()];
    if !emitters.is_empty() {
        for (c, level) in chans.iter_mut().enumerate() {
            *level = vec![0u8; P3];
            for &(i, e) in &emitters {
                if e[c] > level[i as usize] {
                    level[i as usize] = e[c];
                    if e[c] >= 2 {
                        buckets[e[c] as usize].push(i);
                    }
                }
            }
            spread(level, &opa, &mut buckets);
        }
    }

    // 4) Merkez + 1 kenar (bölgede 15..=32)
    let mut cells = vec![[0u8; 4]; FIELD * FIELD * FIELD];
    for z in 0..FIELD {
        for y in 0..FIELD {
            for x in 0..FIELD {
                let i = pidx(x + 15, y + 15, z + 15);
                let mut l = [sky_l[i], 0, 0, 0];
                if !emitters.is_empty() {
                    l[1] = chans[0][i];
                    l[2] = chans[1][i];
                    l[3] = chans[2][i];
                }
                cells[(z * FIELD + y) * FIELD + x] = l;
            }
        }
    }
    LightField { cells }
}

/// Işık seviyesinin (0-15, kesirli olabilir) algısal parlaklığı (0-1).
#[inline]
pub fn brightness(level: f32) -> f32 {
    (level / 15.0).clamp(0.0, 1.0).powf(1.45)
}

/// Köşe ışığını (seviye) ve gölge çarpanını vertex baytlarına çevirir:
/// [gökyüzü, R, G, B] 0-255.
#[inline]
pub fn bake(levels: [f32; 4], shade: f32) -> [u8; 4] {
    let q = |l: f32| (brightness(l) * shade * 255.0).round().clamp(0.0, 255.0) as u8;
    [q(levels[0]), q(levels[1]), q(levels[2]), q(levels[3])]
}

/// Eski (gökyüzü, meşale) seviye çiftinden vertex ışığı — dinamik nesneler
/// (yere düşen eşya, yaratık, makine parçası) için. Meşale ışığı sıcak beyaz.
#[inline]
pub fn light_from_levels(sky: f32, torch: f32, shade: f32) -> [u8; 4] {
    bake([sky, torch, torch * 0.92, torch * 0.8], shade)
}

/// Işıktan etkilenmeyen tam parlak çizim (güneş, ışık kaynağı modelleri).
pub const FULLBRIGHT: [u8; 4] = [255, 255, 255, 255];

#[cfg(test)]
mod tests {
    use super::*;

    const STONE: u32 = 2;
    const GLOW: u32 = 9;

    fn filled(id: u32) -> [u32; 4096] {
        [id; 4096]
    }

    /// Bütün komşuluğu tek bir chunk deseniyle doldurur.
    fn neighborhood(f: impl Fn(i32, i32, i32) -> u32) -> Neighborhood {
        let mut nb = Neighborhood::new();
        for dz in -1..=1 {
            for dy in -1..=1 {
                for dx in -1..=1 {
                    let mut c = [0u32; 4096];
                    for z in 0..16 {
                        for y in 0..16 {
                            for x in 0..16 {
                                c[(z * 256 + y * 16 + x) as usize] = f(dx * 16 + x, dy * 16 + y, dz * 16 + z);
                            }
                        }
                    }
                    nb.set(dx, dy, dz, &c);
                }
            }
        }
        nb
    }

    #[test]
    fn open_sky_is_full_daylight_and_ground_is_dark() {
        // z < 8 taş, üstü hava
        let nb = neighborhood(|_, _, z| if z < 8 { STONE } else { 0 });
        let f = compute_light(&nb, &SkyMask::all_open());
        assert_eq!(f.get(5, 5, 8)[0], 15, "zemin üstü tam güneş");
        assert_eq!(f.get(5, 5, 16)[0], 15);
        assert_eq!(f.get(5, 5, 7)[0], 0, "taşın içi karanlık");
    }

    #[test]
    fn roof_casts_shade_that_fades_inward() {
        // z = 10'da geniş bir tavan (x 0..15), altı açık hava, yanları açık
        let nb = neighborhood(|x, _, z| {
            if z < 4 {
                STONE
            } else if z == 10 && (0..16).contains(&x) {
                STONE
            } else {
                0
            }
        });
        let f = compute_light(&nb, &SkyMask::all_open());
        let edge = f.get(0, 8, 6)[0];
        let mid = f.get(8, 8, 6)[0];
        assert_eq!(f.get(-1, 8, 6)[0], 15, "tavanın dışı tam güneş");
        assert_eq!(edge, 14, "kenarda bir adım söner");
        assert!(mid < edge && mid >= 6, "içeri doğru azalır ({mid})");
    }

    #[test]
    fn leaves_and_water_dim_sunlight() {
        let nb = neighborhood(|_, _, z| match z {
            z if z < 0 => STONE,
            0..=3 => 6,     // 4 blok su
            20..=22 => 7,   // 3 kat yaprak
            _ => 0,
        });
        let f = compute_light(&nb, &SkyMask::all_open());
        assert_eq!(f.get(3, 3, 16)[0], 12, "3 kat yaprağın altı");
        assert_eq!(f.get(3, 3, 0)[0], 8, "3 yaprak + 4 su = 7 kayıp");
    }

    #[test]
    fn closed_sky_keeps_caves_dark_and_glowstone_lights_them_in_color() {
        let nb = neighborhood(|x, y, z| {
            if (x, y, z) == (8, 8, 8) {
                GLOW
            } else if (2..14).contains(&x) && (2..14).contains(&y) && (4..12).contains(&z) {
                0 // mağara odası
            } else {
                STONE
            }
        });
        let f = compute_light(&nb, &SkyMask::all_closed());
        assert_eq!(f.get(5, 5, 5)[0], 0, "gökyüzü ışığı yok");
        let near = f.get(9, 8, 8);
        assert_eq!(near[1], 14, "kaynağın yanı R=14");
        assert!(near[1] >= near[2] && near[2] >= near[3], "sıcak beyaz (R≥G≥B)");
        let far = f.get(3, 8, 8);
        assert_eq!(far[1], 10, "5 adım ötede R=10");
    }

    #[test]
    fn lava_glows_orange() {
        let nb = neighborhood(|_, _, z| if z < 3 { STONE } else if z == 3 { 138 } else if z > 12 { STONE } else { 0 });
        let f = compute_light(&nb, &SkyMask::all_closed());
        let l = f.get(4, 4, 5);
        assert!(l[1] > l[2] && l[2] > l[3], "turuncu: R > G > B ({l:?})");
    }

    #[test]
    fn neighbouring_chunks_agree_on_shared_border() {
        // Aynı dünyadan iki komşu chunk: x ekseninde sınır hücreleri aynı ışığı bulmalı
        let world = |x: i32, y: i32, z: i32| -> u32 {
            if z < 2 || (x.rem_euclid(7) == 0 && z < 9) || (z == 9 && x > 3 && x < 30) {
                STONE
            } else if (x, y, z) == (20, 6, 5) {
                GLOW
            } else {
                0
            }
        };
        let a = neighborhood(world);
        let b = neighborhood(|x, y, z| world(x + 16, y, z));
        let fa = compute_light(&a, &SkyMask::all_open());
        let fb = compute_light(&b, &SkyMask::all_open());
        for z in 0..16 {
            for y in 0..16 {
                assert_eq!(fa.get(16, y, z), fb.get(0, y, z), "sınır uyuşmazlığı y={y} z={z}");
                assert_eq!(fa.get(15, y, z), fb.get(-1, y, z));
            }
        }
    }

    #[test]
    fn missing_chunk_above_lets_sky_in_but_missing_sides_do_not_leak() {
        let mut nb = Neighborhood::new();
        let mut floor = [0u32; 4096];
        for i in 0..256 {
            floor[i] = STONE;
        }
        nb.set(0, 0, 0, &floor); // yalnızca merkez var
        let f = compute_light(&nb, &SkyMask::all_open());
        assert_eq!(f.get(8, 8, 5)[0], 15, "üstteki eksik chunk hava sayılır");
        let mut sealed = Neighborhood::new();
        sealed.set(0, 0, 0, &filled(0));
        sealed.set(0, 0, 1, &filled(STONE));
        let g = compute_light(&sealed, &SkyMask::all_open());
        assert_eq!(g.get(8, 8, 8)[0], 0, "kapalı tavan: yan eksik chunk'lardan ışık sızmaz");
    }

    #[test]
    fn packed_center_matches_field() {
        let nb = neighborhood(|x, y, z| if z < 4 { STONE } else if (x, y, z) == (3, 3, 4) { GLOW } else { 0 });
        let f = compute_light(&nb, &SkyMask::all_open());
        let p = f.packed_center();
        let i = (5 << 8) | (3 << 4) | 4;
        assert_eq!(p[i] & 15, f.get(4, 3, 5)[0]);
        assert_eq!(p[i] >> 4, f.get(4, 3, 5)[1].max(f.get(4, 3, 5)[2]).max(f.get(4, 3, 5)[3]));
    }

    #[test]
    fn baking_is_monotonic_and_bounded() {
        let mut prev = 0;
        for l in 0..=15 {
            let b = bake([l as f32; 4], 1.0)[0];
            assert!(b >= prev);
            prev = b;
        }
        assert_eq!(bake([15.0; 4], 1.0), [255; 4]);
        assert_eq!(bake([0.0; 4], 1.0), [0; 4]);
    }

    #[test]
    fn light_is_fast_enough_for_streaming() {
        // Tipik yüzey bölgesi: engebeli zemin, hava ve seyrek ışık kaynakları
        let nb = neighborhood(|x, y, z| {
            if z < (x + y).rem_euclid(5) - 2 {
                STONE
            } else if (x * 7 + y * 3 + z * 11).rem_euclid(1999) == 0 {
                GLOW
            } else {
                0
            }
        });
        let t = std::time::Instant::now();
        for _ in 0..10 {
            std::hint::black_box(compute_light(&nb, &SkyMask::all_open()));
        }
        let per = t.elapsed().as_secs_f64() * 100.0; // ms / chunk
        println!("ışık hesabı: {per:.2} ms/chunk");
        assert!(per < 20.0, "ışık hesabı çok yavaş: {per:.2} ms");
    }
}
