#version 450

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

layout(location = 0) in vec3 inPosition;
layout(location = 1) in vec2 inTexCoord;
layout(location = 2) in float inLight; // YENİ: Işık verisi girdi

layout(location = 0) out vec2 fragTexCoord;
layout(location = 1) out float fragLight; // YENİ: Işık verisi boyayıcıya aktarıldı
layout(location = 2) out vec3 fragWorldPos;

void main() {
    vec4 worldPos = ubo.model * vec4(inPosition, 1.0);
    gl_Position = ubo.proj * ubo.view * worldPos;
    
    fragTexCoord = inTexCoord;
    fragLight = inLight;
    fragWorldPos = worldPos.xyz;
}