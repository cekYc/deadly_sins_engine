// ============================================================================
//  ENTITY SİSTEMİ (v0.2.0 "Entities") — Durum Makinesi (State Machine) tabanlı
// ----------------------------------------------------------------------------
//  Tüm varlıklar tek bir Entity struct'ı üzerinden yönetilir. Fizik, v0.1.10'daki
//  AABB + blocks.rs mantığıyla aynı: eksen-ayrık çarpışma + yerçekimi.
//  Blok sorgusu, çağıran tarafın verdiği `is_solid` kapanışıyla yapılır (motor hafif kalsın).
// ============================================================================

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum EntityType {
    Echo,
    AbyssalSnare,
    CursedTaint,
    // v0.2.3 — pasif çiftlik hayvanları
    Chicken,
    Pig,
    Cow,
    Sheep,
}

/// Oyuncuya gösterilen Türkçe ad.
pub fn display_name(t: EntityType) -> &'static str {
    match t {
        EntityType::Echo => "Yankı",
        EntityType::AbyssalSnare => "Derinlik Pusu",
        EntityType::CursedTaint => "Lanet",
        EntityType::Chicken => "Tavuk",
        EntityType::Pig => "Domuz",
        EntityType::Cow => "İnek",
        EntityType::Sheep => "Koyun",
    }
}

/// Pasif (saldırmayan) çiftlik hayvanı mı? Bunlar yaşlanıp kaybolmaz,
/// uzaklıkla silinmez (çiftlikler kalıcıdır) ve dünya kaydına yazılır.
#[inline]
pub fn is_passive(t: EntityType) -> bool {
    matches!(t, EntityType::Chicken | EntityType::Pig | EntityType::Cow | EntityType::Sheep)
}

/// Ağ/kayıt için tür kimliği.
pub fn kind_id(t: EntityType) -> u8 {
    match t {
        EntityType::Echo => 0,
        EntityType::AbyssalSnare => 1,
        EntityType::CursedTaint => 2,
        EntityType::Chicken => 3,
        EntityType::Pig => 4,
        EntityType::Cow => 5,
        EntityType::Sheep => 6,
    }
}

pub fn kind_from_id(k: u8) -> EntityType {
    match k {
        0 => EntityType::Echo,
        1 => EntityType::AbyssalSnare,
        3 => EntityType::Chicken,
        4 => EntityType::Pig,
        5 => EntityType::Cow,
        6 => EntityType::Sheep,
        _ => EntityType::CursedTaint,
    }
}

/// Hayvanın üremek için istediği yem (sağ tıkla verilir).
pub fn breed_food(t: EntityType) -> Option<u32> {
    match t {
        EntityType::Chicken => Some(96), // buğday tohumu
        EntityType::Pig => Some(97),     // patates
        EntityType::Cow | EntityType::Sheep => Some(95), // buğday
        _ => None,
    }
}

/// Hayvan çarpışma kutusu: (yarı genişlik, yükseklik).
pub fn animal_hitbox(t: EntityType) -> (f32, f32) {
    match t {
        EntityType::Chicken => (0.2, 0.5),
        EntityType::Pig => (0.35, 0.75),
        EntityType::Cow => (0.4, 0.95),
        EntityType::Sheep => (0.35, 0.9),
        _ => (0.3, 0.8),
    }
}

/// Yavrunun yetişkin olma süresi (sn).
pub const BABY_GROW_TIME: f32 = 180.0;
/// Kırkılan koyunun yününün geri gelme süresi (sn).
pub const WOOL_REGROW_TIME: f32 = 120.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum EntityState {
    // Echo
    Idle,
    Chase,
    Attack,
    // Abyssal Snare (sonra)
    Waiting,
    PullDown,
    // Cursed Taint (sonra)
    Corrupt,
    Dead,
}

/// Bir varlığın o tick içinde oyuncuya uygulanmasını istediği etki.
pub struct EntityHit {
    pub damage: f32,
    pub knockback: [f32; 3],
}

