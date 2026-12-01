use super::VoxelEngineApp;
use crate::automation::machines::{MachineKind, MachineState};
use crate::automation::mechanical::BlockPos;
use crate::blocks::{MECHANICAL_SAW_ID, is_mechanical_machine};
use crate::game_state::GameMode;

const SAW_DAMAGE_INTERVAL: f32 = 0.50;
const SAW_DAMAGE: f32 = 2.0;

impl VoxelEngineApp {
    pub(crate) fn ensure_machine_at(&mut self, pos: BlockPos, block_id: u32) {
        let Some(kind) = MachineKind::from_block_id(block_id) else {
            return;
        };
        self.mechanical_machines
            .entry(pos)
            .and_modify(|state| {
                if state.kind != kind {
                    *state = MachineState::new(kind);
                }
            })
            .or_insert_with(|| MachineState::new(kind));
    }

    pub(crate) fn sync_machine_at(&mut self, pos: BlockPos, block_id: u32) {
        if is_mechanical_machine(block_id) {
            self.ensure_machine_at(pos, block_id);
            return;
        }
        let Some(state) = self.mechanical_machines.remove(&pos) else {
            return;
        };
        for item in [state.input, state.output].into_iter().flatten() {
            self.spawn_drop_data(pos.x, pos.y, pos.z, item.block_id, item.count, item.data);
        }
        if self.open_machine_pos == Some(pos) {
            // panel kapanır; imleçteki/mattaki eşyalar çantaya döner
            self.close_inventory();
        }
    }

    /// Advances only loaded machines on the authoritative host.
    pub(crate) fn update_mechanical_machines(&mut self, delta_time: f32) {
        if self.net.as_ref().is_some_and(|net| !net.is_host) {
            return;
        }
        let delta_time = if delta_time.is_finite() {
            delta_time.clamp(0.0, 0.05)
        } else {
            0.0
        };
        let positions: Vec<_> = self.mechanical_machines.keys().copied().collect();
        let mut removed = Vec::new();
        let mut active_saws = Vec::new();
        let mut sound_events = Vec::new();

        for pos in positions {
            if !self
                .chunk_cache
                .contains_key(&(pos.chunk().x, pos.chunk().y, pos.chunk().z))
            {
                continue;
            }
            let block_id = self.get_block_at(pos.x, pos.y, pos.z);
            let Some(kind) = MachineKind::from_block_id(block_id) else {
                removed.push(pos);
                continue;
            };
            let Some(mut state) = self.mechanical_machines.get(&pos).copied() else {
                continue;
            };
            if state.kind != kind {
                state = MachineState::new(kind);
            }
            let was_running = state.running;
            let previous_output = state.output.map_or(0, |item| item.count);

            let requested_load = if state.wants_power() {
                state.kind.requested_load()
            } else {
                0.0
            };
            let update = self
                .mechanical_graph
                .set_consumer_load(pos, requested_load)
                .ok();
            let overloaded = update.is_some_and(|update| update.overloaded)
                || self
                    .mechanical_graph
                    .network_at(pos)
                    .is_some_and(|network| network.overloaded);
            let rpm = self
                .mechanical_graph
                .motion_at(pos)
                .map_or(0.0, |motion| motion.rpm);
            state.advance(rpm, overloaded, delta_time);
            if !was_running && state.running {
                sound_events.push((
                    pos,
                    if state.kind == MachineKind::Saw {
                        crate::audio::AutomationSoundEvent::SawStart
                    } else {
                        crate::audio::AutomationSoundEvent::MechanicalStart
                    },
                ));
            }
            if state.output.map_or(0, |item| item.count) > previous_output {
                sound_events.push((pos, crate::audio::AutomationSoundEvent::CrusherCycle));
            }
            state.hazard_timer = (state.hazard_timer - delta_time).max(0.0);
            if state.kind == MachineKind::Saw && state.running && state.hazard_timer <= 0.0 {
                state.hazard_timer = SAW_DAMAGE_INTERVAL;
                active_saws.push(pos);
            }
            self.mechanical_machines.insert(pos, state);
        }

        for pos in removed {
            self.sync_machine_at(pos, 0);
        }
        for pos in active_saws {
            self.apply_saw_hazard(pos);
        }
        for (pos, event) in sound_events {
            self.play_automation_event_near(pos, event);
        }
    }

