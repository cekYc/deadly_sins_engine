#[derive(Clone, Copy)]
pub struct PlayerState {
    pub health: f32,
    pub max_health: f32,
    pub oxygen: f32,
    pub max_oxygen: f32,
    pub body_temperature: f32,
    pub hunger: f32,
    pub max_hunger: f32,
    pub damage_cooldown: f32,
}

impl Default for PlayerState {
    fn default() -> Self {
        Self {
            health: 20.0,
            max_health: 20.0,
            oxygen: 20.0,
            max_oxygen: 20.0,
            body_temperature: 36.5,
            hunger: 100.0,
            max_hunger: 100.0,
            damage_cooldown: 0.0,
        }
    }
}

impl PlayerState {
    /// Hasar uygular; bekleme süresi nedeniyle uygulanmadıysa false döner.
    pub fn take_damage(&mut self, amount: f32) -> bool {
        if self.damage_cooldown <= 0.0 {
            self.health -= amount;
            if self.health < 0.0 { self.health = 0.0; }
            self.damage_cooldown = 1.0; // 1 saniye hasar alınmaz
            true
        } else {
            false
        }
    }
    
    pub fn is_dead(&self) -> bool {
        self.health <= 0.0
    }
}