pub struct Entity {
    pub id: u32,
    // Konum (z = ayak/taban hizası) ve hız
    pub x: f32,
    pub y: f32,
    pub z: f32,
    // Co-op CLIENT interpolasyon hedefi (host'tan gelen son snapshot konumu). Host
    // bunları kullanmaz; client render konumunu (x/y/z) her kare bunlara lerp eder.
    pub tx: f32,
    pub ty: f32,
    pub tz: f32,
    pub vx: f32,
    pub vy: f32,
    pub vz: f32,
    pub entity_type: EntityType,
    pub state: EntityState,
    pub health: f32,
    pub timer: f32,     // durum/davranış zamanlayıcı
    pub attack_cd: f32, // saldırı sonrası bekleme
    pub on_ground: bool,
    pub anim: f32,      // render salınımı için yaş
    pub rng: u32,       // basit per-entity rastgelelik (xorshift)
    pub dash_side: f32, // Chase zig-zag: her dash'te işaret değiştirir (+1/-1)
    pub wants_corrupt: bool, // Cursed Taint: bu tick app.rs çevreyi kirletsin mi?
    pub move_phase: f32, // yürüyüş animasyon fazı (yatay hıza göre ilerler)
    /// Doğumdan beri geçen süre (sn) — öldürülmeyen varlıklar sonsuza dek
    /// birikmesin diye ömür dolunca (oyuncunun dibinde değillerse) doğaya karışır.
    pub age: f32,
    // --- v0.2.3: çiftlik hayvanı durumları ---
    /// >0 = üreme modunda (yem verildi); yakında aynı türden aşık biri varsa yavru olur
    pub love_timer: f32,
    /// Üreme sonrası bekleme (tekrar yem kabul etmez)
    pub breed_cd: f32,
    /// Yavru mu? (yarı boy çizilir, büyüyünce yetişkin olur)
    pub is_baby: bool,
    /// Yavrunun kalan büyüme süresi
    pub baby_timer: f32,
    /// Koyun: kırkıldı mı? (yün tekrar uzayana dek yeniden kırkılamaz)
    pub sheared: bool,
    pub wool_timer: f32,
    /// Hasar alınca kaçış süresi (pasif hayvanlar)
    pub flee_timer: f32,
}

/// Varlığın doğal ömrü (sn). Taint dünyayı kirlettiği için en kısa;
/// Snare hareketsiz bir pusu olduğu için en uzun yaşar.
/// Pasif hayvanlar YAŞLANMAZ (çiftlik kalıcıdır).
pub fn lifetime(entity_type: EntityType) -> f32 {
    match entity_type {
        EntityType::CursedTaint => 150.0,
        EntityType::Echo => 240.0,
        EntityType::AbyssalSnare => 600.0,
        _ => f32::MAX, // çiftlik hayvanları
    }
}

impl Entity {
    pub fn new(id: u32, entity_type: EntityType, x: f32, y: f32, z: f32) -> Self {
        let health = match entity_type {
            EntityType::Echo => 10.0,
            EntityType::AbyssalSnare => 8.0,
            EntityType::CursedTaint => 20.0,
            EntityType::Chicken => 4.0,
            EntityType::Pig => 10.0,
            EntityType::Cow => 12.0,
            EntityType::Sheep => 8.0,
        };
        let state = match entity_type {
            EntityType::AbyssalSnare => EntityState::Waiting,
            EntityType::CursedTaint => EntityState::Corrupt,
            _ => EntityState::Idle, // Echo + tüm çiftlik hayvanları gezinerek başlar
        };
        Self {
            id,
            x, y, z,
            tx: x, ty: y, tz: z,
            vx: 0.0, vy: 0.0, vz: 0.0,
            entity_type, state, health,
            timer: 0.0, attack_cd: 0.0, on_ground: false, anim: 0.0,
            rng: id.wrapping_mul(2654435761).wrapping_add(0x9E3779B9) | 1,
            dash_side: 1.0,
            wants_corrupt: false,
            move_phase: 0.0,
            age: 0.0,
            love_timer: 0.0,
            breed_cd: 0.0,
            is_baby: false,
            baby_timer: 0.0,
            sheared: false,
            wool_timer: 0.0,
            flee_timer: 0.0,
        }
    }

