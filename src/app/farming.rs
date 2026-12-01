// ============================================================================
//  TARIM SİSTEMİ (v0.2.3) — sürülmüş toprak, ekinler, büyüme, kova, meyve
// ----------------------------------------------------------------------------
//  * Çapa çim/toprağı Sürülmüş Toprak'a (90) çevirir; yakında (4 blok) su
//    varsa toprak ISLAK olur (yön bit 0) — üst dokusu koyulaşır.
//  * Ekinler (91-93) sürülmüş toprağa ekilir; 4 evrede büyür (yön bit 0-1).
//    Büyüme, oyuncu çevresindeki chunk'larda rastgele örneklemeyle ilerler:
//    MEVSİM çarpanı (kışın 0 → büyüme durur) ve ıslaklık hızı belirler.
//  * Meşe yapraklarına sağ tık: kırmadan elma toplanır (yön bit 0 = toplandı);
//    meyve zamanla YENİDEN büyür (kış hariç).
//  * Kovalar su kaynağını taşır: bakır kova az, demir kova çok kullanım.
//  Co-op: büyüme yalnızca host'ta işler ve BlockChange ile yayılır.
// ============================================================================

use super::VoxelEngineApp;
use super::notify::NoticeKind;
use crate::game_state::Season;

/// Büyüme tick aralığı (sn) ve chunk başına örnek sayısı.
const GROWTH_TICK: f32 = 2.0;
const SAMPLES_PER_CHUNK: u32 = 128;
/// Sürülmüş toprağın ıslak sayılması için su arama yarıçapı (blok).
pub const WET_RADIUS: i32 = 4;

impl VoxelEngineApp {
    /// Bir hücrenin yön/durum bitlerini değiştir + remesh + co-op yayını.
    fn set_state_broadcast(&mut self, x: i32, y: i32, z: i32, id: u32, orient: u32) {
        self.set_orient(x, y, z, orient);
        self.invalidate_mesh_cache_for_block(
            x.div_euclid(16), y.div_euclid(16), z.div_euclid(16),
            x.rem_euclid(16), y.rem_euclid(16), z.rem_euclid(16),
        );
        self.mesh_dirty = true;
        self.player_block_edit(x, y, z, (id & 0xFF) | (orient << 28));
    }

    /// Sürülmüş toprağın WET_RADIUS içinde su kaynağı/akıntısı var mı?
    pub(crate) fn has_water_nearby(&self, x: i32, y: i32, z: i32) -> bool {
        for dy in -WET_RADIUS..=WET_RADIUS {
            for dx in -WET_RADIUS..=WET_RADIUS {
                for dz in -1..=1 {
                    let b = self.get_block_at(x + dx, y + dy, z + dz);
                    if b == 6 || (100..=106).contains(&b) {
                        return true;
                    }
                }
            }
        }
        false
    }

