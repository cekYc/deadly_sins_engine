use super::VoxelEngineApp;
use crate::automation::electrical::ElectricalNodeKind;
use crate::automation::mechanical::{Axis, BlockPos, ChunkPos};
use crate::automation::sources::{
    SourceOutput, WindEnvironment, deterministic_wind, evaluate_water_wheel, evaluate_windmill,
    inspect_owned_windmill,
};
use crate::blocks::{
    MECHANICAL_PUMP_ID, PIPE_ID, WATER_WHEEL_ID, WINDMILL_BLADE_ID, WINDMILL_HUB_ID,
    has_mechanical_node,
};

const MECHANICAL_REBUILD_BUDGET: usize = 256;
const SOURCE_UPDATE_INTERVAL: f32 = 0.10;
const SOURCE_RESPONSE_SECONDS: f32 = 0.70;
const WIND_OPENNESS_REFRESH_SECONDS: f32 = 2.0;
const WIND_OPENNESS_RADIUS: i32 = 6;

#[derive(Clone, Copy, Debug)]
pub(crate) struct MechanicalSourceState {
    pub(crate) block_id: u32,
    pub(crate) axis: Axis,
    pub(crate) current: SourceOutput,
    target: SourceOutput,
    pub(crate) structure_mask: u8,
    openness: f32,
    environment_dirty: bool,
    refresh_left: f32,
}

impl MechanicalSourceState {
    fn new(block_id: u32, axis: Axis) -> Self {
        Self {
            block_id,
            axis,
            current: SourceOutput::OFF,
            target: SourceOutput::OFF,
            structure_mask: 0,
            openness: 0.0,
            environment_dirty: true,
            refresh_left: 0.0,
        }
    }
}

impl VoxelEngineApp {
    pub(crate) fn play_automation_event_near(
        &self,
        pos: BlockPos,
        event: crate::audio::AutomationSoundEvent,
    ) {
        let Some(player) = self.camera_pos else {
            return;
        };
        let dx = player.x - (pos.x as f32 + 0.5);
        let dy = player.y - (pos.y as f32 + 0.5);
        let dz = player.z - (pos.z as f32 + 0.5);
        if dx * dx + dy * dy + dz * dz <= 32.0 * 32.0 {
            if let Some(audio) = &self.audio_engine {
                audio.play_automation_event(event);
            }
        }
    }

    /// Activates a loaded chunk and derives its mechanical nodes from block data.
    pub(crate) fn activate_mechanical_chunk(&mut self, coords: (i32, i32, i32)) {
        let Some(data) = self.chunk_cache.get(&coords) else {
            return;
        };

        let chunk = ChunkPos::from(coords);
        self.mechanical_graph.activate_chunk(chunk);
        self.pipe_graph.activate_chunk(chunk);
        self.electrical_graph.activate_chunk(chunk);

        let mut nodes = Vec::new();
        let mut sources = Vec::new();
        let mut blades = Vec::new();
        let mut pipes = Vec::new();
        let mut pumps = Vec::new();
        let mut electrical_nodes = Vec::new();
        for local_z in 0..16 {
            for local_y in 0..16 {
                for local_x in 0..16 {
                    let index = (local_z * 256) + (local_y * 16) + local_x;
                    let block = data[index as usize];
                    let block_id = block & 0xFF;
                    let pos = BlockPos::new(
                        coords.0 * 16 + local_x,
                        coords.1 * 16 + local_y,
                        coords.2 * 16 + local_z,
                    );
                    let orient = (block >> 28) & 0xF;
                    if has_mechanical_node(block_id) {
                        nodes.push((pos, block_id, orient));
                    }
                    if matches!(block_id, WATER_WHEEL_ID | WINDMILL_HUB_ID) {
                        sources.push((pos, block_id, orient));
                    } else if block_id == WINDMILL_BLADE_ID {
                        blades.push(pos);
                    }
                    if block_id == PIPE_ID {
                        pipes.push(pos);
                    } else if block_id == MECHANICAL_PUMP_ID {
                        pumps.push(pos);
                    }
                    if let Some(kind) = ElectricalNodeKind::from_block_id(block_id) {
                        electrical_nodes.push((pos, kind, orient));
                    }
                }
            }
        }

        for (pos, block_id, orient) in nodes {
            if self
                .mechanical_graph
                .register_node(pos, block_id, orient)
                .is_err()
            {
                self.mechanical_graph.remove_node(pos);
            }
            self.ensure_machine_at(pos, block_id);
        }
        if !sources.is_empty() {
            let source_positions = self.mechanical_source_chunks.entry(chunk).or_default();
            for (pos, block_id, orient) in sources {
                let Some(axis) = Axis::from_orient(orient) else {
                    continue;
                };
                source_positions.insert(pos);
                self.mechanical_source_states
                    .entry(pos)
                    .and_modify(|state| {
                        if state.block_id != block_id || state.axis != axis {
                            *state = MechanicalSourceState::new(block_id, axis);
                        }
                    })
                    .or_insert_with(|| MechanicalSourceState::new(block_id, axis));
            }
        }
        if !blades.is_empty() {
            self.wind_blade_chunks
                .entry(chunk)
                .or_default()
                .extend(blades);
        }
        for pos in pipes {
            self.pipe_graph.upsert_pipe(pos);
        }
        for pos in pumps {
            self.pump_states.entry(pos).or_default();
        }
        for (pos, kind, orient) in electrical_nodes {
            self.electrical_graph.upsert_node(pos, kind);
            if kind == ElectricalNodeKind::Lamp {
                self.restore_loaded_lamp_light(pos, orient & 1 == 1);
            }
        }
    }

