use noise::{NoiseFn, Perlin};

// Çok oktavlı (fractal/FBM) gürültü — sonuç ~[-1, 1] aralığında normalize edilir.
fn fbm2(noise: &Perlin, x: f64, y: f64, octaves: u32, base_freq: f64, persistence: f64) -> f64 {
    let mut sum = 0.0;
    let mut amp = 1.0;
    let mut norm = 0.0;
    let mut freq = base_freq;
    for _ in 0..octaves {
        sum += noise.get([x * freq, y * freq]) * amp;
        norm += amp;
        amp *= persistence;
        freq *= 2.0;
    }
    sum / norm
}

// Bir sütunun yüzey yüksekliğini hesaplar: kıtasallık + dağlılık faktörü + çok-oktav detay.
pub fn terrain_height(perlin: &Perlin, relief: &Perlin, gx: i32, gy: i32) -> i32 {
    let fx = gx as f64;
    let fy = gy as f64;
    // Kıtasallık: deniz seviyesi 64. Düşük → okyanus tabanı (su altı), yüksek → kara/yayla.
    let continent = fbm2(perlin, fx, fy, 3, 0.002, 0.5);
    let relief_raw = fbm2(relief, fx, fy, 2, 0.0032, 0.5);
    let m = (((relief_raw + 1.0) * 0.5).max(0.0)).powf(2.2);
    let detail = fbm2(perlin, fx + 4096.0, fy - 4096.0, 4, 0.008, 0.42);
    // Taban ~70; continent ±24 → alçaklar ~50 (okyanus), yükseklikler ~88 (yayla).
    // Dağlar (m) yalnızca KARADA yükselsin (okyanusu mantıksız tepelerle doldurmasın).
    let base = 70.0 + continent * 24.0;
    let land = ((base - 64.0) / 8.0).clamp(0.0, 1.0); // 0 = deniz, 1 = iç kara
    let h = base + detail * (2.0 + m * 16.0 * land) + m * 48.0 * land;
    h.floor() as i32
}

// Verilen seed için yükseklik örnekleyici (gürültüleri bir kez oluşturur, spawn-bulma için).
pub fn make_height_fn(seed: u32) -> impl Fn(i32, i32) -> i32 {
    let perlin = Perlin::new(seed);
    let relief = Perlin::new(seed + 4);
    move |gx, gy| terrain_height(&perlin, &relief, gx, gy)
}