    /// Her kare çağrılır: GROWTH_TICK aralığıyla oyuncu çevresindeki chunk'larda
    /// rastgele hücreler örnekler — ekin evresi, toprak ıslaklığı, meyve yenilenmesi.
    pub(crate) fn update_growth(&mut self, dt: f32) {
        // Co-op client: dünya host-yetkili — büyüme host'tan BlockChange ile gelir
        if self.net.as_ref().map_or(false, |n| !n.is_host) {
            return;
        }
        self.growth_timer += dt;
        if self.growth_timer < GROWTH_TICK {
            return;
        }
        self.growth_timer = 0.0;

        let cam = match self.camera_pos { Some(c) => c, None => return };
        let season = Season::from_day(self.day_count);
        let season_mult = season.growth_multiplier();

        let pcx = (cam.x / 16.0).floor() as i32;
        let pcy = (cam.y / 16.0).floor() as i32;
        let pcz = (cam.z / 16.0).floor() as i32;

        // 1) ADAY TOPLAMA (salt okuma) — rastgelelik yerel xorshift ile
        let mut rng = self.growth_rng;
        let mut rand = || -> u32 {
            rng ^= rng << 13;
            rng ^= rng >> 17;
            rng ^= rng << 5;
            rng
        };

        // (x, y, z, id, mevcut_orient) adayları
        let mut crops: Vec<(i32, i32, i32, u32, u32)> = Vec::new();
        let mut farmlands: Vec<(i32, i32, i32, u32)> = Vec::new();
        let mut leaves: Vec<(i32, i32, i32)> = Vec::new();

        for dcy in -2..=2i32 {
            for dcx in -2..=2i32 {
                for dcz in -1..=1i32 {
                    let cc = (pcx + dcx, pcy + dcy, pcz + dcz);
                    let Some(data) = self.chunk_cache.get(&cc) else { continue };
                    for _ in 0..SAMPLES_PER_CHUNK {
                        let idx = (rand() % 4096) as usize;
                        let cell = data[idx];
                        let b = cell & 0xFF;
                        if b != 90 && b != 7 && !crate::blocks::is_crop(b) {
                            continue;
                        }
                        let lx = (idx % 16) as i32;
                        let ly = ((idx / 16) % 16) as i32;
                        let lz = (idx / 256) as i32;
                        let wx = cc.0 * 16 + lx;
                        let wy = cc.1 * 16 + ly;
                        let wz = cc.2 * 16 + lz;
                        let orient = (cell >> 28) & 0xF;
                        if crate::blocks::is_crop(b) {
                            if (orient & 3) < crate::blocks::CROP_MAX_STAGE {
                                crops.push((wx, wy, wz, b, orient));
                            }
                        } else if b == 90 {
                            farmlands.push((wx, wy, wz, orient));
                        } else if b == 7 && orient & 1 == 1 {
                            leaves.push((wx, wy, wz)); // toplanan meyve yeri
                        }
                    }
                }
            }
        }

        // 2) UYGULAMA (yazma)
        // Toprak ıslaklığı: yakın su durumu değiştiyse bit 0'ı güncelle
        for (x, y, z, orient) in farmlands {
            let wet_now = self.has_water_nearby(x, y, z);
            let was_wet = orient & 1 == 1;
            if wet_now != was_wet {
                let no = (orient & !1) | (wet_now as u32);
                self.set_state_broadcast(x, y, z, 90, no);
            }
        }

        // Ekin büyümesi: mevsim × ıslaklık şansıyla evre ilerlet
        for (x, y, z, id, orient) in crops {
            if season_mult <= 0.0 {
                continue; // KIŞ: büyüme tamamen durur
            }
            // Altındaki sürülmüş toprak ıslaksa tam hız, kuruysa %35
            let below = self.get_block_at(x, y, z - 1);
            if below != 90 {
                continue; // toprağı bozulmuş ekin büyümez
            }
            let wet = self.get_orient(x, y, z - 1) & 1 == 1;
            let p = season_mult * if wet { 1.0 } else { 0.35 };
            if (rand() % 1000) as f32 >= p * 1000.0 {
                continue;
            }
            let stage = (orient & 3) + 1;
            self.set_state_broadcast(x, y, z, id, (orient & !3) | stage);
        }

        // Meyve yenilenmesi: toplanmış meşe yaprağı (kış hariç) meyveye durur
        for (x, y, z) in leaves {
            if season == Season::Winter {
                continue;
            }
            if rand() % 100 < 35 {
                self.set_state_broadcast(x, y, z, 7, 0); // bit 0 temizlendi = meyve hazır
            }
        }

        self.growth_rng = rng;
    }

    /// Çapa kullanımı: çim (1) / toprak (3) → Sürülmüş Toprak (90).
    /// Üstü boş olmalı. Başarılıysa true (çağıran aleti aşındırır).
    pub(crate) fn use_hoe(&mut self, x: i32, y: i32, z: i32) -> bool {
        let b = self.get_block_at(x, y, z);
        if !crate::blocks::is_grass_block(b) && b != 3 {
            return false;
        }
        if self.get_block_at(x, y, z + 1) != 0 {
            return false;
        }
        self.set_block_at(x, y, z, 90);
        let wet = self.has_water_nearby(x, y, z);
        self.set_orient(x, y, z, wet as u32);
        self.player_block_edit(x, y, z, 90 | ((wet as u32) << 28));
        if let Some(audio) = &self.audio_engine {
            audio.play_sound("sounds/step.ogg");
        }
        true
    }

