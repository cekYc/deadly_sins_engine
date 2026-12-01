// ============================================================================
//  IŞIK MOTORU — uygulama tarafı (hesap: src/world/light.rs)
// ----------------------------------------------------------------------------
//  * Örücü girdisi: merkez + 26 komşu chunk ve bölgenin tepesindeki gökyüzü
//    maskesi. Maske, yukarıdaki yüklü chunk'ların sütun özetlerinden; yüklü
//    olmayan yükseklikler için dünya üreticisinin yüzey yüksekliğinden çıkar.
//  * Her yüklü chunk için bir ışık özeti tutulur (sütun başına en üst opak
//    blok + ışık özelliklerinin parmak izi). Chunk yeniden örülürken parmak izi
//    değişmişse ışığı etkilenebilecek komşular, bir sütunun gökyüzü açıklığı
//    değişmişse o sütunun altındaki chunk'lar da yeniden örülür. Böylece blok
//    kırma/koyma, lamba yakma, uzak oyuncunun düzenlemesi, su akışı gibi bütün
//    değişiklikler tek bir yoldan doğru ışığa ulaşır.
//  * Örücünün hesapladığı ışık blok verisine (bit 8-15) geri yazılır; dinamik
//    nesneler (yere düşen eşya, yaratık, makine parçası) oradan okur.
// ============================================================================

use super::VoxelEngineApp;
use crate::settings::{WORLD_MAX_CHUNK_Z, WORLD_MIN_CHUNK_Z};
use crate::world::light::{self, Neighborhood, SkyMask};
use crate::world::mesh::MeshInput;

type ChunkCoords = (i32, i32, i32);

/// Bir chunk'ın ışıkla ilgili özeti.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) struct ChunkLightInfo {
    /// Sütun başına en üst opak bloğun yerel z'si (yoksa -1).
    pub tops: [i8; 256],
    /// Işık özelliklerinin (opaklık sınıfı + ışıma) parmak izi.
    pub signature: u64,
    /// Bütün hücreler ışığı kayıpsız geçirir (hava, cam...).
    pub clear: bool,
    /// Bütün hücreler opak.
    pub solid: bool,
    /// En az bir ışık kaynağı var.
    pub emits: bool,
}

impl ChunkLightInfo {
    pub fn of(data: &[u32; 4096]) -> Self {
        let mut tops = [-1i8; 256];
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let (mut clear, mut solid, mut emits) = (true, true, false);
        for (i, &raw) in data.iter().enumerate() {
            let class = light::light_class(raw);
            h = (h ^ class as u64).wrapping_mul(0x0100_0000_01b3);
            clear &= class == 0;
            solid &= class == 2;
            emits |= class >= 3;
            if light::opacity(raw) >= light::OPAQUE {
                tops[i & 255] = (i >> 8) as i8; // z artan sırada: son yazılan en üstteki
            }
        }
        ChunkLightInfo { tops, signature: h, clear, solid, emits }
    }

    #[inline]
    pub fn blocks(&self, column: usize) -> bool {
        self.tops[column] >= 0
    }
}

impl VoxelEngineApp {
    /// Yüklü (ya da bellekte bekleyen kalıcı) chunk'ın ışık özeti.
    fn light_info_for(&mut self, coords: ChunkCoords) -> Option<ChunkLightInfo> {
        if let Some(data) = self.chunk_cache.get(&coords) {
            if let Some(info) = self.chunk_light.get(&coords) {
                return Some(info.clone());
            }
            let info = ChunkLightInfo::of(data);
            self.chunk_light.insert(coords, info.clone());
            return Some(info);
        }
        self.unloaded_chunk_cache.get(&coords).map(ChunkLightInfo::of)
    }

    /// Dünya üreticisinin bir chunk sütunu için yüzey yükseklikleri (önbellekli).
    fn generated_tops(&mut self, cx: i32, cy: i32) -> [i16; 256] {
        if self.generated_tops_seed != self.world_seed {
            self.generated_tops.clear();
            self.generated_tops_seed = self.world_seed;
        }
        if let Some(t) = self.generated_tops.get(&(cx, cy)) {
            return **t;
        }
        let tops = crate::world::terrain::column_tops(cx, cy, self.world_seed);
        self.generated_tops.insert((cx, cy), Box::new(tops));
        tops
    }