pub fn worker_generate_chunk(chunk_x: i32, chunk_y: i32, chunk_z: i32, seed: u32) -> [u32; 4096] {
    let perlin = Perlin::new(seed);
    let temp_noise = Perlin::new(seed + 1);
    let moist_noise = Perlin::new(seed + 2);
    let cave_noise = Perlin::new(seed + 3);
    let relief_noise = Perlin::new(seed + 4);
    let _river_noise = Perlin::new(seed + 5); // nehirler şimdilik kapalı

    // === ARAZİ YÜKSEKLİĞİ ===
    // Kıtasallık (çok büyük ölçek) + dağlılık faktörü (ayrı gürültü) + çok-oktav detay + nehirler.
    // Dağlılık faktörü çoğu yerde ~0 (düz ova), nadiren ~1 (dramatik dağ) → kontrast sağlar.
    let height_at = |gx: i32, gy: i32| -> i32 { terrain_height(&perlin, &relief_noise, gx, gy) };

    let mut data = [0u32; 4096];

    // Ağaçların yerini bulmak için 
    // Tüm lokal x ve y için (komşu ağaçlar taşabilir) -5 ile +20 aralığında sanal ağaç noktaları bul
    let mut trees: Vec<(i32, i32, i32, u32)> = Vec::new(); // (x, y, z_base, tree_type)
    for ty in -5..=20 {
        for tx in -5..=20 {
            let global_tx = (chunk_x * 16) + tx;
            let global_ty = (chunk_y * 16) + ty;
            
            // Ağaç oluşma şansını belirle
            let tree_hash = ((global_tx.wrapping_mul(31) ^ global_ty.wrapping_mul(17)) as u32).wrapping_add(seed) % 1000;
            
            // Hangi biyomda olduğumuzu bulalım ki ağaç yoğunluğunu bilelim
            let tn = temp_noise.get([(global_tx as f64) * 0.01, (global_ty as f64) * 0.01]);
            let mn = moist_noise.get([(global_tx as f64) * 0.01, (global_ty as f64) * 0.01]);
            
            let mut tree_chance = 0; // out of 1000
            
            let mut is_beach_or_ocean = false;
            let ez = height_at(global_tx, global_ty);

            if ez < 68 {
                is_beach_or_ocean = true;
            } else if tn > 0.3 {
                // Çöl
                tree_chance = 0;
            } else if mn > 0.0 {
                // Orman
                tree_chance = 15;
            } else {
                // Düzlük
                tree_chance = 2;
            }
            
            if ez > 120 { tree_chance = 0; } // Ağaç sınırı: dağ zirvelerinde ağaç yok
            if !is_beach_or_ocean && tree_hash < tree_chance {
                let mut tree_type = 4; // Default Oak
                let sub_hash = ((global_tx.wrapping_mul(101) ^ global_ty.wrapping_mul(73)) as u32).wrapping_add(seed) % 100;
                
                if tn < 0.0 {
                    // Soğuk bölge (Çam Ormanı)
                    tree_type = if sub_hash < 85 { 33 } else if sub_hash < 95 { 34 } else { 4 };
                } else if mn > 0.4 {
                    // Bataklık/Orman Karışımı (Huş)
                    tree_type = if sub_hash < 85 { 34 } else if sub_hash < 95 { 4 } else { 33 };
                } else {
                    // Normal Orman (Meşe)
                    tree_type = if sub_hash < 85 { 4 } else if sub_hash < 95 { 34 } else { 33 };
                }
                trees.push((tx, ty, ez, tree_type));
            }
        }
    }

    // Yükseklik haritasını sütun başına bir kez hesapla (performans)
    let mut heightmap = [[0i32; 16]; 16];
    for ly in 0..16usize {
        for lx in 0..16usize {
            heightmap[ly][lx] = height_at(chunk_x * 16 + lx as i32, chunk_y * 16 + ly as i32);
        }
    }

    for z in 0..16 {
        let global_z = (chunk_z * 16) + z;
        for y in 0..16 {
            for x in 0..16 {
                let global_x = (chunk_x * 16) + x;
                let global_y = (chunk_y * 16) + y;

                let expected_z = heightmap[y as usize][x as usize];

                let temp = temp_noise.get([(global_x as f64) * 0.01, (global_y as f64) * 0.01]);
                let moist = moist_noise.get([(global_x as f64) * 0.01, (global_y as f64) * 0.01]);
                
                // Adjust heat by height and depth
                let mut heat = temp - ((expected_z as f64 - 64.0) * 0.005);
                if global_z < expected_z {
                    // Yeraltına indikçe magma yüzünden ısınır
                    heat += ((expected_z - global_z) as f64) * 0.01;
                }

                let mut block_type: u32 = 0;

                // Biyom sınırlarını yumuşatmak için küçük dither (eşikleri bulanıklaştırır)
                let dith = perlin.get([(global_x as f64) * 0.07, (global_y as f64) * 0.07]) * 0.04;
                let bheat = heat + dith;
                let bmoist = moist + dith;

                // ARAZİ KATMANLARI
                if global_z <= expected_z {
                    if expected_z < 65 {
                        // Okyanus tabanı
                        let floor_noise = perlin.get([(global_x as f64) * 0.1, (global_y as f64) * 0.1]);
                        block_type = if global_z == expected_z { 
                            if floor_noise > 0.3 { 11 } // Kil
                            else if floor_noise < -0.3 { 10 } // Çakıl
                            else { 5 } // Kum
                        } else { 2 }; // Taş (Eski: 3, Yeni: 2)
                    } else if expected_z < 68 {
                        // Sahil
                        let beach_noise = perlin.get([(global_x as f64) * 0.1, (global_y as f64) * 0.1]);
                        block_type = if global_z > expected_z - 3 { 
                            if beach_noise > 0.5 { 10 } else { 5 } // Çakıl veya Kum
                        } else { 2 }; // Taş
                    } else {
                        // Dağlar (Zirve)
                        if expected_z >= 110 && heat < 0.2 {
                            block_type = if global_z == expected_z { 14 } // Kar
                            else if global_z > expected_z - 4 { 2 } // Taş
                            else { 2 };
                        }
                        // Biyomlara göre yüzey (dither'lı eşikler → yumuşak sınırlar)
                        else if bheat > 0.3 && bmoist < 0.0 {
                            // Çöl
                            block_type = if global_z > expected_z - 4 { 5 } else { 2 }; // Kum
                        } else if bmoist > 0.4 {
                            // Bataklık
                            block_type = if global_z == expected_z { 12 } // Çamur
                            else if global_z > expected_z - 4 { 3 } // Toprak
                            else { 2 };
                        } else if bheat < 0.0 {
                            // Karlı Düzlükler
                            block_type = if global_z == expected_z { 14 } // Kar
                            else if global_z > expected_z - 4 { 3 } // Toprak
                            else { 2 };
                        } else {
                            // Orman / Düzlük
                            block_type = if global_z == expected_z { 1 } else if global_z > expected_z - 4 { 3 } else { 2 }; // Çimen, Toprak, Taş
                        }
                    }
                } else if global_z <= 64 { 
                    // SU SEVİYESİ
                    if global_z == 64 && (heat < 0.0 || (expected_z >= 110 && heat < 0.2)) {
                        block_type = 15; // BUZ
                    } else {
                        block_type = 6; // SU
                    }
                }

                // YÜZEY BİTKİLERİ
                if block_type == 0 && global_z == expected_z + 1 && expected_z >= 68 {
                    if heat <= 0.3 { // Çöl değilse
                        let flora_hash = ((global_x.wrapping_mul(17) ^ global_y.wrapping_mul(31)) as u32).wrapping_add(seed) % 1000;
                        if flora_hash < 85 { // %8.5 şans
                            if flora_hash >= 80 {
                                block_type = 44; // Çakıl Taşı (Pebble)
                            } else if moist > 0.2 { // Orman/Bataklık
                                if flora_hash < 20 { block_type = 27; } // Eğrelti
                                else if flora_hash < 30 { block_type = 30; } // Kırmızı Mantar
                                else if flora_hash < 40 { block_type = 31; } // Kahverengi Mantar
                                else if flora_hash < 60 { block_type = 29; } // Meyve Çalısı
                                else { block_type = 26; } // Uzun Çimen
                            } else { // Düzlük
                                if flora_hash < 60 { block_type = 26; } // Uzun Çimen
                                else { block_type = 28; } // Çalı
                            }
                        }
                    }
                }

                // MAĞARALAR VE MADENLER
                if block_type == 2 { // Taş
                    if global_z < 60 && global_z > 40 {
                        // Kireçtaşı katmanı (13)
                        let lime_noise = perlin.get([(global_x as f64) * 0.02, (global_y as f64) * 0.02, (global_z as f64) * 0.2]);
                        if lime_noise > 0.4 {
                            block_type = 13;
                        }
                    }

                    if global_z < 60 {
                        let cv = cave_noise.get([(global_x as f64) * 0.05, (global_y as f64) * 0.05, (global_z as f64) * 0.05]);
                        if cv > 0.3 {
                            block_type = 0; // Mağara boşluğu
                        } else if cv > 0.25 { // Mağara duvarı
                            let ore_hash = ((global_x.wrapping_mul(73) ^ global_y.wrapping_mul(101) ^ global_z.wrapping_mul(137)) as u32).wrapping_add(seed) % 1000;
                            if ore_hash < 10 && global_z < 20 { block_type = 19; } // Obsidyen
                            else if ore_hash < 25 { block_type = 18; } // Demir
                            else if ore_hash < 40 { block_type = 17; } // Bakır
                            else if ore_hash < 80 { block_type = 16; } // Kömür
                        } else {
                            // Rastgele derin madenler
                            let ore_hash = ((global_x.wrapping_mul(73) ^ global_y.wrapping_mul(101) ^ global_z.wrapping_mul(137)) as u32).wrapping_add(seed) % 2000;
                            if ore_hash < 2 && global_z < 20 { block_type = 19; } // Obsidyen
                            else if ore_hash < 10 { block_type = 18; } // Demir
                            else if ore_hash < 15 { block_type = 17; } // Bakır
                            else if ore_hash < 30 { block_type = 16; } // Kömür
                        }
                    }
                } else if block_type != 0 && block_type != 6 && block_type != 15 && global_z < 60 {
                    let cv = cave_noise.get([(global_x as f64) * 0.05, (global_y as f64) * 0.05, (global_z as f64) * 0.05]);
                    if cv > 0.3 {
                        block_type = 0; // Mağara boşluğu
                    }
                }

                // DÜNYA TABANI: kırılması imkansız lonsdaleit (katman kayası)
                // En alt katman (global_z = -128) her zaman dolu; üstündeki birkaç sıra
                // pürüzlü geçiş yapar (Minecraft bedrock görünümü gibi).
                let world_bottom = -128;
                if global_z <= world_bottom {
                    block_type = 53;
                } else if global_z <= world_bottom + 3 {
                    let bh = ((global_x.wrapping_mul(91) ^ global_y.wrapping_mul(53) ^ global_z.wrapping_mul(140009)) as u32).wrapping_add(seed) % 100;
                    let chance = match global_z - world_bottom { 1 => 70, 2 => 40, _ => 15 };
                    if bh < chance {
                        block_type = 53;
                    }
                }

                // Block type ve Heat değerini kaydet
                let block_index = (z * 256) + (y * 16) + x;
                // Heat'i 0-255 arasına sıkıştır (128 = 0 Derece Nötr)
                let heat_val = ((heat.clamp(-1.0, 1.0) * 127.0) + 128.0) as u32;
                
                // data format: [Bits 0-7: BlockID] [Bits 8-11: Torch] [Bits 12-15: Sun] [Bits 16-23: Heat] [Bits 24-27: Support]
                let support_val = if block_type != 0 { 15u32 } else { 0u32 };
                data[block_index as usize] = block_type | (heat_val << 16) | (support_val << 24);
            }
        }
    }
    
    // AĞAÇLARI ÇİZ
    for &(tx, ty, tz, tree_type) in &trees {
        let trunk_height = match tree_type {
            33 => 8, // Çam
            34 => 7, // Huş
            _ => 5,  // Meşe
        };

        // Gövde
        for h in 1..=trunk_height {
            let global_z = tz + h;
            if global_z >= chunk_z * 16 && global_z < (chunk_z + 1) * 16 {
                if tx >= 0 && tx < 16 && ty >= 0 && ty < 16 {
                    let local_z = global_z - chunk_z * 16;
                    let block_index = (local_z * 256) + (ty * 16) + tx;
                    let current = data[block_index as usize];
                    data[block_index as usize] = (current & 0xF0FFFF00) | (tree_type as u32 & 0xFF) | (15 << 24);
                }
            }
        }

        // Yapraklar (7)
        let leaf_start_z = if tree_type == 33 { tz + 3 } else { tz + 3 };
        let leaf_end_z = tz + trunk_height + 2;

        for lz in leaf_start_z..=leaf_end_z {
            if lz >= chunk_z * 16 && lz < (chunk_z + 1) * 16 {
                let local_z = lz - chunk_z * 16;
                let mut radius = 2;
                if tree_type == 33 { // Çam ağacı için konik
                    let dist_from_top = leaf_end_z - lz;
                    radius = 1 + (dist_from_top / 2);
                } else {
                    if lz >= leaf_end_z - 1 { radius = 1; }
                }

                for ly in ty - radius ..= ty + radius {
                    for lx in tx - radius ..= tx + radius {
                        // Gövdenin içini boşaltma
                        if lx == tx && ly == ty && lz <= tz + trunk_height { continue; }

                        // Köşeleri yuvarlat
                        if tree_type != 33 {
                            if (lx - tx).abs() == radius && (ly - ty).abs() == radius && (lz >= leaf_end_z - 1 || lz == leaf_start_z) { continue; }
                        } else {
                            if (lx - tx).abs() == radius && (ly - ty).abs() == radius && radius > 1 { continue; }
                        }

                        if lx >= 0 && lx < 16 && ly >= 0 && ly < 16 {
                            let leaf_type = match tree_type {
                                33 => 41, // Çam Yaprağı
                                34 => 40, // Huş Yaprağı
                                _ => 7,   // Meşe Yaprağı
                            };
                            let block_index = (local_z * 256) + (ly * 16) + lx;
                            let current = data[block_index as usize];
                            let existing = current & 0xFF;
                            if existing == 0 {
                                data[block_index as usize] = (current & 0xF0FFFF00) | leaf_type | (15 << 24);
                            }
                        }
                    }
                }
            }
        }
    }
    
    // GÜNEŞ IŞIĞINI (SUNLIGHT) HESAPLA
    for lx in 0..16 {
        for ly in 0..16 {
            let ez = heightmap[ly as usize][lx as usize];

            for lz in 0..16 {
                let global_z = chunk_z * 16 + lz;
                let block_index = (lz * 256) + (ly * 16) + lx;
                let b = data[block_index as usize] & 0xFF;
                let is_transparent = b == 0 || b == 6 || b == 7 || b == 8 || b == 15 || b == 40 || b == 41 || b == 42 || (b >= 26 && b <= 32) || (b >= 100 && b <= 106);
                
                // Yüzeyin üstündeki şeffaf bloklar her zaman tam güneş ışığı (15) alır
                if is_transparent && global_z >= ez {
                    data[block_index as usize] = (data[block_index as usize] & 0xFFFF_F0FF) | (15 << 8);
                }
            }
        }
    }
    
    data
}
