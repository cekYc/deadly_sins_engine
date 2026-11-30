#version 450
layout(location = 0) in vec2 fragTexCoord;
layout(location = 0) out vec4 outColor;
layout(binding = 1) uniform sampler2D texSampler;

layout(binding = 0) uniform UniformBufferObject {
    mat4 model;
    mat4 view;
    mat4 proj;
    vec4 screen_res; // z = selected_block ID for reference (not used for slots directly)
    vec4 hit_block;
    vec4 sky_color;
    vec4 sun_intensity;
    vec4 inventory_slots[10]; // x: block_id, y: count, z: is_selected
    vec4 main_inventory[30]; // 0..15 left, 15..30 right
    vec4 crafting_area[5]; // 5 slots in center
    vec4 mouse_item;
    vec4 player_stats; // x: health, y: oxygen, z: hunger, w: is_flashing
    vec4 player_stats_2; // y: is_chest_open, z: game_state, w: is_inventory_open
    vec4 chest_inventory[24]; // 3x8 chest slots
    vec4 armor_slots[4]; // v0.2.2: kask/zırh/tozluk/kolluk (x=id, w=dayanıklılık)
    vec4 furnace[4]; // v0.2.2: [0] girdi, [1] yakıt, [2] çıktı, [3] (sıcaklık, pişme, ateş, açık)
} ubo;

