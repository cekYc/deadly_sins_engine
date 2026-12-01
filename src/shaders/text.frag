#version 450

layout(location = 0) in vec2 fragTexCoord;
layout(location = 1) in vec4 fragColor;
layout(location = 2) in vec4 fragParams;

layout(location = 0) out vec4 outColor;

layout(binding = 2) uniform sampler2D fontSampler;
// Blok atlası, doğrusal örnekleyiciyle (arayüz ikonları)
layout(binding = 5) uniform sampler2D atlasSampler;

// Yuvarlatılmış kutunun işaretli uzaklığı (içeride negatif)
float sd_round_box(vec2 p, vec2 half_size, float r) {
    r = min(r, min(half_size.x, half_size.y));
    vec2 q = abs(p) - half_size + vec2(r);
    return length(max(q, 0.0)) + min(max(q.x, q.y), 0.0) - r;
}

void main() {
    int mode = int(fragParams.x + 0.5);
    vec4 c;
    if (mode == 1) {
        // Keskin çift-doğrusal: piksel sanatını tam sayı olmayan ölçeklerde de
        // eşit genişlikte texel'lerle, kenarlarda 1 piksellik yumuşatmayla büyütür.
        vec2 tex_size = vec2(textureSize(atlasSampler, 0));
        vec2 texel = fragTexCoord * tex_size;
        vec2 scale = max(1.0 / max(fwidth(texel), vec2(1e-4)), vec2(1.0));
        vec2 base = floor(texel);
        vec2 center_dist = fract(texel) - 0.5;
        vec2 range = 0.5 - 0.5 / scale;
        vec2 f = (center_dist - clamp(center_dist, -range, range)) * scale + 0.5;
        vec2 uv = (base + f) / tex_size;
        // Komşu hücreden renk sızmasın: hücre sınırları içinde kal
        vec2 cell_min = fragParams.yz + 0.5 / tex_size;
        vec2 cell_max = fragParams.yz + vec2(fragParams.w) - 0.5 / tex_size;
        uv = clamp(uv, cell_min, cell_max);
        vec4 t = texture(atlasSampler, uv);
        c = vec4(t.rgb * fragColor.rgb, t.a * fragColor.a);
    } else if (mode == 2) {
        c = fragColor;
    } else if (mode == 3) {
        float packed = fragParams.w;
        float thickness = floor(packed / 1000.0);
        float radius = packed - thickness * 1000.0;
        float d = sd_round_box(fragTexCoord, fragParams.yz, radius);
        float a = clamp(0.5 - d, 0.0, 1.0);
        if (thickness > 0.0) {
            a *= clamp(d + thickness + 0.5, 0.0, 1.0); // yalnızca kenar halkası
        }
        c = vec4(fragColor.rgb, fragColor.a * a);
    } else if (mode == 4) {
        float soft = max(fragParams.w, 1.0);
        float d = sd_round_box(fragTexCoord, fragParams.yz, soft);
        float a = 1.0 - smoothstep(-soft, soft, d);
        c = vec4(fragColor.rgb, fragColor.a * a * a);
    } else {
        vec4 t = texture(fontSampler, fragTexCoord);
        c = vec4(fragColor.rgb, t.a * fragColor.a);
    }
    if (c.a < 0.004) {
        discard;
    }
    outColor = c;
}
