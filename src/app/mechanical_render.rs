//! Dynamic batched geometry for shafts and gears.
//!
//! `MechanicalGraph` intentionally does not expose its node map as a flat
//! iterator. The app can cheaply walk completed network members, resolve their
//! nodes, and pass the resulting compact slice to
//! [`build_mechanical_mesh_from_inputs`].

use std::f32::consts::TAU;

use crate::automation::mechanical::{Axis, BlockPos};
use crate::automation::sources::{blade_owner, windmill_plane_faces};
use crate::blocks::{
    COPPER_CABLE_ID, IRON_GEAR_ID, IRON_SHAFT_ID, LARGE_WOODEN_GEAR_ID, MECHANICAL_CRUSHER_ID,
    MECHANICAL_SAW_ID, SMALL_WOODEN_GEAR_ID, WATER_WHEEL_ID, WINDMILL_BLADE_ID, WINDMILL_HUB_ID,
    def, is_gear, is_shaft,
};
use crate::vulkan::types::Vertex;

use super::VoxelEngineApp;

pub(crate) const DEFAULT_SHAFT_CULL_DISTANCE: f32 = 64.0;
pub(crate) const MAX_SHAFT_VERTICES: usize = 65_536;
pub(crate) const MAX_SHAFT_INDICES: usize = 98_304;

const SHAFT_HALF_LENGTH: f32 = 0.50;
const WOODEN_SHAFT_RADIUS: f32 = 0.17;
const IRON_SHAFT_RADIUS: f32 = 0.14;
const VERTICES_PER_SHAFT: usize = 24;
const INDICES_PER_SHAFT: usize = 36;
const GEAR_PROFILE_STEPS_PER_TOOTH: usize = 3;
const GEAR_HUB_SEGMENTS: usize = 8;
const VERTICES_PER_GEAR_PROFILE_STEP: usize = 12;
const INDICES_PER_GEAR_PROFILE_STEP: usize = 18;
const VERTICES_PER_GEAR_HUB_SEGMENT: usize = 10;
const INDICES_PER_GEAR_HUB_SEGMENT: usize = 12;
const VERTICES_PER_BOX: usize = 24;
const INDICES_PER_BOX: usize = 36;
const WATER_WHEEL_PADDLES: usize = 8;
const WORK_PARTICLE_COUNT: usize = 2;

#[derive(Clone, Copy, Debug)]
struct GearSpec {
    teeth: usize,
    root_radius: f32,
    tip_radius: f32,
    half_thickness: f32,
    hub_radius: f32,
    hub_half_length: f32,
}

impl GearSpec {
    const fn profile_steps(self) -> usize {
        self.teeth * GEAR_PROFILE_STEPS_PER_TOOTH
    }

    const fn vertex_count(self) -> usize {
        self.profile_steps() * VERTICES_PER_GEAR_PROFILE_STEP
            + GEAR_HUB_SEGMENTS * VERTICES_PER_GEAR_HUB_SEGMENT
    }

    const fn index_count(self) -> usize {
        self.profile_steps() * INDICES_PER_GEAR_PROFILE_STEP
            + GEAR_HUB_SEGMENTS * INDICES_PER_GEAR_HUB_SEGMENT
    }
}

const SMALL_WOOD_GEAR_SPEC: GearSpec = GearSpec {
    teeth: 16,
    root_radius: 0.34,
    tip_radius: 0.50,
    half_thickness: 0.09,
    hub_radius: 0.15,
    hub_half_length: 0.50,
};
const LARGE_WOOD_GEAR_SPEC: GearSpec = GearSpec {
    teeth: 32,
    root_radius: 0.40,
    tip_radius: 0.50,
    half_thickness: 0.12,
    hub_radius: 0.17,
    hub_half_length: 0.50,
};
const IRON_GEAR_SPEC: GearSpec = GearSpec {
    teeth: 16,
    root_radius: 0.36,
    tip_radius: 0.50,
    half_thickness: 0.11,
    hub_radius: 0.14,
    hub_half_length: 0.50,
};

/// Render-only snapshot of one loaded shaft or gear.
///
/// `phase_radians` is a stable per-network or per-shaft offset. The mesh
/// builder advances it with `rpm`, `direction`, and the animation time supplied
/// in [`ShaftMeshConfig`].
#[derive(Clone, Copy, Debug)]
pub(crate) struct ShaftRenderInput {
    pub pos: BlockPos,
    pub block_id: u32,
    pub axis: Axis,
    pub rpm: f32,
    pub direction: i8,
    pub phase_radians: f32,
    pub sunlight: f32,
    pub torchlight: f32,
    pub structure_mask: u8,
    pub connection_mask: u8,
}

impl ShaftRenderInput {
    pub(crate) fn new(pos: BlockPos, block_id: u32, axis: Axis) -> Self {
        Self {
            pos,
            block_id,
            axis,
            rpm: 0.0,
            direction: 0,
            phase_radians: 0.0,
            sunlight: 15.0,
            torchlight: 0.0,
            structure_mask: 0,
            connection_mask: 0,
        }
    }

    pub(crate) fn with_network_motion(
        mut self,
        rpm: f32,
        direction: i8,
        phase_radians: f32,
    ) -> Self {
        self.rpm = rpm;
        self.direction = direction.signum();
        self.phase_radians = phase_radians;
        self
    }

    pub(crate) fn with_light(mut self, sunlight: f32, torchlight: f32) -> Self {
        self.sunlight = sunlight;
        self.torchlight = torchlight;
        self
    }

    pub(crate) fn with_structure_mask(mut self, structure_mask: u8) -> Self {
        self.structure_mask = structure_mask & 0xF;
        self
    }

    pub(crate) fn with_connection_mask(mut self, connection_mask: u8) -> Self {
        self.connection_mask = connection_mask & 0x3F;
        self
    }
}

/// Per-frame controls and hard upload limits for the shared dynamic batch.
#[derive(Clone, Copy, Debug)]
pub(crate) struct ShaftMeshConfig {
    pub camera_pos: [f32; 3],
    pub cull_distance: f32,
    pub animation_seconds: f32,
    pub max_vertices: usize,
    pub max_indices: usize,
}

impl ShaftMeshConfig {
    pub(crate) fn for_camera(camera_pos: [f32; 3], animation_seconds: f32) -> Self {
        Self {
            camera_pos,
            animation_seconds,
            ..Self::default()
        }
    }
}

impl Default for ShaftMeshConfig {
    fn default() -> Self {
        Self {
            camera_pos: [0.0; 3],
            cull_distance: DEFAULT_SHAFT_CULL_DISTANCE,
            animation_seconds: 0.0,
            max_vertices: MAX_SHAFT_VERTICES,
            max_indices: MAX_SHAFT_INDICES,
        }
    }
}