    #[inline]
    fn rand(&mut self) -> f32 {
        // xorshift32 → [0, 1)
        let mut x = self.rng;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng = x;
        (x >> 8) as f32 / 16_777_216.0
    }

    pub fn is_dead(&self) -> bool {
        self.health <= 0.0
    }

    /// Hasar alınca tepki. Önce canı app.rs düşürür, sonra bunu çağırır.
    pub fn on_damage(&mut self) {
        // Echo boştaysa hemen kovalamaya geçer
        if self.entity_type == EntityType::Echo && self.state == EntityState::Idle {
            self.state = EntityState::Chase;
            self.timer = 0.0;
        }
        // Pasif hayvanlar panikle kaçar (v0.2.3)
        if is_passive(self.entity_type) {
            self.flee_timer = 5.0;
            self.timer = 0.0; // hemen yeni (hızlı) yön seçsin
            self.love_timer = 0.0; // korku aşkı bozar
        }
        // Canı bittiyse öl
        if self.health <= 0.0 {
            self.state = EntityState::Dead;
        }
    }

    /// Her tick çağrılır. player = oyuncunun [x, y, z(göz)] konumu,
    /// player_in_water = oyuncunun ayakları su içinde mi (Abyssal Snare için).
    pub fn update(
        &mut self,
        dt: f32,
        player: [f32; 3],
        player_in_water: bool,
        is_solid: &impl Fn(i32, i32, i32) -> bool,
    ) -> Option<EntityHit> {
        self.anim += dt;
        if self.attack_cd > 0.0 {
            self.attack_cd -= dt;
        }
        match self.entity_type {
            EntityType::Echo => self.update_echo(dt, player, is_solid),
            EntityType::AbyssalSnare => self.update_snare(player, player_in_water),
            EntityType::CursedTaint => self.update_taint(dt, is_solid),
            _ => self.update_animal(dt, is_solid), // çiftlik hayvanları (v0.2.3)
        }
    }

    // === ÇİFTLİK HAYVANLARI (v0.2.3) — pasif gezinme + kaçış + yavru büyümesi ===
    fn update_animal(&mut self, dt: f32, is_solid: &impl Fn(i32, i32, i32) -> bool) -> Option<EntityHit> {
        self.vz -= 24.0 * dt; // yerçekimi

        if self.love_timer > 0.0 { self.love_timer -= dt; }
        if self.breed_cd > 0.0 { self.breed_cd -= dt; }
        if self.flee_timer > 0.0 { self.flee_timer -= dt; }
        // Kırkılan koyunun yünü zamanla geri gelir
        if self.sheared {
            self.wool_timer -= dt;
            if self.wool_timer <= 0.0 {
                self.sheared = false;
            }
        }
        // Yavru büyümesi
        if self.is_baby {
            self.baby_timer -= dt;
            if self.baby_timer <= 0.0 {
                self.is_baby = false;
            }
        }

        // Gezinme: ara ara rastgele yön seç; korkuyorsa hızlı ve sık yön değiştirir
        let fleeing = self.flee_timer > 0.0;
        self.timer -= dt;
        if self.timer <= 0.0 {
            let ang = self.rand() * std::f32::consts::TAU;
            if fleeing {
                self.vx = ang.cos() * 3.8;
                self.vy = ang.sin() * 3.8;
                self.timer = 0.4 + self.rand() * 0.4;
            } else if self.rand() < 0.4 {
                // otlama molası: yerinde dur
                self.vx = 0.0;
                self.vy = 0.0;
                self.timer = 1.5 + self.rand() * 2.5;
            } else {
                let s = if self.entity_type == EntityType::Chicken { 1.1 } else { 0.9 };
                self.vx = ang.cos() * s;
                self.vy = ang.sin() * s;
                self.timer = 2.0 + self.rand() * 3.0;
            }
        } else {
            self.vx *= 0.96;
            self.vy *= 0.96;
        }

        // Önü kapalıysa küçük engel zıplaması (1 blok)
        let hspeed = (self.vx * self.vx + self.vy * self.vy).sqrt();
        if hspeed > 0.3 && self.on_ground {
            let ahead_x = (self.x + self.vx.signum() * 0.6).floor() as i32;
            let ahead_y = (self.y + self.vy.signum() * 0.6).floor() as i32;
            let feet_z = self.z.floor() as i32;
            if is_solid(ahead_x, ahead_y, feet_z) && !is_solid(ahead_x, ahead_y, feet_z + 1) {
                self.vz = 7.0;
            }
        }

        self.move_phase += hspeed * dt * 2.6;
        let (hw, h) = animal_hitbox(self.entity_type);
        let scale = if self.is_baby { 0.55 } else { 1.0 };
        self.move_with_collision(dt, is_solid, hw * scale, h * scale);
        None // pasif: asla saldırmaz
    }

