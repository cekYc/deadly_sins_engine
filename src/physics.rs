pub struct CollapseGroup {
    pub base_x: i32,
    pub base_y: i32,
    pub base_z: f32,
    pub velocity_z: f32,
    pub blocks: Vec<(i32, i32, i32, u32)>, // dx, dy, dz, block_id
}