    /// Removes all derived mechanical nodes owned by an unloaded chunk.
    pub(crate) fn deactivate_mechanical_chunk(&mut self, coords: (i32, i32, i32)) {
        let chunk = ChunkPos::from(coords);
        if let Some(sources) = self.mechanical_source_chunks.remove(&chunk) {
            for pos in sources {
                self.mechanical_source_states.remove(&pos);
                self.mechanical_phases.remove(&pos);
            }
        }
        self.wind_blade_chunks.remove(&chunk);
        self.clear_lamp_lights_in_chunk(chunk);
        self.mechanical_graph.deactivate_chunk(chunk);
        self.pipe_graph.deactivate_chunk(chunk);
        self.electrical_graph.deactivate_chunk(chunk);
    }

    /// Synchronizes one loaded block after its ID or orientation changes.
    pub(crate) fn sync_mechanical_node_at(&mut self, x: i32, y: i32, z: i32) {
        let coords = (x.div_euclid(16), y.div_euclid(16), z.div_euclid(16));
        if !self.chunk_cache.contains_key(&coords) {
            let pos = BlockPos::new(x, y, z);
            self.remove_mechanical_source_index(pos);
            self.mechanical_graph.remove_node(pos);
            return;
        }

        let chunk = ChunkPos::from(coords);
        if !self.mechanical_graph.is_chunk_active(chunk) {
            self.activate_mechanical_chunk(coords);
        }

        let pos = BlockPos::new(x, y, z);
        let block_id = self.get_block_at(x, y, z);
        if self
            .remote_automation
            .get(&pos)
            .is_some_and(|remote| remote.snapshot.block_id != block_id)
        {
            self.remote_automation.remove(&pos);
        }
        let orient = self.get_orient(x, y, z);
        self.remove_mechanical_source_index(pos);
        if matches!(block_id, WATER_WHEEL_ID | WINDMILL_HUB_ID) {
            if let Some(axis) = Axis::from_orient(orient) {
                self.mechanical_source_chunks
                    .entry(chunk)
                    .or_default()
                    .insert(pos);
                self.mechanical_source_states
                    .insert(pos, MechanicalSourceState::new(block_id, axis));
            }
        } else if block_id == WINDMILL_BLADE_ID {
            self.wind_blade_chunks.entry(chunk).or_default().insert(pos);
        }

        if has_mechanical_node(block_id) {
            if self
                .mechanical_graph
                .upsert_node(pos, block_id, orient)
                .is_err()
            {
                self.mechanical_graph.remove_node(pos);
            }
        } else {
            self.mechanical_graph.remove_node(pos);
        }
        self.sync_machine_at(pos, block_id);
        self.mark_mechanical_sources_near(pos);
    }

    fn remove_mechanical_source_index(&mut self, pos: BlockPos) {
        let chunk = pos.chunk();
        if let Some(positions) = self.mechanical_source_chunks.get_mut(&chunk) {
            positions.remove(&pos);
            if positions.is_empty() {
                self.mechanical_source_chunks.remove(&chunk);
            }
        }
        if let Some(positions) = self.wind_blade_chunks.get_mut(&chunk) {
            positions.remove(&pos);
            if positions.is_empty() {
                self.wind_blade_chunks.remove(&chunk);
            }
        }
        self.mechanical_source_states.remove(&pos);
    }