/// Builds all visible shafts and gears into one CPU-side vertex/index batch.
///
/// Invalid block IDs are ignored. Once either upload budget cannot fit one
/// complete component, construction stops without leaving partial geometry.
pub(crate) fn build_mechanical_mesh_from_inputs(
    components: &[ShaftRenderInput],
    config: ShaftMeshConfig,
) -> (Vec<Vertex>, Vec<u32>) {
    let max_vertices = config.max_vertices.min(u32::MAX as usize);
    let max_indices = config.max_indices;
    let estimated_vertices = components
        .iter()
        .filter_map(component_geometry_budget)
        .fold(0usize, |total, (vertices, _)| {
            total.saturating_add(vertices)
        })
        .min(max_vertices);
    let estimated_indices = components
        .iter()
        .filter_map(component_geometry_budget)
        .fold(0usize, |total, (_, indices)| total.saturating_add(indices))
        .min(max_indices);
    let mut vertices = Vec::with_capacity(estimated_vertices);
    let mut indices = Vec::with_capacity(estimated_indices);
    let cull_distance = finite_or(config.cull_distance, 0.0).max(0.0);
    let cull_distance_sq = cull_distance * cull_distance;

    let mut visible: Vec<_> = components
        .iter()
        .filter_map(|component| {
            let budget = component_geometry_budget(component)?;
            let distance_sq = distance_sq(component.pos, config.camera_pos);
            (distance_sq <= cull_distance_sq).then_some((distance_sq, component, budget))
        })
        .collect();
    visible.sort_unstable_by(|left, right| left.0.total_cmp(&right.0));

    for (_, component, (required_vertices, required_indices)) in visible {
        if vertices.len() + required_vertices > max_vertices
            || indices.len() + required_indices > max_indices
        {
            continue;
        }

        let vertex_start = vertices.len();
        let index_start = indices.len();
        append_mechanical_component(
            &mut vertices,
            &mut indices,
            *component,
            config.animation_seconds,
        );
        debug_assert_eq!(vertices.len() - vertex_start, required_vertices);
        debug_assert_eq!(indices.len() - index_start, required_indices);
    }

    (vertices, indices)
}

/// Compatibility entry point retained for the Phase 1 shaft tests and callers.
#[cfg(test)]
pub(crate) fn build_shaft_mesh(
    shafts: &[ShaftRenderInput],
    config: ShaftMeshConfig,
) -> (Vec<Vertex>, Vec<u32>) {
    build_mechanical_mesh_from_inputs(shafts, config)
}

impl VoxelEngineApp {
    /// Captures loaded mechanical state and builds it into one dynamic batch.
    pub(crate) fn build_mechanical_mesh(
        &self,
        camera_pos: [f32; 3],
        max_vertices: usize,
        max_indices: usize,
    ) -> (Vec<Vertex>, Vec<u32>) {
        let remote_client = self.net.as_ref().is_some_and(|net| !net.is_host);
        let mut components: Vec<_> =
            self.mechanical_graph
                .nodes()
                .filter_map(|(pos, node)| {
                    let block_id = node.kind.block_id();
                    if !is_shaft(block_id)
                        && !is_gear(block_id)
                        && !matches!(
                            block_id,
                            WATER_WHEEL_ID
                                | WINDMILL_HUB_ID
                                | MECHANICAL_CRUSHER_ID
                                | MECHANICAL_SAW_ID
                        )
                    {
                        return None;
                    }
                    if distance_sq(pos, camera_pos)
                        > DEFAULT_SHAFT_CULL_DISTANCE * DEFAULT_SHAFT_CULL_DISTANCE
                    {
                        return None;
                    }
                    let phase = self.mechanical_phases.get(&pos).copied().unwrap_or(0.0);
                    let (rpm, direction) = if remote_client {
                        self.remote_automation.get(&pos).map_or((0.0, 0), |state| {
                            (state.current_rpm, state.snapshot.direction.signum())
                        })
                    } else {
                        let (network_rpm, direction) = self
                            .mechanical_graph
                            .motion_at(pos)
                            .map_or((0.0, 0), |motion| (motion.rpm, motion.direction));
                        let rpm =
                            self.mechanical_machines
                                .get(&pos)
                                .map_or(network_rpm, |machine| {
                                    if machine.running { machine.rpm } else { 0.0 }
                                });
                        (rpm, direction)
                    };
                    let structure_mask = self
                        .mechanical_source_states
                        .get(&pos)
                        .map_or(0, |state| state.structure_mask);
                    Some(
                        ShaftRenderInput::new(pos, block_id, node.axis)
                            .with_network_motion(rpm, direction, phase)
                            .with_structure_mask(structure_mask)
                            .with_light(
                                self.get_sunlight(pos.x, pos.y, pos.z) as f32,
                                self.get_torchlight(pos.x, pos.y, pos.z) as f32,
                            ),
                    )
                })
                .collect();

        components.extend(self.electrical_graph.nodes().filter_map(|(pos, kind)| {
            (kind == crate::automation::electrical::ElectricalNodeKind::Cable
                && distance_sq(pos, camera_pos)
                    <= DEFAULT_SHAFT_CULL_DISTANCE * DEFAULT_SHAFT_CULL_DISTANCE)
                .then(|| {
                    ShaftRenderInput::new(pos, COPPER_CABLE_ID, Axis::Z)
                        .with_connection_mask(self.electrical_graph.connection_mask(pos))
                        .with_light(
                            self.get_sunlight(pos.x, pos.y, pos.z) as f32,
                            self.get_torchlight(pos.x, pos.y, pos.z) as f32,
                        )
                })
        }));

        for &blade in self.wind_blade_chunks.values().flatten() {
            let owner = blade_owner(blade, &|pos| self.loaded_block_and_orient(pos));
            if owner.is_some_and(|hub| self.mechanical_source_states.contains_key(&hub)) {
                continue;
            }
            if distance_sq(blade, camera_pos)
                > DEFAULT_SHAFT_CULL_DISTANCE * DEFAULT_SHAFT_CULL_DISTANCE
            {
                continue;
            }
            components.push(
                ShaftRenderInput::new(blade, WINDMILL_BLADE_ID, Axis::Z).with_light(
                    self.get_sunlight(blade.x, blade.y, blade.z) as f32,
                    self.get_torchlight(blade.x, blade.y, blade.z) as f32,
                ),
            );
        }

        let mut config = ShaftMeshConfig::for_camera(camera_pos, 0.0);
        config.max_vertices = max_vertices;
        config.max_indices = max_indices;
        build_mechanical_mesh_from_inputs(&components, config)
    }
}

