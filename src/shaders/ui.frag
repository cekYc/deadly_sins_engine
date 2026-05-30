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
                    int tex[40] = int[](
                        0, 3, 2, 1, 4, 6, 7, 8, 9, 10,
                        11, 12, 13, 14, 15, 16, 17, 18, 19, 20,
                        21, 22, 23, 24, 25, 26, 27, 28, 29, 31,
                        34, 37, 39, 41, 43, 46, 48, 51, 54, 57
                    );
                    float tex_id = 0.0;
                    if (bid >= 1 && bid <= 39) {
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
    
    // Eğer hiçbir şey çizilmediyse, bu pikseli boş bırak (Arkada dünya görünür)
    if (final_color.a < 0.01) {
        discard;
    }
    outColor = final_color;
}