    /// Invalidates only cached environment samples near a world edit.
    pub(crate) fn mark_mechanical_sources_near(&mut self, changed: BlockPos) {
        for (&pos, state) in &mut self.mechanical_source_states {
            if (pos.x - changed.x).abs() <= WIND_OPENNESS_RADIUS
                && (pos.y - changed.y).abs() <= WIND_OPENNESS_RADIUS
                && (pos.z - changed.z).abs() <= WIND_OPENNESS_RADIUS
            {
                state.environment_dirty = true;
                state.refresh_left = 0.0;
            }
        }
        self.sync_pipe_node_at(changed);
        self.sync_electrical_node_at(changed);
    }

    /// Samples loaded water/wind at 10 Hz on the authoritative simulation.
    pub(crate) fn update_mechanical_sources(&mut self, delta_time: f32) {
        if self.net.as_ref().is_some_and(|net| !net.is_host) {
            return;
        }
        let delta_time = if delta_time.is_finite() {
            delta_time.clamp(0.0, 0.25)
        } else {
            0.0
        };
        self.mechanical_source_timer += delta_time;
        if self.mechanical_source_timer < SOURCE_UPDATE_INTERVAL {
            return;
        }
        let step = self.mechanical_source_timer.min(0.5);
        self.mechanical_source_timer = 0.0;
        let world_seconds = (self.day_count as f32 + self.day_time) * 1800.0;
        let wind = deterministic_wind(self.world_seed, world_seconds);
        let positions: Vec<_> = self.mechanical_source_states.keys().copied().collect();

        let mut start_sounds = Vec::new();
        for pos in positions {
            let Some(mut state) = self.mechanical_source_states.get(&pos).copied() else {
                continue;
            };
            let was_running = state.current.produced > 0.01;
            state.refresh_left -= step;
            state.target = if state.block_id == WATER_WHEEL_ID {
                evaluate_water_wheel(pos, state.axis, &|sample| self.loaded_block_id(sample)).output
            } else {
                let structure = inspect_owned_windmill(pos, state.axis, &|sample| {
                    self.loaded_block_and_orient(sample)
                });
                state.structure_mask = structure.mask;
                if state.environment_dirty || state.refresh_left <= 0.0 {
                    state.openness = self.calculate_wind_openness(pos);
                    state.environment_dirty = false;
                    state.refresh_left = WIND_OPENNESS_REFRESH_SECONDS;
                }
                evaluate_windmill(
                    structure,
                    wind,
                    WindEnvironment {
                        biome: crate::world::terrain::map_color(
                            self.world_seed,
                            pos.x.div_euclid(16),
                            pos.y.div_euclid(16),
                        ),
                        height: pos.z,
                        openness: state.openness,
                    },
                )
            };
            state.current = smooth_source_output(state.current, state.target, step);
            if !was_running && state.current.produced > 0.01 {
                start_sounds.push(pos);
            }
            let _ = self.mechanical_graph.set_source_output(
                pos,
                state.current.produced,
                state.current.rpm,
                state.current.direction,
            );
            self.mechanical_source_states.insert(pos, state);
        }
        for pos in start_sounds {
            self.play_automation_event_near(
                pos,
                crate::audio::AutomationSoundEvent::MechanicalStart,
            );
        }
    }

    pub(crate) fn loaded_block_id(&self, pos: BlockPos) -> Option<u32> {
        self.loaded_block_word(pos).map(|word| word & 0xFF)
    }

    fn loaded_block_word(&self, pos: BlockPos) -> Option<u32> {
        let chunk = pos.chunk();
        let data = self.chunk_cache.get(&(chunk.x, chunk.y, chunk.z))?;
        let local_x = pos.x.rem_euclid(16);
        let local_y = pos.y.rem_euclid(16);
        let local_z = pos.z.rem_euclid(16);
        Some(data[(local_z * 256 + local_y * 16 + local_x) as usize])
    }

    pub(crate) fn loaded_block_and_orient(&self, pos: BlockPos) -> Option<(u32, u32)> {
        self.loaded_block_word(pos)
            .map(|word| (word & 0xFF, (word >> 28) & 0xF))
    }