float get_tex_id(float block_id, int face) {
    int b = int(block_id + 0.1);
    if (b == 1) {
        if (face == 0) return 0.0;
        return 3.0;
    }
    if (b == 2) return 1.0;
    if (b == 3) return 2.0;
    if (b == 4) {
        if (face == 0) return 5.0;
        return 4.0;
    }
    if (b == 5) return 6.0;
    if (b == 6 || (b >= 100 && b <= 106)) return 7.0;
    if (b == 7) return 8.0;
    if (b == 8) return 9.0;
    if (b == 9) return 10.0;
    if (b == 10) return 11.0;
    if (b == 11) return 12.0;
    if (b == 12) return 13.0;
    if (b == 13) return 14.0;
    if (b == 14) return 15.0;
    if (b == 15) return 16.0;
    if (b == 16) return 17.0;
    if (b == 17) return 18.0;
    if (b == 18) return 19.0;
    if (b == 19) return 20.0;
    if (b == 20) return 21.0;
    if (b == 21) return 22.0;
    if (b == 22) return 23.0;
    if (b == 23) return 24.0;
    if (b == 24) return 25.0;
    if (b == 25) return 26.0;
    if (b == 26) return 27.0;
    if (b == 27) return 28.0;
    if (b == 28) {
        if (face == 0) return 29.0;
        return 30.0;
    }
    if (b == 29) {
        if (face == 0) return 31.0;
        return 32.0;
    }
    if (b == 30) {
        if (face == 0) return 33.0;
        return 34.0;
    }
    if (b == 31) {
        if (face == 0) return 36.0;
        return 37.0;
    }
    if (b == 32) {
        if (face == 0) return 40.0;
        return 39.0;
    }
    if (b == 33) {
        if (face == 0) return 42.0;
        return 41.0;
    }
    if (b == 34) {
        if (face == 0) return 44.0;
        return 43.0;
    }
    if (b == 35) {
        if (face == 0) return 45.0;
        return 46.0;
    }
    if (b == 36) {
        if (face == 0) return 47.0;
        return 48.0;
    }
    if (b == 37) {
        if (face == 1) return 50.0;
        if (face == 0) return 52.0;
        return 51.0;
    }
    if (b == 38) {
        if (face == 1) return 53.0;
        if (face == 0) return 55.0;
        return 54.0;
    }
    if (b == 39) {
        if (face == 1) return 56.0;
        if (face == 0) return 58.0;
        return 57.0;
    }
    if (b == 40) return 59.0;
    if (b == 41) return 60.0;
    if (b == 42) return 61.0;
    if (b == 43) return 69.0;
    if (b == 44) return 70.0;
    if (b == 45) return 71.0;
    if (b == 46) return 72.0;
    if (b == 47) return 73.0;
    if (b == 48) return 69.0;
    if (b == 49) return 84.0; // Keskin Çakmak Taşı (ayrı doku)
    if (b >= 50 && b <= 52) return 71.0;
    // --- v0.2.2: ham malzemeler / işlenmiş metaller ---
    if (b == 55) return 86.0;                 // Kömür (item)
    if (b == 56 || b == 59) return 87.0;      // Ham / İşlenmiş Bakır
    if (b == 57 || b == 60) return 88.0;      // Ham / İşlenmiş Demir
    if (b == 58) return 89.0;                 // Obsidyen Parçası
    if (b == 61) return 102.0;                // Keskinleştirilmiş Obsidyen
    if (b == 62) return 114.0;                // Çakmak
    if (b == 63) return 115.0;                // Bakır Kova
    if (b == 64) return 116.0;                // Demir Kova
    if (b == 65) return 117.0;                // Makas
    // Kapılar (66-71 → 90-95, sıralı)
    if (b >= 66 && b <= 71) return float(90 + (b - 66));
    // Aletler: bakır 72-74 → 96-98, demir 75-77 → 99-101, obsidyen 78-80 → 103-105
    if (b >= 72 && b <= 77) return float(96 + (b - 72));
    if (b >= 78 && b <= 80) return float(103 + (b - 78));
    // Zırh: 81-88 → 106-113 (sıralı)
    if (b >= 81 && b <= 88) return float(106 + (b - 81));
    // Örs
    if (b == 89) {
        if (face == 0) return 118.0;
        if (face == 1) return 120.0;
        return 121.0;
    }
    // --- v0.2.3: tarım & hayvancılık ---
    if (b == 90) { // Sürülmüş toprak (ikonu: kuru üst + toprak yanlar)
        if (face == 0) return 122.0;
        return 2.0;
    }
    if (b == 91) return 127.0;                // Buğday ekini (olgun ikon)
    if (b == 92) return 131.0;                // Patates ekini
    if (b == 93) return 135.0;                // Domates ekini
    if (b == 94) return 141.0;                // Yün bloğu
    if (b == 95) return 136.0;                // Buğday
    if (b == 96) return 137.0;                // Buğday tohumu
    if (b == 97) return 138.0;                // Patates
    if (b == 98) return 139.0;                // Domates
    if (b == 99) return 140.0;                // Ekmek
    if (b == 107) return 142.0;               // Deri
    if (b == 108) return 143.0;               // Su dolu bakır kova
    if (b == 109) return 144.0;               // Su dolu demir kova
    if (b >= 121 && b <= 124) return float(145 + (b - 121)); // Kürekler
    if (b >= 125 && b <= 128) return float(149 + (b - 125)); // Çapalar
    if (b >= 129 && b <= 136) return float(153 + (b - 129)); // Çiğ/pişmiş etler
    // --- v0.2.4: Keşif Çağı ---
    if (b == 137) return 161.0;               // Bazalt
    if (b == 138) return 162.0;               // Lav
    if (b == 139) {                            // Kızıl Kütük
        if (face == 0) return 163.0;
        return 164.0;
    }
    if (b == 140) return 165.0;               // Kızıl Yaprak
    if (b == 141) return 166.0;               // Kızıl Kalas
    if (b == 142) return 167.0;               // Mantar Sapı
    if (b == 143) return 168.0;               // Kırmızı Mantar Şapkası
    if (b == 144) return 169.0;               // Kahverengi Mantar Şapkası
    if (b == 145) return 170.0;               // Dürbün
    if (b == 146) return 171.0;               // Harita
    // --- v0.2.4: Elektrik & Mekanik Çağı ---
    if (b == 147) {
        if (face == 0) return 5.0;
        return 4.0;
    }
    if (b == 148) {
        if (face == 0) return 118.0;
        return 120.0;
    }
    if (b == 149 || b == 150) {
        if (face == 0) return 5.0;
        return 24.0;
    }
    if (b == 151) {
        if (face == 0) return 118.0;
        return 120.0;
    }
    if (b == 152) {
        if (face == 0) return 5.0;
        return 24.0;
    }
    if (b == 153) {
        if (face == 0) return 5.0;
        return 4.0;
    }
    if (b == 154) return 24.0;
    if (b == 155) {                            // Mekanik kırıcı
        if (face == 0) return 184.0;
        return 185.0;
    }
    if (b == 156) {                            // Mekanik testere
        if (face == 0) return 186.0;
        return 187.0;
    }
    // Öğütülmüş ürünler + kemik (atlas 172-177)
    if (b == 157) return 176.0;               // Kırılmış bakır cevheri
    if (b == 158) return 177.0;               // Kırılmış demir cevheri
    if (b == 159) return 172.0;               // Kemik
    if (b == 160) return 173.0;               // Kemik tozu
    if (b == 161) return 174.0;               // Un
    if (b == 162) return 175.0;               // Kömür tozu
    if (b == 163) {                            // Konveyör bandı
        if (face == 0) return 188.0;
        return 189.0;
    }
    if (b == 164) {                            // Mekanik pompa
        if (face == 0) return 190.0;
        return 191.0;
    }
    if (b == 165) return 178.0;               // Bakır boru
    if (b == 166) {                            // Mekanik jeneratör
        if (face == 0) return 182.0;
        return 183.0;
    }
    if (b == 167) return 181.0;               // Bakır kablo
    if (b == 168) return 179.0;               // Elektrik lambası
    if (b == 110) return 24.0;
    if (b == 111) return 25.0;
    if (b == 112) return 26.0;
    if (b == 113) return 74.0;
    if (b == 114) return 75.0;
    if (b == 115) return 76.0;
    if (b == 116) return 77.0;
    if (b == 117) return 78.0;
    if (b == 118) return 79.0;
    if (b == 119) return 80.0;
    if (b == 120) return 81.0;
    return 0.0;
}

