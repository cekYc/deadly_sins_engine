// ============================================================================
//  ISI TABANLI FIRIN SİSTEMİ (v0.2.2)
// ----------------------------------------------------------------------------
//  Basit "yakıt koy → piş" yerine süreç odaklı bir sistem:
//  * Yakıt önce TUTUŞUR — soğuk fırında çok yavaş, sıcak fırında hızlı,
//    çakmakla (62) anında. Her yakıtın yanma süresi ve karakteristik
//    sıcaklığı farklıdır (çubuk ılık/kısa, kömür çok sıcak/uzun).
//  * Yanan yakıt iç sıcaklığı kendi hedef sıcaklığına doğru çeker; yakıt
//    bitince fırın ortama doğru yavaşça soğur.
//  * İşlenen eşyanın İDEAL bir sıcaklık bandı ve süresi vardır: bandın
//    içinde geçirilen süre pişirmeyi ilerletir, bandın ÜSTÜNDE geçirilen
//    süre kaliteyi düşürür (metali yakarsın!).
//  * Çıkan işlenmiş metalin kalitesi (data alanı 0-100) craft sırasında
//    aletin başlangıç dayanıklılığına aktarılır.
//  Örnek ilerleme: bakır kütük ateşiyle (~800°) ideal pişer; demir için
//  kömür (1100°) şarttır; kömürle bakır pişirirsen bandı aşar, kalite düşer.
// ============================================================================

use super::VoxelEngineApp;
use crate::inventory::ItemStack;

#[derive(Clone, Copy)]
pub struct FurnaceState {
    pub input: Option<ItemStack>,
    pub fuel: Option<ItemStack>,
    pub output: Option<ItemStack>,
    pub temp: f32,      // iç sıcaklık (°C)
    pub ignition: f32,  // bekleyen yakıtın tutuşma ilerlemesi 0..1
    pub burn_left: f32, // tutuşmuş yakıtın kalan yanma süresi (sn)
    pub burn_temp: f32, // aktif yakıtın hedef sıcaklığı (°C)
    pub cook: f32,      // ideal bantta biriken pişme süresi (sn)
    pub overheat: f32,  // bandın üstünde geçen süre (kalite cezası)
}

impl Default for FurnaceState {
    fn default() -> Self {
        Self {
            input: None,
            fuel: None,
            output: None,
            temp: 20.0,
            ignition: 0.0,
            burn_left: 0.0,
            burn_temp: 0.0,
            cook: 0.0,
            overheat: 0.0,
        }
    }
}

/// Yakıt özellikleri: (yanma süresi sn, hedef sıcaklık °C).
pub fn fuel_stats(id: u32) -> Option<(f32, f32)> {
    match id {
        45 => Some((8.0, 400.0)),                    // çubuk: kısa ve ılık
        23..=25 | 110..=112 => Some((20.0, 700.0)),  // kalas
        4 | 33 | 34 => Some((35.0, 800.0)),          // kütük: bakır için ideal
        55 => Some((60.0, 1100.0)),                  // kömür: uzun ve çok sıcak (demir için şart)
        crate::blocks::COAL_DUST_ID => Some((35.0, 1100.0)),
        _ => None,
    }
}

/// İşleme tarifi: girdi id → (çıktı id, ideal bant alt °C, bant üst °C, süre sn).
pub fn smelt_recipe(id: u32) -> Option<(u32, f32, f32, f32)> {
    match id {
        5 => Some((8, 600.0, 900.0, 12.0)),      // kum → cam
        56 => Some((59, 750.0, 950.0, 20.0)),    // ham bakır → işlenmiş bakır
        57 => Some((60, 1000.0, 1200.0, 25.0)),  // ham demir → işlenmiş demir
        crate::blocks::CRUSHED_COPPER_ORE_ID => Some((59, 750.0, 950.0, 12.0)),
        crate::blocks::CRUSHED_IRON_ORE_ID => Some((60, 1000.0, 1200.0, 15.0)),
        12 => Some((20, 500.0, 800.0, 10.0)),    // çamur → kerpiç tuğla
        21 => Some((2, 650.0, 1000.0, 15.0)),    // kırık taş → taş (yeniden kaynaştırma)
        // v0.2.3 — çiğ etler: kalas/kütük ateşi ideal; kömürle YANAR (kalite düşer)
        129 => Some((130, 550.0, 800.0, 12.0)),  // tavuk
        131 => Some((132, 600.0, 850.0, 14.0)),  // domuz
        133 => Some((134, 600.0, 850.0, 14.0)),  // biftek
        135 => Some((136, 600.0, 850.0, 13.0)),  // koyun
        _ => None,
    }
}