    fn calculate_wind_openness(&self, pos: BlockPos) -> f32 {
        let mut open = 0_u32;
        let mut total = 0_u32;
        for face in crate::automation::mechanical::Face::ALL {
            for distance in 1..=WIND_OPENNESS_RADIUS {
                let (dx, dy, dz) = face.offset();
                let sample = BlockPos::new(
                    pos.x + dx * distance,
                    pos.y + dy * distance,
                    pos.z + dz * distance,
                );
                total += 1;
                let Some(block_id) = self.loaded_block_id(sample) else {
                    continue;
                };
                if block_id == 0
                    || block_id == 6
                    || (100..=106).contains(&block_id)
                    || crate::blocks::def(block_id).transparent
                {
                    open += 1;
                } else {
                    break;
                }
            }
        }
        if total == 0 {
            0.0
        } else {
            open as f32 / total as f32
        }
    }

    /// Advances event-driven topology work without allowing one frame to scan
    /// more than a fixed number of mechanical nodes.
    pub(crate) fn update_mechanical_graph(&mut self) {
        self.mechanical_graph
            .rebuild_with_budget(MECHANICAL_REBUILD_BUDGET);
    }

    /// Integrates visual phase from frame delta so RPM changes never jump to a
    /// different angle merely because the application has been running longer.
    pub(crate) fn advance_mechanical_animation(&mut self, delta_time: f32) {
        let delta_time = if delta_time.is_finite() {
            delta_time.clamp(0.0, 0.05)
        } else {
            0.0
        };
        self.mechanical_phases
            .retain(|pos, _| self.mechanical_graph.node(*pos).is_some());
        let camera = self.camera_pos;
        let cull_distance_sq = super::mechanical_render::DEFAULT_SHAFT_CULL_DISTANCE.powi(2);
        let visible = |pos: BlockPos| {
            camera.map_or(true, |camera| {
                let dx = camera.x - (pos.x as f32 + 0.5);
                let dy = camera.y - (pos.y as f32 + 0.5);
                let dz = camera.z - (pos.z as f32 + 0.5);
                dx * dx + dy * dy + dz * dz <= cull_distance_sq
            })
        };
        let remote_client = self.net.as_ref().is_some_and(|net| !net.is_host);
        if remote_client {
            let alpha = 1.0 - (-delta_time * 8.0).exp();
            for (pos, remote) in &mut self.remote_automation {
                if !visible(*pos) {
                    continue;
                }
                let target_rpm = if remote.snapshot.running {
                    remote.snapshot.rpm.max(0.0)
                } else {
                    0.0
                };
                remote.current_rpm += (target_rpm - remote.current_rpm) * alpha;
            }
        }
        let graph = &self.mechanical_graph;
        let phases = &mut self.mechanical_phases;
        if remote_client {
            let remote = &self.remote_automation;
            for (pos, _) in graph.nodes().filter(|(pos, _)| visible(*pos)) {
                let (rpm, direction) = remote.get(&pos).map_or((0.0, 0), |state| {
                    (state.current_rpm, state.snapshot.direction.signum())
                });
                advance_animation_phase(
                    phases.entry(pos).or_insert(0.0),
                    rpm,
                    direction,
                    delta_time,
                );
            }
        } else {
            let machines = &self.mechanical_machines;
            for (pos, _) in graph.nodes().filter(|(pos, _)| visible(*pos)) {
                let (mut rpm, direction) = graph
                    .motion_at(pos)
                    .map_or((0.0, 0), |motion| (motion.rpm, motion.direction));
                if let Some(machine) = machines.get(&pos) {
                    rpm = if machine.running { machine.rpm } else { 0.0 };
                }
                advance_animation_phase(
                    phases.entry(pos).or_insert(0.0),
                    rpm,
                    direction,
                    delta_time,
                );
            }
        }
    }
}

fn advance_animation_phase(phase: &mut f32, rpm: f32, direction: i8, delta_time: f32) {
    *phase = (*phase + direction as f32 * rpm * (std::f32::consts::TAU / 60.0) * delta_time)
        .rem_euclid(std::f32::consts::TAU);
}

