#version 450

// x, y = screen pos, z, w = u, v
layout(location = 0) in vec4 inPosUV;
// x, y, z = rgb, w = alpha/mode
layout(location = 1) in vec4 inColor;

layout(location = 0) out vec2 fragTexCoord;
layout(location = 1) out vec4 fragColor;

layout(binding = 0) uniform UniformBufferObject {
    mat4 model;
    mat4 view;
    mat4 proj;
    vec4 screen_res; // x: width, y: height
} ubo;

void main() {
    // Orto projection: Map [0, width] -> [-1, 1] and [0, height] -> [-1, 1]
    // Note: Vulkan Y is down, so y=0 maps to y=-1
    float x = (inPosUV.x / ubo.screen_res.x) * 2.0 - 1.0;
    float y = (inPosUV.y / ubo.screen_res.y) * 2.0 - 1.0;
    
    gl_Position = vec4(x, y, 0.0, 1.0);
    fragTexCoord = inPosUV.zw;
    fragColor = inColor;
}
