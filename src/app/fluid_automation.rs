use std::collections::HashSet;

use super::VoxelEngineApp;
use crate::automation::mechanical::{BlockPos, Face};
use crate::blocks::{MECHANICAL_PUMP_ID, facing_offset, is_pipe};

const PIPE_REBUILD_BUDGET: usize = 256;
const PUMP_LOAD: f32 = 8.0;
const PUMP_MIN_RPM: f32 = 8.0;
const PUMP_CYCLE_SECONDS: f32 = 2.5;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum PumpError {
    None,
    NoWater,
    NoPipe,
    NoOutlet,
    Unpowered,
    Overloaded,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct PumpState {
    pub(crate) progress: f32,
    pub(crate) running: bool,
    pub(crate) rpm: f32,
    pub(crate) error: PumpError,
}

impl Default for PumpState {
    fn default() -> Self {
        Self {
            progress: 0.0,
            running: false,
            rpm: 0.0,
            error: PumpError::None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct PumpRoute {
    input: BlockPos,
    input_id: u32,
    outlet: BlockPos,
    outlet_id: u32,
}

impl VoxelEngineApp {
    pub(crate) fn sync_pipe_node_at(&mut self, pos: BlockPos) {
        let chunk = pos.chunk();
        if !self.chunk_cache.contains_key(&(chunk.x, chunk.y, chunk.z)) {
            self.pipe_graph.remove_pipe(pos);
            return;
        }
        if !self.pipe_graph.is_chunk_active(chunk) {
            self.pipe_graph.activate_chunk(chunk);
        }
        let block_id = self.get_block_at(pos.x, pos.y, pos.z);
        if is_pipe(block_id) {
            self.pipe_graph.upsert_pipe(pos);
        } else {
            self.pipe_graph.remove_pipe(pos);
        }
        if block_id == MECHANICAL_PUMP_ID {
            self.pump_states.entry(pos).or_default();
        } else {
            self.pump_states.remove(&pos);
        }
    }

    pub(crate) fn update_pipe_graph(&mut self) {
        self.pipe_graph.rebuild_with_budget(PIPE_REBUILD_BUDGET);
    }

    /// Runs loaded pumps only on the authoritative simulation. Pump progress is
    /// retained through power and water interruptions and frozen while unloaded.
    pub(crate) fn update_mechanical_pumps(&mut self, delta_time: f32) {
        if self.net.as_ref().is_some_and(|net| !net.is_host) {
            return;
        }
        let delta_time = if delta_time.is_finite() {
            delta_time.clamp(0.0, 0.05)
        } else {
            0.0
        };
        let positions: Vec<_> = self.pump_states.keys().copied().collect();

        for pos in positions {
            let chunk = pos.chunk();
            if !self.chunk_cache.contains_key(&(chunk.x, chunk.y, chunk.z)) {
                continue;
            }
            if self.get_block_at(pos.x, pos.y, pos.z) != MECHANICAL_PUMP_ID {
                self.pump_states.remove(&pos);
                continue;
            }

            let orient = self.get_orient(pos.x, pos.y, pos.z);
            let route = self.resolve_pump_route(pos, orient);
            let requested_load = if route.is_ok() { PUMP_LOAD } else { 0.0 };
            let load_update = self
                .mechanical_graph
                .set_consumer_load(pos, requested_load)
                .ok();
            let overloaded = load_update.is_some_and(|update| update.overloaded)
                || self
                    .mechanical_graph
                    .network_at(pos)
                    .is_some_and(|network| network.overloaded);
            let has_power = self
                .mechanical_graph
                .network_at(pos)
                .is_some_and(|network| network.produced > 0.01);
            let rpm = self
                .mechanical_graph
                .motion_at(pos)
                .map_or(0.0, |motion| motion.rpm);

            let mut state = self.pump_states.get(&pos).copied().unwrap_or_default();
            state.rpm = rpm;
            state.running = false;
            state.error = match route {
                Err(error) => error,
                Ok(_) if overloaded && has_power => PumpError::Overloaded,
                Ok(_) if rpm < PUMP_MIN_RPM => PumpError::Unpowered,
                Ok(_) => PumpError::None,
            };

            let mut completed_route = None;
            if let Ok(route) = route {
                if state.error == PumpError::None {
                    state.running = true;
                    let speed_scale = (rpm / 16.0).clamp(0.25, 1.5);
                    state.progress += delta_time * speed_scale / PUMP_CYCLE_SECONDS;
                    if state.progress >= 1.0 {
                        state.progress -= 1.0;
                        completed_route = Some(route);
                    }
                }
            }
            self.pump_states.insert(pos, state);

            if let Some(route) = completed_route {
                self.complete_pump_cycle(route);
                self.play_automation_event_near(pos, crate::audio::AutomationSoundEvent::PumpCycle);
            }
        }
    }

    fn resolve_pump_route(&self, pump: BlockPos, orient: u32) -> Result<PumpRoute, PumpError> {
        let (dx, dy, dz) = facing_offset(orient);
        let input = BlockPos::new(pump.x - dx, pump.y - dy, pump.z - dz);
        let input_id = self.loaded_block_id(input).ok_or(PumpError::NoWater)?;
        if input_id != 6 && !(100..=106).contains(&input_id) {
            return Err(PumpError::NoWater);
        }

        let pipe = BlockPos::new(pump.x + dx, pump.y + dy, pump.z + dz);
        if !self.pipe_graph.contains_pipe(pipe) {
            return Err(PumpError::NoPipe);
        }
        let network = self.pipe_graph.network_at(pipe).ok_or(PumpError::NoPipe)?;
        let members: HashSet<_> = network.members.iter().copied().collect();
        let mut candidates: Vec<_> = network
            .members
            .iter()
            .copied()
            .map(|member| {
                let pipe_neighbors = Face::ALL
                    .iter()
                    .filter(|face| members.contains(&member.adjacent(**face)))
                    .count();
                let distance = (member.x - pump.x).abs()
                    + (member.y - pump.y).abs()
                    + (member.z - pump.z).abs();
                (pipe_neighbors <= 1, distance, member)
            })
            .collect();
        candidates.sort_by(|left, right| {
            right
                .0
                .cmp(&left.0)
                .then_with(|| right.1.cmp(&left.1))
                .then_with(|| left.2.cmp(&right.2))
        });

        for (_, _, member) in candidates {
            for face in Face::ALL {
                let outlet = member.adjacent(face);
                if outlet == pump || members.contains(&outlet) {
                    continue;
                }
                let Some(outlet_id) = self.loaded_block_id(outlet) else {
                    continue;
                };
                if matches!(outlet_id, 0 | 90) {
                    return Ok(PumpRoute {
                        input,
                        input_id,
                        outlet,
                        outlet_id,
                    });
                }
            }
        }
        Err(PumpError::NoOutlet)
    }

    fn complete_pump_cycle(&mut self, route: PumpRoute) {
        let input_id = self.get_block_at(route.input.x, route.input.y, route.input.z);
        if input_id != 6 && !(100..=106).contains(&input_id) {
            return;
        }
        self.set_block(route.input.x, route.input.y, route.input.z, 0);
        self.player_block_edit(route.input.x, route.input.y, route.input.z, 0);

        if route.outlet_id == 90
            && self.get_block_at(route.outlet.x, route.outlet.y, route.outlet.z) == 90
        {
            let orient = self.get_orient(route.outlet.x, route.outlet.y, route.outlet.z) | 1;
            self.set_orient(route.outlet.x, route.outlet.y, route.outlet.z, orient);
            self.player_block_edit(
                route.outlet.x,
                route.outlet.y,
                route.outlet.z,
                90 | (orient << 28),
            );
        } else if self.get_block_at(route.outlet.x, route.outlet.y, route.outlet.z) == 0 {
            self.set_block(
                route.outlet.x,
                route.outlet.y,
                route.outlet.z,
                route.input_id,
            );
            self.player_block_edit(
                route.outlet.x,
                route.outlet.y,
                route.outlet.z,
                route.input_id,
            );
        }
        self.queue_surrounding_blocks(route.input.x, route.input.y, route.input.z);
        self.queue_surrounding_blocks(route.outlet.x, route.outlet.y, route.outlet.z);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::automation::mechanical::{
        Axis, ChunkPos, MechanicalNode, MechanicalPorts, MechanicalRole,
    };
    use crate::blocks::{MECHANICAL_PUMP_ID, PIPE_ID};

    fn powered_pump_app() -> (VoxelEngineApp, BlockPos) {
        let mut app = VoxelEngineApp::default();
        app.chunk_cache.insert((0, 0, 0), [0; 4096]);
        app.activate_mechanical_chunk((0, 0, 0));
        let source = BlockPos::new(1, 1, 0);
        let pump = BlockPos::new(1, 1, 1);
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
        app.set_block_at(pump.x, pump.y, pump.z, MECHANICAL_PUMP_ID);
        app.set_orient(pump.x, pump.y, pump.z, 0);
        app.set_block_at(1, 0, 1, 6);
        app.set_block_at(1, 2, 1, PIPE_ID);
        app.set_block_at(1, 3, 1, PIPE_ID);
        app.mechanical_graph.rebuild_all();
        app.pipe_graph.rebuild_all();
        (app, pump)
    }

    #[test]
    fn powered_pump_consumes_water_and_outputs_at_pipe_endpoint() {
        let (mut app, pump) = powered_pump_app();
        for _ in 0..80 {
            app.update_mechanical_pumps(0.05);
        }
        assert_eq!(app.get_block_at(1, 0, 1), 0);
        assert_eq!(app.get_block_at(0, 3, 1), 6);
        assert!(app.pump_states[&pump].progress < 1.0);
    }

    #[test]
    fn pump_preserves_progress_when_power_is_cut() {
        let (mut app, pump) = powered_pump_app();
        app.update_mechanical_pumps(0.05);
        let progress = app.pump_states[&pump].progress;
        app.mechanical_graph
            .set_source_output(BlockPos::new(1, 1, 0), 0.0, 0.0, 0)
            .unwrap();
        app.update_mechanical_pumps(0.05);
        assert_eq!(app.pump_states[&pump].progress, progress);
        assert_eq!(app.pump_states[&pump].error, PumpError::Unpowered);
    }

    #[test]
    fn unloaded_pump_is_frozen() {
        let (mut app, pump) = powered_pump_app();
        app.update_mechanical_pumps(0.05);
        let state = app.pump_states[&pump];
        app.chunk_cache.remove(&(0, 0, 0));
        app.update_mechanical_pumps(0.05);
        assert_eq!(app.pump_states[&pump].progress, state.progress);
    }

    #[test]
    fn active_pipe_chunk_is_registered_with_world_chunk() {
        let mut app = VoxelEngineApp::default();
        app.chunk_cache.insert((0, 0, 0), [0; 4096]);
        app.activate_mechanical_chunk((0, 0, 0));
        assert!(app.pipe_graph.is_chunk_active(ChunkPos::new(0, 0, 0)));
    }
}