fn smooth_source_output(
    current: SourceOutput,
    target: SourceOutput,
    delta_time: f32,
) -> SourceOutput {
    let alpha = 1.0 - (-delta_time / SOURCE_RESPONSE_SECONDS).exp();
    let signed_current_power = current.produced * f32::from(current.direction);
    let signed_target_power = target.produced * f32::from(target.direction);
    let signed_current_rpm = current.rpm * f32::from(current.direction);
    let signed_target_rpm = target.rpm * f32::from(target.direction);
    let signed_power = signed_current_power + (signed_target_power - signed_current_power) * alpha;
    let signed_rpm = signed_current_rpm + (signed_target_rpm - signed_current_rpm) * alpha;
    if signed_power.abs() <= 0.01 || signed_rpm.abs() <= 0.01 {
        SourceOutput::OFF
    } else {
        SourceOutput {
            produced: signed_power.abs(),
            rpm: signed_rpm.abs(),
            direction: signed_rpm.signum() as i8,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::automation::mechanical::{Axis, MechanicalNode, MechanicalPorts, MechanicalRole};
    use crate::blocks::{WATER_WHEEL_ID, WOODEN_SHAFT_ID};

    #[test]
    fn chunk_scan_and_block_edits_keep_graph_in_sync() {
        let mut app = VoxelEngineApp::default();
        let coords = (-1, 0, 0);
        app.chunk_cache.insert(coords, [0; 4096]);

        app.set_block_at(-1, 2, 3, WOODEN_SHAFT_ID);
        app.set_orient(-1, 2, 3, 1);
        app.update_mechanical_graph();

        let pos = BlockPos::new(-1, 2, 3);
        assert!(app.mechanical_graph.node(pos).is_some());
        assert!(app.mechanical_graph.network_at(pos).is_some());

        app.set_block_at(-1, 2, 3, 0);
        app.update_mechanical_graph();
        assert!(app.mechanical_graph.node(pos).is_none());

        app.unload_chunk_data(coords);
        assert!(!app.mechanical_graph.is_chunk_active(ChunkPos::from(coords)));
    }

    #[test]
    fn animation_phase_integrates_across_rpm_changes() {
        let mut app = VoxelEngineApp::default();
        app.mechanical_graph.activate_chunk(ChunkPos::new(0, 0, 0));
        let source_pos = BlockPos::new(0, 0, 0);
        let shaft_pos = BlockPos::new(1, 0, 0);
        let source = |rpm| {
            MechanicalNode::custom(
                200,
                Axis::X,
                MechanicalRole::PowerSource,
                MechanicalPorts::axial(Axis::X),
                f32::MAX,
            )
            .with_source(16.0, rpm, 1)
        };
        app.mechanical_graph
            .upsert_component(source_pos, source(60.0))
            .unwrap();
        app.mechanical_graph
            .upsert_node(shaft_pos, WOODEN_SHAFT_ID, Axis::X.orient())
            .unwrap();
        app.mechanical_graph.rebuild_all();
        app.advance_mechanical_animation(0.05);
        let first = app.mechanical_phases[&shaft_pos];

        app.mechanical_graph
            .upsert_component(source_pos, source(30.0))
            .unwrap();
        app.mechanical_graph.rebuild_all();
        app.advance_mechanical_animation(0.05);
        let second = app.mechanical_phases[&shaft_pos];

        assert!(first > 0.0);
        assert!(second > first);
        assert!((second - first - std::f32::consts::TAU * 0.025).abs() < 0.000_1);
    }

    #[test]
    fn falling_water_publishes_power_without_rebuilding_topology() {
        let mut app = VoxelEngineApp::default();
        app.chunk_cache.insert((0, 0, 0), [0; 4096]);
        let wheel = BlockPos::new(5, 5, 5);
        app.set_block_at(wheel.x, wheel.y, wheel.z, WATER_WHEEL_ID);
        app.set_orient(wheel.x, wheel.y, wheel.z, Axis::X.orient());
        app.set_block_at(5, 6, 5, 103);
        app.set_block_at(5, 6, 6, 6);
        app.update_mechanical_graph();
        let network_id = app.mechanical_graph.network_id_at(wheel).unwrap();

        app.update_mechanical_sources(SOURCE_UPDATE_INTERVAL);

        let state = app.mechanical_source_states.get(&wheel).unwrap();
        assert!(state.current.produced > 0.0);
        assert_eq!(app.mechanical_graph.network_id_at(wheel), Some(network_id));
        assert!(app.mechanical_graph.network(network_id).unwrap().produced > 0.0);
        assert!(!app.mechanical_graph.has_pending_rebuild());
    }
}
