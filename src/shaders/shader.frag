#version 450

layout(location = 0) in vec2 fragTexCoord;
layout(location = 1) in float fragLight;
layout(location = 2) in vec3 fragWorldPos; // YENİ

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
    vec4 point_lights[16];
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

    vec3 lit_color = color.rgb * fragLight;
    
    // Gündüz/Gece aydınlatması (Sun Light)
    // ubo.sky_color.a değerini "Gökyüzüne açık mı?" (1.0 = açık, 0.0 = kapalı) olarak kullanabiliriz.
    // Şimdilik sadece sun_intensity kullanıyoruz.
    vec3 ambient = lit_color * ubo.sun_intensity.x * 0.1; // %10 her zaman var olan ortam ışığı
    lit_color = (lit_color * ubo.sun_intensity.x) * fragLight;

    // Noktasal Işıklar (Meşale, Işık Taşı)
    vec3 point_light_contribution = vec3(0.0);
    for(int i = 0; i < 16; i++) {
        if (ubo.point_lights[i].w > 0.0) {
            float dist = distance(fragWorldPos, ubo.point_lights[i].xyz);
            if (dist < 15.0) {
                // Uzaklığa göre azalan ışık (Mesafe karesi ile ters orantılı veya doğrusal)
                float attenuation = 1.0 - (dist / 15.0);
                attenuation = max(0.0, attenuation * attenuation); // Daha yumuşak düşüş
                // Işığı dokunun rengiyle çarparak sıcak bir parlama elde et
                vec3 light_color = vec3(1.0, 0.8, 0.4) * attenuation * ubo.point_lights[i].w * 1.5;
                point_light_contribution += color.rgb * light_color;
            }
        }
    }
    
    lit_color = min(lit_color + ambient + point_light_contribution, vec3(1.0));

    // Işık Taşı (Emissive Block) - texture id 10
    if (tex_id >= 9.9 && tex_id <= 10.1) {
        lit_color = color.rgb * vec3(1.5, 1.4, 1.2); // Kendisi her zaman parlak!
        lit_color = min(lit_color, vec3(1.0));
    }

    // Fiziksel Güneş Objesi için (light < 0.0)
    if (fragLight < 0.0) {
        outColor = vec4(1.0, 0.95, 0.6, 1.0); // Güneş rengi
        return;
    }

    // === 1. TEL KAFES (WIREFRAME) HEDEFLEME ===
    // Eğer ışınımız bir bloğa çarpmışsa (w > 0.5)
    if (ubo.hit_block.w > 0.5) { 
        // Çizilen pikselin, hedeflenen bloğun 'merkezine' olan uzaklığını hesapla
        vec3 dist_to_center = abs(fragWorldPos - (ubo.hit_block.xyz + vec3(0.5)));
        
        // Piksel gerçekten hedef bloğun yüzeyinde mi? (0.5 küpün yarıçapıdır)
        if (dist_to_center.x <= 0.501 && dist_to_center.y <= 0.501 && dist_to_center.z <= 0.501) {
            int edge_count = 0;
            float thickness = 0.485; // Çizgi kalınlığı
            
            if (dist_to_center.x > thickness) edge_count++;
            if (dist_to_center.y > thickness) edge_count++;
            if (dist_to_center.z > thickness) edge_count++;
            
            // Eğer piksel iki eksenin ucundaysa, bloğun köşe çizgisi demektir!
            if (edge_count >= 2) {
                lit_color = vec3(0.0); // Çerçeveyi siyaha boya
            }
        }
    }

    // Derinlik Sisi (Fog)
    float depth = gl_FragCoord.z / gl_FragCoord.w; 
    float fog_density = 0.015;
    float fog_factor = clamp(exp(-pow(depth * fog_density, 2.0)), 0.0, 1.0); 
    vec3 final_rgb = mix(ubo.sky_color.rgb, lit_color, fog_factor);
    
    float final_alpha = color.a;
    if (tex_id == 7.0) {
        final_alpha = 0.6; // Su için sabit yarı-şeffaflık
    }
    
    outColor = vec4(final_rgb, final_alpha);
    
    // === 2. CROSSHAIR (NİŞANGAH) ===
    vec2 center = ubo.screen_res.xy / 2.0;
    float dist_x = abs(gl_FragCoord.x - center.x);
    float dist_y = abs(gl_FragCoord.y - center.y);
    
    // Ekranın tam ortasına 2px kalınlığında, 16px uzunluğunda bir artı (+) çiz
    if ((dist_x < 1.5 && dist_y < 8.0) || (dist_y < 1.5 && dist_x < 8.0)) {
        // Sisten veya aydınlatmadan etkilenmemesi için en son saf beyaz basıyoruz
        outColor = vec4(1.0, 1.0, 1.0, 1.0); 
    }
}