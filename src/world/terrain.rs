use noise::{NoiseFn, Perlin};

pub fn worker_generate_chunk(chunk_x: i32, chunk_y: i32, chunk_z: i32, seed: u32) -> [u32; 1024] {
    let perlin = Perlin::new(seed);
    let temp_noise = Perlin::new(seed + 1);
    let moist_noise = Perlin::new(seed + 2);
    let cave_noise = Perlin::new(seed + 3);
    
    let mut data = [0u32; 1024];

    // Ağaçların yerini bulmak için 
    // Tüm lokal x ve y için (komşu ağaçlar taşabilir) -5 ile +20 aralığında sanal ağaç noktaları bul
    let mut trees = Vec::new(); // (x, y, z_base)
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
            let b_scale = 0.008;
            let d_scale = 0.03;
            let bn = perlin.get([(global_tx as f64) * b_scale, (global_ty as f64) * b_scale]);
            let dn = perlin.get([(global_tx as f64) * d_scale, (global_ty as f64) * d_scale]);
            let ez = (bn * 50.0 + dn * 15.0).floor() as i32 + 80;
            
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
            
            if !is_beach_or_ocean && tree_hash < tree_chance {
                // Ağaç var!
                trees.push((tx, ty, ez)); // yerel x, y ve dünya Z'si
            }
        }
    }

    for z in 0..16 {
        let global_z = (chunk_z * 16) + z;
        for y in 0..16 {
            for x in 0..16 {
                let global_x = (chunk_x * 16) + x;
                let global_y = (chunk_y * 16) + y;
                
                let base_scale = 0.008;
                let detail_scale = 0.03;
                
                let base_noise = perlin.get([(global_x as f64) * base_scale, (global_y as f64) * base_scale]);
                let detail_noise = perlin.get([(global_x as f64) * detail_scale, (global_y as f64) * detail_scale]);
                
                let expected_z = (base_noise * 50.0 + detail_noise * 15.0).floor() as i32 + 80;
                
                let temp = temp_noise.get([(global_x as f64) * 0.01, (global_y as f64) * 0.01]);

                let mut block_type: u32 = 0;

                // ARAZİ KATMANLARI
                if global_z <= expected_z {
                    if expected_z < 65 {
                        // Okyanus tabanı
                        block_type = if global_z == expected_z { 5 } else { 3 }; // Kum veya Taş
                    } else if expected_z < 68 {
                        // Sahil
                        block_type = if global_z > expected_z - 3 { 5 } else { 3 }; // Kum ve Taş
                    } else {
                        // Biyomlara göre yüzey
                        if temp > 0.3 {
                            // Çöl
                            block_type = if global_z > expected_z - 4 { 5 } else { 3 }; // Kum
                        } else {
                            // Orman / Düzlük
                            block_type = if global_z == expected_z { 1 } else if global_z > expected_z - 4 { 2 } else { 3 }; // Çimen, Toprak, Taş
                        }
                    }
                } else if global_z <= 64 { 
                    // SU SEVİYESİ
                    block_type = 6; // SU
                }

                // MAĞARALAR (Z < 60 aralığında ve su değilse)
                if block_type != 0 && block_type != 6 && global_z < 60 {
                    let cv = cave_noise.get([(global_x as f64) * 0.05, (global_y as f64) * 0.05, (global_z as f64) * 0.05]);
                    if cv > 0.3 {
                        block_type = 0; // Mağara boşluğu
                    }
                }
                
                // Block type kaydet
                if block_type != 0 {
                    let block_index = (z * 256) + (y * 16) + x;
                    let array_idx = (block_index / 4) as usize; 
                    let byte_shift = (block_index % 4) * 8; 
                    data[array_idx] |= block_type << byte_shift; 
                }
            }
        }
    }
    
    // AĞAÇLARI ÇİZ
    for &(tx, ty, tz) in &trees {
        // Gövde Yüksekliği
        let trunk_height = 5;
        
        // Gövde (4)
        for h in 1..=trunk_height {
            let global_z = tz + h;
            if global_z >= chunk_z * 16 && global_z < (chunk_z + 1) * 16 {
                if tx >= 0 && tx < 16 && ty >= 0 && ty < 16 {
                    let local_z = global_z - chunk_z * 16;
                    let block_index = (local_z * 256) + (ty * 16) + tx;
                    let array_idx = (block_index / 4) as usize; 
                    let byte_shift = (block_index % 4) * 8; 
                    
                    data[array_idx] &= !(0xFF << byte_shift); // Temizle
                    data[array_idx] |= 4 << byte_shift; // KÜTÜK (4)
                }
            }
        }
        
        // Yapraklar (7)
        let leaf_start_z = tz + 3;
        let leaf_end_z = tz + trunk_height + 2;
        
        for lz in leaf_start_z..=leaf_end_z {
            if lz >= chunk_z * 16 && lz < (chunk_z + 1) * 16 {
                let local_z = lz - chunk_z * 16;
                let mut radius = 2;
                if lz == leaf_end_z { radius = 1; }
                
                for ly in ty - radius ..= ty + radius {
                    for lx in tx - radius ..= tx + radius {
                        // Gövdenin içini boşaltma
                        if lx == tx && ly == ty && lz <= tz + trunk_height { continue; }
                        
                        // Köşeleri yuvarlat
                        if (lx - tx).abs() == radius && (ly - ty).abs() == radius && (lz == leaf_end_z || lz == leaf_start_z) { continue; }
                        
                        if lx >= 0 && lx < 16 && ly >= 0 && ly < 16 {
                            let block_index = (local_z * 256) + (ly * 16) + lx;
                            let array_idx = (block_index / 4) as usize; 
                            let byte_shift = (block_index % 4) * 8; 
                            
                            let existing = (data[array_idx] >> byte_shift) & 0xFF;
                            if existing == 0 {
                                data[array_idx] |= 7 << byte_shift; // YAPRAK (7)
                            }
                        }
                    }
                }
            }
        }
    }

    data
}
