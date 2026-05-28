# Deadly Sins Engine (Voxel Prototype)

A Vulkan + Rust voxel engine prototype focused on chunked terrain rendering, FPS camera controls, and basic block interaction. This is a tech demo / engine prototype (not a full game).

## Features
- Vulkan rendering pipeline (swapchain, depth, descriptor sets)
- Chunked voxel data (16x16x16 blocks per chunk)
- Perlin-based terrain generation
- FPS camera movement + mouse look
- Block interaction (break/place)
- Texture atlas sampling
- Render radius: 7x7 chunk grid around the player (tunable in `src/main.rs`)

## Requirements
- Rust (2024 edition)
- Vulkan-capable GPU + drivers
- Vulkan SDK (only required if you want to recompile shaders with `glslc`)

## Build and Run
```bash
cargo run
```

## Benchmark (local machine, release build)
- Before optimization (3x3): ~95% GPU, 2000-3000 FPS
- After optimization (3x3): ~60% GPU, 3200-3700 FPS

Note: Results vary by hardware, drivers, and settings.

## Controls
- WASD: move
- Space: up
- Left Shift: down
- Mouse: look
- Left click: break block
- Right click: place block

## Texture Atlas
The current atlas is `textures/block.png` and is expected to be **48x16** (3x1 tiles).
If you change the atlas layout, update `ATLAS_COLS` and `ATLAS_ROWS` in:
- `src/shaders/shader.vert`

## Shaders
SPIR-V binaries are committed in `src/shaders/*.spv`.
If you edit the GLSL shader, recompile with:
```bash
glslc src/shaders/shader.vert -o src/shaders/vert.spv
glslc src/shaders/shader.frag -o src/shaders/frag.spv
```

## Project Status
Prototype / tech demo. Core rendering and interaction are in place; gameplay systems are not implemented.
