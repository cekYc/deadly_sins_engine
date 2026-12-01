// ============================================================================
//  ÖLÜM VE YENİDEN DOĞMA
// ----------------------------------------------------------------------------
//  Eskiden can bitince oyuncu hiçbir şey görmeden doğma noktasına ışınlanıyor,
//  eşyalarının nereye düştüğünü bilmiyordu. Artık:
//  * Son hasarın kaynağı tutulur (lav, boğulma, düşme, donma, sıcak, açlık,
//    saldırı, testere) ve ölüm ekranında gösterilir.
//  * Ölünce açık envanter kapanır (imleçteki/mattaki eşyalar da düşer), tüm
//    eşyalar ölünen yere saçılır, ekranda "Öldün" paneli çıkar: neden, eşyaların
//    düştüğü koordinat, "Yeniden Doğ" ve "Ana Menüye Dön".
//  * Ölüyken hareket, bakış, kırma ve eşya toplama yoktur.
// ============================================================================

use super::VoxelEngineApp;
use crate::physics::DroppedItem;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DamageCause {
    Unknown,
    Lava,
    Drowning,
    Fall,
    Cold,
    Heat,
    Starvation,
    Attack,
    Saw,
}

impl DamageCause {
    pub(crate) fn death_message(self) -> &'static str {
        match self {
            DamageCause::Unknown => "Canın tükendi",
            DamageCause::Lava => "Lavda yandın",
            DamageCause::Drowning => "Boğuldun",
            DamageCause::Fall => "Yüksekten düştün",
            DamageCause::Cold => "Donarak öldün",
            DamageCause::Heat => "Isı çarpmasından öldün",
            DamageCause::Starvation => "Açlıktan öldün",
            DamageCause::Attack => "Saldırıya uğrayıp öldün",
            DamageCause::Saw => "Mekanik testereye kapıldın",
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct DeathInfo {
    /// Eşyaların saçıldığı nokta (ayak hizası)
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub cause: DamageCause,
    /// Yere düşen yığın sayısı
    pub dropped_stacks: usize,
}

impl VoxelEngineApp {
    /// Can bittiğinde bir kez çağrılır: eşyaları düşürür ve ölüm ekranını açar.
    pub(crate) fn begin_death(&mut self) {
        // Açık envanter: imleçteki ve mattaki eşyalar önce çantaya döner
        if self.inventory.is_open {
            self.close_inventory();
        }
        let cause = self.last_damage;
        println!("💀 Oyuncu öldü: {}", cause.death_message());
        let mut dropped_stacks = 0;
        let (mut x, mut y, mut z) = (0.0, 0.0, 0.0);
        if let Some(death_pos) = self.camera_pos {
            x = death_pos.x;
            y = death_pos.y;
            z = death_pos.z - 1.6;
            let stacks: Vec<_> = self
                .inventory
                .slots
                .iter()
                .chain(self.inventory.main.iter())
                .chain(self.inventory.armor.iter()) // giyili zırh da düşer
                .flatten()
                .copied()
                .collect();
            dropped_stacks = stacks.len();
            for (i, item) in stacks.into_iter().enumerate() {
                let ang = i as f32 * 1.3;
                self.dropped_items.push(DroppedItem {
                    id: 0,
                    x: death_pos.x + ang.cos() * 0.5,
                    y: death_pos.y + ang.sin() * 0.5,
                    z: death_pos.z - 0.5,
                    vx: ang.cos() * 1.5,
                    vy: ang.sin() * 1.5,
                    vz: 2.0,
                    block_id: item.block_id,
                    count: item.count,
                    data: item.data,
                    age: 0.0,
                });
            }
            self.inventory.slots = [None; 10];
            self.inventory.main = [None; 30];
            self.inventory.armor = [None; 4];
        }
        self.death = Some(DeathInfo { x, y, z, cause, dropped_stacks });
        // Girdi bırakılır: ölüyken yürüme, kırma, bakış yok
        self.keys_down.clear();
        self.is_left_clicking = false;
        self.is_right_holding = false;
        self.breaking_pos = None;
        self.breaking_timer = 0.0;
        self.chat_open = false;
        if let Some(window) = &self.window {
            let _ = window.set_cursor_grab(winit::window::CursorGrabMode::None);
            window.set_cursor_visible(true);
        }
    }

    /// Ölüm ekranından doğma noktasında yeniden başlar.
    pub(crate) fn respawn_player(&mut self) {
        self.player_state.health = self.player_state.max_health;
        self.player_state.hunger = self.player_state.max_hunger;
        self.player_state.oxygen = self.player_state.max_oxygen;
        self.player_state.body_temperature = 37.0;
        self.player_state.damage_cooldown = 1.0; // doğar doğmaz hasar alma
        self.last_damage = DamageCause::Unknown;
        // Sütun yüklüyse gerçek zemine otur (ağaç tepesi dahil) —
        // yaprak/kanopi içinde yeniden doğmayı engeller
        let mut sp = self.find_spawn();
        sp.z = self.settle_spawn_z(sp.x.floor() as i32, sp.y.floor() as i32, sp.z);
        self.camera_pos = Some(sp);
        self.prev_camera_pos = self.camera_pos;
        self.player_velocity = cgmath::Vector3::new(0.0, 0.0, 0.0);
        self.knockback_velocity = cgmath::Vector3::new(0.0, 0.0, 0.0);
        self.yaw = 0.0;
        self.pitch = 0.0;
        self.sync_camera_front();
        self.death = None;
        if self.game_state == crate::game_state::GameState::Playing {
            if let Some(window) = &self.window {
                let _ = window.set_cursor_grab(winit::window::CursorGrabMode::Confined);
                window.set_cursor_visible(false);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inventory::ItemStack;

    #[test]
    fn death_drops_everything_and_waits_for_respawn() {
        let mut app = VoxelEngineApp::default();
        app.camera_pos = Some(cgmath::Point3::new(10.5, -3.5, 70.0));
        app.camera_front = Some(cgmath::Vector3::new(1.0, 0.0, 0.0));
        app.inventory.slots[0] = Some(ItemStack { block_id: 74, count: 1, data: 90 });
        app.inventory.main[5] = Some(ItemStack { block_id: 2, count: 40, data: 0 });
        app.inventory.armor[1] = Some(ItemStack { block_id: 86, count: 1, data: 0 });
        // ölürken açık envanterde imleçte ve matta eşya var
        app.inventory.is_open = true;
        app.inventory.dragged_item = Some(ItemStack { block_id: 5, count: 3, data: 0 });
        app.inventory.crafting_mat[0] = Some(ItemStack { block_id: 4, count: 2, data: 0 });
        app.last_damage = DamageCause::Lava;
        app.player_state.health = 0.0;

        app.begin_death();
        let info = app.death.expect("ölüm ekranı açılmalı");
        assert_eq!(info.cause, DamageCause::Lava);
        assert_eq!(info.dropped_stacks, 5, "hotbar + çanta + zırh + imleç + mat");
        assert_eq!(app.dropped_items.len(), 5);
        assert!(app.inventory.slots.iter().chain(app.inventory.main.iter()).all(|s| s.is_none()));
        assert!(app.inventory.dragged_item.is_none() && app.inventory.crafting_mat.iter().all(|c| c.is_none()));
        assert!(!app.inventory.is_open);
        let total: u32 = app.dropped_items.iter().map(|d| d.count).sum();
        assert_eq!(total, 1 + 40 + 1 + 3 + 2, "hiçbir eşya kaybolmamalı");
        assert_eq!(app.death.unwrap().cause.death_message(), "Lavda yandın");
    }
}
