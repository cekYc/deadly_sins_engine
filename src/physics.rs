pub struct CollapseGroup {
    pub base_x: i32,
    pub base_y: i32,
    pub base_z: f32,
    pub velocity_z: f32,
    pub blocks: Vec<(i32, i32, i32, u32)>, // dx, dy, dz, block_id
}

// Yere düşen toplanabilir eşya (blok kırınca veya Q ile atılınca çıkar)
pub struct DroppedItem {
    /// co-op ağ kimliği: 0 = yerel/senkronsuz (kendi madenciliğin/atışın),
    /// >0 = host-yetkili ağ eşyası (yaratık ganimeti — herkes görür ve toplayabilir).
    pub id: u32,
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub vx: f32,
    pub vy: f32,
    pub vz: f32,
    pub block_id: u32,
    pub count: u32,
    /// Eşya verisi (dayanıklılık/kalite) — düşen alet toplandığında korunur
    pub data: u32,
    pub age: f32, // saniye — toplama gecikmesi, salınım ve despawn için
}
