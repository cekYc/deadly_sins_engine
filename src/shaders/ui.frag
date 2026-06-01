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
    vec4 player_stats; // x: health, y: oxygen, z: hunger, w: is_flashing
    vec4 player_stats_2; // x: body_temp
} ubo;

void main() {
    // Ekran koordinatlarını hesapla (Piksel cinsinden)
    vec2 pixel_pos = vec2(fragTexCoord.x * ubo.screen_res.x, fragTexCoord.y * ubo.screen_res.y);
    vec4 final_color = vec4(0.0);
    vec2 center = ubo.screen_res.xy / 2.0;
    
    // === 1. CROSSHAIR (Nişangah) ===
    float dist_x = abs(pixel_pos.x - center.x);
    float dist_y = abs(pixel_pos.y - center.y);
    if ((dist_x < 1.5 && dist_y < 12.0) || (dist_y < 1.5 && dist_x < 12.0)) {
        final_color = vec4(1.0, 1.0, 1.0, 0.8); 
    }
    
    // === 2. HOTBAR (Envanter Çubuğu) ===
    // Dinamik ölçekleme (Ekrana göre)
    float ui_scale = max(2.0, floor(ubo.screen_res.x / 600.0));
    float slot_size = 28.0 * ui_scale; 
    float hotbar_width = slot_size * 10.0; // 10 slot için güncellendi
    
    float start_x = center.x - hotbar_width / 2.0;
    float start_y = ubo.screen_res.y - slot_size - 10.0 * ui_scale; // Alt kenardan boşluk
    
    // Eğer piksel Hotbar bölgesinin içindeyse
    if (pixel_pos.x > start_x && pixel_pos.x < start_x + hotbar_width &&
        pixel_pos.y > start_y && pixel_pos.y < start_y + slot_size) {
        
        int slot_index = int(floor((pixel_pos.x - start_x) / slot_size));
        if (slot_index >= 0 && slot_index < 10) {
            float block_id = ubo.inventory_slots[slot_index].x;
            bool is_selected = ubo.inventory_slots[slot_index].z > 0.5;
            
            vec2 slot_uv = vec2(
                fract((pixel_pos.x - start_x) / slot_size),
                fract((pixel_pos.y - start_y) / slot_size)
            );
            
            // Kenarlık hesapla (%5 kalınlık)
            float border = 0.05;
            bool is_border = slot_uv.x < border || slot_uv.x > 1.0 - border ||
                             slot_uv.y < border || slot_uv.y > 1.0 - border;
                             
            if (is_border) {
                if (is_selected) {
                    final_color = vec4(1.0, 1.0, 1.0, 1.0); // Seçili olanın çerçevesi parlak beyaz
                } else {
                    final_color = vec4(0.1, 0.1, 0.1, 0.9); // Normal çerçeverler koyu gri
                }
            } else {
                // İç kutunun içine bloğun resmini çiz!
                float padding = 0.15; // Çerçeve ile ikon arasındaki boşluk
                if (block_id > 0.0 && slot_uv.x > padding && slot_uv.x < 1.0 - padding &&
                    slot_uv.y > padding && slot_uv.y < 1.0 - padding) {
                    
                    vec2 tex_uv = (slot_uv - padding) / (1.0 - 2.0 * padding);
                    
                    int bid = int(block_id);
                    int tex[43] = int[](
                        0, 0, 1, 2, 4, 6, 7, 8, 9, 10,
                        11, 12, 13, 14, 15, 16, 17, 18, 19, 20,
                        21, 22, 23, 24, 25, 26, 27, 28, 30, 32,
                        34, 37, 39, 41, 43, 46, 48, 51, 54, 57,
                        59, 60, 61
                    );
                    float tex_id = 0.0;
                    if (bid >= 1 && bid <= 42) {
                        tex_id = float(tex[bid]);
                    }
        
                    float atlas_cols = 16.0;
                    float atlas_rows = 16.0; 
                    float t_x = mod(tex_id, atlas_cols);
                    float t_y = floor(tex_id / atlas_cols);
        
                    vec2 final_uv = vec2((t_x + tex_uv.x) / atlas_cols, (t_y + tex_uv.y) / atlas_rows);
                    vec4 ui_tex = texture(texSampler, final_uv);
                    
                    if (ui_tex.a > 0.1) {
                        final_color = vec4(ui_tex.rgb, 1.0);
                        // Seçili olan blok hafif daha parlak
                        if (is_selected) {
                            final_color.rgb += vec3(0.2); 
                        }
                    } else {
                        final_color = vec4(0.2, 0.2, 0.2, 0.7); // İkon arkası koyu
                    }
                } else {
                    final_color = vec4(0.2, 0.2, 0.2, 0.7); // İç arkaplan koyu
                    if (is_selected) {
                        final_color.rgb += vec3(0.2); // Seçili slotun arkası da biraz açık
                    }
                }
            }
        }
    }
    
    // === 3. HEALTH BAR (Hearts) ===
    float stat_size = 13.0 * ui_scale; // Kalp boyutu
    float health_start_x = start_x; // Sol hizada
    float health_start_y = start_y - stat_size - 5.0 * ui_scale; // Hotbar'ın üstünde
    
    if (final_color.a < 0.01 && 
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
    
    if (final_color.a < 0.01 && 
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
    if (final_color.a < 0.01 && oxygen_val < 20.0) { // Sadece su altında azalmaya başlayınca göster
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
    
    if (final_color.a < 0.01 && 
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
