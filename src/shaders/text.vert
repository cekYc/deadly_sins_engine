#version 450

// Ekran-uzayı arayüz köşesi: yazı, panel, ikon (mod: inParams.x — text.frag)
// x, y = ekran konumu (piksel), z, w = uv / yerel koordinat
layout(location = 0) in vec4 inPosUV;
layout(location = 1) in vec4 inColor;
layout(location = 2) in vec4 inParams;

layout(location = 0) out vec2 fragTexCoord;
layout(location = 1) out vec4 fragColor;
layout(location = 2) out vec4 fragParams;

layout(binding = 0) uniform UniformBufferObject {
    mat4 model;
    mat4 view;
    mat4 proj;
    vec4 screen_res; // x: genişlik, y: yükseklik
} ubo;

void main() {
    // Piksel → NDC (Vulkan'da y aşağı)
    float x = (inPosUV.x / ubo.screen_res.x) * 2.0 - 1.0;
    float y = (inPosUV.y / ubo.screen_res.y) * 2.0 - 1.0;
    gl_Position = vec4(x, y, 0.0, 1.0);
    fragTexCoord = inPosUV.zw;
    fragColor = inColor;
    fragParams = inParams;
}
