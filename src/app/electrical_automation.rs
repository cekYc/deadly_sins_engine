use super::VoxelEngineApp;
use crate::automation::electrical::ElectricalNodeKind;
use crate::automation::mechanical::BlockPos;
use crate::blocks::{ELECTRIC_LAMP_ID, MECHANICAL_GENERATOR_ID};

const ELECTRICAL_REBUILD_BUDGET: usize = 256;
const GENERATOR_MIN_RPM: f32 = 10.0;
const LAMP_LOAD: f32 = 4.0;
const GENERATOR_MAX_LOAD: f32 = 32.0;

impl VoxelEngineApp {
    pub(crate) fn sync_electrical_node_at(&mut self, pos: BlockPos) {
        let chunk = pos.chunk();
        if !self.chunk_cache.contains_key(&(chunk.x, chunk.y, chunk.z)) {
            self.electrical_graph.remove_node(pos);
            return;
        }
        if !self.electrical_graph.is_chunk_active(chunk) {
            self.electrical_graph.activate_chunk(chunk);
        }
        let block_id = self.get_block_at(pos.x, pos.y, pos.z);
        if let Some(kind) = ElectricalNodeKind::from_block_id(block_id) {
            self.electrical_graph.upsert_node(pos, kind);
        } else {
            self.electrical_graph.remove_node(pos);
        }
        if block_id != ELECTRIC_LAMP_ID && self.powered_lamps.contains(&pos) {
            self.apply_electric_lamp_state(pos, false, false);
        }
    }

    pub(crate) fn update_electrical_graph(&mut self) {
        self.electrical_graph
            .rebuild_with_budget(ELECTRICAL_REBUILD_BUDGET);
    }

    /// Converts mechanical motion to the intentionally simple v0.2.4
    /// electrical state. Runtime output changes do not rebuild cable topology.
    pub(crate) fn update_mechanical_generators(&mut self) {
        if self.net.as_ref().is_some_and(|net| !net.is_host) {
            self.electrical_graph.take_lamp_updates();
            return;
        }
        let generators: Vec<_> = self
            .electrical_graph
            .nodes()
            .filter_map(|(pos, kind)| (kind == ElectricalNodeKind::Generator).then_some(pos))
            .collect();
        for pos in generators {
            if self.get_block_at(pos.x, pos.y, pos.z) != MECHANICAL_GENERATOR_ID {
                continue;
            }
            let lamp_count = self.electrical_graph.generator_demand(pos);
            let requested_load = (lamp_count as f32 * LAMP_LOAD).min(GENERATOR_MAX_LOAD);
            let load_update = self
                .mechanical_graph
                .set_consumer_load(pos, requested_load)
                .ok();
            let network = self.mechanical_graph.network_at(pos);
            let overloaded = load_update.is_some_and(|update| update.overloaded)
                || network.is_some_and(|network| network.overloaded);
            let rpm = self
                .mechanical_graph
                .motion_at(pos)
                .map_or(0.0, |motion| motion.rpm);
            let active = lamp_count > 0 && !overloaded && rpm >= GENERATOR_MIN_RPM;
            let was_energized = self
                .electrical_graph
                .network_at(pos)
                .is_some_and(|network| network.energized);
            self.electrical_graph.set_generator_active(pos, active);
            let energized = self
                .electrical_graph
                .network_at(pos)
                .is_some_and(|network| network.energized);
            if !was_energized && energized {
                self.play_automation_event_near(
                    pos,
                    crate::audio::AutomationSoundEvent::GeneratorStart,
                );
            }
        }
        self.apply_pending_lamp_updates();
    }

    pub(crate) fn restore_loaded_lamp_light(&mut self, pos: BlockPos, lit: bool) {
        if lit {
            self.powered_lamps.insert(pos);
            self.light_sources.insert((pos.x, pos.y, pos.z));
        } else {
            self.powered_lamps.remove(&pos);
            self.light_sources.remove(&(pos.x, pos.y, pos.z));
        }
    }

    pub(crate) fn clear_lamp_lights_in_chunk(
        &mut self,
        chunk: crate::automation::mechanical::ChunkPos,
    ) {
        let positions: Vec<_> = self
            .powered_lamps
            .iter()
            .copied()
            .filter(|pos| pos.chunk() == chunk)
            .collect();
        for pos in positions {
            self.powered_lamps.remove(&pos);
            self.light_sources.remove(&(pos.x, pos.y, pos.z));
        }
    }

    /// Applies host-replicated lamp state without echoing it back to the wire.
    pub(crate) fn apply_remote_lamp_state(&mut self, pos: BlockPos, lit: bool) {
        self.apply_electric_lamp_state(pos, lit, false);
    }

    fn apply_pending_lamp_updates(&mut self) {
        for (pos, lit) in self.electrical_graph.take_lamp_updates() {
            self.apply_electric_lamp_state(pos, lit, true);
        }
    }