    /// Bir chunk sütununda `layer` katmanından yukarısı hangi sütunları
    /// kapatıyor? Yüklü katmanlar gerçek veriden, ilk yüklü olmayan katmandan
    /// yukarısı üreticinin yüzeyinden okunur.
    fn columns_blocked_from(&mut self, cx: i32, cy: i32, layer: i32) -> [bool; 256] {
        let mut blocked = [false; 256];
        let mut remaining = 256;
        let mut layer = layer.max(WORLD_MIN_CHUNK_Z);
        while layer <= WORLD_MAX_CHUNK_Z && remaining > 0 {
            let Some(info) = self.light_info_for((cx, cy, layer)) else { break };
            for (i, b) in blocked.iter_mut().enumerate() {
                if !*b && info.blocks(i) {
                    *b = true;
                    remaining -= 1;
                }
            }
            layer += 1;
        }
        if layer <= WORLD_MAX_CHUNK_Z && remaining > 0 {
            let tops = self.generated_tops(cx, cy);
            for (i, b) in blocked.iter_mut().enumerate() {
                if !*b && tops[i] as i32 >= layer * 16 {
                    *b = true;
                }
            }
        }
        blocked
    }

    /// Bölgenin tepesinde (chunk'ın iki üstündeki katmanın tabanı) gökyüzünü
    /// gören sütunlar. Bölgenin üst katmanı yüklü değilse ışık hesabı onu hava
    /// sayar; o katmanda üreticinin yüzeyi olan sütunlar burada kapatılır ki
    /// komşu gelene kadar yerin altına gün ışığı sızmasın.
    pub(crate) fn sky_mask_for(&mut self, coords: ChunkCoords) -> SkyMask {
        let mut mask = SkyMask::all_closed();
        let upper = coords.2 + 1;
        for dy in -1..=1i32 {
            for dx in -1..=1i32 {
                let (cx, cy) = (coords.0 + dx, coords.1 + dy);
                let mut blocked = self.columns_blocked_from(cx, cy, coords.2 + 2);
                if upper <= WORLD_MAX_CHUNK_Z && !self.chunk_cache.contains_key(&(cx, cy, upper)) {
                    let tops = self.generated_tops(cx, cy);
                    for (b, &top) in blocked.iter_mut().zip(tops.iter()) {
                        *b |= top as i32 >= upper * 16;
                    }
                }
                for ly in 0..16usize {
                    for lx in 0..16usize {
                        if !blocked[ly * 16 + lx] {
                            mask.set((dx + 1) as usize * 16 + lx, (dy + 1) as usize * 16 + ly, true);
                        }
                    }
                }
            }
        }
        mask
    }

    /// Bloksuz bir chunk'ın ışığı hesapsız bilinebiliyor mu: bütün sütunları
    /// gökyüzüne açık ve yakınında ışık kaynağı yok → her yerde gündüz ışığı.
    pub(crate) fn trivially_sky_lit(&mut self, coords: ChunkCoords, mask: &SkyMask) -> bool {
        for y in 16..32 {
            for x in 16..32 {
                if !mask.get(x, y) {
                    return false;
                }
            }
        }
        let above = (coords.0, coords.1, coords.2 + 1);
        if above.2 <= WORLD_MAX_CHUNK_Z {
            if let Some(info) = self.light_info_for(above) {
                if !info.clear {
                    return false;
                }
            }
        }
        for dz in -1..=1 {
            for dy in -1..=1 {
                for dx in -1..=1 {
                    if let Some(info) = self.light_info_for((coords.0 + dx, coords.1 + dy, coords.2 + dz)) {
                        if info.emits {
                            return false;
                        }
                    }
                }
            }
        }
        true
    }

    /// Örücü girdisi: 27 chunk'lık komşuluk + gökyüzü maskesi + animasyon durumu.
    pub(crate) fn build_mesh_input(&mut self, coords: ChunkCoords, sky: SkyMask, force_light: bool) -> MeshInput {
        let mut nb = Neighborhood::new();
        for dz in -1..=1 {
            for dy in -1..=1 {
                for dx in -1..=1 {
                    if let Some(data) = self.chunk_cache.get(&(coords.0 + dx, coords.1 + dy, coords.2 + dz)) {
                        nb.set(dx, dy, dz, data);
                    }
                }
            }
        }
        let (x, y, z) = coords;
        let local_of = |pos: Option<ChunkCoords>| {
            pos.and_then(|(ax, ay, az)| {
                (ax.div_euclid(16) == x && ay.div_euclid(16) == y && az.div_euclid(16) == z)
                    .then(|| (ax.rem_euclid(16), ay.rem_euclid(16), az.rem_euclid(16)))
            })
        };
        MeshInput {
            chunk: coords,
            nb,
            sky,
            open_chest_local: local_of(self.chest_anim_pos),
            door_anim_local: local_of(self.door_anim_pos),
            force_light,
        }
    }

