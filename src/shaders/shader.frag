#version 450

layout(location = 0) in vec2 fragTexCoord;

layout(location = 0) out vec4 outColor;

// YENİ: Descriptor Set üzerinden gelecek olan Resim ve Sampler (Okuyucu Mercek)
layout(binding = 1) uniform sampler2D texSampler;

void main() {
    // texture() fonksiyonu, belirttiğimiz (U,V) koordinatındaki pikselin rengini resimden çeker
    outColor = texture(texSampler, fragTexCoord);
}