fn geometry_budget(block_id: u32) -> Option<(usize, usize)> {
    if is_shaft(block_id) {
        Some((VERTICES_PER_SHAFT, INDICES_PER_SHAFT))
    } else if block_id == WATER_WHEEL_ID {
        Some((
            VERTICES_PER_SHAFT + WATER_WHEEL_PADDLES * VERTICES_PER_BOX,
            INDICES_PER_SHAFT + WATER_WHEEL_PADDLES * INDICES_PER_BOX,
        ))
    } else if block_id == WINDMILL_HUB_ID {
        Some((
            VERTICES_PER_SHAFT + 4 * VERTICES_PER_BOX,
            INDICES_PER_SHAFT + 4 * INDICES_PER_BOX,
        ))
    } else if block_id == WINDMILL_BLADE_ID {
        Some((VERTICES_PER_BOX, INDICES_PER_BOX))
    } else if block_id == MECHANICAL_CRUSHER_ID {
        let boxes = 2 + WORK_PARTICLE_COUNT;
        Some((boxes * VERTICES_PER_BOX, boxes * INDICES_PER_BOX))
    } else if block_id == MECHANICAL_SAW_ID {
        let boxes = 8 + WORK_PARTICLE_COUNT;
        Some((boxes * VERTICES_PER_BOX, boxes * INDICES_PER_BOX))
    } else if block_id == COPPER_CABLE_ID {
        Some((VERTICES_PER_BOX, INDICES_PER_BOX))
    } else {
        gear_spec(block_id).map(|spec| (spec.vertex_count(), spec.index_count()))
    }
}

fn component_geometry_budget(component: &ShaftRenderInput) -> Option<(usize, usize)> {
    if component.block_id == WINDMILL_HUB_ID {
        let blade_count = component.structure_mask.count_ones() as usize;
        Some((
            VERTICES_PER_SHAFT + blade_count * VERTICES_PER_BOX,
            INDICES_PER_SHAFT + blade_count * INDICES_PER_BOX,
        ))
    } else if component.block_id == COPPER_CABLE_ID {
        let boxes = 1 + component.connection_mask.count_ones() as usize;
        Some((boxes * VERTICES_PER_BOX, boxes * INDICES_PER_BOX))
    } else if component.block_id == MECHANICAL_CRUSHER_ID || component.block_id == MECHANICAL_SAW_ID
    {
        let base_boxes = if component.block_id == MECHANICAL_CRUSHER_ID {
            2
        } else {
            8
        };
        let particles = if component.rpm > 0.01 && component.direction != 0 {
            WORK_PARTICLE_COUNT
        } else {
            0
        };
        let boxes = base_boxes + particles;
        Some((boxes * VERTICES_PER_BOX, boxes * INDICES_PER_BOX))
    } else {
        geometry_budget(component.block_id)
    }
}

fn gear_spec(block_id: u32) -> Option<GearSpec> {
    match block_id {
        SMALL_WOODEN_GEAR_ID => Some(SMALL_WOOD_GEAR_SPEC),
        LARGE_WOODEN_GEAR_ID => Some(LARGE_WOOD_GEAR_SPEC),
        IRON_GEAR_ID => Some(IRON_GEAR_SPEC),
        _ => None,
    }
}

fn append_mechanical_component(
    vertices: &mut Vec<Vertex>,
    indices: &mut Vec<u32>,
    component: ShaftRenderInput,
    animation_seconds: f32,
) {
    match component.block_id {
        WATER_WHEEL_ID => append_water_wheel(vertices, indices, component, animation_seconds),
        WINDMILL_HUB_ID => append_windmill(vertices, indices, component, animation_seconds),
        WINDMILL_BLADE_ID => append_orphan_blade(vertices, indices, component),
        MECHANICAL_CRUSHER_ID => {
            append_crusher_motion(vertices, indices, component, animation_seconds)
        }
        MECHANICAL_SAW_ID => append_saw_motion(vertices, indices, component, animation_seconds),
        COPPER_CABLE_ID => append_cable(vertices, indices, component),
        block_id if is_shaft(block_id) => {
            append_shaft(vertices, indices, component, animation_seconds);
        }
        block_id if is_gear(block_id) => {
            append_gear(vertices, indices, component, animation_seconds);
        }
        _ => {}
    }
}

fn append_cable(vertices: &mut Vec<Vertex>, indices: &mut Vec<u32>, cable: ShaftRenderInput) {
    let center = block_center(cable.pos);
    let x_axis = [1.0, 0.0, 0.0];
    let y_axis = [0.0, 1.0, 0.0];
    let z_axis = [0.0, 0.0, 1.0];
    let texture = def(COPPER_CABLE_ID).faces[0] as f32 * 100.0;
    append_oriented_box(
        vertices,
        indices,
        cable,
        center,
        x_axis,
        y_axis,
        z_axis,
        [0.14, 0.14, 0.14],
        texture,
    );
    for (index, direction, half) in [
        (0, [-1.0, 0.0, 0.0], [0.18, 0.08, 0.08]),
        (1, [1.0, 0.0, 0.0], [0.18, 0.08, 0.08]),
        (2, [0.0, -1.0, 0.0], [0.08, 0.18, 0.08]),
        (3, [0.0, 1.0, 0.0], [0.08, 0.18, 0.08]),
        (4, [0.0, 0.0, -1.0], [0.08, 0.08, 0.18]),
        (5, [0.0, 0.0, 1.0], [0.08, 0.08, 0.18]),
    ] {
        if cable.connection_mask & (1 << index) == 0 {
            continue;
        }
        append_oriented_box(
            vertices,
            indices,
            cable,
            add_scaled(center, direction, 0.32),
            x_axis,
            y_axis,
            z_axis,
            half,
            texture,
        );
    }
}

fn append_water_wheel(
    vertices: &mut Vec<Vertex>,
    indices: &mut Vec<u32>,
    wheel: ShaftRenderInput,
    animation_seconds: f32,
) {
    append_shaft(vertices, indices, wheel, animation_seconds);
    let center = block_center(wheel.pos);
    let (axis, basis_u, basis_v) = axis_basis(wheel.axis);
    let phase = animated_phase(wheel, animation_seconds);
    let texture = def(wheel.block_id).faces[2] as f32 * 100.0;
    for paddle in 0..WATER_WHEEL_PADDLES {
        let angle = phase + paddle as f32 * TAU / WATER_WHEEL_PADDLES as f32;
        let radial = add_scaled(scale(basis_u, angle.cos()), basis_v, angle.sin());
        let tangent = normalize(cross(axis, radial));
        append_oriented_box(
            vertices,
            indices,
            wheel,
            add_scaled(center, radial, 0.36),
            axis,
            radial,
            tangent,
            [0.34, 0.13, 0.18],
            texture,
        );
    }
}

fn append_windmill(
    vertices: &mut Vec<Vertex>,
    indices: &mut Vec<u32>,
    hub: ShaftRenderInput,
    animation_seconds: f32,
) {
    append_shaft(vertices, indices, hub, animation_seconds);
    let center = block_center(hub.pos);
    let (axis, _, _) = axis_basis(hub.axis);
    let phase = animated_phase(hub, animation_seconds);
    let texture = def(WINDMILL_BLADE_ID).faces[2] as f32 * 100.0;
    for (index, face) in windmill_plane_faces(hub.axis).into_iter().enumerate() {
        if hub.structure_mask & (1 << index) == 0 {
            continue;
        }
        let (dx, dy, dz) = face.offset();
        let initial_radial = [dx as f32, dy as f32, dz as f32];
        let radial = rotate_around_axis(initial_radial, axis, phase);
        let tangent = normalize(cross(axis, radial));
        append_oriented_box(
            vertices,
            indices,
            hub,
            add_scaled(center, radial, 0.90),
            axis,
            radial,
            tangent,
            [0.06, 0.70, 0.13],
            texture,
        );
    }
}

