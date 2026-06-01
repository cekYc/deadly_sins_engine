#version 450
layout(location = 0) out vec2 fragTexCoord;

void main() {
    // 3 köşe (Vertex) ile tüm ekranı kaplayan devasa bir üçgen çiziyoruz.
    // Vertex Buffer'a ihtiyacımız yok!
    vec2 pos = vec2((gl_VertexIndex == 2 ? 2 : 0), (gl_VertexIndex == 1 ? 2 : 0));
    gl_Position = vec4(pos * 2.0 - 1.0, 0.0, 1.0);
    fragTexCoord = pos;
}
