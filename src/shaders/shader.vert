#version 450

struct ChunkData {
    vec4 offset;
    uvec4 blocks[256];
};

// DİKKAT: std140 yerine SSBO'lar için en güvenli dizilim olan std430'u kullanıyoruz
layout(std430, binding = 0) buffer StorageBufferObject {
    mat4 model;
    mat4 view;
    mat4 proj;
    ChunkData chunks[9];
} sbo;

layout(location = 0) in vec3 inPosition;
layout(location = 1) in vec2 inTexCoord;
layout(location = 0) out vec2 fragTexCoord;

const uint ATLAS_COLS = 3u;
const uint ATLAS_ROWS = 1u;

void main() {
    uint global_instance = uint(gl_InstanceIndex);
    
    uint chunk_idx = global_instance / 4096;
    uint block_idx = global_instance % 4096;

    uint u32_idx = block_idx / 4;
    uint vec4_idx = u32_idx / 4;
    uint scalar_idx = u32_idx % 4;

    uint val = sbo.chunks[chunk_idx].blocks[vec4_idx][scalar_idx];
    uint byte_shift = (block_idx % 4) * 8;
    uint block_type = (val >> byte_shift) & 0xFFu;

    float scale = (block_type != 0u) ? 1.0 : 0.0;

    float x_offset = float(block_idx % 16);
    float y_offset = float((block_idx / 16) % 16);
    float z_offset = float(block_idx / 256);

    vec3 instancePos = vec3(
        x_offset + sbo.chunks[chunk_idx].offset.x, 
        y_offset + sbo.chunks[chunk_idx].offset.y, 
        z_offset
    );

    gl_Position = sbo.proj * sbo.view * sbo.model * vec4((inPosition * scale) + instancePos, 1.0);
    
    uint tex_id = block_type - 1u; 
    uint tex_x = tex_id % ATLAS_COLS;
    uint tex_y = tex_id / ATLAS_COLS;
    vec2 uv = inTexCoord;
    uv.x = (uv.x + float(tex_x)) / float(ATLAS_COLS);
    uv.y = (uv.y + float(tex_y)) / float(ATLAS_ROWS);
    
    fragTexCoord = uv;
}