fn append_orphan_blade(
    vertices: &mut Vec<Vertex>,
    indices: &mut Vec<u32>,
    blade: ShaftRenderInput,
) {
    append_oriented_box(
        vertices,
        indices,
        blade,
        block_center(blade.pos),
        [0.0, 0.0, 1.0],
        [1.0, 0.0, 0.0],
        [0.0, 1.0, 0.0],
        [0.06, 0.42, 0.13],
        def(blade.block_id).faces[2] as f32 * 100.0,
    );
}

fn append_crusher_motion(
    vertices: &mut Vec<Vertex>,
    indices: &mut Vec<u32>,
    crusher: ShaftRenderInput,
    animation_seconds: f32,
) {
    let center = block_center(crusher.pos);
    let (axis, basis_u, basis_v) = axis_basis(crusher.axis);
    let phase = animated_phase(crusher, animation_seconds);
    let face_center = add_scaled(center, axis, 0.53);
    let texture = def(crusher.block_id).faces[0] as f32 * 100.0;
    for arm in 0..2 {
        let angle = phase + arm as f32 * TAU / 4.0;
        let radial = add_scaled(scale(basis_u, angle.cos()), basis_v, angle.sin());
        let tangent = normalize(cross(axis, radial));
        append_oriented_box(
            vertices,
            indices,
            crusher,
            face_center,
            axis,
            radial,
            tangent,
            [0.05, 0.28, 0.06],
            texture,
        );
    }
    append_work_particles(
        vertices,
        indices,
        crusher,
        face_center,
        axis,
        basis_u,
        basis_v,
        phase,
        texture,
    );
}

fn append_saw_motion(
    vertices: &mut Vec<Vertex>,
    indices: &mut Vec<u32>,
    saw: ShaftRenderInput,
    animation_seconds: f32,
) {
    let center = block_center(saw.pos);
    let (axis, basis_u, basis_v) = axis_basis(saw.axis);
    let phase = animated_phase(saw, animation_seconds);
    let face_center = add_scaled(center, axis, 0.54);
    let texture = def(saw.block_id).faces[0] as f32 * 100.0;
    for tooth in 0..8 {
        let angle = phase + tooth as f32 * TAU / 8.0;
        let radial = add_scaled(scale(basis_u, angle.cos()), basis_v, angle.sin());
        let tangent = normalize(cross(axis, radial));
        append_oriented_box(
            vertices,
            indices,
            saw,
            add_scaled(face_center, radial, 0.30),
            axis,
            radial,
            tangent,
            [0.04, 0.16, 0.07],
            texture,
        );
    }
    append_work_particles(
        vertices,
        indices,
        saw,
        face_center,
        axis,
        basis_u,
        basis_v,
        phase,
        texture,
    );
}

#[allow(clippy::too_many_arguments)]
fn append_work_particles(
    vertices: &mut Vec<Vertex>,
    indices: &mut Vec<u32>,
    machine: ShaftRenderInput,
    emitter: [f32; 3],
    axis: [f32; 3],
    basis_u: [f32; 3],
    basis_v: [f32; 3],
    phase: f32,
    texture: f32,
) {
    if machine.rpm <= 0.01 || machine.direction == 0 {
        return;
    }
    for particle in 0..WORK_PARTICLE_COUNT {
        let offset = particle as f32 / WORK_PARTICLE_COUNT as f32;
        let life = (phase / TAU * 0.65 + offset).rem_euclid(1.0);
        let angle = phase * 1.7 + particle as f32 * TAU / WORK_PARTICLE_COUNT as f32;
        let radial = add_scaled(scale(basis_u, angle.cos()), basis_v, angle.sin());
        let center = add_scaled(
            add_scaled(emitter, radial, 0.08 + life * 0.18),
            axis,
            0.08 + life * 0.32,
        );
        let size = 0.035 - life * 0.012;
        append_oriented_box(
            vertices,
            indices,
            machine,
            center,
            axis,
            basis_u,
            basis_v,
            [size, size, size],
            texture,
        );
    }
}

fn append_shaft(
    vertices: &mut Vec<Vertex>,
    indices: &mut Vec<u32>,
    shaft: ShaftRenderInput,
    animation_seconds: f32,
) {
    let center = block_center(shaft.pos);
    let (axis, basis_u, basis_v) = axis_basis(shaft.axis);
    let radius = if shaft.block_id == IRON_SHAFT_ID {
        IRON_SHAFT_RADIUS
    } else {
        WOODEN_SHAFT_RADIUS
    };
    let seconds = finite_or(animation_seconds, 0.0);
    let rpm = finite_or(shaft.rpm, 0.0).max(0.0);
    let phase = finite_or(shaft.phase_radians, 0.0)
        + shaft.direction.signum() as f32 * rpm * (TAU / 60.0) * seconds;
    let mut negative_ring = [[0.0; 3]; 4];
    let mut positive_ring = [[0.0; 3]; 4];

    for corner in 0..4 {
        let angle = phase + corner as f32 * (TAU / 4.0);
        let radial = add_scaled(
            scale(basis_u, angle.cos() * radius),
            basis_v,
            angle.sin() * radius,
        );
        negative_ring[corner] = add_scaled(add(center, radial), axis, -SHAFT_HALF_LENGTH);
        positive_ring[corner] = add_scaled(add(center, radial), axis, SHAFT_HALF_LENGTH);
    }

    let block = def(shaft.block_id);
    let side_texture = block.faces[2] as f32 * 100.0;
    let cap_texture = block.faces[0] as f32 * 100.0;

    for side in 0..4 {
        let next = (side + 1) % 4;
        let normal = normalize(add(
            subtract(negative_ring[side], center),
            subtract(negative_ring[next], center),
        ));
        push_quad(
            vertices,
            indices,
            [
                negative_ring[side],
                negative_ring[next],
                positive_ring[next],
                positive_ring[side],
            ],
            side_texture,
            encoded_light(shaft, directional_shade(normal)),
        );
    }

    push_quad(
        vertices,
        indices,
        positive_ring,
        cap_texture,
        encoded_light(shaft, directional_shade(axis)),
    );
    push_quad(
        vertices,
        indices,
        [
            negative_ring[0],
            negative_ring[3],
            negative_ring[2],
            negative_ring[1],
        ],
        cap_texture,
        encoded_light(shaft, directional_shade(scale(axis, -1.0))),
    );
}