    /// Yeniden örülmesi gereken bir chunk'ı işaretler (örülmüş, yükleme
    /// bekleyen ya da şu an örülen chunk'lar; diğerleri zaten güncel veriyle örülür).
    fn mark_relight(&mut self, c: ChunkCoords) {
        if self.mesh_cache.contains_key(&c) || self.pending_meshes.contains(&c) || self.generating_meshes.contains(&c) {
            self.dirty_meshes.insert(c);
        }
    }

    /// `coords` chunk sütununun `changed` sütunlarında gökyüzü açıklığı değişti:
    /// maskesinde bu sütunlar olan alttaki chunk'lar yeniden örülür. Arada bu
    /// sütunları kapatan bir katman varsa daha aşağısı etkilenmez.
    fn relight_columns_below(&mut self, coords: ChunkCoords, mut changed: Vec<usize>) {
        let (cx, cy, cz) = coords;
        let mut layer = cz - 2;
        while layer >= WORLD_MIN_CHUNK_Z && !changed.is_empty() {
            for dy in -1..=1 {
                for dx in -1..=1 {
                    self.mark_relight((cx + dx, cy + dy, layer));
                }
            }
            // Bir alttaki katmanın maskesi `layer + 1`'den başlar
            let Some(info) = self.light_info_for((cx, cy, layer + 1)) else { break };
            changed.retain(|&i| !info.blocks(i));
            layer -= 1;
        }
    }

    /// Chunk örülmeden önce çağrılır: ışık özetini günceller; ışığı etkileyen
    /// bir değişiklik olduysa etkilenecek diğer chunk'ları yeniden örmeye alır.
    pub(crate) fn refresh_chunk_light(&mut self, coords: ChunkCoords) {
        let Some(data) = self.chunk_cache.get(&coords) else { return };
        let new = ChunkLightInfo::of(data);
        let Some(old) = self.chunk_light.insert(coords, new.clone()) else {
            return; // özet yoktu: chunk gelişte zaten işlendi
        };
        if old.signature != new.signature {
            // 15 blok menzil: komşu chunk'ların ışığı değişebilir
            for dz in -1..=1 {
                for dy in -1..=1 {
                    for dx in -1..=1 {
                        if (dx, dy, dz) != (0, 0, 0) {
                            self.mark_relight((coords.0 + dx, coords.1 + dy, coords.2 + dz));
                        }
                    }
                }
            }
        }
        let changed: Vec<usize> = (0..256).filter(|&i| old.blocks(i) != new.blocks(i)).collect();
        if !changed.is_empty() {
            self.relight_columns_below(coords, changed);
        }
    }

    /// Yeni üretilen / diskten ya da bellekten geri gelen chunk: komşularının
    /// sınır yüzleri ve ışığı, altındakilerin gökyüzü maskesi güncellenir.
    pub(crate) fn on_chunk_arrived(&mut self, coords: ChunkCoords) {
        let Some(data) = self.chunk_cache.get(&coords) else { return };
        let info = ChunkLightInfo::of(data);
        self.chunk_light.insert(coords, info.clone());
        let (cx, cy, cz) = coords;
        for dz in -1..=1i32 {
            for dy in -1..=1i32 {
                for dx in -1..=1i32 {
                    let manhattan = dx.abs() + dy.abs() + dz.abs();
                    // Yüz komşuları her zaman (sınır yüzleri); diğerleri yalnızca
                    // chunk ışığı geçirebiliyor ya da ışık saçıyorsa (eksik chunk
                    // ışık hesabında opak sayılır)
                    if manhattan == 1 || (manhattan > 1 && (!info.solid || info.emits)) {
                        self.mark_relight((cx + dx, cy + dy, cz + dz));
                    }
                }
            }
        }
        // Alttaki chunk'ların maskesi bu katmanda üreticinin yüzeyini varsaymıştı
        let generated = self.generated_tops(cx, cy);
        let above = self.columns_blocked_from(cx, cy, cz + 1);
        let changed: Vec<usize> = (0..256)
            .filter(|&i| (generated[i] as i32 >= cz * 16) != (info.blocks(i) || above[i]))
            .collect();
        if !changed.is_empty() {
            self.relight_columns_below(coords, changed);
        }
    }