    /// Ekin ekme: (x,y,z) sürülmüş toprak, üstü boşsa ekini diker.
    pub(crate) fn plant_crop(&mut self, x: i32, y: i32, z: i32, crop_block: u32) -> bool {
        if self.get_block_at(x, y, z) != 90 {
            return false;
        }
        if self.get_block_at(x, y, z + 1) != 0 {
            return false;
        }
        self.set_block_at(x, y, z + 1, crop_block);
        self.set_orient(x, y, z + 1, 0); // evre 0
        self.set_support(x, y, z + 1, 15);
        self.player_block_edit(x, y, z + 1, crop_block & 0xFF);
        if let Some(audio) = &self.audio_engine {
            audio.play_sound("sounds/place.ogg");
        }
        true
    }

    /// Meşe yaprağından meyve topla (kırmadan). Toplandıysa true.
    /// Yön bit 0 = meyvesi toplandı (büyüme tick'i kış dışında geri getirir).
    pub(crate) fn harvest_fruit(&mut self, x: i32, y: i32, z: i32) -> bool {
        if self.get_block_at(x, y, z) != 7 {
            return false;
        }
        let orient = self.get_orient(x, y, z);
        if orient & 1 == 1 {
            return false; // meyvesi zaten toplanmış
        }
        self.set_state_broadcast(x, y, z, 7, orient | 1);
        if self.inventory.add_item(42, 1) > 0 {
            // Envanter dolu: elma yaprağın altına düşer
            self.spawn_drop(x, y, z, 42, 1);
        }
        if let Some(audio) = &self.audio_engine {
            audio.play_sound("sounds/eat.ogg");
        }
        self.notify(NoticeKind::Success, "Ağaçtan elma topladın");
        true
    }

    /// Boş kovayla (63/64) su kaynağı al: kaynak kalkar, kova dolar.
    pub(crate) fn fill_bucket(&mut self, x: i32, y: i32, z: i32) -> bool {
        if self.get_block_at(x, y, z) != 6 {
            return false;
        }
        let sel = self.inventory.selected_slot;
        let Some(item) = self.inventory.slots[sel] else { return false };
        let filled = match item.block_id {
            63 => 108,
            64 => 109,
            _ => return false,
        };
        self.set_block(x, y, z, 0); // kaynak kalkar (akıntılar kurur)
        self.player_block_edit(x, y, z, 0);
        // Kova dönüşür — dayanıklılık (data) korunur
        self.inventory.slots[sel] = Some(crate::inventory::ItemStack {
            block_id: filled,
            count: 1,
            data: item.data,
        });
        if let Some(audio) = &self.audio_engine {
            audio.play_sound("sounds/splash.ogg");
        }
        true
    }

