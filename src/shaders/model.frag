#version 450

// Model fragment shader. Skin dokusunu (binding 3) STANDART UV ile örnekler;
// blok atlasının tex*100 şeması YOK. Aydınlatma + sis dünya shader'ıyla aynı.

layout(location = 0) in vec2 fragTexCoord;
layout(location = 1) in vec2 fragLight;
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

    if (fragLight.x < 0.0) {
        outColor = color;
        return;
    }

    float sl = fragLight.x / 15.0;
    float tl = fragLight.y / 15.0;

    vec3 lit_sun = color.rgb * sl * ubo.sun_intensity.x;
    vec3 lit_torch = color.rgb * tl * vec3(1.0, 0.9, 0.8);
    vec3 lit = max(lit_sun, lit_torch);

    vec3 ambient = color.rgb * ubo.sun_intensity.x * 0.1;
    lit = min(lit + ambient, vec3(1.0));

    // Mesafe sisi (dünya shader'ıyla aynı)
    vec3 cam = -transpose(mat3(ubo.view)) * ubo.view[3].xyz;
    float dist = length(fragWorldPos - cam);
    float fog_end = ubo.sun_intensity.z > 1.0 ? ubo.sun_intensity.z : 160.0;
    float fog = 1.0 - smoothstep(fog_end * 0.55, fog_end * 0.97, dist);
    vec3 final_rgb = mix(ubo.sky_color.rgb, lit, fog);

    outColor = vec4(final_rgb, color.a);
}
