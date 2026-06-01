#version 450

layout(location = 0) in vec2 fragTexCoord;
layout(location = 1) in vec4 fragColor;

layout(location = 0) out vec4 outColor;

layout(binding = 2) uniform sampler2D fontSampler;

void main() {
    vec4 texColor = texture(fontSampler, fragTexCoord);
    
    // RGB = text color, Alpha = font alpha * text alpha
    outColor = vec4(fragColor.rgb, texColor.a * fragColor.a);
    
    // Discard transparent pixels to avoid depth/blending issues
    if (outColor.a < 0.01) {
        discard;
    }
}