    /// Dolu kovayı (108/109) boş hücreye dök: su kaynağı oluşur, kova boşalır
    /// ve 1 puan aşınır (bakır kova çabuk eskir). Kırılırsa kova yok olur.
    pub(crate) fn pour_bucket(&mut self, x: i32, y: i32, z: i32) -> bool {
        let target = self.get_block_at(x, y, z);
        if target != 0 && !(100..=106).contains(&target) {
            return false;
        }
        let sel = self.inventory.selected_slot;
        let Some(item) = self.inventory.slots[sel] else { return false };
        let empty = match item.block_id {
            108 => 63,
            109 => 64,
            _ => return false,
        };
        self.set_block(x, y, z, 6);
        self.evaluate_and_propagate_support(x, y, z);
        self.player_block_edit(x, y, z, 6);
        // Aşınma: her dökme 1 puan; biterse kova delinir (yok olur)
        let max = crate::blocks::max_durability(item.block_id);
        let left = if item.data == 0 { max } else { item.data };
        if left <= 1 {
            self.inventory.slots[sel] = None;
            self.notify(NoticeKind::Danger, "Kova delindi!");
        } else {
            self.inventory.slots[sel] = Some(crate::inventory::ItemStack {
                block_id: empty,
                count: 1,
                data: left - 1,
            });
        }
        if let Some(audio) = &self.audio_engine {
            audio.play_sound("sounds/splash.ogg");
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::ItemStack;

    /// Test dünyası: (0,0,0) chunk'ında sürülmüş toprak + su + ekin.
    fn farm_app() -> VoxelEngineApp {
        let mut app = VoxelEngineApp::default();
        let mut data = [0u32; 4096];
        let idx = |x: i32, y: i32, z: i32| ((z * 256) + (y * 16) + x) as usize;
        data[idx(0, 0, 0)] = 90;         // sürülmüş toprak
        data[idx(0, 0, 1)] = 91;         // buğday ekini (evre 0)
        data[idx(3, 0, 0)] = 6;          // yakın su (ıslaklık için)
        app.chunk_cache.insert((0, 0, 0), data);
        app.camera_pos = Some(cgmath::Point3::new(0.5, 0.5, 4.0));
        app
    }

    /// Yazın ıslak toprakta ekin evreleri son evreye kadar ilerler.
    #[test]
    fn crops_grow_in_summer() {
        let mut app = farm_app();
        app.day_count = crate::game_state::SEASON_DAYS; // yaz
        for _ in 0..800 {
            app.update_growth(2.0);
        }
        let stage = app.get_orient(0, 0, 1) & 3;
        assert_eq!(stage, crate::blocks::CROP_MAX_STAGE, "yazın ekin olgunlaşmalıydı");
        // Islaklık da işlendi: toprak ıslak olmalı (3 blok ötede su var)
        assert_eq!(app.get_orient(0, 0, 0) & 1, 1, "yakınında su olan toprak ıslak olmalı");
    }

    /// KIŞIN büyüme tamamen durur.
    #[test]
    fn crops_do_not_grow_in_winter() {
        let mut app = farm_app();
        app.day_count = 3 * crate::game_state::SEASON_DAYS; // kış
        for _ in 0..800 {
            app.update_growth(2.0);
        }
        assert_eq!(app.get_orient(0, 0, 1) & 3, 0, "kışın ekin büyümemeli");
    }

    /// Kova: su kaynağını alır (dolu kovaya dönüşür), dökünce kaynak oluşur ve aşınır.
    #[test]
    fn bucket_fill_and_pour() {
        let mut app = farm_app();
        app.inventory.slots[0] = Some(ItemStack { block_id: 63, count: 1, data: 0 }); // boş bakır kova
        app.inventory.selected_slot = 0;

        assert!(app.fill_bucket(3, 0, 0), "su kaynağı alınmalıydı");
        assert_eq!(app.get_block_at(3, 0, 0), 0, "kaynak kalkmalı");
        assert_eq!(app.inventory.slots[0].unwrap().block_id, 108, "kova dolmalı");

        assert!(app.pour_bucket(5, 0, 1), "su dökülmeliydi");
        assert_eq!(app.get_block_at(5, 0, 1), 6, "dökülen yerde kaynak olmalı");
        let it = app.inventory.slots[0].unwrap();
        assert_eq!(it.block_id, 63, "kova boşalmalı");
        assert_eq!(it.data, crate::blocks::max_durability(63) - 1, "dökme kovayı 1 puan aşındırır");
    }

    /// Çapa + ekme akışı: çim → sürülmüş toprak → tohum ekilir.
    #[test]
    fn hoe_and_plant() {
        let mut app = VoxelEngineApp::default();
        let mut data = [0u32; 4096];
        data[((0 * 256) + (5 * 16) + 5) as usize] = 1; // (5,5,0) çim
        app.chunk_cache.insert((0, 0, 0), data);
        assert!(app.use_hoe(5, 5, 0), "çim sürülebilmeli");
        assert_eq!(app.get_block_at(5, 5, 0), 90);
        assert!(app.plant_crop(5, 5, 0, 91), "tohum ekilebilmeli");
        assert_eq!(app.get_block_at(5, 5, 1), 91, "ekin dikilmiş olmalı");
    }
}