fn append_gear(
    vertices: &mut Vec<Vertex>,
    indices: &mut Vec<u32>,
    gear: ShaftRenderInput,
    animation_seconds: f32,
) {
    let Some(spec) = gear_spec(gear.block_id) else {
        return;
    };
    let center = [
        gear.pos.x as f32 + 0.5,
        gear.pos.y as f32 + 0.5,
        gear.pos.z as f32 + 0.5,
    ];
    let (axis, basis_u, basis_v) = axis_basis(gear.axis);
    let phase = animated_phase(gear, animation_seconds);
    let profile_steps = spec.profile_steps();
    let inner_radius = spec.hub_radius * 0.72;
    let block = def(gear.block_id);
    let side_texture = block.faces[2] as f32 * 100.0;
    let cap_texture = block.faces[0] as f32 * 100.0;

    for step in 0..profile_steps {
        let next = (step + 1) % profile_steps;
        let angle = phase + step as f32 * TAU / profile_steps as f32;
        let next_angle = phase + next as f32 * TAU / profile_steps as f32;
        let radius = gear_profile_radius(spec, step);
        let next_radius = gear_profile_radius(spec, next);

        let inner = radial_offset(basis_u, basis_v, angle, inner_radius);
        let next_inner = radial_offset(basis_u, basis_v, next_angle, inner_radius);
        let outer = radial_offset(basis_u, basis_v, angle, radius);
        let next_outer = radial_offset(basis_u, basis_v, next_angle, next_radius);

        let inner_front = add_scaled(add(center, inner), axis, spec.half_thickness);
        let next_inner_front = add_scaled(add(center, next_inner), axis, spec.half_thickness);
        let outer_front = add_scaled(add(center, outer), axis, spec.half_thickness);
        let next_outer_front = add_scaled(add(center, next_outer), axis, spec.half_thickness);
        let inner_back = add_scaled(add(center, inner), axis, -spec.half_thickness);
        let next_inner_back = add_scaled(add(center, next_inner), axis, -spec.half_thickness);
        let outer_back = add_scaled(add(center, outer), axis, -spec.half_thickness);
        let next_outer_back = add_scaled(add(center, next_outer), axis, -spec.half_thickness);

        push_quad(
            vertices,
            indices,
            [inner_front, outer_front, next_outer_front, next_inner_front],
            cap_texture,
            encoded_light(gear, directional_shade(axis)),
        );
        push_quad(
            vertices,
            indices,
            [inner_back, next_inner_back, next_outer_back, outer_back],
            cap_texture,
            encoded_light(gear, directional_shade(scale(axis, -1.0))),
        );

        let outer_normal = normalize(add(outer, next_outer));
        push_quad(
            vertices,
            indices,
            [outer_back, next_outer_back, next_outer_front, outer_front],
            side_texture,
            encoded_light(gear, directional_shade(outer_normal)),
        );
    }

    append_gear_hub(
        vertices,
        indices,
        gear,
        spec,
        center,
        axis,
        basis_u,
        basis_v,
        phase,
        side_texture,
        cap_texture,
    );
}

#[allow(clippy::too_many_arguments)]
fn append_gear_hub(
    vertices: &mut Vec<Vertex>,
    indices: &mut Vec<u32>,
    gear: ShaftRenderInput,
    spec: GearSpec,
    center: [f32; 3],
    axis: [f32; 3],
    basis_u: [f32; 3],
    basis_v: [f32; 3],
    phase: f32,
    side_texture: f32,
    cap_texture: f32,
) {
    let front_center = add_scaled(center, axis, spec.hub_half_length);
    let back_center = add_scaled(center, axis, -spec.hub_half_length);

    for segment in 0..GEAR_HUB_SEGMENTS {
        let next = (segment + 1) % GEAR_HUB_SEGMENTS;
        let angle = phase + segment as f32 * TAU / GEAR_HUB_SEGMENTS as f32;
        let next_angle = phase + next as f32 * TAU / GEAR_HUB_SEGMENTS as f32;
        let radial = radial_offset(basis_u, basis_v, angle, spec.hub_radius);
        let next_radial = radial_offset(basis_u, basis_v, next_angle, spec.hub_radius);
        let front = add(front_center, radial);
        let next_front = add(front_center, next_radial);
        let back = add(back_center, radial);
        let next_back = add(back_center, next_radial);
        let normal = normalize(add(radial, next_radial));

        push_quad(
            vertices,
            indices,
            [back, next_back, next_front, front],
            side_texture,
            encoded_light(gear, directional_shade(normal)),
        );
        push_triangle(
            vertices,
            indices,
            [front_center, front, next_front],
            cap_texture,
            encoded_light(gear, directional_shade(axis)),
        );
        push_triangle(
            vertices,
            indices,
            [back_center, next_back, back],
            cap_texture,
            encoded_light(gear, directional_shade(scale(axis, -1.0))),
        );
    }
}

fn animated_phase(component: ShaftRenderInput, animation_seconds: f32) -> f32 {
    let seconds = finite_or(animation_seconds, 0.0);
    let rpm = finite_or(component.rpm, 0.0).max(0.0);
    finite_or(component.phase_radians, 0.0)
        + component.direction.signum() as f32 * rpm * (TAU / 60.0) * seconds
}

fn gear_profile_radius(spec: GearSpec, profile_step: usize) -> f32 {
    if profile_step % GEAR_PROFILE_STEPS_PER_TOOTH == 0 {
        spec.root_radius
    } else {
        spec.tip_radius
    }
}

fn radial_offset(basis_u: [f32; 3], basis_v: [f32; 3], angle: f32, radius: f32) -> [f32; 3] {
    add_scaled(
        scale(basis_u, angle.cos() * radius),
        basis_v,
        angle.sin() * radius,
    )
}

#[allow(clippy::too_many_arguments)]
fn append_oriented_box(
    vertices: &mut Vec<Vertex>,
    indices: &mut Vec<u32>,
    component: ShaftRenderInput,
    center: [f32; 3],
    axis_a: [f32; 3],
    axis_b: [f32; 3],
    axis_c: [f32; 3],
    half: [f32; 3],
    texture: f32,
) {
    let point = |a: f32, b: f32, c: f32| {
        add_scaled(
            add_scaled(add_scaled(center, axis_a, a * half[0]), axis_b, b * half[1]),
            axis_c,
            c * half[2],
        )
    };
    let nnn = point(-1.0, -1.0, -1.0);
    let nnp = point(-1.0, -1.0, 1.0);
    let npn = point(-1.0, 1.0, -1.0);
    let npp = point(-1.0, 1.0, 1.0);
    let pnn = point(1.0, -1.0, -1.0);
    let pnp = point(1.0, -1.0, 1.0);
    let ppn = point(1.0, 1.0, -1.0);
    let ppp = point(1.0, 1.0, 1.0);
    for (positions, normal) in [
        ([pnn, ppn, ppp, pnp], axis_a),
        ([nnn, nnp, npp, npn], scale(axis_a, -1.0)),
        ([npn, npp, ppp, ppn], axis_b),
        ([nnn, pnn, pnp, nnp], scale(axis_b, -1.0)),
        ([nnp, pnp, ppp, npp], axis_c),
        ([nnn, npn, ppn, pnn], scale(axis_c, -1.0)),
    ] {
        push_quad(
            vertices,
            indices,
            positions,
            texture,
            encoded_light(component, directional_shade(normal)),
        );
    }
}