    fn apply_electric_lamp_state(&mut self, pos: BlockPos, lit: bool, broadcast: bool) {
        let is_lamp = self.get_block_at(pos.x, pos.y, pos.z) == ELECTRIC_LAMP_ID;
        let lit = lit && is_lamp;
        let was_lit = self.powered_lamps.contains(&pos)
            || (is_lamp && self.get_orient(pos.x, pos.y, pos.z) & 1 == 1);
        if is_lamp {
            let old_orient = self.get_orient(pos.x, pos.y, pos.z);
            let new_orient = (old_orient & !1) | u32::from(lit);
            if new_orient != old_orient {
                self.set_orient(pos.x, pos.y, pos.z, new_orient);
                if broadcast {
                    self.player_block_edit(
                        pos.x,
                        pos.y,
                        pos.z,
                        ELECTRIC_LAMP_ID | (new_orient << 28),
                    );
                }
            }
        }
        if lit {
            if self.powered_lamps.insert(pos) || !was_lit {
                self.light_sources.insert((pos.x, pos.y, pos.z));
                self.play_automation_event_near(pos, crate::audio::AutomationSoundEvent::LampOn);
            }
        } else if self.powered_lamps.remove(&pos) || was_lit {
            self.light_sources.remove(&(pos.x, pos.y, pos.z));
        }
        // Işık: lambanın yanma biti (yön bit 0) ışık motorunda ışımayı belirler;
        // chunk yeniden örülürken ışık yeniden hesaplanır.
        if is_lamp {
            let chunk = pos.chunk();
            self.invalidate_mesh_cache_for_block(
                chunk.x,
                chunk.y,
                chunk.z,
                pos.x.rem_euclid(16),
                pos.y.rem_euclid(16),
                pos.z.rem_euclid(16),
            );
            self.mesh_dirty = true;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::automation::mechanical::{Axis, MechanicalNode, MechanicalPorts, MechanicalRole};
    use crate::blocks::{COPPER_CABLE_ID, ELECTRIC_LAMP_ID, is_electrical_block};

    #[test]
    fn powered_generator_energizes_lamp_and_power_cut_removes_light() {
        let mut app = VoxelEngineApp::default();
        app.chunk_cache.insert((0, 0, 0), [0; 4096]);
        app.activate_mechanical_chunk((0, 0, 0));
        let source = BlockPos::new(1, 1, 0);
        let generator = BlockPos::new(1, 1, 1);
        let cable = BlockPos::new(2, 1, 1);
        let lamp = BlockPos::new(3, 1, 1);
        app.mechanical_graph
            .upsert_component(
                source,
                MechanicalNode::custom(
                    240,
                    Axis::Z,
                    MechanicalRole::PowerSource,
                    MechanicalPorts::axial(Axis::Z),
                    64.0,
                )
                .with_source(32.0, 16.0, 1),
            )
            .unwrap();
        app.set_block_at(
            generator.x,
            generator.y,
            generator.z,
            MECHANICAL_GENERATOR_ID,
        );
        app.set_block_at(cable.x, cable.y, cable.z, COPPER_CABLE_ID);
        app.set_block_at(lamp.x, lamp.y, lamp.z, ELECTRIC_LAMP_ID);
        app.mechanical_graph.rebuild_all();
        app.electrical_graph.rebuild_all();

        app.update_mechanical_generators();
        assert_eq!(app.get_orient(lamp.x, lamp.y, lamp.z) & 1, 1);
        app.relight_chunk_now((0, 0, 0));
        assert_eq!(app.get_torchlight(lamp.x, lamp.y, lamp.z), 15);
        assert_eq!(app.get_torchlight(lamp.x + 1, lamp.y, lamp.z), 14);

        app.mechanical_graph
            .set_source_output(source, 0.0, 0.0, 0)
            .unwrap();
        app.update_mechanical_generators();
        assert_eq!(app.get_orient(lamp.x, lamp.y, lamp.z) & 1, 0);
        app.relight_chunk_now((0, 0, 0));
        assert_eq!(app.get_torchlight(lamp.x, lamp.y, lamp.z), 0);
        assert_eq!(app.get_torchlight(lamp.x + 1, lamp.y, lamp.z), 0);
    }

    #[test]
    fn lamp_propagation_stops_at_unloaded_chunk_boundary() {
        let mut app = VoxelEngineApp::default();
        app.chunk_cache.insert((0, 0, 0), [0; 4096]);
        let lamp = BlockPos::new(15, 1, 1);
        app.set_block_at(lamp.x, lamp.y, lamp.z, ELECTRIC_LAMP_ID);
        app.apply_remote_lamp_state(lamp, true);
        app.relight_chunk_now((0, 0, 0));
        assert_eq!(app.get_torchlight(15, 1, 1), 15);
        assert_eq!(app.get_torchlight(14, 1, 1), 14);
        assert_eq!(app.get_torchlight(16, 1, 1), 0);
    }

    #[test]
    fn generator_without_electrical_demand_draws_no_load() {
        let mut app = VoxelEngineApp::default();
        app.chunk_cache.insert((0, 0, 0), [0; 4096]);
        app.activate_mechanical_chunk((0, 0, 0));
        let generator = BlockPos::new(1, 1, 1);
        app.set_block_at(
            generator.x,
            generator.y,
            generator.z,
            MECHANICAL_GENERATOR_ID,
        );
        app.mechanical_graph.rebuild_all();
        app.electrical_graph.rebuild_all();
        app.update_mechanical_generators();
        assert_eq!(app.mechanical_graph.node(generator).unwrap().consumed, 0.0);
    }

    #[test]
    fn electrical_predicate_matches_graph_nodes() {
        for id in [MECHANICAL_GENERATOR_ID, COPPER_CABLE_ID, ELECTRIC_LAMP_ID] {
            assert!(is_electrical_block(id));
            assert!(ElectricalNodeKind::from_block_id(id).is_some());
        }
    }
}