impl VoxelEngineApp {
    /// Her kare çağrılır: tüm fırınların sıcaklık / tutuşma / pişme simülasyonu.
    pub(crate) fn update_furnaces(&mut self, dt: f32) {
        if self.furnaces.is_empty() { return; }
        let ambient = 20.0f32;
        let keys: Vec<(i32, i32, i32)> = self.furnaces.keys().copied().collect();
        for pos in keys {
            let chunk = (
                pos.0.div_euclid(16),
                pos.1.div_euclid(16),
                pos.2.div_euclid(16),
            );
            // Unload edilmiş fırın yok olmuş değildir. Chunk geri gelene kadar
            // simülasyonu ve state doğrulamasını dondur.
            if !self.chunk_cache.contains_key(&chunk) {
                continue;
            }
            // Blok artık fırın değilse (kırıldı): içindekileri dök, kaydı sil
            if self.get_block_at(pos.0, pos.1, pos.2) != 37 {
                if let Some(st) = self.furnaces.remove(&pos) {
                    for it in [st.input, st.fuel, st.output].into_iter().flatten() {
                        self.spawn_drop_data(pos.0, pos.1, pos.2, it.block_id, it.count, it.data);
                    }
                }
                if self.open_furnace_pos == Some(pos) {
                    self.open_furnace_pos = None;
                    self.inventory.is_open = false;
                }
                continue;
            }

            let mut st = match self.furnaces.get(&pos) { Some(s) => *s, None => continue };
            let mut heat_pulse = false;

            // 1) Sıcaklık: yanarken hedefe hızlı yaklaşır, sönükken yavaş soğur
            let target = if st.burn_left > 0.0 { st.burn_temp } else { ambient };
            let rate = if st.burn_left > 0.0 { 0.25 } else { 0.06 };
            st.temp += (target - st.temp) * (rate * dt).min(1.0);
            if st.burn_left > 0.0 {
                st.burn_left -= dt;
            }

            // 2) Tutuşma: yakıt bekliyorsa ilerler — fırın sıcaksa hızlı, soğuksa çok yavaş.
            //    (Soğuk fırını çakmakla tutuşturmak en pratiği: ignite_furnace.)
            if st.burn_left <= 0.0 {
                if let Some(f) = st.fuel {
                    if let Some((dur, btemp)) = fuel_stats(f.block_id) {
                        let spd = if st.temp >= 300.0 { 0.5 } else if st.temp >= 100.0 { 0.12 } else { 0.02 };
                        st.ignition = (st.ignition + spd * dt).min(1.0);
                        if st.ignition >= 1.0 {
                            st.ignition = 0.0;
                            st.burn_left = dur;
                            st.burn_temp = btemp;
                            let mut nf = f;
                            nf.count -= 1;
                            st.fuel = if nf.count > 0 { Some(nf) } else { None };
                            heat_pulse = true;
                        }
                    } else {
                        st.ignition = 0.0; // slottaki eşya yakıt değil
                    }
                } else {
                    st.ignition = 0.0;
                }
            }

            // 3) Pişirme: bandın altında ilerlemez (soğursa birikim yavaşça söner),
            //    bandın içinde ilerler, bandın üstünde ilerler AMA kalite yanar.
            if let Some(inp) = st.input {
                if let Some((out_id, lo, hi, need)) = smelt_recipe(inp.block_id) {
                    if st.temp >= lo {
                        st.cook += dt;
                        if st.temp > hi {
                            st.overheat += dt;
                        }
                        if st.cook >= need {
                            let q = (100.0 - (st.overheat / need) * 120.0).clamp(5.0, 100.0) as u32;
                            // kalite: işlenmiş metaller + pişmiş yemekler (besleyicilik) taşır
                            let out_data = if matches!(out_id, 59 | 60 | 130 | 132 | 134 | 136) { q } else { 0 };
                            let fits = match st.output {
                                None => true,
                                Some(o) => o.block_id == out_id && o.data == out_data && o.count < 128,
                            };
                            if fits {
                                st.output = Some(match st.output {
                                    Some(o) => ItemStack { block_id: out_id, count: o.count + 1, data: out_data },
                                    None => ItemStack { block_id: out_id, count: 1, data: out_data },
                                });
                                let mut ni = inp;
                                ni.count -= 1;
                                st.input = if ni.count > 0 { Some(ni) } else { None };
                                st.cook = 0.0;
                                st.overheat = 0.0;
                            }
                            // çıktı slotu doluysa pişmiş bekler (slot boşalınca alınır)
                        }
                    } else if st.cook > 0.0 {
                        st.cook = (st.cook - dt * 0.5).max(0.0);
                    }
                } else {
                    st.cook = 0.0;
                    st.overheat = 0.0;
                }
            } else {
                st.cook = 0.0;
                st.overheat = 0.0;
            }

            self.furnaces.insert(pos, st);
            // Yeni yakıt tutuştu: fırın çevresini ısıtır (mevcut ısı sistemi)
            if heat_pulse {
                self.propagate_heat(pos.0, pos.1, pos.2, 200);
            }
        }
    }

