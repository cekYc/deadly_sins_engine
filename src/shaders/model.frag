#version 450

// Model fragment shader. Skin dokusunu (binding 3) STANDART UV ile örnekler;
// blok atlasının tex*100 şeması YOK. Aydınlatma + sis dünya shader'ıyla aynı.

layout(location = 0) in vec2 fragTexCoord;
layout(location = 1) in vec4 fragLight; // [gökyüzü, blok R, G, B]
layout(location = 2) in vec3 fragWorldPos;

layout(location = 0) out vec4 outColor;

layout(binding = 3) uniform sampler2D skinSampler;

layout(binding = 0) uniform UniformBufferObject {
    mat4 model;
    mat4 view;
    mat4 proj;
    vec4 screen_res;
    vec4 hit_block;
    vec4 sky_color;
    vec4 sun_intensity;
    vec4 inventory_slots[10];
} ubo;

void main() {
    vec4 color = texture(skinSampler, fragTexCoord);
    if (color.a < 0.1) discard;

    // Dünya shader'ıyla aynı ışık modeli (+ modeller için biraz daha taban ışığı)
    float sun = ubo.sun_intensity.x;
    vec3 light = max(vec3(fragLight.x * sun), fragLight.yzw) + vec3(0.1 * sun + 0.04);
    vec3 lit = min(color.rgb * light, vec3(1.0));

    // Mesafe sisi (dünya shader'ıyla aynı)
    vec3 cam = -transpose(mat3(ubo.view)) * ubo.view[3].xyz;
    float dist = length(fragWorldPos - cam);
    float fog_end = ubo.sun_intensity.z > 1.0 ? ubo.sun_intensity.z : 160.0;
    float fog = 1.0 - smoothstep(fog_end * 0.55, fog_end * 0.97, dist);
    vec3 final_rgb = mix(ubo.sky_color.rgb, lit, fog);

    outColor = vec4(final_rgb, color.a);
}