fn push_quad(
    vertices: &mut Vec<Vertex>,
    indices: &mut Vec<u32>,
    positions: [[f32; 3]; 4],
    texture_base_u: f32,
    light: f32,
) {
    let start = vertices.len() as u32;
    let uv = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    for (pos, local_uv) in positions.into_iter().zip(uv) {
        vertices.push(Vertex {
            pos,
            tex_coord: [texture_base_u + local_uv[0], local_uv[1]],
            light,
        });
    }
    indices.extend_from_slice(&[start, start + 1, start + 2, start + 2, start + 3, start]);
}

fn push_triangle(
    vertices: &mut Vec<Vertex>,
    indices: &mut Vec<u32>,
    positions: [[f32; 3]; 3],
    texture_base_u: f32,
    light: f32,
) {
    let start = vertices.len() as u32;
    let uv = [[0.5, 0.5], [0.0, 0.0], [1.0, 0.0]];
    for (pos, local_uv) in positions.into_iter().zip(uv) {
        vertices.push(Vertex {
            pos,
            tex_coord: [texture_base_u + local_uv[0], local_uv[1]],
            light,
        });
    }
    indices.extend_from_slice(&[start, start + 1, start + 2]);
}

fn distance_sq(pos: BlockPos, camera: [f32; 3]) -> f32 {
    let dx = pos.x as f32 + 0.5 - camera[0];
    let dy = pos.y as f32 + 0.5 - camera[1];
    let dz = pos.z as f32 + 0.5 - camera[2];
    dx * dx + dy * dy + dz * dz
}

fn encoded_light(shaft: ShaftRenderInput, shade: f32) -> f32 {
    finite_or(shaft.sunlight, 0.0).clamp(0.0, 15.0) * shade
        + finite_or(shaft.torchlight, 0.0).clamp(0.0, 15.0) * 16.0
}

fn directional_shade(normal: [f32; 3]) -> f32 {
    if normal[2] > 0.5 {
        1.0
    } else if normal[2] < -0.5 {
        0.4
    } else if normal[1].abs() >= normal[0].abs() {
        0.8
    } else {
        0.6
    }
}

/// Returns a right-handed `(axis, u, v)` frame: `u × v = axis`.
fn axis_basis(axis: Axis) -> ([f32; 3], [f32; 3], [f32; 3]) {
    match axis {
        Axis::X => ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
        Axis::Y => ([0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]),
        Axis::Z => ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
    }
}

fn block_center(pos: BlockPos) -> [f32; 3] {
    [pos.x as f32 + 0.5, pos.y as f32 + 0.5, pos.z as f32 + 0.5]
}

fn cross(first: [f32; 3], second: [f32; 3]) -> [f32; 3] {
    [
        first[1] * second[2] - first[2] * second[1],
        first[2] * second[0] - first[0] * second[2],
        first[0] * second[1] - first[1] * second[0],
    ]
}

fn rotate_around_axis(vector: [f32; 3], axis: [f32; 3], angle: f32) -> [f32; 3] {
    let cosine = angle.cos();
    let sine = angle.sin();
    add(
        scale(vector, cosine),
        add_scaled(
            scale(axis, dot(axis, vector) * (1.0 - cosine)),
            cross(axis, vector),
            sine,
        ),
    )
}

fn dot(first: [f32; 3], second: [f32; 3]) -> f32 {
    first[0] * second[0] + first[1] * second[1] + first[2] * second[2]
}

fn finite_or(value: f32, fallback: f32) -> f32 {
    if value.is_finite() { value } else { fallback }
}

fn add(first: [f32; 3], second: [f32; 3]) -> [f32; 3] {
    [
        first[0] + second[0],
        first[1] + second[1],
        first[2] + second[2],
    ]
}

fn subtract(first: [f32; 3], second: [f32; 3]) -> [f32; 3] {
    [
        first[0] - second[0],
        first[1] - second[1],
        first[2] - second[2],
    ]
}

fn scale(vector: [f32; 3], factor: f32) -> [f32; 3] {
    [vector[0] * factor, vector[1] * factor, vector[2] * factor]
}

fn add_scaled(first: [f32; 3], second: [f32; 3], factor: f32) -> [f32; 3] {
    [
        first[0] + second[0] * factor,
        first[1] + second[1] * factor,
        first[2] + second[2] * factor,
    ]
}

