pub fn get_block_hardness(block_type: u32) -> f32 {
    match block_type {
        // Bitkiler, mantarlar — anlık
        26..=32 | 42 | 44 => 0.0,
        // Yumuşak bloklar
        1 | 3 | 5 | 11 | 12 | 14 => 0.5,
        // Kütükler, kalaslar, saman
        4 | 23..=25 | 33 | 34 | 35 | 110..=112 | 115..=120 => 1.0,
        // Çakıl, kireçtaşı
        7 | 10 | 13 | 40 | 41 => 0.8,
        // Taş, kırık taş, vb.
        2 | 19 | 20 | 21 | 22 => 1.5,
        // Cevherler
        16..=18 => 2.0,
        // Cam, buz
        8 | 15 => 0.3,
        // Işık taşı
        9 => 0.6,
        // Özel item/objeler
        36..=39 => 1.2,
        48..=52 | 113 | 114 => 0.2, // Craft aşamaları kolay kırılır
        _ => 1.0,
    }
}

pub fn can_harvest_block(tool_id: u32, block_type: u32) -> bool {
    match block_type {
        2 | 13 | 16 | 17 | 18 | 19 => {
            if tool_id == 114 {
                if block_type == 18 || block_type == 19 {
                    false
                } else {
                    true
                }
            } else {
                false
            }
        }
        _ => true,
    }
}

pub fn get_tool_speed_multiplier(tool_id: u32, block_type: u32) -> f32 {
    let base = match tool_id {
        113 => { // Balta
            match block_type {
                4 | 33 | 34 => 3.0, // Kütükler
                110..=112 | 115..=120 | 23..=25 => 3.0, // Kalaslar ve türevleri
                _ => 1.0,
            }
        }
        114 => { // Kazma
            match block_type {
                2 | 13 | 16 | 17 | 19 | 20 | 21 | 22 => 3.0, // Taş ve madenler
                _ => 1.0,
            }
        }
        47 => { // Kılıç
            match block_type {
                7 | 40 | 41 => 5.0, // Yapraklar
                26..=32 => 2.0, // Çalı vb.
                1 | 3 | 5 => 1.5,
                _ => 1.2,
            }
        }
        _ => 1.0, // Çıplak el
    };

    // Eğer taş, kireçtaşı veya madense ve kazma değilse (veya çıplak else) 10 kat daha yavaş kır!
    if matches!(block_type, 2 | 13 | 16 | 17 | 18 | 19) && tool_id != 114 {
        return 0.1;
    }

    base
}