    fn apply_saw_hazard(&mut self, pos: BlockPos) {
        if self.get_block_at(pos.x, pos.y, pos.z) != MECHANICAL_SAW_ID {
            return;
        }
        if self.game_mode != GameMode::Creative {
            if let Some(player) = self.camera_pos {
                let foot_z = player.z - 1.7;
                if overlaps_saw(player.x, player.y, foot_z, 0.30, 1.8, pos) {
                    if self.player_state.take_damage(SAW_DAMAGE) {
                        self.last_damage = super::death::DamageCause::Saw;
                    }
                }
            }
        }
        for entity in &mut self.entities {
            let (radius, height) = crate::entities::animal_hitbox(entity.entity_type);
            if overlaps_saw(entity.x, entity.y, entity.z, radius, height, pos) {
                entity.health -= SAW_DAMAGE;
                entity.on_damage();
            }
        }
    }
}

fn overlaps_saw(x: f32, y: f32, z: f32, radius: f32, height: f32, saw: BlockPos) -> bool {
    let min_x = saw.x as f32 - radius;
    let max_x = saw.x as f32 + 1.0 + radius;
    let min_y = saw.y as f32 - radius;
    let max_y = saw.y as f32 + 1.0 + radius;
    let blade_min_z = saw.z as f32 + 0.65;
    let blade_max_z = saw.z as f32 + 1.35;
    x >= min_x
        && x <= max_x
        && y >= min_y
        && y <= max_y
        && z + height >= blade_min_z
        && z <= blade_max_z
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::automation::mechanical::{
        Axis, ChunkPos, MechanicalNode, MechanicalPorts, MechanicalRole,
    };
    use crate::blocks::MECHANICAL_CRUSHER_ID;
    use crate::inventory::ItemStack;

    #[test]
    fn powered_crusher_stops_and_preserves_progress_after_power_cut() {
        let mut app = VoxelEngineApp::default();
        app.chunk_cache.insert((0, 0, 0), [0; 4096]);
        app.mechanical_graph.activate_chunk(ChunkPos::new(0, 0, 0));
        let source_pos = BlockPos::new(0, 0, 0);
        let crusher_pos = BlockPos::new(1, 0, 0);
        let source = MechanicalNode::custom(
            240,
            Axis::X,
            MechanicalRole::PowerSource,
            MechanicalPorts::axial(Axis::X),
            64.0,
        )
        .with_source(32.0, 18.0, 1);
        app.mechanical_graph
            .upsert_component(source_pos, source)
            .unwrap();
        app.set_block_at(
            crusher_pos.x,
            crusher_pos.y,
            crusher_pos.z,
            MECHANICAL_CRUSHER_ID,
        );
        app.set_orient(
            crusher_pos.x,
            crusher_pos.y,
            crusher_pos.z,
            Axis::X.orient(),
        );
        app.mechanical_graph.rebuild_all();
        app.mechanical_machines.get_mut(&crusher_pos).unwrap().input = Some(ItemStack {
            block_id: 2,
            count: 1,
            data: 0,
        });

        app.update_mechanical_machines(0.05);
        let progress = app.mechanical_machines[&crusher_pos].progress;
        assert!(progress > 0.0);

        app.mechanical_graph
            .set_source_output(source_pos, 0.0, 0.0, 0)
            .unwrap();
        app.update_mechanical_machines(0.05);
        let stopped = app.mechanical_machines[&crusher_pos];
        assert!(!stopped.running);
        assert_eq!(stopped.progress, progress);
    }

    #[test]
    fn saw_overlap_does_not_depend_on_dropped_items() {
        let saw = BlockPos::new(2, 3, 4);
        assert!(overlaps_saw(2.5, 3.5, 4.0, 0.3, 1.8, saw));
        assert!(!overlaps_saw(4.0, 3.5, 4.0, 0.3, 1.8, saw));
    }

    #[test]
    fn breaking_machine_drops_both_inventory_slots() {
        let mut app = VoxelEngineApp::default();
        app.chunk_cache.insert((0, 0, 0), [0; 4096]);
        let pos = BlockPos::new(1, 1, 1);
        app.set_block_at(pos.x, pos.y, pos.z, MECHANICAL_CRUSHER_ID);
        let state = app.mechanical_machines.get_mut(&pos).unwrap();
        state.input = Some(ItemStack {
            block_id: 2,
            count: 3,
            data: 0,
        });
        state.output = Some(ItemStack {
            block_id: 21,
            count: 2,
            data: 0,
        });

        app.set_block_at(pos.x, pos.y, pos.z, 0);

        assert!(!app.mechanical_machines.contains_key(&pos));
        assert_eq!(app.dropped_items.len(), 2);
        assert_eq!(
            app.dropped_items.iter().map(|item| item.count).sum::<u32>(),
            5
        );
    }
}