    // === THE ECHO (Yankı) — Refleks Sınayıcı ===
    fn update_echo(&mut self, dt: f32, player: [f32; 3], is_solid: &impl Fn(i32, i32, i32) -> bool) -> Option<EntityHit> {
        let dx = player[0] - self.x;
        let dy = player[1] - self.y;
        let dz = (player[2] - 0.9) - (self.z + 0.4); // oyuncu gövde ortası ↔ varlık merkezi
        let dist = (dx * dx + dy * dy + dz * dz).sqrt().max(0.0001);
        let dxy = (dx * dx + dy * dy).sqrt().max(0.0001); // yatay mesafe (yön normalleştirme)

        self.vz -= 24.0 * dt; // yerçekimi

        let mut hit = None;

        match self.state {
            EntityState::Idle => {
                // Yavaşça gezinme: ara ara rastgele yön seç
                self.timer -= dt;
                if self.timer <= 0.0 {
                    let ang = self.rand() * std::f32::consts::TAU;
                    self.vx = ang.cos() * 1.4;
                    self.vy = ang.sin() * 1.4;
                    self.timer = 1.5 + self.rand() * 2.0;
                } else {
                    self.vx *= 0.94;
                    self.vy *= 0.94;
                }
                if dist < 11.0 {
                    self.state = EntityState::Chase;
                    self.timer = 0.0;
                }
            }
            EntityState::Chase => {
                // Düz yürüme yerine: oyuncuya zayıf ileri bias + DİK eksende güçlü, taraf
                // değiştiren kısa sıçramalar → belirgin zig-zag.
                self.timer -= dt;
                if self.timer <= 0.0 && self.attack_cd <= 0.0 {
                    let nx = dx / dxy;        // oyuncuya yatay yön
                    let ny = dy / dxy;
                    let px = -ny;             // buna dik eksen (zig-zag)
                    let py = nx;
                    self.dash_side = -self.dash_side; // her dash'te tarafı değiştir
                    let lateral = (11.0 + self.rand() * 5.0) * self.dash_side; // güçlü yanal (zig-zag)
                    let forward = 11.0;       // güçlü ileri itiş → çabuk yaklaşır
                    self.vx = nx * forward + px * lateral;
                    self.vy = ny * forward + py * lateral;
                    if self.on_ground {
                        self.vz = 8.0; // daha büyük yay → daha uzun, geniş atılımlar
                    }
                    self.timer = 0.28 + self.rand() * 0.18;
                } else {
                    self.vx *= 0.96; // az sönümleme → momentum taşınır, atılım uzar
                    self.vy *= 0.96;
                }

                // Saldırı: 3B yakınlık (çukurdaki/alttaki Echo vurmasın) + görüş hattı
                // açık (duvar/blok arkasından vurmasın).
                if dist < 1.7 && self.attack_cd <= 0.0 && self.los_clear(player, is_solid) {
                    self.state = EntityState::Attack;
                } else if dist > 20.0 {
                    self.state = EntityState::Idle;
                    self.timer = 0.0;
                }
            }
            EntityState::Attack => {
                // Oyuncuya temas: hasar + geri itme, sonra bekleme ile tekrar kovalama.
                // Geri itme YATAY yönde (dik bileşensiz) olsun ki oyuncu net geriye gitsin.
                let nx = dx / dxy;
                let ny = dy / dxy;
                hit = Some(EntityHit {
                    damage: 2.0,
                    knockback: [nx * 7.0, ny * 7.0, 4.5],
                });
                self.attack_cd = 0.8;
                self.state = EntityState::Chase;
                self.timer = 0.4;
            }
            _ => {}
        }

        // Yürüyüş animasyon fazı: yatay hıza göre ilerler (hızlı dash → hızlı salınım)
        let hspeed = (self.vx * self.vx + self.vy * self.vy).sqrt();
        self.move_phase += hspeed * dt * 2.2;

        self.move_with_collision(dt, is_solid, 0.3, 0.8);
        hit
    }

