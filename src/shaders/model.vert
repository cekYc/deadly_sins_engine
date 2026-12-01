#version 450

// Model (kutu-yaratık / oyuncu) vertex shader.
// Mesh CPU'da dünya-uzayına pişirildiği için model = identity; UV standart (0..1).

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
layout(location = 2) in vec4 inLight; // [gökyüzü, blok R, G, B] (0-1, gölge pişirilmiş)

layout(location = 0) out vec2 fragTexCoord;
layout(location = 1) out vec4 fragLight;
layout(location = 2) out vec3 fragWorldPos;

void main() {
    vec4 worldPos = ubo.model * vec4(inPosition, 1.0);
    gl_Position = ubo.proj * ubo.view * worldPos;

    fragTexCoord = inTexCoord;
    fragWorldPos = worldPos.xyz;

    fragLight = inLight;
}
