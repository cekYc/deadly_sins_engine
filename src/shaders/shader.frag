#version 450

layout(location = 0) in vec2 fragTexCoord;
layout(location = 1) in vec4 fragLight; // [gökyüzü, blok R, G, B]
layout(location = 2) in vec3 fragWorldPos;

layout(location = 0) out vec4 outColor;

// Mip'li blok doku dizisi: her atlas hücresi ayrı bir katman (taşma/dikiş yok,
// uzakta titreme yok). UI hâlâ binding 1'deki 2D atlası kullanır.
layout(binding = 4) uniform sampler2DArray blockTextures;

layout(binding = 0) uniform UniformBufferObject {
    mat4 model;
    mat4 view;
    mat4 proj;
    vec4 screen_res;
    vec4 hit_block;
    vec4 sky_color;
    vec4 sun_intensity;   // x: güneş, y: kırılma evresi, z: sis bitiş mesafesi (blok)
    vec4 inventory_slots[10];
} ubo;

void main() {
    // Fiziksel güneş objesi (doku koordinatında işaret)
    if (fragTexCoord.x < -500.0) {
        outColor = vec4(1.0, 0.95, 0.6, 1.0);
        return;
    }

    // UV düzeni: u = doku_no * 100 + yerel_u (greedy yüzlerde 0..w), v = yerel_v
    float tex_id = floor(fragTexCoord.x / 100.0);
    vec2 uv = vec2(fragTexCoord.x - tex_id * 100.0, fragTexCoord.y);

    // Yakında keskin pikseller, uzakta yumuşak mip + anizotropi:
    // büyütme bölgesinde (bir texel birden çok piksele yayılıyorsa) UV texel
    // merkezine oturtulur. Böylece sürücü anizotropik süzmede büyütmeyi
    // doğrusal yapsa bile pikseller bulanıklaşmaz. Türevler sürekli UV'den
    // alınır → mip seçimi ve dikiş davranışı bozulmaz.
    vec2 tex_size = vec2(textureSize(blockTextures, 0).xy);
    vec2 duv_dx = dFdx(uv);
    vec2 duv_dy = dFdy(uv);
    vec2 fx = duv_dx * tex_size;
    vec2 fy = duv_dy * tex_size;
    bool magnified = max(dot(fx, fx), dot(fy, fy)) < 1.0;
    vec2 suv = magnified ? (floor(uv * tex_size) + 0.5) / tex_size : uv;

    vec4 color = textureGrad(blockTextures, vec3(suv, tex_id), duv_dx, duv_dy);
    if (color.a < 0.1) discard;

    // Işık: gökyüzü kanalı gündüz/gece ile çarpılır, renkli blok ışığı (lav,
    // lamba, ışık taşı) bundan bağımsızdır; ikisinin parlak olanı kazanır.
    // Ortam ışığı gündüz %10 (eski görünümün parlaklığı) + gece için küçük bir
    // taban: mağaralar kapkara olmaz, açık arazi eskisi kadar aydınlık kalır.
    float sun = ubo.sun_intensity.x;
    vec3 light = max(vec3(fragLight.x * sun), fragLight.yzw) + vec3(0.1 * sun + 0.025);
    vec3 lit_color = min(color.rgb * light, vec3(1.0));

    // Kendi ışığını saçan bloklar: Işık Taşı (10), yanan lamba (180) ve Lav (162)
    if (abs(tex_id - 10.0) < 0.5 || abs(tex_id - 180.0) < 0.5) {
        lit_color = min(color.rgb * vec3(1.5, 1.4, 1.2), vec3(1.0));
    } else if (abs(tex_id - 162.0) < 0.5) {
        lit_color = min(color.rgb * 1.35, vec3(1.0));
    }

    // === HEDEFLENEN BLOK: tel kafes + kırılma katmanı ===
    if (ubo.hit_block.w > 0.5) {
        float bid = ubo.hit_block.w;
        vec3 center = ubo.hit_block.xyz + vec3(0.5, 0.5, 0.5);
        vec3 size = vec3(0.5, 0.5, 0.5);

        if (bid >= 115.0 && bid <= 117.0) { // Basamaklar
            center.z -= 0.25;
            size.z = 0.25;
        } else if (bid >= 118.0 && bid <= 120.0) { // Dikey kalaslar
            size.y = 0.25;
        }

        vec3 dist_to_center = abs(fragWorldPos - center);
        if (dist_to_center.x <= size.x + 0.001 && dist_to_center.y <= size.y + 0.001 && dist_to_center.z <= size.z + 0.001) {
            int edge_count = 0;
            float thickness = 0.015;
            if (dist_to_center.x > size.x - thickness) edge_count++;
            if (dist_to_center.y > size.y - thickness) edge_count++;
            if (dist_to_center.z > size.z - thickness) edge_count++;
            if (edge_count >= 2) {
                lit_color = vec3(0.0);
            }

            // Kırma animasyonu katmanı (doku 62..68)
            float break_stage = ubo.sun_intensity.y;
            if (break_stage >= 0.0) {
                vec4 break_color = textureGrad(blockTextures, vec3(suv, 62.0 + floor(break_stage)), duv_dx, duv_dy);
                if (break_color.a > 0.1) {
                    lit_color = mix(lit_color, break_color.rgb * 0.3, break_color.a);
                }
            }
        }
    }

    // Mesafe sisi: görüş mesafesinin sonunda gökyüzüne karışır (chunk kenarı görünmez).
    // Kamera konumu görünüm matrisinden çıkarılır (radyal mesafe: dönünce sis değişmez).
    vec3 cam = -transpose(mat3(ubo.view)) * ubo.view[3].xyz;
    float dist = length(fragWorldPos - cam);
    float fog_end = ubo.sun_intensity.z > 1.0 ? ubo.sun_intensity.z : 160.0;
    float fog = 1.0 - smoothstep(fog_end * 0.55, fog_end * 0.97, dist);
    vec3 final_rgb = mix(ubo.sky_color.rgb, lit_color, fog);

    float final_alpha = color.a;
    if (abs(tex_id - 7.0) < 0.5) {
        final_alpha = 0.6; // Su: sabit yarı saydamlık
    }

    outColor = vec4(final_rgb, final_alpha);
}