    // === ABYSSAL SNARE (Derinlik Pusu) — Su Altı Tehdidi ===
    // Su tabanında sabit durur (fizik yok). Oyuncu suya girip yaklaşınca onu
    // aşağı çeker; hasar vermez, amacı su altı oksijenini bitirmektir.
    fn update_snare(&mut self, player: [f32; 3], player_in_water: bool) -> Option<EntityHit> {
        let dx = player[0] - self.x;
        let dy = player[1] - self.y;
        let dz = player[2] - (self.z + 0.5);
        let dist = (dx * dx + dy * dy + dz * dz).sqrt();

        match self.state {
            EntityState::Waiting => {
                if player_in_water && dist < 7.0 {
                    self.state = EntityState::PullDown;
                }
                None
            }
            EntityState::PullDown => {
                if !player_in_water || dist > 9.0 {
                    self.state = EntityState::Waiting;
                    return None;
                }
                // Sürekli aşağı çekim (app.rs nazik batış hızına kelepçeler). Hasar yok.
                Some(EntityHit {
                    damage: 0.0,
                    knockback: [0.0, 0.0, -3.0],
                })
            }
            _ => None,
        }
    }

    // === THE CURSED TAINT (Lanet) — Dünya Bozucu ===
    // Havada YAVAŞÇA, hedefsiz süzülür ve arkasında kirletme izi bırakır. Her 5
    // saniyede bir "kirlet" sinyali verir (asıl blok değişimini app.rs yapar).
    // Zemin yüksekliğini takip eder (tepe/vadi üstünde süzülür). Saldırmaz/kovalamaz.
    fn update_taint(&mut self, dt: f32, is_solid: &impl Fn(i32, i32, i32) -> bool) -> Option<EntityHit> {
        if self.state != EntityState::Corrupt {
            return None;
        }

        // --- Kirletme zamanlayıcısı ---
        self.timer -= dt;
        if self.timer <= 0.0 {
            self.timer = 5.0;
            self.wants_corrupt = true;
        }

        // --- Yavaş, hedefsiz yön seçimi (attack_cd'yi gezinme sayacı olarak kullan) ---
        if self.attack_cd <= 0.0 {
            let ang = self.rand() * std::f32::consts::TAU;
            self.vx = ang.cos() * 1.2;
            self.vy = ang.sin() * 1.2;
            self.attack_cd = 2.5 + self.rand() * 2.0;
        }

        // --- Yatay süzülme (gövde hizasında katı varsa yön değiştir) ---
        let nx = self.x + self.vx * dt;
        let ny = self.y + self.vy * dt;
        let bz = (self.z + 0.6).floor() as i32;
        if !is_solid(nx.floor() as i32, ny.floor() as i32, bz) {
            self.x = nx;
            self.y = ny;
        } else {
            self.vx = 0.0;
            self.vy = 0.0;
            self.attack_cd = 0.0; // bir sonraki tick yeni yön seçilsin
        }

        // --- Zemin üstünde süzülme: altındaki ilk katı bloğu bulup ~2.5 blok üstte dur ---
        let col_x = self.x.floor() as i32;
        let col_y = self.y.floor() as i32;
        let probe_top = (self.z + 1.0).floor() as i32;
        let mut z = probe_top;
        let lo = probe_top - 10;
        let mut ground = None;
        while z >= lo {
            if is_solid(col_x, col_y, z) {
                ground = Some(z);
                break;
            }
            z -= 1;
        }
        if let Some(gz) = ground {
            let target = gz as f32 + 2.5;
            let max_step = 2.0 * dt;
            self.z += (target - self.z).clamp(-max_step, max_step);
        }

        None
    }