    /// Örücünün hesapladığı ışığı blok verisine (bit 8-15) yazar.
    pub(crate) fn apply_light_writeback(&mut self, coords: ChunkCoords, light: &[u8]) {
        if let Some(data) = self.chunk_cache.get_mut(&coords) {
            for (cell, &l) in data.iter_mut().zip(light.iter()) {
                *cell = (*cell & !0xFF00) | ((l as u32) << 8);
            }
        }
    }

    /// Bloksuz ve gökyüzüne tamamen açık chunk: her hücre gündüz ışığı.
    pub(crate) fn fill_daylight(&mut self, coords: ChunkCoords) {
        if let Some(data) = self.chunk_cache.get_mut(&coords) {
            for cell in data.iter_mut() {
                *cell = (*cell & !0xFF00) | (15 << 8);
            }
        }
    }

    /// Bir chunk'ın ışığını hemen hesaplayıp blok verisine yazar (testler ve
    /// örme beklenmeden doğru değer gereken durumlar için).
    #[allow(dead_code)]
    pub(crate) fn relight_chunk_now(&mut self, coords: ChunkCoords) {
        if !self.chunk_cache.contains_key(&coords) {
            return;
        }
        let sky = self.sky_mask_for(coords);
        let input = self.build_mesh_input(coords, sky, true);
        let field = light::compute_light(&input.nb, &input.sky);
        self.apply_light_writeback(coords, &field.packed_center());
    }

    /// Dinamik nesneler (yaratık, yere düşen eşya, makine parçası, düşen blok)
    /// için ışık örneği: (gökyüzü, blok) 0-15. Örnek noktası katı bir bloğun
    /// içine düşerse (yarı gömülü yaratık, yerdeki eşya) komşu açık hücrelerin
    /// en aydınlığı kullanılır; aksi halde model kapkara görünürdü.
    pub(crate) fn dynamic_light(&self, x: i32, y: i32, z: i32) -> (f32, f32) {
        let raw_at = |x: i32, y: i32, z: i32| -> Option<u32> {
            let data = self.chunk_cache.get(&(x.div_euclid(16), y.div_euclid(16), z.div_euclid(16)))?;
            Some(data[((z.rem_euclid(16) << 8) | (y.rem_euclid(16) << 4) | x.rem_euclid(16)) as usize])
        };
        let split = |raw: u32| (((raw >> 8) & 0xF) as f32, ((raw >> 12) & 0xF) as f32);
        let Some(raw) = raw_at(x, y, z) else { return (0.0, 0.0) };
        if light::opacity(raw) < light::OPAQUE {
            return split(raw);
        }
        let mut best = split(raw);
        for (dx, dy, dz) in [(0, 0, 1), (1, 0, 0), (-1, 0, 0), (0, 1, 0), (0, -1, 0), (0, 0, -1)] {
            if let Some(n) = raw_at(x + dx, y + dy, z + dz) {
                if light::opacity(n) < light::OPAQUE {
                    let (s, t) = split(n);
                    best = (best.0.max(s), best.1.max(t));
                }
            }
        }
        best
    }

    /// Chunk bellekten çıkınca ışık özeti de silinir.
    pub(crate) fn forget_chunk_light(&mut self, coords: ChunkCoords) {
        self.chunk_light.remove(&coords);
    }