bool is_flat(float block_id) {
    int b = int(block_id + 0.1);
    return (b >= 26 && b <= 32) || b == 42 || (b >= 43 && b <= 52) || b == 113 || b == 114 || (b >= 115 && b <= 120)
        || (b >= 55 && b <= 88) // v0.2.2 eşyaları, aletler, zırh, kapı ikonları
        || (b >= 91 && b <= 93) || (b >= 95 && b <= 99) || (b >= 107 && b <= 109)
        || (b >= 121 && b <= 136) // v0.2.3 ekin/yiyecek/kova/kürek/çapa/etler
        || b == 145 || b == 146   // v0.2.4 dürbün + harita
        || (b >= 157 && b <= 162); // kırılmış cevherler, kemik, kemik tozu, un, kömür tozu
}


vec4 render_slot(float block_id, bool is_selected, vec2 slot_uv, float dur) {
    vec4 final_color = vec4(0.0);
    float border = 0.05;
    bool is_border = slot_uv.x < border || slot_uv.x > 1.0 - border ||
                     slot_uv.y < border || slot_uv.y > 1.0 - border;

    // Dayanıklılık çubuğu (v0.2.2): aşınmış eşyada slotun altında kırmızı→yeşil bar
    if (dur >= 0.0 && dur < 0.995 && !is_border && block_id > 0.0) {
        if (slot_uv.y > 0.84 && slot_uv.y < 0.93 && slot_uv.x > 0.08 && slot_uv.x < 0.92) {
            if (slot_uv.x < 0.08 + 0.84 * dur) {
                vec3 c = mix(vec3(0.9, 0.15, 0.1), vec3(0.2, 0.9, 0.25), dur);
                return vec4(c, 1.0);
            }
            return vec4(0.05, 0.05, 0.05, 1.0);
        }
    }

    if (is_border) {
        if (is_selected) {
            final_color = vec4(1.0, 1.0, 1.0, 1.0); // Selected
        } else {
            final_color = vec4(0.1, 0.1, 0.1, 0.9); // Normal border
        }
    } else {
        float padding = 0.15;
        if (block_id > 0.0 && slot_uv.x > padding && slot_uv.x < 1.0 - padding &&
            slot_uv.y > padding && slot_uv.y < 1.0 - padding) {
            
            vec2 tex_uv = (slot_uv - padding) / (1.0 - 2.0 * padding);
            float atlas_cols = 16.0;
            float atlas_rows = 16.0; 
            
            if (is_flat(block_id)) {
                float tex_id = get_tex_id(block_id, 1);
                float t_x = mod(tex_id, atlas_cols);
                float t_y = floor(tex_id / atlas_cols);
                vec2 final_uv = vec2((t_x + tex_uv.x) / atlas_cols, (t_y + tex_uv.y) / atlas_rows);
                vec4 ui_tex = texture(texSampler, final_uv);
                
                if (ui_tex.a > 0.1) {
                    final_color = vec4(ui_tex.rgb, 1.0);
                } else {
                    final_color = vec4(0.2, 0.2, 0.2, 0.7);
                }
            } else {
                vec2 p_norm = (tex_uv - 0.5) * 2.0; 
                p_norm.x *= 0.866; 
                
                vec2 f_uv = vec2(0.0);
                int face = -1;
                
                if (p_norm.y < -abs(p_norm.x) * 0.57735) {
                    f_uv.x = p_norm.x * 0.57735 + p_norm.y + 1.0;
                    f_uv.y = -p_norm.x * 0.57735 + p_norm.y + 1.0;
                    face = 0;
                } else if (p_norm.x < 0.0) {
                    f_uv.x = p_norm.x * 1.1547 + 1.0;
                    f_uv.y = p_norm.y - p_norm.x * 0.57735;
                    face = 2; 
                } else {
                    f_uv.x = p_norm.x * 1.1547;
                    f_uv.y = p_norm.y + p_norm.x * 0.57735;
                    face = 1; 
                }
                
                if (f_uv.x >= 0.0 && f_uv.x <= 1.0 && f_uv.y >= 0.0 && f_uv.y <= 1.0) {
                    float tex_id = get_tex_id(block_id, face);
                    float t_x = mod(tex_id, atlas_cols);
                    float t_y = floor(tex_id / atlas_cols);
                    vec2 final_uv = vec2((t_x + f_uv.x) / atlas_cols, (t_y + f_uv.y) / atlas_rows);
                    vec4 ui_tex = texture(texSampler, final_uv);
                    
                    if (ui_tex.a > 0.1) {
                        float shade = 1.0;
                        if (face == 1) shade = 0.8;
                        if (face == 2) shade = 0.6;
                        final_color = vec4(ui_tex.rgb * shade, 1.0);
                    } else {
                        final_color = vec4(0.2, 0.2, 0.2, 0.7);
                    }
                } else {
                    final_color = vec4(0.2, 0.2, 0.2, 0.7);
                }
            }
            
            if (is_selected && final_color.a > 0.9) {
                final_color.rgb += vec3(0.2); 
            }

        } else {
            final_color = vec4(0.2, 0.2, 0.2, 0.7); 
            if (is_selected) {
                final_color.rgb += vec3(0.2); 
            }
        }
    }
    return final_color;
}