    /// Varlık merkezi ile oyuncu gövdesi arasında katı blok var mı? (görüş hattı)
    /// Hat boyunca ~0.5 blok aralıkla örnekler; herhangi biri katıysa engellidir.
    fn los_clear(&self, player: [f32; 3], is_solid: &impl Fn(i32, i32, i32) -> bool) -> bool {
        let ex = self.x;
        let ey = self.y;
        let ez = self.z + 0.4;
        let dx = player[0] - ex;
        let dy = player[1] - ey;
        let dz = (player[2] - 0.9) - ez;
        let dist = (dx * dx + dy * dy + dz * dz).sqrt();
        let steps = (dist * 2.0).ceil().max(1.0) as i32;
        for i in 1..steps {
            let t = i as f32 / steps as f32;
            let bx = (ex + dx * t).floor() as i32;
            let by = (ey + dy * t).floor() as i32;
            let bz = (ez + dz * t).floor() as i32;
            if is_solid(bx, by, bz) {
                return false;
            }
        }
        true
    }

    /// Eksen-ayrık AABB çarpışmasıyla hareket (v0.1.10 oyuncu fiziğiyle aynı mantık).
    fn move_with_collision(&mut self, dt: f32, is_solid: &impl Fn(i32, i32, i32) -> bool, hw: f32, hh: f32) {
        if self.vz < -45.0 {
            self.vz = -45.0; // terminal hız
        }
        const STEP: f32 = 1.05; // bir blokluk engeli aşma (basamak çıkma) yüksekliği

        let nx = self.x + self.vx * dt;
        if !aabb_solid(is_solid, nx, self.y, self.z, hw, hh) {
            self.x = nx;
        } else if self.on_ground
            && !aabb_solid(is_solid, self.x, self.y, self.z + STEP, hw, hh) // baş üstü boş
            && !aabb_solid(is_solid, nx, self.y, self.z + STEP, hw, hh)     // bir üst basamak boş
        {
            self.x = nx;
            self.z += STEP; // 1 bloğa tırman
        } else {
            self.vx = 0.0;
        }

        let ny = self.y + self.vy * dt;
        if !aabb_solid(is_solid, self.x, ny, self.z, hw, hh) {
            self.y = ny;
        } else if self.on_ground
            && !aabb_solid(is_solid, self.x, self.y, self.z + STEP, hw, hh)
            && !aabb_solid(is_solid, self.x, ny, self.z + STEP, hw, hh)
        {
            self.y = ny;
            self.z += STEP;
        } else {
            self.vy = 0.0;
        }

        self.on_ground = false;
        let nz = self.z + self.vz * dt;
        if !aabb_solid(is_solid, self.x, self.y, nz, hw, hh) {
            self.z = nz;
        } else {
            if self.vz < 0.0 {
                self.on_ground = true;
            }
            self.vz = 0.0;
        }
    }
}

/// Varlığın AABB'si (yatay yarı-genişlik hw, yükseklik hh) herhangi bir katı bloğa değiyor mu?
fn aabb_solid(is_solid: &impl Fn(i32, i32, i32) -> bool, x: f32, y: f32, z: f32, hw: f32, hh: f32) -> bool {
    let x0 = (x - hw).floor() as i32;
    let x1 = (x + hw).floor() as i32;
    let y0 = (y - hw).floor() as i32;
    let y1 = (y + hw).floor() as i32;
    let z0 = z.floor() as i32;
    let z1 = (z + hh).floor() as i32;
    for cz in z0..=z1 {
        for cy in y0..=y1 {
            for cx in x0..=x1 {
                if is_solid(cx, cy, cz) {
                    return true;
                }
            }
        }
    }
    false
}
