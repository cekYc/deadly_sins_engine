//! Deterministic environmental input for mechanical power sources.
//!
//! These routines only inspect caller-provided block data. They neither scan
//! unloaded chunks nor mutate the graph, which keeps host simulation and tests
//! deterministic.

use serde::{Deserialize, Serialize};

use super::mechanical::{Axis, BlockPos, Face};
use crate::blocks::{WINDMILL_BLADE_ID, WINDMILL_HUB_ID};

const WATER_SOURCE_ID: u32 = 6;
const FLOWING_WATER_FIRST: u32 = 100;
const FLOWING_WATER_LAST: u32 = 106;
const WATER_WHEEL_MAX_POWER: f32 = 40.0;
const WINDMILL_MAX_POWER: f32 = 48.0;

/// Sanitized output sent to a source node in the mechanical graph.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SourceOutput {
    pub produced: f32,
    pub rpm: f32,
    pub direction: i8,
}

impl SourceOutput {
    pub const OFF: Self = Self {
        produced: 0.0,
        rpm: 0.0,
        direction: 0,
    };
}

/// Decoded water cell. Lower flowing levels are closer to a source.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WaterCell {
    Source,
    Flowing(u8),
}

pub const fn water_cell(block_id: u32) -> Option<WaterCell> {
    if block_id == WATER_SOURCE_ID {
        Some(WaterCell::Source)
    } else if block_id >= FLOWING_WATER_FIRST && block_id <= FLOWING_WATER_LAST {
        Some(WaterCell::Flowing((block_id - FLOWING_WATER_FIRST) as u8))
    } else {
        None
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WaterWheelEvaluation {
    pub output: SourceOutput,
    pub flowing_contacts: u8,
    pub water_contacts: u8,
}

/// Infers a normalized flow direction for a flowing water cell.
///
/// Water above takes precedence and means a downward fall. Otherwise every
/// horizontal neighbour closer to a source contributes a parent-to-child
/// vector. Ambiguous symmetric parents cancel instead of inventing torque.
pub fn infer_water_flow(
    pos: BlockPos,
    block_at: &impl Fn(BlockPos) -> Option<u32>,
) -> Option<[f32; 3]> {
    let WaterCell::Flowing(level) = water_cell(block_at(pos)?)? else {
        return None;
    };
    if block_at(pos.adjacent(Face::PositiveZ))
        .and_then(water_cell)
        .is_some()
    {
        return Some([0.0, 0.0, -1.0]);
    }

    let mut flow = [0.0_f32; 3];
    for face in [
        Face::NegativeX,
        Face::PositiveX,
        Face::NegativeY,
        Face::PositiveY,
    ] {
        let parent = pos.adjacent(face);
        let parent_is_closer = match block_at(parent).and_then(water_cell) {
            Some(WaterCell::Source) => true,
            Some(WaterCell::Flowing(parent_level)) => parent_level < level,
            None => false,
        };
        if parent_is_closer {
            let (dx, dy, dz) = face.offset();
            // `face` points child -> parent, so negate it for parent -> child.
            flow[0] -= dx as f32;
            flow[1] -= dy as f32;
            flow[2] -= dz as f32;
        }
    }
    normalize(flow)
}

/// Samples the six cells touching a wheel and converts flowing water to torque.
pub fn evaluate_water_wheel(
    pos: BlockPos,
    axis: Axis,
    block_at: &impl Fn(BlockPos) -> Option<u32>,
) -> WaterWheelEvaluation {
    let mut evaluation = WaterWheelEvaluation::default();
    let axis_vector = axis_vector(axis);
    let mut signed_torque = 0.0_f32;
    let mut possible_torque = 0.0_f32;

    for face in Face::ALL {
        let water_pos = pos.adjacent(face);
        let Some(cell) = block_at(water_pos).and_then(water_cell) else {
            continue;
        };
        evaluation.water_contacts = evaluation.water_contacts.saturating_add(1);
        let WaterCell::Flowing(level) = cell else {
            continue;
        };
        let Some(flow) = infer_water_flow(water_pos, block_at) else {
            continue;
        };
        evaluation.flowing_contacts = evaluation.flowing_contacts.saturating_add(1);
        let (rx, ry, rz) = face.offset();
        let radial = [rx as f32, ry as f32, rz as f32];
        let leverage = dot(axis_vector, cross(radial, flow));
        let amount = (7.0 - f32::from(level)) / 7.0;
        signed_torque += leverage * amount;
        possible_torque += leverage.abs() * amount;
    }

    if possible_torque <= f32::EPSILON || signed_torque.abs() <= 0.01 {
        return evaluation;
    }
    let submersion = if evaluation.water_contacts >= 5 {
        0.50
    } else {
        1.0
    };
    let drive = (signed_torque.abs() / 2.0).clamp(0.0, 1.0) * submersion;
    evaluation.output = SourceOutput {
        produced: WATER_WHEEL_MAX_POWER * drive,
        rpm: 8.0 + 16.0 * drive,
        direction: signed_torque.signum() as i8,
    };
    evaluation
}

/// Occupied blade cells around a hub. Bits map to the four plane faces.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct WindmillStructure {
    pub mask: u8,
    pub blade_count: u8,
    pub symmetric_pairs: u8,
}

impl WindmillStructure {
    pub fn efficiency(self) -> f32 {
        match (self.blade_count, self.symmetric_pairs) {
            (4, 2) => 1.0,
            (3, _) => 0.60,
            (_, pairs) if pairs >= 1 => 0.35,
            _ => 0.0,
        }
    }
}

/// Returns the four blade directions in stable opposite pairs.
pub const fn windmill_plane_faces(axis: Axis) -> [Face; 4] {
    match axis {
        Axis::X => [
            Face::NegativeY,
            Face::PositiveY,
            Face::NegativeZ,
            Face::PositiveZ,
        ],
        Axis::Y => [
            Face::NegativeX,
            Face::PositiveX,
            Face::NegativeZ,
            Face::PositiveZ,
        ],
        Axis::Z => [
            Face::NegativeX,
            Face::PositiveX,
            Face::NegativeY,
            Face::PositiveY,
        ],
    }
}

pub fn inspect_windmill(
    hub: BlockPos,
    axis: Axis,
    block_at: &impl Fn(BlockPos) -> Option<u32>,
) -> WindmillStructure {
    let mut mask = 0_u8;
    for (index, face) in windmill_plane_faces(axis).into_iter().enumerate() {
        if block_at(hub.adjacent(face)) == Some(WINDMILL_BLADE_ID) {
            mask |= 1 << index;
        }
    }
    let blade_count = mask.count_ones() as u8;
    let symmetric_pairs = u8::from(mask & 0b0011 == 0b0011) + u8::from(mask & 0b1100 == 0b1100);
    WindmillStructure {
        mask,
        blade_count,
        symmetric_pairs,
    }
}

/// Inspects only blades deterministically owned by `hub`.
pub fn inspect_owned_windmill(
    hub: BlockPos,
    axis: Axis,
    block_and_orient_at: &impl Fn(BlockPos) -> Option<(u32, u32)>,
) -> WindmillStructure {
    let mut mask = 0_u8;
    for (index, face) in windmill_plane_faces(axis).into_iter().enumerate() {
        let blade = hub.adjacent(face);
        if block_and_orient_at(blade).map(|cell| cell.0) == Some(WINDMILL_BLADE_ID)
            && blade_owner(blade, block_and_orient_at) == Some(hub)
        {
            mask |= 1 << index;
        }
    }
    let blade_count = mask.count_ones() as u8;
    let symmetric_pairs = u8::from(mask & 0b0011 == 0b0011) + u8::from(mask & 0b1100 == 0b1100);
    WindmillStructure {
        mask,
        blade_count,
        symmetric_pairs,
    }
}

/// Selects a deterministic owner if a blade touches multiple eligible hubs.
pub fn blade_owner(
    blade: BlockPos,
    block_and_orient_at: &impl Fn(BlockPos) -> Option<(u32, u32)>,
) -> Option<BlockPos> {
    Face::ALL
        .into_iter()
        .filter_map(|face| {
            let hub = blade.adjacent(face);
            let (block_id, orient) = block_and_orient_at(hub)?;
            if block_id != WINDMILL_HUB_ID {
                return None;
            }
            let axis = Axis::from_orient(orient)?;
            windmill_plane_faces(axis)
                .into_iter()
                .any(|blade_face| hub.adjacent(blade_face) == blade)
                .then_some(hub)
        })
        .min()
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct WindSample {
    pub strength: f32,
    pub direction: i8,
}

/// Smooth deterministic wind based solely on seed and world time.
pub fn deterministic_wind(seed: u32, world_seconds: f32) -> WindSample {
    let time = if world_seconds.is_finite() {
        world_seconds.max(0.0)
    } else {
        0.0
    };
    let phase = (seed as f32 * 0.000_001_93).rem_euclid(std::f32::consts::TAU);
    let gust =
        0.68 + 0.20 * (time * 0.031 + phase).sin() + 0.12 * (time * 0.077 + phase * 1.73).sin();
    WindSample {
        strength: gust.clamp(0.25, 1.0),
        direction: if seed.rotate_left(13) & 1 == 0 { 1 } else { -1 },
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WindEnvironment {
    pub biome: u8,
    pub height: i32,
    pub openness: f32,
}

impl WindEnvironment {
    pub fn multiplier(self) -> f32 {
        let biome = match self.biome {
            0 => 1.15,
            1 => 1.10,
            3 => 0.75,
            4 => 1.10,
            5 => 1.25,
            6 => 0.90,
            7 => 0.70,
            8 => 0.65,
            9 => 0.80,
            10 => 1.20,
            11 => 1.10,
            12 => 0.85,
            _ => 1.0,
        };
        let height = (0.75 + (self.height - 64) as f32 / 160.0).clamp(0.65, 1.35);
        biome * height * self.openness.clamp(0.0, 1.0)
    }
}

pub fn evaluate_windmill(
    structure: WindmillStructure,
    wind: WindSample,
    environment: WindEnvironment,
) -> SourceOutput {
    let drive = (structure.efficiency() * wind.strength.clamp(0.0, 1.0) * environment.multiplier())
        .clamp(0.0, 1.0);
    if drive <= 0.001 {
        return SourceOutput::OFF;
    }
    SourceOutput {
        produced: WINDMILL_MAX_POWER * drive,
        rpm: 6.0 + 18.0 * drive,
        direction: wind.direction.signum(),
    }
}

const fn axis_vector(axis: Axis) -> [f32; 3] {
    match axis {
        Axis::X => [1.0, 0.0, 0.0],
        Axis::Y => [0.0, 1.0, 0.0],
        Axis::Z => [0.0, 0.0, 1.0],
    }
}

fn normalize(vector: [f32; 3]) -> Option<[f32; 3]> {
    let length_sq = dot(vector, vector);
    if length_sq <= f32::EPSILON {
        None
    } else {
        let inverse = length_sq.sqrt().recip();
        Some([
            vector[0] * inverse,
            vector[1] * inverse,
            vector[2] * inverse,
        ])
    }
}

const fn dot(first: [f32; 3], second: [f32; 3]) -> f32 {
    first[0] * second[0] + first[1] * second[1] + first[2] * second[2]
}

const fn cross(first: [f32; 3], second: [f32; 3]) -> [f32; 3] {
    [
        first[1] * second[2] - first[2] * second[1],
        first[2] * second[0] - first[0] * second[2],
        first[0] * second[1] - first[1] * second[0],
    ]
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    #[test]
    fn flowing_water_levels_decode_but_static_water_does_not_flow() {
        assert_eq!(water_cell(6), Some(WaterCell::Source));
        assert_eq!(water_cell(100), Some(WaterCell::Flowing(0)));
        assert_eq!(water_cell(106), Some(WaterCell::Flowing(6)));
        assert_eq!(water_cell(0), None);
    }

    #[test]
    fn falling_water_drives_a_horizontal_wheel() {
        let wheel = BlockPos::new(0, 0, 0);
        let water = wheel.adjacent(Face::PositiveY);
        let mut blocks = HashMap::from([(water, 103)]);
        blocks.insert(water.adjacent(Face::PositiveZ), 6);
        let evaluation = evaluate_water_wheel(wheel, Axis::X, &|pos| blocks.get(&pos).copied());
        assert_eq!(evaluation.flowing_contacts, 1);
        assert!(evaluation.output.produced > 0.0);
        assert_eq!(evaluation.output.direction, -1);
    }

    #[test]
    fn axial_flow_cannot_turn_a_wheel() {
        let wheel = BlockPos::new(0, 0, 0);
        let water = wheel.adjacent(Face::PositiveX);
        let blocks = HashMap::from([(water, 103), (water.adjacent(Face::NegativeY), 100)]);
        let evaluation = evaluate_water_wheel(wheel, Axis::X, &|pos| blocks.get(&pos).copied());
        assert_eq!(evaluation.output, SourceOutput::OFF);
    }

    #[test]
    fn nearly_submerged_wheel_receives_drag_penalty() {
        let wheel = BlockPos::new(0, 0, 0);
        let falling = wheel.adjacent(Face::PositiveY);
        let mut blocks = HashMap::from([(falling, 100), (falling.adjacent(Face::PositiveZ), 6)]);
        let open = evaluate_water_wheel(wheel, Axis::X, &|pos| blocks.get(&pos).copied());
        for face in [
            Face::NegativeX,
            Face::PositiveX,
            Face::NegativeY,
            Face::NegativeZ,
        ] {
            blocks.insert(wheel.adjacent(face), 6);
        }
        let submerged = evaluate_water_wheel(wheel, Axis::X, &|pos| blocks.get(&pos).copied());
        assert!(submerged.output.produced < open.output.produced);
    }

    #[test]
    fn windmill_structure_recognizes_full_and_opposite_pairs() {
        let hub = BlockPos::new(4, 5, 6);
        let full: HashMap<_, _> = windmill_plane_faces(Axis::Z)
            .into_iter()
            .map(|face| (hub.adjacent(face), WINDMILL_BLADE_ID))
            .collect();
        let structure = inspect_windmill(hub, Axis::Z, &|pos| full.get(&pos).copied());
        assert_eq!(structure.mask, 0b1111);
        assert_eq!(structure.symmetric_pairs, 2);
        assert_eq!(structure.efficiency(), 1.0);
    }

    #[test]
    fn unbalanced_blades_do_not_produce_power() {
        let structure = WindmillStructure {
            mask: 0b0101,
            blade_count: 2,
            symmetric_pairs: 0,
        };
        assert_eq!(
            evaluate_windmill(
                structure,
                WindSample {
                    strength: 1.0,
                    direction: 1,
                },
                WindEnvironment {
                    biome: 2,
                    height: 80,
                    openness: 1.0,
                },
            ),
            SourceOutput::OFF
        );
    }

    #[test]
    fn shared_blade_uses_lexicographically_smallest_hub() {
        let blade = BlockPos::new(0, 0, 0);
        let hubs = HashMap::from([
            (BlockPos::new(-1, 0, 0), (WINDMILL_HUB_ID, Axis::Z.orient())),
            (BlockPos::new(1, 0, 0), (WINDMILL_HUB_ID, Axis::Z.orient())),
        ]);
        assert_eq!(
            blade_owner(blade, &|pos| hubs.get(&pos).copied()),
            Some(BlockPos::new(-1, 0, 0))
        );
    }

    #[test]
    fn shared_blade_contributes_to_only_one_structure() {
        let blade = BlockPos::new(0, 0, 0);
        let left = BlockPos::new(-1, 0, 0);
        let right = BlockPos::new(1, 0, 0);
        let cells = HashMap::from([
            (blade, (WINDMILL_BLADE_ID, 0)),
            (left, (WINDMILL_HUB_ID, Axis::Z.orient())),
            (right, (WINDMILL_HUB_ID, Axis::Z.orient())),
        ]);
        assert_eq!(
            inspect_owned_windmill(left, Axis::Z, &|pos| cells.get(&pos).copied()).blade_count,
            1
        );
        assert_eq!(
            inspect_owned_windmill(right, Axis::Z, &|pos| cells.get(&pos).copied()).blade_count,
            0
        );
    }

    #[test]
    fn wind_is_deterministic_and_bounded() {
        let first = deterministic_wind(12345, 678.0);
        assert_eq!(first, deterministic_wind(12345, 678.0));
        assert!((0.25..=1.0).contains(&first.strength));
        assert!(matches!(first.direction, -1 | 1));
    }

    #[test]
    fn openness_and_height_affect_wind_power() {
        let structure = WindmillStructure {
            mask: 0b1111,
            blade_count: 4,
            symmetric_pairs: 2,
        };
        let wind = WindSample {
            strength: 0.8,
            direction: -1,
        };
        let sheltered = evaluate_windmill(
            structure,
            wind,
            WindEnvironment {
                biome: 3,
                height: 64,
                openness: 0.25,
            },
        );
        let exposed = evaluate_windmill(
            structure,
            wind,
            WindEnvironment {
                biome: 5,
                height: 128,
                openness: 1.0,
            },
        );
        assert!(exposed.produced > sheltered.produced);
        assert_eq!(exposed.direction, -1);
    }
}