void main() {

    // Ekran koordinatlarını hesapla (Piksel cinsinden)
    vec2 pixel_pos = vec2(fragTexCoord.x * ubo.screen_res.x, fragTexCoord.y * ubo.screen_res.y);
    vec4 final_color = vec4(0.0);
    vec2 center = ubo.screen_res.xy / 2.0;
    
    // Eğer menüdeysek arka planı toprak dokusuyla kapla
    float game_state = ubo.player_stats_2.z;
    if (game_state > 0.5) {
        float tex_index = 2.0; // Toprak (Dirt)
        float tile_size = 64.0;
        vec2 tile_uv = fract(pixel_pos / tile_size);
        
        vec2 atlas_uv;
        atlas_uv.x = (mod(tex_index, 16.0) + tile_uv.x) / 16.0;
        atlas_uv.y = (floor(tex_index / 16.0) + tile_uv.y) / 16.0;
        
        vec4 bg_color = texture(texSampler, atlas_uv);
        
        // Yazıların okunabilmesi için dokuyu koyulaştır
        bg_color.rgb *= 0.35;
        
        outColor = vec4(bg_color.rgb, 1.0);
        return;
    }
    
    // === 1. CROSSHAIR (Nişangah) ===
    float dist_x = abs(pixel_pos.x - center.x);
    float dist_y = abs(pixel_pos.y - center.y);
    if ((dist_x < 1.5 && dist_y < 12.0) || (dist_y < 1.5 && dist_x < 12.0)) {
        final_color = vec4(1.0, 1.0, 1.0, 0.8); 
    }
    
    // (Progress Bar kaldırıldı, overlay olarak dünyada çizilecek)
    
    
    // === 2. HOTBAR (Envanter Çubuğu) ===
    // Dinamik ölçekleme (Ekrana göre)
    float ui_scale = max(2.0, floor(ubo.screen_res.x / 600.0));
    float slot_size = 28.0 * ui_scale; 
    float hotbar_width = slot_size * 10.0; // 10 slot için güncellendi
    
    float start_x = center.x - hotbar_width / 2.0;
    float start_y = ubo.screen_res.y - slot_size - 10.0 * ui_scale; // Alt kenardan boşluk
    
    bool is_inv_open = ubo.player_stats_2.w > 0.5;
    
    if (is_inv_open && final_color.a < 0.01) {
        final_color = vec4(0.0, 0.0, 0.0, 0.6); // Karanlık arkaplan overlay
    }
    
    // Eğer piksel Hotbar bölgesinin içindeyse
    if (pixel_pos.x > start_x && pixel_pos.x < start_x + hotbar_width &&
        pixel_pos.y > start_y && pixel_pos.y < start_y + slot_size) {
        
        int slot_index = int(floor((pixel_pos.x - start_x) / slot_size));
        if (slot_index >= 0 && slot_index < 10) {
            float block_id = ubo.inventory_slots[slot_index].x;
            bool is_selected = (!is_inv_open) && (ubo.inventory_slots[slot_index].z > 0.5); // Only glow when playing
            
            vec2 slot_uv = vec2(
                fract((pixel_pos.x - start_x) / slot_size),
                fract((pixel_pos.y - start_y) / slot_size)
            );
            
            final_color = render_slot(block_id, is_selected, slot_uv, ubo.inventory_slots[slot_index].w);
        }
    }

    if (is_inv_open) {
        // Zırh slotları (v0.2.2): sol sütun — kask / zırh / tozluk / kolluk
        float armor_x = center.x - 10.0 * slot_size;
        float armor_y0 = center.y - 2.0 * slot_size;
        if (pixel_pos.x > armor_x && pixel_pos.x < armor_x + slot_size &&
            pixel_pos.y > armor_y0 && pixel_pos.y < armor_y0 + 4.0 * slot_size) {
            int row = int(floor((pixel_pos.y - armor_y0) / slot_size));
            vec2 slot_uv = vec2(
                fract((pixel_pos.x - armor_x) / slot_size),
                fract((pixel_pos.y - armor_y0) / slot_size)
            );
            final_color = render_slot(ubo.armor_slots[row].x, false, slot_uv, ubo.armor_slots[row].w);
        }

        // Fırın paneli (v0.2.2): girdi + yakıt + ateş + sıcaklık göstergesi + çıktı
        bool is_furnace_open = ubo.furnace[3].w > 0.5;
        if (is_furnace_open) {
            float fx = center.x - 2.5 * slot_size;
            float fin_y = center.y - 4.75 * slot_size;
            float fuel_y = center.y - 2.75 * slot_size;
            if (pixel_pos.x > fx && pixel_pos.x < fx + slot_size) {
                if (pixel_pos.y > fin_y && pixel_pos.y < fin_y + slot_size) {
                    vec2 uv = vec2(fract((pixel_pos.x - fx) / slot_size), fract((pixel_pos.y - fin_y) / slot_size));
                    final_color = render_slot(ubo.furnace[0].x, false, uv, ubo.furnace[0].w);
                }
                if (pixel_pos.y > fuel_y && pixel_pos.y < fuel_y + slot_size) {
                    vec2 uv = vec2(fract((pixel_pos.x - fx) / slot_size), fract((pixel_pos.y - fuel_y) / slot_size));
                    final_color = render_slot(ubo.furnace[1].x, false, uv, ubo.furnace[1].w);
                }
                // Ateş göstergesi: tutuşma ilerledikçe / yanarken alev yükselir
                float fl_y0 = fin_y + 1.15 * slot_size;
                float fl_y1 = fuel_y - 0.15 * slot_size;
                if (pixel_pos.y > fl_y0 && pixel_pos.y < fl_y1) {
                    float lit = ubo.furnace[3].z;
                    float fr = (pixel_pos.y - fl_y0) / max(fl_y1 - fl_y0, 1.0);
                    if (lit > 0.01 && (1.0 - fr) < lit) {
                        final_color = vec4(mix(vec3(1.0, 0.85, 0.2), vec3(0.9, 0.25, 0.05), fr), 1.0);
                    } else {
                        final_color = vec4(0.12, 0.12, 0.12, 0.9);
                    }
                }
            }
            // Dikey sıcaklık göstergesi: dolum = iç sıcaklık, yeşil bant = ideal aralık
            float g_x = center.x - 0.6 * slot_size;
            float g_w = 0.45 * slot_size;
            float g_y0 = center.y - 4.75 * slot_size;
            float g_h = 3.0 * slot_size;
            if (pixel_pos.x > g_x && pixel_pos.x < g_x + g_w &&
                pixel_pos.y > g_y0 && pixel_pos.y < g_y0 + g_h) {
                float frg = 1.0 - (pixel_pos.y - g_y0) / g_h; // 0 = alt (soğuk), 1 = üst
                float t = ubo.furnace[3].x;
                float lo = ubo.furnace[0].z;
                float hi = ubo.furnace[1].z;
                vec3 c = vec3(0.15, 0.15, 0.15);
                if (frg < t) {
                    c = mix(vec3(0.25, 0.3, 0.9), vec3(1.0, 0.2, 0.05), frg);
                }
                if (hi > 0.0 && frg >= lo && frg <= hi) {
                    c = mix(c, vec3(0.1, 0.9, 0.2), 0.45);
                }
                final_color = vec4(c, 0.95);
            }
            // Çıktı slotu + pişme ilerleme çubuğu
            float out_x = center.x + 1.0 * slot_size;
            float out_y = center.y - 3.75 * slot_size;
            if (pixel_pos.x > out_x && pixel_pos.x < out_x + slot_size &&
                pixel_pos.y > out_y && pixel_pos.y < out_y + slot_size) {
                vec2 uv = vec2(fract((pixel_pos.x - out_x) / slot_size), fract((pixel_pos.y - out_y) / slot_size));
                final_color = render_slot(ubo.furnace[2].x, false, uv, ubo.furnace[2].w);
            }
            float p_x0 = center.x + 0.05 * slot_size;
            float p_x1 = center.x + 0.9 * slot_size;
            float p_y0 = center.y - 3.4 * slot_size;
            float p_y1 = center.y - 3.2 * slot_size;
            if (pixel_pos.x > p_x0 && pixel_pos.x < p_x1 &&
                pixel_pos.y > p_y0 && pixel_pos.y < p_y1) {
                float frp = (pixel_pos.x - p_x0) / (p_x1 - p_x0);
                final_color = frp < ubo.furnace[3].y ? vec4(0.95, 0.8, 0.2, 1.0) : vec4(0.1, 0.1, 0.1, 0.9);
            }
        }

        // Chest UI (3x8)
        bool is_chest_open = ubo.player_stats_2.y > 0.5;
        if (is_chest_open) {
            float chest_start_x = center.x - 4.0 * slot_size;
            float chest_start_y = center.y - 4.5 * slot_size;
            
            if (pixel_pos.x > chest_start_x && pixel_pos.x < chest_start_x + 8.0 * slot_size &&
                pixel_pos.y > chest_start_y && pixel_pos.y < chest_start_y + 3.0 * slot_size) {
                
                int col = int(floor((pixel_pos.x - chest_start_x) / slot_size));
                int row = int(floor((pixel_pos.y - chest_start_y) / slot_size));
                int idx = row * 8 + col;
                
                float block_id = ubo.chest_inventory[idx].x;
                vec2 slot_uv = vec2(
                    fract((pixel_pos.x - chest_start_x) / slot_size),
                    fract((pixel_pos.y - chest_start_y) / slot_size)
                );
                final_color = render_slot(block_id, false, slot_uv, ubo.chest_inventory[idx].w);
            }
        }

        // Left Main (3x5)
        float left_start_x = center.x - 8.0 * slot_size;
        float main_start_y = center.y - 1.5 * slot_size;
        
        if (pixel_pos.x > left_start_x && pixel_pos.x < left_start_x + 5.0 * slot_size &&
            pixel_pos.y > main_start_y && pixel_pos.y < main_start_y + 3.0 * slot_size) {
            
            int col = int(floor((pixel_pos.x - left_start_x) / slot_size));
            int row = int(floor((pixel_pos.y - main_start_y) / slot_size));
            int idx = row * 5 + col;
            
            float block_id = ubo.main_inventory[idx].x;
            vec2 slot_uv = vec2(
                fract((pixel_pos.x - left_start_x) / slot_size),
                fract((pixel_pos.y - main_start_y) / slot_size)
            );
            final_color = render_slot(block_id, false, slot_uv, ubo.main_inventory[idx].w);
        }
        
        // Right Main (3x5)
        float right_start_x = center.x + 3.0 * slot_size;
        if (pixel_pos.x > right_start_x && pixel_pos.x < right_start_x + 5.0 * slot_size &&
            pixel_pos.y > main_start_y && pixel_pos.y < main_start_y + 3.0 * slot_size) {
            
            int col = int(floor((pixel_pos.x - right_start_x) / slot_size));
            int row = int(floor((pixel_pos.y - main_start_y) / slot_size));
            int idx = 15 + row * 5 + col;
            
            float block_id = ubo.main_inventory[idx].x;
            vec2 slot_uv = vec2(
                fract((pixel_pos.x - right_start_x) / slot_size),
                fract((pixel_pos.y - main_start_y) / slot_size)
            );
            final_color = render_slot(block_id, false, slot_uv, ubo.main_inventory[idx].w);
        }
        
        // Crafting Mat (1x5)
        float mat_start_x = center.x - 2.5 * slot_size;
        float mat_y = center.y - slot_size / 2.0;
        if (pixel_pos.x > mat_start_x && pixel_pos.x < mat_start_x + 5.0 * slot_size &&
            pixel_pos.y > mat_y && pixel_pos.y < mat_y + slot_size) {
            
            int col = int(floor((pixel_pos.x - mat_start_x) / slot_size));
            float block_id = ubo.crafting_area[col].x;
            vec2 slot_uv = vec2(
                fract((pixel_pos.x - mat_start_x) / slot_size),
                fract((pixel_pos.y - mat_y) / slot_size)
            );
            final_color = render_slot(block_id, false, slot_uv, ubo.crafting_area[col].w);
        }
        
        // Dynamic Craft Results (1x5 max)
        float result_start_x = center.x - 2.5 * slot_size;
        float result_y = center.y + slot_size;
        if (pixel_pos.y > result_y && pixel_pos.y < result_y + slot_size) {
            for (int i = 0; i < 5; i++) {
                float block_id = ubo.crafting_area[i].z;
                if (block_id > 0.0) {
                    float slot_x = result_start_x + float(i) * slot_size;
                    if (pixel_pos.x > slot_x && pixel_pos.x < slot_x + slot_size) {
                        vec2 slot_uv = vec2(
                            fract((pixel_pos.x - slot_x) / slot_size),
                            fract((pixel_pos.y - result_y) / slot_size)
                        );
                        final_color = render_slot(block_id, false, slot_uv, -1.0);
                    }
                }
            }
        }
    }
    // === 3. HEALTH BAR (Hearts) ===
    float stat_size = 13.0 * ui_scale; // Kalp boyutu
    float health_start_x = start_x; // Sol hizada
    float health_start_y = start_y - stat_size - 5.0 * ui_scale; // Hotbar'ın üstünde
    
    if (ubo.player_stats.x >= 0.0 && final_color.a < 0.01 && 
        pixel_pos.x > health_start_x && pixel_pos.x < health_start_x + stat_size * 10.0 &&
        pixel_pos.y > health_start_y && pixel_pos.y < health_start_y + stat_size) {
        
        int heart_index = int(floor((pixel_pos.x - health_start_x) / stat_size));
        vec2 h_uv = vec2(
            fract((pixel_pos.x - health_start_x) / stat_size),
            fract((pixel_pos.y - health_start_y) / stat_size)
        );
        
        // p'yi -1.2 to 1.2 arasına çek (Y eksenini ters çeviriyoruz ki kalp düz dursun)
        vec2 p = (h_uv - vec2(0.5, 0.45)) * 2.5; 
        p.y = -p.y; 
        
        // Basit Kalp SDF formülü (x^2 + y^2 - 1)^3 - x^2 * y^3
        float a = p.x*p.x + p.y*p.y - 1.0;
        float d = a*a*a - p.x*p.x * p.y*p.y*p.y;
        
        if (d < 0.0) { // Kalbin içi
            float health_val = ubo.player_stats.x;
            float heart_val = health_val / 2.0; // Her kalp 2 can temsil eder
            
            // Eğer hasar almışsa beyaz renkte kısa süreli titreme (flash) efekti
            bool is_flashing = ubo.player_stats.w > 0.5; // damage_cooldown > 0.5 ise flash
            
            if (float(heart_index) < floor(heart_val)) {
                final_color = is_flashing ? vec4(1.0, 1.0, 1.0, 1.0) : vec4(0.9, 0.1, 0.1, 1.0); // Tam dolu kalp
            } else if (float(heart_index) < heart_val) {
                if (h_uv.x < 0.5) {
                    final_color = is_flashing ? vec4(1.0, 1.0, 1.0, 1.0) : vec4(0.9, 0.1, 0.1, 1.0); // Yarım kalp
                } else {
                    final_color = vec4(0.2, 0.0, 0.0, 0.6); // Boş yarım
                }
            } else {
                final_color = vec4(0.2, 0.0, 0.0, 0.6); // Boş kalp
            }
        } else if (d < 0.5) {
            // Siyah çerçeve (Anti-aliasing için basit sınır)
            final_color = vec4(0.0, 0.0, 0.0, 0.8);
        }
    }
    
    // === 3.5 HUNGER BAR (Food) ===
    // Sağdan sola doğru çizilir.
    float hunger_start_x = start_x + (28.0 * ui_scale * 10.0) - stat_size * 10.0;
    float hunger_start_y = health_start_y; // Kalplerle aynı yükseklikte
    
    if (ubo.player_stats.z >= 0.0 && final_color.a < 0.01 && 
        pixel_pos.x > hunger_start_x && pixel_pos.x < hunger_start_x + stat_size * 10.0 &&
        pixel_pos.y > hunger_start_y && pixel_pos.y < hunger_start_y + stat_size) {
        
        int hunger_index = 9 - int(floor((pixel_pos.x - hunger_start_x) / stat_size)); // Sağdan sola indeksleme
        vec2 h_uv = vec2(
            fract((pixel_pos.x - hunger_start_x) / stat_size),
            fract((pixel_pos.y - hunger_start_y) / stat_size)
        );
        
        // Basit bir daire/elma SDF'si
        vec2 p = (h_uv - 0.5) * 2.0;
        float d = length(p) - 0.7; // Yarıçap 0.7
        
        if (d < 0.0) {
            float hunger_val = ubo.player_stats.z;
            float food_val = hunger_val / 10.0; // 100 açlık, 10 ikon = her ikon 10 açlık
            
            bool is_starving = hunger_val <= 0.0;
            
            if (float(hunger_index) < floor(food_val)) {
                // Tok - Kahverengi/Turuncu renk
                final_color = is_starving ? vec4(0.5, 0.0, 0.0, 1.0) : vec4(0.8, 0.5, 0.2, 1.0); 
            } else if (float(hunger_index) < food_val) {
                // Yarım
                if (h_uv.x > 0.5) { // Sağdan sola olduğu için sağı dolu sol yarısı boş
                    final_color = is_starving ? vec4(0.5, 0.0, 0.0, 1.0) : vec4(0.8, 0.5, 0.2, 1.0);
                } else {
                    final_color = vec4(0.2, 0.1, 0.0, 0.6); // Boş yarım
                }
            } else {
                // Aç
                final_color = vec4(0.2, 0.1, 0.0, 0.6);
            }
        } else if (d < 0.2) {
            // Siyah çerçeve
            final_color = vec4(0.0, 0.0, 0.0, 0.8);
        }
    }
    
    // === 4. OXYGEN BAR (Bubbles) ===
    float oxygen_val = ubo.player_stats.y;
    if (oxygen_val >= 0.0 && final_color.a < 0.01 && oxygen_val < 20.0) { // Sadece su altında azalmaya başlayınca göster
        float ox_start_x = start_x + hotbar_width - stat_size * 10.0; // Sağ hizada
        float ox_start_y = hunger_start_y - stat_size - 5.0 * ui_scale; // Açlık barının bir üstünde
        
        if (pixel_pos.x > ox_start_x && pixel_pos.x < ox_start_x + stat_size * 10.0 &&
            pixel_pos.y > ox_start_y && pixel_pos.y < ox_start_y + stat_size) {
            
            int bubble_index = 9 - int(floor((pixel_pos.x - ox_start_x) / stat_size)); // Sağdan sola
            vec2 b_uv = vec2(
                fract((pixel_pos.x - ox_start_x) / stat_size),
                fract((pixel_pos.y - ox_start_y) / stat_size)
            );
            
            vec2 bp = (b_uv - vec2(0.5, 0.5)) * 2.0;
            float dist = length(bp);
            
            if (dist < 0.7) { // Dış sınır
                float bub_val = oxygen_val / 2.0;
                if (float(bubble_index) < floor(bub_val)) {
                    // Dolu baloncuk (Açık Mavi)
                    if (dist > 0.5 && dist < 0.7) final_color = vec4(0.0, 0.5, 0.9, 1.0); // Çerçeve
                    else if (bp.x > 0.1 && bp.y < -0.1 && dist > 0.3) final_color = vec4(0.8, 0.9, 1.0, 1.0); // Parlama
                    else final_color = vec4(0.2, 0.7, 1.0, 0.6); // İç
                } else if (float(bubble_index) < bub_val) {
                    // Yarım baloncuk
                    if (b_uv.x > 0.5) { // Sağdan sola azaldığı için yarımı sağda
                        if (dist > 0.5 && dist < 0.7) final_color = vec4(0.0, 0.5, 0.9, 1.0);
                        else final_color = vec4(0.2, 0.7, 1.0, 0.6);
                    } else {
                        if (dist > 0.5 && dist < 0.7) final_color = vec4(0.0, 0.0, 0.0, 0.5); // Boş çerçeve
                    }
                } else {
                    // Boş baloncuk
                    if (dist > 0.5 && dist < 0.7) final_color = vec4(0.0, 0.0, 0.0, 0.5); // Boş çerçeve
                }
            }
        }
    }
    
    // === 5. TEMPERATURE BAR ===
    float temp_val = ubo.player_stats_2.x;
    float temp_start_x = health_start_x; // Sol hizada (Kalplerin üstünde)
    float temp_start_y = health_start_y - stat_size - 5.0 * ui_scale; 
    
    if (temp_val >= -50.0 && final_color.a < 0.01 && 
        pixel_pos.x > temp_start_x && pixel_pos.x < temp_start_x + stat_size * 10.0 &&
        pixel_pos.y > temp_start_y && pixel_pos.y < temp_start_y + stat_size) {
        
        int temp_index = int(floor((pixel_pos.x - temp_start_x) / stat_size)); // Soldan sağa
        vec2 t_uv = vec2(
            fract((pixel_pos.x - temp_start_x) / stat_size),
            fract((pixel_pos.y - temp_start_y) / stat_size)
        );
        
        vec2 tp = (t_uv - vec2(0.5, 0.5)) * 2.0;
        float dist = length(tp);
        
        // Termometre yuvarlağı şekli (damla)
        if (dist < 0.6 || (abs(tp.x) < 0.3 && tp.y < 0.0 && length(tp - vec2(0.0, -0.3)) < 0.4)) { 
            float fill_val = temp_val - 31.5; // 31.5 derece = 0 ikon, 36.5 = 5 ikon, 41.5 = 10 ikon
            
            vec4 icon_color;
            if (temp_val < 35.0) icon_color = vec4(0.3, 0.8, 1.0, 1.0); // Soğuk (Mavi)
            else if (temp_val > 38.0) icon_color = vec4(1.0, 0.4, 0.1, 1.0); // Sıcak (Turuncu)
            else icon_color = vec4(0.4, 0.9, 0.4, 1.0); // Normal (Yeşil)
            
            if (float(temp_index) < floor(fill_val)) {
                // Dolu
                if (dist > 0.4 && dist < 0.6) final_color = vec4(0.0, 0.0, 0.0, 0.8); // Çerçeve
                else final_color = icon_color;
            } else if (float(temp_index) < fill_val) {
                // Yarım
                if (t_uv.x < 0.5) {
                    if (dist > 0.4 && dist < 0.6) final_color = vec4(0.0, 0.0, 0.0, 0.8); // Çerçeve
                    else final_color = icon_color;
                } else {
                    if (dist > 0.4 && dist < 0.6) final_color = vec4(0.0, 0.0, 0.0, 0.5); // Çerçeve
                    else final_color = vec4(0.2, 0.2, 0.2, 0.6); // Boş yarım
                }
            } else {
                // Boş
                if (dist > 0.4 && dist < 0.6) final_color = vec4(0.0, 0.0, 0.0, 0.5); // Çerçeve
                else final_color = vec4(0.2, 0.2, 0.2, 0.6); // Boş
            }
        }
    }
    
    // Eğer hiçbir şey çizilmediyse, bu pikseli boş bırak (Arkada dünya görünür)
    if (final_color.a < 0.01) {
        discard;
    }
    outColor = final_color;
}
