#version 450

layout(location = 0) in vec2 fragTexCoord;
layout(location = 1) in vec2 fragLight;
layout(location = 2) in vec3 fragWorldPos;

layout(location = 0) out vec4 outColor;
layout(binding = 1) uniform sampler2D texSampler;

layout(binding = 0) uniform UniformBufferObject {
    mat4 model;
    mat4 view;
    mat4 proj;
    vec4 screen_res;
    vec4 hit_block;
    vec4 sky_color;
    vec4 sun_intensity;
    vec4 inventory_slots[10]; // point_lights removed
} ubo;

void main() {
    float tex_id = floor(fragTexCoord.x / 100.0);
    float local_u = fract(fragTexCoord.x - (tex_id * 100.0));
    float local_v = fract(fragTexCoord.y);

    float atlas_cols = 16.0;
    float atlas_rows = 16.0; 

    float tex_x = mod(tex_id, atlas_cols);
    float tex_y = floor(tex_id / atlas_cols);

    vec2 final_uv = vec2((tex_x + local_u) / atlas_cols, (tex_y + local_v) / atlas_rows);
    vec4 color = texture(texSampler, final_uv);
    if (color.a < 0.1) discard;

    float sl = fragLight.x / 15.0;
    float tl = fragLight.y / 15.0;

    vec3 lit_color_sun = color.rgb * sl * ubo.sun_intensity.x;
    vec3 lit_color_torch = color.rgb * tl * vec3(1.0, 0.9, 0.8); // Meşale ışığı hafif sıcak sarımtırak
    
    vec3 lit_color = max(lit_color_sun, lit_color_torch);
    
    // Gündüz/Gece aydınlatması
    vec3 ambient = color.rgb * ubo.sun_intensity.x * 0.1;

    lit_color = min(lit_color + ambient, vec3(1.0));

    // Işık Taşı (Emissive Block) - texture id 10
    if (tex_id >= 9.9 && tex_id <= 10.1) {
        lit_color = color.rgb * vec3(1.5, 1.4, 1.2); // Kendisi her zaman parlak!
        lit_color = min(lit_color, vec3(1.0));
    }

    // Fiziksel Güneş Objesi için (light < 0.0)
    if (fragLight.x < 0.0) {
        outColor = vec4(1.0, 0.95, 0.6, 1.0); // Güneş rengi
        return;
    }

    // === 1. TEL KAFES (WIREFRAME) HEDEFLEME ===
    // Eğer ışınımız bir bloğa çarpmışsa (w > 0.5)
    if (ubo.hit_block.w > 0.5) { 
        float bid = ubo.hit_block.w;
        vec3 center = ubo.hit_block.xyz + vec3(0.5, 0.5, 0.5);
        vec3 size = vec3(0.5, 0.5, 0.5);
        
        if (bid >= 115.0 && bid <= 117.0) { // Slabs
            center.z -= 0.25;
            size.z = 0.25;
        } else if (bid >= 118.0 && bid <= 120.0) { // Vertical Slabs
            size.y = 0.25;
        }

        vec3 dist_to_center = abs(fragWorldPos - center);
        
        if (dist_to_center.x <= size.x + 0.001 && dist_to_center.y <= size.y + 0.001 && dist_to_center.z <= size.z + 0.001) {
            int edge_count = 0;
            float thickness = 0.015; // Çizgi kalınlığı
            
            if (dist_to_center.x > size.x - thickness) edge_count++;
            if (dist_to_center.y > size.y - thickness) edge_count++;
            if (dist_to_center.z > size.z - thickness) edge_count++;
            
            // Eğer piksel iki eksenin ucundaysa, bloğun köşe çizgisi demektir!
            if (edge_count >= 2) {
                lit_color = vec3(0.0); // Çerçeveyi siyaha boya
            }
            
            // Kırma animasyonu overlay
            float break_stage = ubo.sun_intensity.y;
            if (break_stage >= 0.0) {
                float break_tex_id = 62.0 + floor(break_stage);
                float bt_x = mod(break_tex_id, atlas_cols);
                float bt_y = floor(break_tex_id / atlas_cols);
                vec2 break_uv = vec2((bt_x + local_u) / atlas_cols, (bt_y + local_v) / atlas_rows);
                vec4 break_color = texture(texSampler, break_uv);
                if (break_color.a > 0.1) {
                    lit_color = mix(lit_color, break_color.rgb * 0.3, break_color.a);
                }
            }
        }
    }

    // Derinlik Sisi (Fog)
    float depth = gl_FragCoord.z / gl_FragCoord.w; 
    float fog_density = 0.010;
    float fog_factor = clamp(exp(-pow(depth * fog_density, 2.0)), 0.0, 1.0); 
    vec3 final_rgb = mix(ubo.sky_color.rgb, lit_color, fog_factor);
    
    float final_alpha = color.a;
    if (tex_id == 7.0) {
        final_alpha = 0.6; // Su için sabit yarı-şeffaflık
    }
    
    outColor = vec4(final_rgb, final_alpha);
}