    /// Uzakta kalan üretici yüzey önbelleğini bırakır.
    pub(crate) fn prune_light_caches(&mut self, center: ChunkCoords, radius: i32) {
        self.generated_tops
            .retain(|&(x, y), _| (x - center.0).abs() <= radius && (y - center.1).abs() <= radius);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app_with(chunks: &[(ChunkCoords, [u32; 4096])]) -> VoxelEngineApp {
        let mut app = VoxelEngineApp::default();
        app.world_seed = 12345;
        for (c, d) in chunks {
            app.chunk_cache.insert(*c, *d);
        }
        app
    }

    fn floor() -> [u32; 4096] {
        let mut d = [0u32; 4096];
        for cell in d.iter_mut().take(256) {
            *cell = 2;
        }
        d
    }

    #[test]
    fn light_info_tracks_top_opaque_block_per_column() {
        let mut d = [0u32; 4096];
        d[3 * 256 + 5] = 2; // (5,0,3)
        d[9 * 256 + 5] = 2; // (5,0,9)
        d[4 * 256 + 6] = 7; // yaprak opak değil
        let info = ChunkLightInfo::of(&d);
        assert_eq!(info.tops[5], 9);
        assert_eq!(info.tops[6], -1);
        assert!(!info.clear && !info.solid && !info.emits);
        let mut e = d;
        e[9 * 256 + 5] = 0;
        assert_ne!(ChunkLightInfo::of(&e).signature, info.signature);
        e[0] = 9; // ışık taşı
        assert!(ChunkLightInfo::of(&e).emits);
        assert!(ChunkLightInfo::of(&[0; 4096]).clear);
        assert!(ChunkLightInfo::of(&[2; 4096]).solid);
    }

    #[test]
    fn sky_mask_uses_loaded_chunks_above_then_generator() {
        // Üstteki yüklü katmanda bir tavan bloğu varsa o sütun kapalı olmalı
        let mut roof = [0u32; 4096];
        roof[0] = 2; // (0,0,0) yerel
        let mut app = app_with(&[((0, 0, 20), [0; 4096]), ((0, 0, 22), roof)]);
        let mask = app.sky_mask_for((0, 0, 20));
        assert!(!mask.get(16, 16), "tavanın altındaki sütun kapalı");
        assert!(mask.get(17, 16), "yanı açık (çok yüksekte, üretici yüzeyinin üstü)");
        // Yerin derinlerinde (üstü yüklü değil): üretici yüzeyi bölgenin üstünde → kapalı
        let mut deep = app_with(&[((0, 0, -5), [0; 4096])]);
        let m2 = deep.sky_mask_for((0, 0, -5));
        assert!(!m2.get(20, 20), "derin yeraltı gökyüzünü görmez");
        // Yüzeyin hemen altındaki katman, üstü henüz yüklenmemişken
        let h = crate::world::terrain::make_height_fn(12345)(0, 0);
        let below = h.div_euclid(16) - 1;
        let mut near = app_with(&[((0, 0, below), [0; 4096])]);
        let m3 = near.sky_mask_for((0, 0, below));
        assert!(!m3.get(16, 16), "üst katmandaki yüzey (üretici) sütunu kapatır");
    }

    #[test]
    fn placing_a_roof_relights_neighbours_and_chunks_below() {
        let mut app = app_with(&[
            ((0, 0, 17), floor()),
            ((0, 0, 18), [0; 4096]),
            ((0, 0, 19), [0; 4096]),
            ((0, 0, 20), [0; 4096]),
            ((1, 0, 17), floor()),
            ((0, 0, 16), [0; 4096]),
        ]);
        for c in [(0, 0, 16), (0, 0, 17), (0, 0, 18), (0, 0, 19), (0, 0, 20), (1, 0, 17)] {
            app.mesh_cache.insert(c, Default::default());
            app.refresh_chunk_light(c);
        }
        app.dirty_meshes.clear();
        // En üst katmana bir tavan bloğu koy → parmak izi ve sütun değişir
        app.chunk_cache.get_mut(&(0, 0, 20)).unwrap()[5] = 2;
        app.refresh_chunk_light((0, 0, 20));
        assert!(app.dirty_meshes.contains(&(0, 0, 19)), "komşu katman yeniden örülür");
        assert!(app.dirty_meshes.contains(&(0, 0, 18)), "iki alttaki katmanın gökyüzü maskesi değişti");
        assert!(app.dirty_meshes.contains(&(0, 0, 17)), "altındaki katman da (arada kapatan blok yok)");
        assert!(app.dirty_meshes.contains(&(1, 0, 17)), "yan sütundaki chunk'ın maskesi de bu sütunu içerir");
        assert!(app.dirty_meshes.contains(&(0, 0, 16)), "maskesi 18. katmandan başlar, zemin bölgesinde ama maske yine değişti");
    }

    #[test]
    fn a_full_floor_stops_the_relight_from_going_further_down() {
        let mut app = app_with(&[
            ((0, 0, 15), [0; 4096]),
            ((0, 0, 16), [0; 4096]),
            ((0, 0, 17), floor()),
            ((0, 0, 18), [0; 4096]),
            ((0, 0, 19), [0; 4096]),
            ((0, 0, 20), [0; 4096]),
        ]);
        for z in 15..=20 {
            app.mesh_cache.insert((0, 0, z), Default::default());
            app.refresh_chunk_light((0, 0, z));
        }
        app.dirty_meshes.clear();
        app.chunk_cache.get_mut(&(0, 0, 20)).unwrap()[5] = 2;
        app.refresh_chunk_light((0, 0, 20));
        assert!(app.dirty_meshes.contains(&(0, 0, 16)));
        assert!(!app.dirty_meshes.contains(&(0, 0, 15)), "17. katmanın zemini sütunu zaten kapatıyor");
    }

    #[test]
    fn arriving_chunk_relights_meshed_neighbours() {
        let mut app = app_with(&[((0, 0, 18), [0; 4096]), ((1, 1, 18), [0; 4096])]);
        app.mesh_cache.insert((0, 0, 18), Default::default());
        app.mesh_cache.insert((1, 1, 18), Default::default());
        // Opak olmayan bir chunk geldi: köşe komşusu da etkilenir
        app.chunk_cache.insert((1, 0, 18), [0; 4096]);
        app.on_chunk_arrived((1, 0, 18));
        assert!(app.dirty_meshes.contains(&(0, 0, 18)));
        assert!(app.dirty_meshes.contains(&(1, 1, 18)));
        // Tamamen opak bir chunk: yalnızca yüz komşuları (sınır yüzleri)
        app.dirty_meshes.clear();
        app.mesh_cache.insert((3, 3, 18), Default::default());
        app.mesh_cache.insert((2, 3, 18), Default::default());
        app.chunk_cache.insert((3, 2, 18), [2; 4096]);
        app.on_chunk_arrived((3, 2, 18));
        assert!(app.dirty_meshes.contains(&(3, 3, 18)), "yüz komşusu");
        assert!(!app.dirty_meshes.contains(&(2, 3, 18)), "köşe komşusu opak chunk'tan etkilenmez");
    }

    #[test]
    fn relight_writes_daylight_and_lamp_light_into_block_data() {
        let mut app = app_with(&[((0, 0, 18), floor()), ((0, 0, 19), [0; 4096])]);
        app.relight_chunk_now((0, 0, 18));
        assert_eq!(app.get_sunlight(3, 3, 18 * 16 + 1), 15, "zeminin üstü gündüz ışığı");
        assert_eq!(app.get_sunlight(3, 3, 18 * 16), 0, "taşın içi karanlık");
        // Yanan lamba: yakınında blok ışığı
        let lamp = crate::blocks::ELECTRIC_LAMP_ID | (1 << 28);
        app.chunk_cache.get_mut(&(0, 0, 18)).unwrap()[(5 << 8) | (8 << 4) | 8] = lamp;
        app.relight_chunk_now((0, 0, 18));
        assert_eq!(app.get_torchlight(8, 8, 18 * 16 + 5), 15);
        assert_eq!(app.get_torchlight(9, 8, 18 * 16 + 5), 14);
    }

    #[test]
    fn dynamic_light_looks_past_a_solid_sample_cell() {
        let mut app = app_with(&[((0, 0, 18), floor()), ((0, 0, 19), [0; 4096])]);
        app.relight_chunk_now((0, 0, 18));
        // Zeminin (katı) içinden örnek: üstteki açık hücrenin ışığı
        assert_eq!(app.dynamic_light(4, 4, 18 * 16), (15.0, 0.0));
        assert_eq!(app.dynamic_light(4, 4, 18 * 16 + 2), (15.0, 0.0));
        assert_eq!(app.dynamic_light(4, 4, 400), (0.0, 0.0), "yüklü olmayan yer");
    }

    #[test]
    fn empty_sky_chunk_is_trivially_lit_but_not_near_a_light() {
        let mut app = app_with(&[((0, 0, 20), [0; 4096]), ((0, 0, 21), [0; 4096])]);
        let mask = app.sky_mask_for((0, 0, 20));
        assert!(app.trivially_sky_lit((0, 0, 20), &mask));
        let mut glow = [0u32; 4096];
        glow[100] = 9;
        app.chunk_cache.insert((1, 0, 20), glow);
        app.forget_chunk_light((1, 0, 20));
        assert!(!app.trivially_sky_lit((0, 0, 20), &mask));
        // Yeraltındaki bloksuz chunk gökyüzünü görmez
        let mut deep = app_with(&[((0, 0, -4), [0; 4096])]);
        let m = deep.sky_mask_for((0, 0, -4));
        assert!(!deep.trivially_sky_lit((0, 0, -4), &m));
    }
}