    /// Çakmakla (62) tutuşturma: bekleyen yakıt anında yanar. Başarılıysa true.
    pub(crate) fn ignite_furnace(&mut self, pos: (i32, i32, i32)) -> bool {
        let st = self.furnaces.entry(pos).or_default();
        if st.burn_left > 0.0 { return false; }
        if let Some(f) = st.fuel {
            if let Some((dur, btemp)) = fuel_stats(f.block_id) {
                st.burn_left = dur;
                st.burn_temp = btemp;
                st.ignition = 0.0;
                let mut nf = f;
                nf.count -= 1;
                st.fuel = if nf.count > 0 { Some(nf) } else { None };
                self.propagate_heat(pos.0, pos.1, pos.2, 200);
                return true;
            }
        }
        false
    }

    /// Fırın panelinin UBO verisi: [0] girdi, [1] yakıt, [2] çıktı, [3] durum.
    /// [0].z = bant altı (normalize), [1].z = bant üstü (normalize, 1300°C ölçeği).
    /// [3] = (sıcaklık/1300, pişme 0-1, ateş 0-1, panel açık mı).
    pub(crate) fn furnace_ubo(&self) -> [cgmath::Vector4<f32>; 4] {
        let mut arr = [cgmath::Vector4::new(0.0, 0.0, 0.0, -1.0); 4];
        arr[3] = cgmath::Vector4::new(0.0, 0.0, 0.0, 0.0);
        let pack = |it: Option<ItemStack>| match it {
            Some(i) => cgmath::Vector4::new(
                i.block_id as f32,
                i.count as f32,
                0.0,
                crate::blocks::durability_fraction(i.block_id, i.data),
            ),
            None => cgmath::Vector4::new(0.0, 0.0, 0.0, -1.0),
        };
        if let Some(pos) = self.open_furnace_pos {
            if let Some(st) = self.furnaces.get(&pos) {
                arr[0] = pack(st.input);
                arr[1] = pack(st.fuel);
                arr[2] = pack(st.output);
                if let Some((_, lo, hi, need)) = st.input.and_then(|i| smelt_recipe(i.block_id)) {
                    arr[0].z = lo / 1300.0;
                    arr[1].z = hi / 1300.0;
                    arr[3].y = (st.cook / need).min(1.0);
                }
                arr[3].x = (st.temp / 1300.0).clamp(0.0, 1.0);
                arr[3].z = if st.burn_left > 0.0 { 1.0 } else { st.ignition * 0.6 };
                arr[3].w = 1.0;
            }
        } else if let Some(pos) = self.open_machine_pos {
            if let Some(machine) = self.mechanical_machines.get(&pos) {
                arr[0] = pack(machine.input);
                arr[2] = pack(machine.output);
                arr[3] = cgmath::Vector4::new(
                    (machine.rpm / 40.0).clamp(0.0, 1.0),
                    machine.progress.clamp(0.0, 1.0),
                    if machine.running { 1.0 } else { 0.0 },
                    1.0,
                );
            }
        }
        arr
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app_with_furnace() -> (VoxelEngineApp, (i32, i32, i32)) {
        let mut app = VoxelEngineApp::default();
        let mut data = [0u32; 4096];
        data[0] = 37; // (0,0,0) hücresinde kil fırın
        app.chunk_cache.insert((0, 0, 0), data);
        (app, (0, 0, 0))
    }

    #[test]
    fn unloaded_furnace_state_is_preserved_and_frozen() {
        let mut app = VoxelEngineApp::default();
        let pos = (32, -1, 0);
        app.furnaces.insert(
            pos,
            FurnaceState {
                input: Some(ItemStack {
                    block_id: 56,
                    count: 2,
                    data: 0,
                }),
                fuel: Some(ItemStack {
                    block_id: 55,
                    count: 1,
                    data: 0,
                }),
                temp: 700.0,
                ignition: 0.4,
                burn_left: 12.0,
                burn_temp: 1100.0,
                cook: 3.0,
                ..FurnaceState::default()
            },
        );

        app.update_furnaces(5.0);

        let state = app.furnaces.get(&pos).expect("unloaded fırın silinmemeli");
        assert_eq!(state.temp, 700.0);
        assert_eq!(state.burn_left, 12.0);
        assert_eq!(state.cook, 3.0);
        assert_eq!(state.input.unwrap().count, 2);
        assert_eq!(state.fuel.unwrap().count, 1);
    }

    /// Demir, kömür ateşinin bandında (1000-1200°C) pişer → TAM kalite.
    #[test]
    fn iron_with_coal_reaches_full_quality() {
        let (mut app, pos) = app_with_furnace();
        {
            let st = app.furnaces.entry(pos).or_default();
            st.input = Some(ItemStack { block_id: 57, count: 1, data: 0 });
            st.fuel = Some(ItemStack { block_id: 55, count: 1, data: 0 });
        }
        assert!(app.ignite_furnace(pos), "çakmakla tutuşmalıydı");
        for _ in 0..1000 { app.update_furnaces(0.05); } // 50 sn simülasyon
        let st = app.furnaces.get(&pos).unwrap();
        let out = st.output.expect("işlenmiş demir çıkmalıydı");
        assert_eq!(out.block_id, 60);
        assert_eq!(out.data, 100, "kömür demir bandının içinde: tam kalite beklenir");
    }

    /// Bakır kömürle AŞIRI ısınır (band 750-950, kömür 1100°) → kalite yanar.
    /// Doğru yakıt seçimi (kütük ~800°) oyuncunun öğreneceği bir mekanik.
    #[test]
    fn copper_overheats_with_coal() {
        let (mut app, pos) = app_with_furnace();
        {
            let st = app.furnaces.entry(pos).or_default();
            st.input = Some(ItemStack { block_id: 56, count: 1, data: 0 });
            st.fuel = Some(ItemStack { block_id: 55, count: 1, data: 0 });
        }
        assert!(app.ignite_furnace(pos));
        for _ in 0..1000 { app.update_furnaces(0.05); }
        let st = app.furnaces.get(&pos).unwrap();
        let out = st.output.expect("işlenmiş bakır çıkmalıydı");
        assert_eq!(out.block_id, 59);
        assert!(out.data < 30, "kömürle bakır yanmalı, kalite düşük olmalı (çıkan: {})", out.data);
    }

    /// Bakır, kütük ateşiyle (800°) bandın içinde pişer → yüksek kalite.
    #[test]
    fn copper_ideal_with_log_fire() {
        let (mut app, pos) = app_with_furnace();
        {
            let st = app.furnaces.entry(pos).or_default();
            st.input = Some(ItemStack { block_id: 56, count: 1, data: 0 });
            st.fuel = Some(ItemStack { block_id: 4, count: 2, data: 0 }); // meşe kütüğü
        }
        assert!(app.ignite_furnace(pos));
        for _ in 0..1200 { app.update_furnaces(0.05); } // 60 sn (2. kütük kendiliğinden tutuşur)
        let st = app.furnaces.get(&pos).unwrap();
        let out = st.output.expect("işlenmiş bakır çıkmalıydı");
        assert_eq!(out.block_id, 59);
        assert_eq!(out.data, 100, "kütük ateşi bakır bandında: tam kalite");
    }

    /// Soğuk fırında yakıt kendiliğinden neredeyse tutuşmaz — süreç ister
    /// (çakmak ya da fırının önceden sıcak olması).
    #[test]
    fn cold_furnace_ignites_very_slowly() {
        let (mut app, pos) = app_with_furnace();
        {
            let st = app.furnaces.entry(pos).or_default();
            st.fuel = Some(ItemStack { block_id: 55, count: 1, data: 0 });
        }
        for _ in 0..40 { app.update_furnaces(0.05); } // 2 sn
        let st = app.furnaces.get(&pos).unwrap();
        assert!(st.burn_left <= 0.0, "2 saniyede kendiliğinden tutuşmamalı");
        assert!(st.ignition > 0.0 && st.ignition < 0.2, "tutuşma yavaş ilerlemeli");
    }
}

#[cfg(test)]
mod stone_tests {
    use super::*;

    /// Kırık taş, kütük ateşiyle yeniden Taş'a kaynaşmalı (örs tarifi için).
    #[test]
    fn cracked_stone_refuses_back_to_stone() {
        let mut app = VoxelEngineApp::default();
        let mut data = [0u32; 4096];
        data[0] = 37;
        app.chunk_cache.insert((0, 0, 0), data);
        let pos = (0, 0, 0);
        {
            let st = app.furnaces.entry(pos).or_default();
            st.input = Some(ItemStack { block_id: 21, count: 1, data: 0 }); // kırık taş
            st.fuel = Some(ItemStack { block_id: 4, count: 1, data: 0 });   // kütük
        }
        assert!(app.ignite_furnace(pos));
        for _ in 0..800 { app.update_furnaces(0.05); } // 40 sn
        let st = app.furnaces.get(&pos).unwrap();
        let out = st.output.expect("taş çıkmalıydı");
        assert_eq!(out.block_id, 2, "kırık taş fırında Taş'a dönmeli");
    }
}