fn normalize(vector: [f32; 3]) -> [f32; 3] {
    let length = (vector[0] * vector[0] + vector[1] * vector[1] + vector[2] * vector[2]).sqrt();
    if length > f32::EPSILON {
        scale(vector, 1.0 / length)
    } else {
        [0.0; 3]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::blocks::WOODEN_SHAFT_ID;

    fn bounds(vertices: &[Vertex]) -> ([f32; 3], [f32; 3]) {
        let mut minimum = [f32::INFINITY; 3];
        let mut maximum = [f32::NEG_INFINITY; 3];
        for vertex in vertices {
            for axis in 0..3 {
                minimum[axis] = minimum[axis].min(vertex.pos[axis]);
                maximum[axis] = maximum[axis].max(vertex.pos[axis]);
            }
        }
        (minimum, maximum)
    }

    fn assert_long_axis(axis: Axis, expected_long_index: usize) {
        let shaft = ShaftRenderInput::new(BlockPos::new(0, 0, 0), WOODEN_SHAFT_ID, axis);
        let (vertices, indices) = build_shaft_mesh(
            &[shaft],
            ShaftMeshConfig {
                cull_distance: 8.0,
                ..ShaftMeshConfig::default()
            },
        );
        assert_eq!(vertices.len(), VERTICES_PER_SHAFT);
        assert_eq!(indices.len(), INDICES_PER_SHAFT);

        let (minimum, maximum) = bounds(&vertices);
        let extents = [
            maximum[0] - minimum[0],
            maximum[1] - minimum[1],
            maximum[2] - minimum[2],
        ];
        assert!((extents[expected_long_index] - SHAFT_HALF_LENGTH * 2.0).abs() < 0.000_1);
        for (index, extent) in extents.into_iter().enumerate() {
            if index != expected_long_index {
                assert!(extent < SHAFT_HALF_LENGTH);
            }
        }
    }

    fn gear_mesh(block_id: u32, axis: Axis) -> (Vec<Vertex>, Vec<u32>) {
        build_mechanical_mesh_from_inputs(
            &[ShaftRenderInput::new(
                BlockPos::new(0, 0, 0),
                block_id,
                axis,
            )],
            ShaftMeshConfig {
                camera_pos: [0.5, 0.5, 0.5],
                cull_distance: 8.0,
                ..ShaftMeshConfig::default()
            },
        )
    }

    fn assert_gear_disk_axis(axis: Axis, axial_index: usize) {
        let (vertices, indices) = gear_mesh(SMALL_WOODEN_GEAR_ID, axis);
        let spec = gear_spec(SMALL_WOODEN_GEAR_ID).unwrap();
        assert_eq!(vertices.len(), spec.vertex_count());
        assert_eq!(indices.len(), spec.index_count());

        let (minimum, maximum) = bounds(&vertices);
        let extents = [
            maximum[0] - minimum[0],
            maximum[1] - minimum[1],
            maximum[2] - minimum[2],
        ];
        assert!((extents[axial_index] - spec.hub_half_length * 2.0).abs() < 0.000_1);
        for (index, extent) in extents.into_iter().enumerate() {
            if index != axial_index {
                assert!(extent > spec.root_radius * 2.0);
                assert!(extent <= spec.tip_radius * 2.0 + 0.000_1);
            }
        }
        for vertex in vertices {
            for coordinate in vertex.pos {
                assert!((-0.000_1..=1.000_1).contains(&coordinate));
            }
        }
    }

    #[test]
    fn shaft_bounds_follow_all_three_orientation_axes() {
        assert_long_axis(Axis::X, 0);
        assert_long_axis(Axis::Y, 1);
        assert_long_axis(Axis::Z, 2);
    }

    #[test]
    fn gear_disks_are_perpendicular_to_all_three_axes_and_stay_in_cell() {
        assert_gear_disk_axis(Axis::X, 0);
        assert_gear_disk_axis(Axis::Y, 1);
        assert_gear_disk_axis(Axis::Z, 2);
    }

    #[test]
    fn large_gear_has_double_teeth_and_a_heavier_profile() {
        let (small_vertices, small_indices) = gear_mesh(SMALL_WOODEN_GEAR_ID, Axis::Z);
        let (large_vertices, large_indices) = gear_mesh(LARGE_WOODEN_GEAR_ID, Axis::Z);
        let small_spec = gear_spec(SMALL_WOODEN_GEAR_ID).unwrap();
        let large_spec = gear_spec(LARGE_WOODEN_GEAR_ID).unwrap();

        assert_eq!(small_spec.teeth, 16);
        assert_eq!(large_spec.teeth, 32);
        assert_eq!(small_vertices.len(), small_spec.vertex_count());
        assert_eq!(small_indices.len(), small_spec.index_count());
        assert_eq!(large_vertices.len(), large_spec.vertex_count());
        assert_eq!(large_indices.len(), large_spec.index_count());
        assert!(large_vertices.len() > small_vertices.len());
        assert!(large_indices.len() > small_indices.len());

        assert_eq!(large_spec.teeth, small_spec.teeth * 2);
        assert!(large_spec.root_radius > small_spec.root_radius);
        assert!(large_spec.half_thickness > small_spec.half_thickness);
    }

    #[test]
    fn adjacent_gears_and_axial_shafts_meet_at_the_shared_face() {
        for id in [SMALL_WOODEN_GEAR_ID, LARGE_WOODEN_GEAR_ID, IRON_GEAR_ID] {
            let (vertices, _) = gear_mesh(id, Axis::Z);
            let (minimum, maximum) = bounds(&vertices);
            assert!(minimum[0] <= 0.01);
            assert!(maximum[0] >= 0.99);
            assert!((minimum[2] - 0.0).abs() < 0.000_1);
            assert!((maximum[2] - 1.0).abs() < 0.000_1);
        }
    }

    #[test]
    fn phase_and_rotation_direction_change_gear_geometry() {
        let clockwise = ShaftRenderInput::new(BlockPos::new(0, 0, 0), IRON_GEAR_ID, Axis::Z)
            .with_network_motion(30.0, 1, 0.17);
        let counter_clockwise =
            ShaftRenderInput::new(BlockPos::new(0, 0, 0), IRON_GEAR_ID, Axis::Z)
                .with_network_motion(30.0, -1, -0.17);
        let config = ShaftMeshConfig {
            camera_pos: [0.5, 0.5, 0.5],
            cull_distance: 8.0,
            animation_seconds: 0.25,
            ..ShaftMeshConfig::default()
        };
        let (clockwise_vertices, _) = build_mechanical_mesh_from_inputs(&[clockwise], config);
        let (counter_clockwise_vertices, _) =
            build_mechanical_mesh_from_inputs(&[counter_clockwise], config);

        assert_eq!(clockwise_vertices.len(), counter_clockwise_vertices.len());
        assert!(
            clockwise_vertices
                .iter()
                .zip(&counter_clockwise_vertices)
                .any(|(clockwise, counter_clockwise)| {
                    clockwise
                        .pos
                        .into_iter()
                        .zip(counter_clockwise.pos)
                        .any(|(left, right)| (left - right).abs() > 0.000_1)
                })
        );
    }

    #[test]
    fn mechanical_batch_never_appends_partial_gear_or_exceeds_budget() {
        let small = ShaftRenderInput::new(BlockPos::new(0, 0, 0), SMALL_WOODEN_GEAR_ID, Axis::Z);
        let shaft = ShaftRenderInput::new(BlockPos::new(1, 0, 0), WOODEN_SHAFT_ID, Axis::X);
        let large = ShaftRenderInput::new(BlockPos::new(2, 0, 0), LARGE_WOODEN_GEAR_ID, Axis::Y);
        let small_budget = geometry_budget(SMALL_WOODEN_GEAR_ID).unwrap();
        let exact_vertices = small_budget.0 + VERTICES_PER_SHAFT;
        let exact_indices = small_budget.1 + INDICES_PER_SHAFT;
        let config = ShaftMeshConfig {
            camera_pos: [0.5, 0.5, 0.5],
            cull_distance: 8.0,
            max_vertices: exact_vertices,
            max_indices: exact_indices,
            ..ShaftMeshConfig::default()
        };
        let (vertices, indices) = build_mechanical_mesh_from_inputs(&[small, shaft, large], config);
        assert_eq!(vertices.len(), exact_vertices);
        assert_eq!(indices.len(), exact_indices);

        let (too_small_vertices, too_small_indices) = build_mechanical_mesh_from_inputs(
            &[small],
            ShaftMeshConfig {
                camera_pos: [0.5, 0.5, 0.5],
                cull_distance: 8.0,
                max_vertices: small_budget.0 - 1,
                max_indices: small_budget.1,
                ..ShaftMeshConfig::default()
            },
        );
        assert!(too_small_vertices.is_empty());
        assert!(too_small_indices.is_empty());
    }

    #[test]
    fn every_mechanical_index_references_a_vertex_in_the_same_batch() {
        let components = [
            ShaftRenderInput::new(BlockPos::new(0, 0, 0), WOODEN_SHAFT_ID, Axis::X),
            ShaftRenderInput::new(BlockPos::new(1, 0, 0), SMALL_WOODEN_GEAR_ID, Axis::Y),
            ShaftRenderInput::new(BlockPos::new(2, 0, 0), LARGE_WOODEN_GEAR_ID, Axis::Z),
            ShaftRenderInput::new(BlockPos::new(3, 0, 0), IRON_GEAR_ID, Axis::X),
        ];
        let (vertices, indices) = build_mechanical_mesh_from_inputs(
            &components,
            ShaftMeshConfig {
                camera_pos: [0.5, 0.5, 0.5],
                cull_distance: 8.0,
                ..ShaftMeshConfig::default()
            },
        );

        assert!(!vertices.is_empty());
        assert!(!indices.is_empty());
        assert!(
            indices
                .iter()
                .all(|index| (*index as usize) < vertices.len())
        );
    }

    #[test]
    fn distant_shafts_are_culled_before_budget_use() {
        let distant = ShaftRenderInput::new(BlockPos::new(100, 0, 0), WOODEN_SHAFT_ID, Axis::X);
        let nearby = ShaftRenderInput::new(BlockPos::new(1, 0, 0), WOODEN_SHAFT_ID, Axis::X);
        let (vertices, indices) = build_shaft_mesh(
            &[distant, nearby],
            ShaftMeshConfig {
                camera_pos: [0.5, 0.5, 0.5],
                cull_distance: 8.0,
                max_vertices: VERTICES_PER_SHAFT,
                max_indices: INDICES_PER_SHAFT,
                ..ShaftMeshConfig::default()
            },
        );

        assert_eq!(vertices.len(), VERTICES_PER_SHAFT);
        assert_eq!(indices.len(), INDICES_PER_SHAFT);
        let (minimum, maximum) = bounds(&vertices);
        assert!(minimum[0] >= 1.0);
        assert!(maximum[0] <= 2.0);
    }

    #[test]
    fn water_wheel_is_one_budgeted_component_for_every_axis() {
        for axis in [Axis::X, Axis::Y, Axis::Z] {
            let wheel = ShaftRenderInput::new(BlockPos::new(0, 0, 0), WATER_WHEEL_ID, axis);
            let (vertices, indices) = build_mechanical_mesh_from_inputs(
                &[wheel],
                ShaftMeshConfig {
                    camera_pos: [0.5, 0.5, 0.5],
                    cull_distance: 8.0,
                    ..ShaftMeshConfig::default()
                },
            );
            assert_eq!(vertices.len(), geometry_budget(WATER_WHEEL_ID).unwrap().0);
            assert_eq!(indices.len(), geometry_budget(WATER_WHEEL_ID).unwrap().1);
            for vertex in vertices {
                for coordinate in vertex.pos {
                    assert!((-0.001..=1.001).contains(&coordinate));
                }
            }
        }
    }

    #[test]
    fn windmill_mask_controls_exact_geometry_and_phase() {
        let hub = ShaftRenderInput::new(BlockPos::new(0, 0, 0), WINDMILL_HUB_ID, Axis::Z)
            .with_structure_mask(0b1111)
            .with_network_motion(20.0, 1, 0.0);
        let config = ShaftMeshConfig {
            camera_pos: [0.5, 0.5, 0.5],
            cull_distance: 8.0,
            animation_seconds: 0.0,
            ..ShaftMeshConfig::default()
        };
        let (first, indices) = build_mechanical_mesh_from_inputs(&[hub], config);
        let expected = geometry_budget(WINDMILL_HUB_ID).unwrap();
        assert_eq!(first.len(), expected.0);
        assert_eq!(indices.len(), expected.1);

        let (rotated, _) = build_mechanical_mesh_from_inputs(
            &[hub],
            ShaftMeshConfig {
                animation_seconds: 0.25,
                ..config
            },
        );
        assert!(
            first
                .iter()
                .zip(rotated)
                .any(|(left, right)| left.pos != right.pos)
        );
    }

    #[test]
    fn incomplete_windmill_never_appends_partial_blades() {
        let hub = ShaftRenderInput::new(BlockPos::new(0, 0, 0), WINDMILL_HUB_ID, Axis::X)
            .with_structure_mask(0b0011);
        let required = component_geometry_budget(&hub).unwrap();
        let (vertices, indices) = build_mechanical_mesh_from_inputs(
            &[hub],
            ShaftMeshConfig {
                camera_pos: [0.5, 0.5, 0.5],
                cull_distance: 8.0,
                max_vertices: required.0 - 1,
                max_indices: required.1,
                ..ShaftMeshConfig::default()
            },
        );
        assert!(vertices.is_empty());
        assert!(indices.is_empty());
    }

    #[test]
    fn machine_motion_is_batched_and_rotates_with_phase() {
        for block_id in [MECHANICAL_CRUSHER_ID, MECHANICAL_SAW_ID] {
            let component = ShaftRenderInput::new(BlockPos::new(0, 0, 0), block_id, Axis::Y)
                .with_network_motion(18.0, 1, 0.0);
            let config = ShaftMeshConfig {
                camera_pos: [0.5, 0.5, 0.5],
                cull_distance: 8.0,
                ..ShaftMeshConfig::default()
            };
            let (first, indices) = build_mechanical_mesh_from_inputs(&[component], config);
            let stopped = ShaftRenderInput::new(BlockPos::new(0, 0, 0), block_id, Axis::Y);
            let (stopped_vertices, stopped_indices) =
                build_mechanical_mesh_from_inputs(&[stopped], config);
            let required = geometry_budget(block_id).unwrap();
            assert_eq!(first.len(), required.0);
            assert_eq!(indices.len(), required.1);
            assert_eq!(
                first.len() - stopped_vertices.len(),
                WORK_PARTICLE_COUNT * VERTICES_PER_BOX
            );
            assert_eq!(
                indices.len() - stopped_indices.len(),
                WORK_PARTICLE_COUNT * INDICES_PER_BOX
            );
            assert!(indices.iter().all(|index| (*index as usize) < first.len()));
            let (rotated, _) = build_mechanical_mesh_from_inputs(
                &[component],
                ShaftMeshConfig {
                    animation_seconds: 0.25,
                    ..config
                },
            );
            assert!(first.iter().zip(rotated).any(|(a, b)| a.pos != b.pos));
        }
    }

    #[test]
    fn cable_geometry_has_only_real_neighbor_arms() {
        let isolated = ShaftRenderInput::new(BlockPos::new(0, 0, 0), COPPER_CABLE_ID, Axis::Z);
        let connected = isolated.with_connection_mask((1 << 1) | (1 << 3));
        let config = ShaftMeshConfig {
            camera_pos: [0.5, 0.5, 0.5],
            cull_distance: 8.0,
            max_vertices: 1_000,
            max_indices: 1_000,
            ..ShaftMeshConfig::default()
        };
        let (isolated_vertices, isolated_indices) =
            build_mechanical_mesh_from_inputs(&[isolated], config);
        assert_eq!(isolated_vertices.len(), VERTICES_PER_BOX);
        assert_eq!(isolated_indices.len(), INDICES_PER_BOX);

        let (vertices, indices) = build_mechanical_mesh_from_inputs(&[connected], config);
        assert_eq!(vertices.len(), 3 * VERTICES_PER_BOX);
        assert_eq!(indices.len(), 3 * INDICES_PER_BOX);
        assert!(vertices.iter().any(|vertex| vertex.pos[0] >= 0.999));
        assert!(vertices.iter().any(|vertex| vertex.pos[1] >= 0.999));
        assert!(vertices.iter().all(|vertex| vertex.pos[0] >= 0.0));
        assert!(vertices.iter().all(|vertex| vertex.pos[1] >= 0.0));
    }
}
