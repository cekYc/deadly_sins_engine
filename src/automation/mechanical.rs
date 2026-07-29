//! Event-driven mechanical-power graph.
//!
//! [`MechanicalGraph`] contains only nodes in active chunks. Block edits and
//! chunk lifecycle events invalidate the affected connected components; callers
//! then advance reconstruction through [`MechanicalGraph::rebuild_with_budget`].
//! Traversal is iterative and cycle-safe, and a node budget keeps large networks
//! from producing a single-frame CPU spike.

use std::collections::{HashMap, HashSet, VecDeque};
use std::error::Error;
use std::fmt;

use serde::{Deserialize, Serialize};

use crate::blocks::{
    CONVEYOR_BELT_ID, IRON_GEAR_ID, IRON_SHAFT_ID, LARGE_WOODEN_GEAR_ID, MECHANICAL_CRUSHER_ID,
    MECHANICAL_GENERATOR_ID, MECHANICAL_PUMP_ID, MECHANICAL_SAW_ID, SMALL_WOODEN_GEAR_ID,
    WATER_WHEEL_ID, WINDMILL_HUB_ID, WOODEN_SHAFT_ID, gear_capacity, gear_order, shaft_capacity,
};

/// Width, depth, and height of a world chunk in blocks.
pub const CHUNK_EDGE: i32 = 16;

/// Small epsilon used for deterministic floating-point power comparisons.
const POWER_EPSILON: f32 = 0.000_1;

/// A typed world-space block coordinate.
#[derive(
    Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize,
)]
pub struct BlockPos {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl BlockPos {
    /// Creates a world-space block position.
    pub const fn new(x: i32, y: i32, z: i32) -> Self {
        Self { x, y, z }
    }

    /// Returns the chunk containing this block, including for negative coordinates.
    pub fn chunk(self) -> ChunkPos {
        ChunkPos::new(
            self.x.div_euclid(CHUNK_EDGE),
            self.y.div_euclid(CHUNK_EDGE),
            self.z.div_euclid(CHUNK_EDGE),
        )
    }

    /// Returns the adjacent block in `face`.
    pub const fn adjacent(self, face: Face) -> Self {
        let (dx, dy, dz) = face.offset();
        Self::new(self.x + dx, self.y + dy, self.z + dz)
    }
}

impl From<(i32, i32, i32)> for BlockPos {
    fn from((x, y, z): (i32, i32, i32)) -> Self {
        Self::new(x, y, z)
    }
}

impl From<BlockPos> for (i32, i32, i32) {
    fn from(pos: BlockPos) -> Self {
        (pos.x, pos.y, pos.z)
    }
}

/// A typed chunk coordinate.
#[derive(
    Clone, Copy, Debug, Default, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize,
)]
pub struct ChunkPos {
    pub x: i32,
    pub y: i32,
    pub z: i32,
}

impl ChunkPos {
    /// Creates a chunk coordinate.
    pub const fn new(x: i32, y: i32, z: i32) -> Self {
        Self { x, y, z }
    }
}

impl From<(i32, i32, i32)> for ChunkPos {
    fn from((x, y, z): (i32, i32, i32)) -> Self {
        Self::new(x, y, z)
    }
}

impl From<ChunkPos> for (i32, i32, i32) {
    fn from(pos: ChunkPos) -> Self {
        (pos.x, pos.y, pos.z)
    }
}

/// Mechanical rotation axis encoded by the existing block orientation bits.
///
/// The world encoding is fixed: `0 = Z`, `1 = X`, and `2 = Y`.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[repr(u8)]
pub enum Axis {
    Z = 0,
    X = 1,
    Y = 2,
}

impl Axis {
    /// Decodes the low two orientation bits. Value `3` is not a valid shaft axis.
    pub const fn from_orient(orient: u32) -> Option<Self> {
        match orient & 0b11 {
            0 => Some(Self::Z),
            1 => Some(Self::X),
            2 => Some(Self::Y),
            _ => None,
        }
    }

    /// Encodes this axis for the existing block orientation field.
    pub const fn orient(self) -> u32 {
        self as u32
    }

    /// Returns the two end faces of this axis.
    pub const fn end_faces(self) -> (Face, Face) {
        match self {
            Self::X => (Face::NegativeX, Face::PositiveX),
            Self::Y => (Face::NegativeY, Face::PositiveY),
            Self::Z => (Face::NegativeZ, Face::PositiveZ),
        }
    }

    /// Returns whether `face` lies on this axis.
    pub const fn contains_face(self, face: Face) -> bool {
        face.axis() as u8 == self as u8
    }
}

/// One of the six block faces.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
#[repr(u8)]
pub enum Face {
    NegativeX = 0,
    PositiveX = 1,
    NegativeY = 2,
    PositiveY = 3,
    NegativeZ = 4,
    PositiveZ = 5,
}

impl Face {
    /// Stable traversal order used by graph rebuilds.
    pub const ALL: [Self; 6] = [
        Self::NegativeX,
        Self::PositiveX,
        Self::NegativeY,
        Self::PositiveY,
        Self::NegativeZ,
        Self::PositiveZ,
    ];

    /// Returns the unit block offset for this face.
    pub const fn offset(self) -> (i32, i32, i32) {
        match self {
            Self::NegativeX => (-1, 0, 0),
            Self::PositiveX => (1, 0, 0),
            Self::NegativeY => (0, -1, 0),
            Self::PositiveY => (0, 1, 0),
            Self::NegativeZ => (0, 0, -1),
            Self::PositiveZ => (0, 0, 1),
        }
    }

    /// Returns the face looking back toward the current block.
    pub const fn opposite(self) -> Self {
        match self {
            Self::NegativeX => Self::PositiveX,
            Self::PositiveX => Self::NegativeX,
            Self::NegativeY => Self::PositiveY,
            Self::PositiveY => Self::NegativeY,
            Self::NegativeZ => Self::PositiveZ,
            Self::PositiveZ => Self::NegativeZ,
        }
    }

    /// Returns the coordinate axis normal to this face.
    pub const fn axis(self) -> Axis {
        match self {
            Self::NegativeX | Self::PositiveX => Axis::X,
            Self::NegativeY | Self::PositiveY => Axis::Y,
            Self::NegativeZ | Self::PositiveZ => Axis::Z,
        }
    }

    const fn bit(self) -> u8 {
        1 << self as u8
    }
}

/// Exact relative angular-motion transform between two connected nodes.
///
/// `sign` is `-1` or `1`; `speed_pow2` represents a power-of-two speed ratio.
/// Keeping ratios as an integer exponent makes path composition and cycle
/// consistency checks exact instead of accumulating floating-point error.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
pub struct MotionTransform {
    pub sign: i8,
    pub speed_pow2: i16,
}

impl MotionTransform {
    /// No direction or speed change.
    pub const IDENTITY: Self = Self {
        sign: 1,
        speed_pow2: 0,
    };

    /// Creates a normalized transform. Zero is treated as a positive sign.
    pub const fn new(sign: i8, speed_pow2: i16) -> Self {
        Self {
            sign: if sign < 0 { -1 } else { 1 },
            speed_pow2,
        }
    }

    /// Exactly composes `self` followed by `next`.
    ///
    /// Panics only if the exact exponent is outside the `i16` representation.
    /// Graph traversal uses [`Self::checked_compose`] and reports that case as a
    /// kinematic conflict instead.
    pub fn compose(self, next: Self) -> Self {
        self.checked_compose(next)
            .expect("mechanical motion exponent overflow")
    }

    /// Checked exact composition used by untrusted world topology.
    pub const fn checked_compose(self, next: Self) -> Option<Self> {
        let Some(speed_pow2) = self.speed_pow2.checked_add(next.speed_pow2) else {
            return None;
        };
        Some(Self::new(self.sign * next.sign, speed_pow2))
    }

    /// Returns the exact inverse transform when its exponent is representable.
    pub const fn inverse(self) -> Option<Self> {
        let Some(speed_pow2) = self.speed_pow2.checked_neg() else {
            return None;
        };
        Some(Self::new(self.sign, speed_pow2))
    }

    /// Applies only the unsigned speed ratio to a magnitude.
    pub fn scale_magnitude(self, magnitude: f32) -> f32 {
        scale_pow2(magnitude, self.speed_pow2)
    }

    /// Applies direction and speed ratio to a signed angular velocity.
    pub fn apply_signed(self, angular_velocity: f32) -> f32 {
        self.scale_magnitude(angular_velocity) * f32::from(self.sign)
    }
}

/// Resolved local motion and load for one node in a completed network.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct MechanicalMotion {
    pub network_id: MechanicalNetworkId,
    /// Exact transform from the network's canonical member to this node.
    pub transform: MotionTransform,
    pub rpm: f32,
    /// Signed local rotation direction: `-1`, `0`, or `1`.
    pub direction: i8,
    /// Total equivalent network demand expressed at this node's ratio.
    pub load: f32,
    /// Remaining equivalent capacity expressed at this node's ratio.
    pub available_load: f32,
}

/// Compact connection-port mask for a mechanical component.
///
/// Future sources, modifiers, gears, and consumers can expose any combination
/// of faces without changing the graph storage format.
#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq, Serialize, Deserialize)]
pub struct MechanicalPorts(u8);

impl MechanicalPorts {
    /// A component with no mechanical connection.
    pub const NONE: Self = Self(0);

    /// A component accepting mechanical connections on all six faces.
    pub const ALL: Self = Self(0b00_111111);

    /// Creates a mask containing one face.
    pub const fn one(face: Face) -> Self {
        Self(face.bit())
    }

    /// Creates a mask containing both ends of an axis.
    pub const fn axial(axis: Axis) -> Self {
        let (negative, positive) = axis.end_faces();
        Self(negative.bit() | positive.bit())
    }

    /// Adds a face to this mask.
    pub const fn with(self, face: Face) -> Self {
        Self(self.0 | face.bit())
    }

    /// Returns whether this component exposes `face`.
    pub const fn contains(self, face: Face) -> bool {
        self.0 & face.bit() != 0
    }
}

/// Functional role of a mechanical node.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
pub enum MechanicalRole {
    PowerSource,
    PowerTransfer,
    PowerModifier,
    PowerConsumer,
}

/// Stable built-in kind plus an extension point for later machine block IDs.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
pub enum MechanicalKind {
    WoodenShaft,
    IronShaft,
    SmallWoodenGear,
    LargeWoodenGear,
    IronGear,
    WaterWheel,
    WindmillHub,
    MechanicalCrusher,
    MechanicalSaw,
    ConveyorBelt,
    MechanicalPump,
    MechanicalGenerator,
    Custom(u32),
}

impl MechanicalKind {
    /// Maps a registered block ID to a built-in mechanical kind.
    pub const fn from_block_id(block_id: u32) -> Option<Self> {
        match block_id {
            WOODEN_SHAFT_ID => Some(Self::WoodenShaft),
            IRON_SHAFT_ID => Some(Self::IronShaft),
            SMALL_WOODEN_GEAR_ID => Some(Self::SmallWoodenGear),
            LARGE_WOODEN_GEAR_ID => Some(Self::LargeWoodenGear),
            IRON_GEAR_ID => Some(Self::IronGear),
            WATER_WHEEL_ID => Some(Self::WaterWheel),
            WINDMILL_HUB_ID => Some(Self::WindmillHub),
            MECHANICAL_CRUSHER_ID => Some(Self::MechanicalCrusher),
            MECHANICAL_SAW_ID => Some(Self::MechanicalSaw),
            CONVEYOR_BELT_ID => Some(Self::ConveyorBelt),
            MECHANICAL_PUMP_ID => Some(Self::MechanicalPump),
            MECHANICAL_GENERATOR_ID => Some(Self::MechanicalGenerator),
            _ => None,
        }
    }

    /// Returns the world block ID represented by this kind.
    pub const fn block_id(self) -> u32 {
        match self {
            Self::WoodenShaft => WOODEN_SHAFT_ID,
            Self::IronShaft => IRON_SHAFT_ID,
            Self::SmallWoodenGear => SMALL_WOODEN_GEAR_ID,
            Self::LargeWoodenGear => LARGE_WOODEN_GEAR_ID,
            Self::IronGear => IRON_GEAR_ID,
            Self::WaterWheel => WATER_WHEEL_ID,
            Self::WindmillHub => WINDMILL_HUB_ID,
            Self::MechanicalCrusher => MECHANICAL_CRUSHER_ID,
            Self::MechanicalSaw => MECHANICAL_SAW_ID,
            Self::ConveyorBelt => CONVEYOR_BELT_ID,
            Self::MechanicalPump => MECHANICAL_PUMP_ID,
            Self::MechanicalGenerator => MECHANICAL_GENERATOR_ID,
            Self::Custom(block_id) => block_id,
        }
    }

    /// Returns whether this kind is one of the two shaft materials.
    pub const fn is_shaft(self) -> bool {
        matches!(self, Self::WoodenShaft | Self::IronShaft)
    }

    /// Returns whether this kind is a built-in gear.
    pub const fn is_gear(self) -> bool {
        matches!(
            self,
            Self::SmallWoodenGear | Self::LargeWoodenGear | Self::IronGear
        )
    }

    /// Returns whether this kind derives mechanical power from the environment.
    pub const fn is_source(self) -> bool {
        matches!(self, Self::WaterWheel | Self::WindmillHub)
    }

    pub const fn is_machine(self) -> bool {
        matches!(self, Self::MechanicalCrusher | Self::MechanicalSaw)
    }

    pub const fn is_consumer(self) -> bool {
        matches!(
            self,
            Self::MechanicalCrusher
                | Self::MechanicalSaw
                | Self::ConveyorBelt
                | Self::MechanicalPump
                | Self::MechanicalGenerator
        )
    }

    /// Returns the exact base-two size order used by gear ratios.
    pub const fn gear_order(self) -> Option<i16> {
        match gear_order(self.block_id()) {
            Some(order) => Some(order as i16),
            None => None,
        }
    }
}

/// Runtime descriptor for one loaded mechanical block.
///
/// This is block-derived state, not the graph itself. `produced`, `consumed`,
/// `rpm`, and `direction` let future source/consumer implementations use the
/// same graph API without adding global registries or graph-specific variants.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct MechanicalNode {
    pub kind: MechanicalKind,
    pub axis: Axis,
    pub role: MechanicalRole,
    pub ports: MechanicalPorts,
    pub capacity: f32,
    pub produced: f32,
    pub consumed: f32,
    pub rpm: f32,
    pub direction: i8,
}

impl MechanicalNode {
    /// Creates a built-in shaft or gear descriptor from its block and orientation.
    pub fn from_block(block_id: u32, orient: u32) -> Result<Self, MechanicalGraphError> {
        let kind = MechanicalKind::from_block_id(block_id)
            .ok_or(MechanicalGraphError::UnsupportedBlock(block_id))?;
        let axis = if matches!(
            kind,
            MechanicalKind::ConveyorBelt | MechanicalKind::MechanicalPump
        ) {
            Axis::Z
        } else {
            Axis::from_orient(orient).ok_or(MechanicalGraphError::InvalidOrientation(orient))?
        };
        let capacity = if kind.is_shaft() {
            shaft_capacity(block_id)
        } else if kind.is_gear() {
            gear_capacity(block_id)
        } else if kind.is_source() {
            Some(match kind {
                MechanicalKind::WaterWheel => 64.0,
                MechanicalKind::WindmillHub => 80.0,
                _ => unreachable!(),
            })
        } else if kind.is_consumer() {
            Some(64.0)
        } else {
            None
        }
        .ok_or(MechanicalGraphError::UnsupportedBlock(block_id))?;

        Ok(Self {
            kind,
            axis,
            role: if kind.is_source() {
                MechanicalRole::PowerSource
            } else if kind.is_consumer() {
                MechanicalRole::PowerConsumer
            } else if kind.is_gear() {
                MechanicalRole::PowerModifier
            } else {
                MechanicalRole::PowerTransfer
            },
            ports: if kind.is_gear() || kind == MechanicalKind::ConveyorBelt {
                MechanicalPorts::ALL
            } else {
                MechanicalPorts::axial(axis)
            },
            capacity,
            produced: 0.0,
            consumed: if kind == MechanicalKind::ConveyorBelt {
                1.0
            } else {
                0.0
            },
            rpm: 0.0,
            direction: 0,
        })
    }

    /// Creates an extensible component descriptor for later machine kinds.
    pub fn custom(
        block_id: u32,
        axis: Axis,
        role: MechanicalRole,
        ports: MechanicalPorts,
        capacity: f32,
    ) -> Self {
        Self {
            kind: MechanicalKind::Custom(block_id),
            axis,
            role,
            ports,
            capacity: sanitize_capacity(capacity),
            produced: 0.0,
            consumed: 0.0,
            rpm: 0.0,
            direction: 0,
        }
    }

    /// Configures this descriptor as a power source.
    pub fn with_source(mut self, produced: f32, rpm: f32, direction: i8) -> Self {
        self.role = MechanicalRole::PowerSource;
        self.produced = sanitize_non_negative(produced);
        self.consumed = 0.0;
        self.rpm = sanitize_non_negative(rpm);
        self.direction = direction.signum();
        self
    }

    /// Configures this descriptor as a power consumer.
    pub fn with_consumer(mut self, consumed: f32) -> Self {
        self.role = MechanicalRole::PowerConsumer;
        self.produced = 0.0;
        self.consumed = sanitize_non_negative(consumed);
        self.rpm = 0.0;
        self.direction = 0;
        self
    }
}

fn sanitize_non_negative(value: f32) -> f32 {
    if value.is_finite() {
        value.max(0.0)
    } else {
        0.0
    }
}

fn sanitize_capacity(value: f32) -> f32 {
    if value.is_finite() && value >= 0.0 {
        value
    } else {
        f32::MAX
    }
}

fn scale_pow2(value: f32, exponent: i16) -> f32 {
    let scaled = value * 2.0_f32.powi(i32::from(exponent));
    if scaled.is_nan() {
        0.0
    } else if scaled == f32::INFINITY {
        f32::MAX
    } else if scaled == f32::NEG_INFINITY {
        -f32::MAX
    } else {
        scaled
    }
}

fn motion_approximately_equal(first: f32, second: f32) -> bool {
    let tolerance = POWER_EPSILON * first.abs().max(second.abs()).max(1.0);
    (first - second).abs() <= tolerance
}

/// Monotonically allocated ID for one completed network generation.
///
/// IDs are process-local derived state and are intentionally not persisted.
#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, Serialize, Deserialize)]
pub struct MechanicalNetworkId(pub u64);

/// A completed connected component and its aggregate mechanical state.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MechanicalNetwork {
    pub id: MechanicalNetworkId,
    pub members: Vec<BlockPos>,
    pub sources: Vec<BlockPos>,
    pub consumers: Vec<BlockPos>,
    pub produced: f32,
    pub consumed: f32,
    pub rpm: f32,
    /// Signed rotation direction: `-1`, `0`, or `1`.
    pub direction: i8,
    pub overloaded: bool,
    /// Lowest transfer capacity in the network.
    pub capacity: f32,
    /// Remaining equivalent load before either supply or capacity is exhausted.
    pub available_load: f32,
    /// At least one cycle implied two different exact transforms for a node.
    pub kinematic_conflict: bool,
    /// Connected sources demanded incompatible signed local RPM values.
    pub source_conflict: bool,
}

/// Error returned when a block event cannot be represented in the loaded graph.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MechanicalGraphError {
    InactiveChunk(ChunkPos),
    UnsupportedBlock(u32),
    InvalidOrientation(u32),
    WrongRole(BlockPos, MechanicalRole),
}

impl fmt::Display for MechanicalGraphError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InactiveChunk(chunk) => write!(
                formatter,
                "mechanical node belongs to inactive chunk ({}, {}, {})",
                chunk.x, chunk.y, chunk.z
            ),
            Self::UnsupportedBlock(block_id) => {
                write!(
                    formatter,
                    "block {block_id} is not a registered mechanical node"
                )
            }
            Self::InvalidOrientation(orient) => {
                write!(
                    formatter,
                    "orientation {orient} has no valid mechanical axis"
                )
            }
            Self::WrongRole(pos, role) => write!(
                formatter,
                "mechanical node at ({}, {}, {}) does not have the required {:?} role",
                pos.x, pos.y, pos.z, role
            ),
        }
    }
}

impl Error for MechanicalGraphError {}

/// Result of one budgeted graph update.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RebuildReport {
    /// Unique nodes visited during this call.
    pub processed_nodes: usize,
    /// Connected components committed during this call.
    pub completed_networks: usize,
    /// Whether more dirty work remains for a later frame.
    pub pending: bool,
}

/// Result of changing source/consumer runtime values without touching topology.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct RuntimeUpdate {
    /// Completed network that was republished, or `None` while topology is pending.
    pub network_id: Option<MechanicalNetworkId>,
    /// Whether the sanitized runtime value actually changed.
    pub changed: bool,
    /// Current network overload state after republishing.
    pub overloaded: bool,
}

#[derive(Debug)]
struct RebuildJob {
    seed: BlockPos,
    frontier: VecDeque<BlockPos>,
    seen: HashSet<BlockPos>,
    transforms: HashMap<BlockPos, MotionTransform>,
    members: Vec<BlockPos>,
    sources: Vec<BlockPos>,
    consumers: Vec<BlockPos>,
    canonical_pos: BlockPos,
    canonical_transform: MotionTransform,
    produced: f32,
    consumed: f32,
    capacity: f32,
    source_seed_velocity: Option<f32>,
    kinematic_conflict: bool,
    source_conflict: bool,
}

impl RebuildJob {
    fn new(seed: BlockPos) -> Self {
        let mut frontier = VecDeque::new();
        frontier.push_back(seed);
        let mut seen = HashSet::new();
        seen.insert(seed);
        let mut transforms = HashMap::new();
        transforms.insert(seed, MotionTransform::IDENTITY);

        Self {
            seed,
            frontier,
            seen,
            transforms,
            members: Vec::new(),
            sources: Vec::new(),
            consumers: Vec::new(),
            canonical_pos: seed,
            canonical_transform: MotionTransform::IDENTITY,
            produced: 0.0,
            consumed: 0.0,
            capacity: f32::MAX,
            source_seed_velocity: None,
            kinematic_conflict: false,
            source_conflict: false,
        }
    }

    fn visit(&mut self, pos: BlockPos, node: MechanicalNode, transform: MotionTransform) {
        self.members.push(pos);
        if pos < self.canonical_pos {
            self.canonical_pos = pos;
            self.canonical_transform = transform;
        }

        let equivalent_capacity =
            scale_pow2(sanitize_capacity(node.capacity), transform.speed_pow2);
        self.capacity = self.capacity.min(equivalent_capacity);

        match node.role {
            MechanicalRole::PowerSource => {
                let produced = sanitize_non_negative(node.produced);
                let rpm = sanitize_non_negative(node.rpm);
                let direction = node.direction.signum();

                self.sources.push(pos);
                self.produced += scale_pow2(produced, transform.speed_pow2);

                if produced > POWER_EPSILON {
                    let local_velocity = rpm * f32::from(direction);
                    let Some(inverse) = transform.inverse() else {
                        self.kinematic_conflict = true;
                        return;
                    };
                    let implied_seed_velocity = inverse.apply_signed(local_velocity);
                    if let Some(existing) = self.source_seed_velocity {
                        self.source_conflict |=
                            !motion_approximately_equal(existing, implied_seed_velocity);
                    } else {
                        self.source_seed_velocity = Some(implied_seed_velocity);
                    }
                }
            }
            MechanicalRole::PowerConsumer => {
                self.consumers.push(pos);
                self.consumed +=
                    scale_pow2(sanitize_non_negative(node.consumed), transform.speed_pow2);
            }
            MechanicalRole::PowerTransfer | MechanicalRole::PowerModifier => {}
        }
    }
}

/// Loaded, event-driven mechanical connectivity graph.
///
/// A graph starts empty. Activate a chunk, register its mechanical blocks, and
/// call [`Self::rebuild_with_budget`] from the frame update until `pending` is
/// false. Placement/break and chunk activation events are the only operations
/// that schedule connectivity work.
#[derive(Debug)]
pub struct MechanicalGraph {
    active_chunks: HashSet<ChunkPos>,
    nodes: HashMap<BlockPos, MechanicalNode>,
    chunk_nodes: HashMap<ChunkPos, HashSet<BlockPos>>,
    networks: HashMap<MechanicalNetworkId, MechanicalNetwork>,
    node_networks: HashMap<BlockPos, MechanicalNetworkId>,
    node_motions: HashMap<BlockPos, MechanicalMotion>,
    dirty_queue: VecDeque<BlockPos>,
    dirty_set: HashSet<BlockPos>,
    active_job: Option<RebuildJob>,
    next_network_id: u64,
}

impl Default for MechanicalGraph {
    fn default() -> Self {
        Self::new()
    }
}

impl MechanicalGraph {
    /// Creates an empty graph. The first completed network receives ID 1.
    pub fn new() -> Self {
        Self {
            active_chunks: HashSet::new(),
            nodes: HashMap::new(),
            chunk_nodes: HashMap::new(),
            networks: HashMap::new(),
            node_networks: HashMap::new(),
            node_motions: HashMap::new(),
            dirty_queue: VecDeque::new(),
            dirty_set: HashSet::new(),
            active_job: None,
            next_network_id: 1,
        }
    }

    /// Marks a chunk active before its mechanical block placements are registered.
    ///
    /// Returns `true` when the chunk changed from inactive to active.
    pub fn activate_chunk(&mut self, chunk: ChunkPos) -> bool {
        self.active_chunks.insert(chunk)
    }

    /// Removes every node owned by a chunk and dirties networks crossing its border.
    ///
    /// The returned count is the number of removed mechanical nodes. Reloading
    /// code should activate the chunk and register its current placements again.
    pub fn deactivate_chunk(&mut self, chunk: ChunkPos) -> usize {
        if !self.active_chunks.remove(&chunk) {
            return 0;
        }

        self.cancel_active_job();
        let positions: Vec<_> = self
            .chunk_nodes
            .remove(&chunk)
            .unwrap_or_default()
            .into_iter()
            .collect();

        if positions.is_empty() {
            return 0;
        }

        let mut affected = positions.clone();
        for pos in &positions {
            affected.extend(Face::ALL.map(|face| pos.adjacent(face)));
        }
        self.invalidate_networks_touching(&affected);

        for pos in &positions {
            self.nodes.remove(pos);
            self.node_networks.remove(pos);
            self.node_motions.remove(pos);
            self.dirty_set.remove(pos);
        }

        for pos in affected {
            if pos.chunk() != chunk {
                self.enqueue_dirty(pos);
            }
        }

        positions.len()
    }

    /// Registers or updates a built-in mechanical block placement.
    ///
    /// Returns `true` when the loaded node changed. The containing chunk must
    /// already be active.
    pub fn upsert_node(
        &mut self,
        pos: BlockPos,
        block_id: u32,
        orient: u32,
    ) -> Result<bool, MechanicalGraphError> {
        let node = MechanicalNode::from_block(block_id, orient)?;
        self.upsert_component(pos, node)
    }

    /// Alias for [`Self::upsert_node`] used while initially scanning a chunk.
    pub fn register_node(
        &mut self,
        pos: BlockPos,
        block_id: u32,
        orient: u32,
    ) -> Result<bool, MechanicalGraphError> {
        self.upsert_node(pos, block_id, orient)
    }

    /// Registers or updates an extensible source, transfer, modifier, or consumer.
    ///
    /// This is the extension point for later gears and machines. Connectivity is
    /// defined by matching ports on adjacent blocks.
    pub fn upsert_component(
        &mut self,
        pos: BlockPos,
        node: MechanicalNode,
    ) -> Result<bool, MechanicalGraphError> {
        let chunk = pos.chunk();
        if !self.active_chunks.contains(&chunk) {
            return Err(MechanicalGraphError::InactiveChunk(chunk));
        }
        if self.nodes.get(&pos) == Some(&node) {
            return Ok(false);
        }

        self.cancel_active_job();
        let affected = positions_with_neighbours(pos);
        self.invalidate_networks_touching(&affected);

        self.nodes.insert(pos, node);
        self.chunk_nodes.entry(chunk).or_default().insert(pos);
        for affected_pos in affected {
            self.enqueue_dirty(affected_pos);
        }
        Ok(true)
    }

    /// Removes a loaded mechanical node and schedules affected components.
    pub fn remove_node(&mut self, pos: BlockPos) -> Option<MechanicalNode> {
        if !self.nodes.contains_key(&pos) {
            return None;
        }

        self.cancel_active_job();
        let affected = positions_with_neighbours(pos);
        self.invalidate_networks_touching(&affected);

        let removed = self.nodes.remove(&pos);
        self.node_networks.remove(&pos);
        self.node_motions.remove(&pos);
        self.dirty_set.remove(&pos);
        if let Some(chunk_positions) = self.chunk_nodes.get_mut(&pos.chunk()) {
            chunk_positions.remove(&pos);
            if chunk_positions.is_empty() {
                self.chunk_nodes.remove(&pos.chunk());
            }
        }

        for affected_pos in affected {
            if affected_pos != pos {
                self.enqueue_dirty(affected_pos);
            }
        }
        removed
    }

    /// Marks a node and its adjacent networks dirty after a connection-state change.
    ///
    /// Returns `false` when no loaded mechanical node exists at `pos`.
    pub fn mark_dirty(&mut self, pos: BlockPos) -> bool {
        if !self.nodes.contains_key(&pos) {
            return false;
        }
        self.cancel_active_job();
        let affected = positions_with_neighbours(pos);
        self.invalidate_networks_touching(&affected);
        for affected_pos in affected {
            self.enqueue_dirty(affected_pos);
        }
        true
    }

    /// Advances pending component rebuilds by at most `node_budget` unique nodes.
    ///
    /// A component is published atomically only after its traversal completes.
    /// Until then, [`Self::network_at`] returns `None` for its invalidated nodes.
    pub fn rebuild_with_budget(&mut self, node_budget: usize) -> RebuildReport {
        let mut report = RebuildReport::default();
        let mut work_remaining = node_budget;

        while work_remaining > 0 {
            if self.active_job.is_none() && !self.start_next_job(&mut work_remaining) {
                break;
            }

            let mut job = self
                .active_job
                .take()
                .expect("a rebuild job was started above");
            let Some(pos) = job.frontier.pop_front() else {
                self.finish_job(job);
                report.completed_networks += 1;
                continue;
            };
            work_remaining -= 1;

            let Some(node) = self.nodes.get(&pos).copied() else {
                if job.frontier.is_empty() {
                    self.finish_job(job);
                    report.completed_networks += 1;
                } else {
                    self.active_job = Some(job);
                }
                continue;
            };
            if !self.active_chunks.contains(&pos.chunk()) {
                if job.frontier.is_empty() {
                    self.finish_job(job);
                    report.completed_networks += 1;
                } else {
                    self.active_job = Some(job);
                }
                continue;
            }

            let transform = job
                .transforms
                .get(&pos)
                .copied()
                .unwrap_or(MotionTransform::IDENTITY);
            job.visit(pos, node, transform);
            report.processed_nodes += 1;

            let connected = self.connected_neighbours(pos, node);
            for (neighbour, edge_transform) in connected.into_iter().flatten() {
                if let Some(network_id) = self.node_networks.get(&neighbour).copied() {
                    // Invalidate only the aggregate. Per-node mappings remain
                    // lazy/stale until this budgeted traversal overwrites them.
                    self.networks.remove(&network_id);
                }

                let expected = transform.checked_compose(edge_transform);
                if expected.is_none() {
                    job.kinematic_conflict = true;
                }
                let expected = expected.unwrap_or(transform);
                if let Some(existing) = job.transforms.get(&neighbour) {
                    job.kinematic_conflict |= *existing != expected;
                } else {
                    job.transforms.insert(neighbour, expected);
                }
                if job.seen.insert(neighbour) {
                    job.frontier.push_back(neighbour);
                }
            }

            if job.frontier.is_empty() {
                self.finish_job(job);
                report.completed_networks += 1;
            } else {
                self.active_job = Some(job);
            }
        }

        report.pending = self.has_pending_rebuild();
        report
    }

    /// Alias suited to a per-frame update loop.
    pub fn update(&mut self, node_budget: usize) -> RebuildReport {
        self.rebuild_with_budget(node_budget)
    }

    /// Completes all currently pending rebuild work.
    ///
    /// This is useful during loading screens and deterministic tests. Real-time
    /// gameplay should normally use [`Self::rebuild_with_budget`].
    pub fn rebuild_all(&mut self) -> RebuildReport {
        let mut total = RebuildReport::default();
        loop {
            let report = self.rebuild_with_budget(usize::MAX);
            total.processed_nodes += report.processed_nodes;
            total.completed_networks += report.completed_networks;
            total.pending = report.pending;
            if !report.pending {
                return total;
            }
        }
    }

    /// Returns whether topology work remains for a future frame.
    pub fn has_pending_rebuild(&self) -> bool {
        self.active_job.is_some() || !self.dirty_set.is_empty()
    }

    /// Returns whether a chunk currently participates in the graph.
    pub fn is_chunk_active(&self, chunk: ChunkPos) -> bool {
        self.active_chunks.contains(&chunk)
    }

    /// Number of active chunks.
    pub fn active_chunk_count(&self) -> usize {
        self.active_chunks.len()
    }

    /// Number of loaded mechanical nodes.
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    /// Iterates over loaded mechanical nodes in unspecified order.
    ///
    /// This is intended for render snapshots and diagnostics. Connectivity
    /// updates remain event-driven; callers must not use it to rebuild graphs.
    pub fn nodes(&self) -> impl Iterator<Item = (BlockPos, &MechanicalNode)> {
        self.nodes.iter().map(|(&pos, node)| (pos, node))
    }

    /// Number of completed, currently valid networks.
    pub fn network_count(&self) -> usize {
        self.networks.len()
    }

    /// Returns the loaded descriptor at a block.
    pub fn node(&self, pos: BlockPos) -> Option<&MechanicalNode> {
        self.nodes.get(&pos)
    }

    /// Returns resolved local motion in constant expected time.
    ///
    /// Motion entries use the same lazy invalidation as node-network mappings:
    /// an entry whose aggregate network was invalidated is filtered out without
    /// an O(network-size) cleanup pass.
    pub fn motion_at(&self, pos: BlockPos) -> Option<MechanicalMotion> {
        let motion = self.node_motions.get(&pos).copied()?;
        (self.nodes.contains_key(&pos)
            && self.active_chunks.contains(&pos.chunk())
            && self.node_networks.get(&pos) == Some(&motion.network_id)
            && self.networks.contains_key(&motion.network_id))
        .then_some(motion)
    }

    /// Returns the completed network ID containing a block.
    pub fn network_id_at(&self, pos: BlockPos) -> Option<MechanicalNetworkId> {
        self.node_networks
            .get(&pos)
            .copied()
            .filter(|network_id| self.networks.contains_key(network_id))
    }

    /// Returns the completed network containing a block.
    pub fn network_at(&self, pos: BlockPos) -> Option<&MechanicalNetwork> {
        self.network_id_at(pos)
            .and_then(|network_id| self.networks.get(&network_id))
    }

    /// Looks up a completed network by ID.
    pub fn network(&self, id: MechanicalNetworkId) -> Option<&MechanicalNetwork> {
        self.networks.get(&id)
    }

    /// Iterates over completed networks in unspecified order.
    pub fn networks(&self) -> impl Iterator<Item = &MechanicalNetwork> {
        self.networks.values()
    }

    /// Updates an environmental source without invalidating connectivity.
    ///
    /// A completed network is republished under the same ID, so low-frequency
    /// water/wind sampling cannot create topology churn or visual phase jumps.
    pub fn set_source_output(
        &mut self,
        pos: BlockPos,
        produced: f32,
        rpm: f32,
        direction: i8,
    ) -> Result<RuntimeUpdate, MechanicalGraphError> {
        if !self.active_chunks.contains(&pos.chunk()) {
            return Err(MechanicalGraphError::InactiveChunk(pos.chunk()));
        }
        let Some(node) = self.nodes.get_mut(&pos) else {
            return Err(MechanicalGraphError::UnsupportedBlock(0));
        };
        if node.role != MechanicalRole::PowerSource {
            return Err(MechanicalGraphError::WrongRole(
                pos,
                MechanicalRole::PowerSource,
            ));
        }

        let produced = sanitize_non_negative(produced);
        let rpm = sanitize_non_negative(rpm);
        let direction = if produced <= POWER_EPSILON || rpm <= POWER_EPSILON {
            0
        } else {
            direction.signum()
        };
        let changed = !motion_approximately_equal(node.produced, produced)
            || !motion_approximately_equal(node.rpm, rpm)
            || node.direction != direction;
        if !changed {
            let network_id = self.network_id_at(pos);
            return Ok(RuntimeUpdate {
                network_id,
                changed: false,
                overloaded: network_id
                    .and_then(|id| self.networks.get(&id))
                    .is_some_and(|network| network.overloaded),
            });
        }

        node.produced = produced;
        node.rpm = rpm;
        node.direction = direction;
        let network_id = self.network_id_at(pos);
        let overloaded = network_id
            .map(|id| self.republish_network_runtime(id))
            .unwrap_or(false);
        Ok(RuntimeUpdate {
            network_id,
            changed: true,
            overloaded,
        })
    }

    /// Updates one machine load while preserving the completed topology.
    pub fn set_consumer_load(
        &mut self,
        pos: BlockPos,
        consumed: f32,
    ) -> Result<RuntimeUpdate, MechanicalGraphError> {
        if !self.active_chunks.contains(&pos.chunk()) {
            return Err(MechanicalGraphError::InactiveChunk(pos.chunk()));
        }
        let Some(node) = self.nodes.get_mut(&pos) else {
            return Err(MechanicalGraphError::UnsupportedBlock(0));
        };
        if node.role != MechanicalRole::PowerConsumer {
            return Err(MechanicalGraphError::WrongRole(
                pos,
                MechanicalRole::PowerConsumer,
            ));
        }

        let consumed = sanitize_non_negative(consumed);
        let changed = !motion_approximately_equal(node.consumed, consumed);
        if !changed {
            let network_id = self.network_id_at(pos);
            return Ok(RuntimeUpdate {
                network_id,
                changed: false,
                overloaded: network_id
                    .and_then(|id| self.networks.get(&id))
                    .is_some_and(|network| network.overloaded),
            });
        }

        node.consumed = consumed;
        let network_id = self.network_id_at(pos);
        let overloaded = network_id
            .map(|id| self.republish_network_runtime(id))
            .unwrap_or(false);
        Ok(RuntimeUpdate {
            network_id,
            changed: true,
            overloaded,
        })
    }

    /// Returns whether two loaded adjacent components satisfy their contact rule.
    pub fn are_connected(&self, first: BlockPos, second: BlockPos) -> bool {
        self.transform_between(first, second).is_some()
    }

    /// Returns the exact motion transform from `first` to adjacent `second`.
    pub fn transform_between(&self, first: BlockPos, second: BlockPos) -> Option<MotionTransform> {
        let Some(first_node) = self.nodes.get(&first).copied() else {
            return None;
        };
        let Some(second_node) = self.nodes.get(&second).copied() else {
            return None;
        };
        if !self.active_chunks.contains(&first.chunk())
            || !self.active_chunks.contains(&second.chunk())
        {
            return None;
        }

        Face::ALL
            .into_iter()
            .find(|face| first.adjacent(*face) == second)
            .and_then(|face| connection_transform(first_node, second_node, face))
    }

    fn start_next_job(&mut self, work_remaining: &mut usize) -> bool {
        if self.dirty_set.is_empty() {
            // BlockPos has no destructor, so replacing the stale queue is
            // constant-time apart from releasing its allocation.
            self.dirty_queue = VecDeque::new();
            return false;
        }

        while *work_remaining > 0 {
            let Some(seed) = self.dirty_queue.pop_front() else {
                return false;
            };
            if !self.dirty_set.remove(&seed) {
                *work_remaining -= 1;
                continue;
            }
            if !self.nodes.contains_key(&seed) || !self.active_chunks.contains(&seed.chunk()) {
                *work_remaining -= 1;
                continue;
            }
            if let Some(network_id) = self.node_networks.get(&seed).copied() {
                if self.networks.contains_key(&network_id) {
                    *work_remaining -= 1;
                    continue;
                }
                self.node_networks.remove(&seed);
            }
            self.active_job = Some(RebuildJob::new(seed));
            return true;
        }
        false
    }

    fn finish_job(&mut self, mut job: RebuildJob) {
        for pos in &job.seen {
            self.dirty_set.remove(pos);
        }
        if job.members.is_empty() {
            return;
        }

        job.members.sort_unstable();
        job.sources.sort_unstable();
        job.consumers.sort_unstable();

        let canonical_inverse = match job.canonical_transform.inverse() {
            Some(transform) => transform,
            None => {
                job.kinematic_conflict = true;
                MotionTransform::IDENTITY
            }
        };
        for transform in job.transforms.values_mut() {
            match canonical_inverse.checked_compose(*transform) {
                Some(normalized) if normalized.inverse().is_some() => *transform = normalized,
                Some(normalized) => {
                    *transform = normalized;
                    job.kinematic_conflict = true;
                }
                None => {
                    *transform = MotionTransform::IDENTITY;
                    job.kinematic_conflict = true;
                }
            }
        }

        let produced = canonical_inverse.scale_magnitude(job.produced);
        let consumed = canonical_inverse.scale_magnitude(job.consumed);
        let capacity = canonical_inverse.scale_magnitude(job.capacity);
        let source_velocity = job
            .source_seed_velocity
            .map(|velocity| job.canonical_transform.apply_signed(velocity))
            .unwrap_or(0.0);

        let insufficient_power = consumed > produced + POWER_EPSILON;
        let capacity_exceeded = consumed > capacity + POWER_EPSILON;
        let overloaded = job.kinematic_conflict
            || job.source_conflict
            || insufficient_power
            || capacity_exceeded;
        let available_load = if overloaded {
            0.0
        } else {
            (produced.min(capacity) - consumed).max(0.0)
        };
        let rpm = if overloaded {
            0.0
        } else {
            source_velocity.abs()
        };
        let direction = if overloaded || source_velocity.abs() <= POWER_EPSILON {
            0
        } else {
            source_velocity.signum() as i8
        };

        let id = self.allocate_network_id();
        for pos in &job.members {
            if let Some(previous_id) = self.node_networks.insert(*pos, id) {
                if previous_id != id {
                    self.networks.remove(&previous_id);
                }
            }
            let transform = job
                .transforms
                .get(pos)
                .copied()
                .unwrap_or(MotionTransform::IDENTITY);
            let local_velocity = if overloaded {
                0.0
            } else {
                transform.apply_signed(source_velocity)
            };
            let inverse = transform.inverse().unwrap_or(MotionTransform::IDENTITY);
            self.node_motions.insert(
                *pos,
                MechanicalMotion {
                    network_id: id,
                    transform,
                    rpm: local_velocity.abs(),
                    direction: if local_velocity.abs() <= POWER_EPSILON {
                        0
                    } else {
                        local_velocity.signum() as i8
                    },
                    load: inverse.scale_magnitude(consumed),
                    available_load: inverse.scale_magnitude(available_load),
                },
            );
        }
        self.networks.insert(
            id,
            MechanicalNetwork {
                id,
                members: job.members,
                sources: job.sources,
                consumers: job.consumers,
                produced,
                consumed,
                rpm,
                direction,
                overloaded,
                capacity,
                available_load,
                kinematic_conflict: job.kinematic_conflict,
                source_conflict: job.source_conflict,
            },
        );
    }

    fn republish_network_runtime(&mut self, id: MechanicalNetworkId) -> bool {
        let Some(previous) = self.networks.get(&id).cloned() else {
            return false;
        };

        let mut sources = Vec::new();
        let mut consumers = Vec::new();
        let mut produced = 0.0;
        let mut consumed = 0.0;
        let mut capacity = f32::MAX;
        let mut source_velocity = None;
        let mut source_conflict = false;
        let mut kinematic_conflict = previous.kinematic_conflict;

        for &pos in &previous.members {
            let Some(node) = self.nodes.get(&pos).copied() else {
                kinematic_conflict = true;
                continue;
            };
            let transform = self
                .node_motions
                .get(&pos)
                .map(|motion| motion.transform)
                .unwrap_or_else(|| {
                    kinematic_conflict = true;
                    MotionTransform::IDENTITY
                });
            capacity = capacity.min(scale_pow2(
                sanitize_capacity(node.capacity),
                transform.speed_pow2,
            ));
            match node.role {
                MechanicalRole::PowerSource => {
                    sources.push(pos);
                    let local_produced = sanitize_non_negative(node.produced);
                    produced += scale_pow2(local_produced, transform.speed_pow2);
                    if local_produced > POWER_EPSILON {
                        let Some(inverse) = transform.inverse() else {
                            kinematic_conflict = true;
                            continue;
                        };
                        let implied =
                            inverse.apply_signed(node.rpm * f32::from(node.direction.signum()));
                        if let Some(existing) = source_velocity {
                            source_conflict |= !motion_approximately_equal(existing, implied);
                        } else {
                            source_velocity = Some(implied);
                        }
                    }
                }
                MechanicalRole::PowerConsumer => {
                    consumers.push(pos);
                    consumed +=
                        scale_pow2(sanitize_non_negative(node.consumed), transform.speed_pow2);
                }
                MechanicalRole::PowerTransfer | MechanicalRole::PowerModifier => {}
            }
        }

        sources.sort_unstable();
        consumers.sort_unstable();
        let source_velocity = source_velocity.unwrap_or(0.0);
        let overloaded = kinematic_conflict
            || source_conflict
            || consumed > produced + POWER_EPSILON
            || consumed > capacity + POWER_EPSILON;
        let available_load = if overloaded {
            0.0
        } else {
            (produced.min(capacity) - consumed).max(0.0)
        };
        let canonical_velocity = if overloaded { 0.0 } else { source_velocity };

        for &pos in &previous.members {
            let Some(existing_motion) = self.node_motions.get(&pos).copied() else {
                continue;
            };
            let local_velocity = existing_motion.transform.apply_signed(canonical_velocity);
            let inverse = existing_motion
                .transform
                .inverse()
                .unwrap_or(MotionTransform::IDENTITY);
            self.node_motions.insert(
                pos,
                MechanicalMotion {
                    network_id: id,
                    transform: existing_motion.transform,
                    rpm: local_velocity.abs(),
                    direction: if local_velocity.abs() <= POWER_EPSILON {
                        0
                    } else {
                        local_velocity.signum() as i8
                    },
                    load: inverse.scale_magnitude(consumed),
                    available_load: inverse.scale_magnitude(available_load),
                },
            );
        }

        self.networks.insert(
            id,
            MechanicalNetwork {
                id,
                members: previous.members,
                sources,
                consumers,
                produced,
                consumed,
                rpm: canonical_velocity.abs(),
                direction: if canonical_velocity.abs() <= POWER_EPSILON {
                    0
                } else {
                    canonical_velocity.signum() as i8
                },
                overloaded,
                capacity,
                available_load,
                kinematic_conflict,
                source_conflict,
            },
        );
        overloaded
    }

    fn allocate_network_id(&mut self) -> MechanicalNetworkId {
        let id = MechanicalNetworkId(self.next_network_id);
        self.next_network_id = self
            .next_network_id
            .checked_add(1)
            .expect("mechanical network ID space exhausted");
        id
    }

    fn connected_neighbours(
        &self,
        pos: BlockPos,
        node: MechanicalNode,
    ) -> [Option<(BlockPos, MotionTransform)>; 6] {
        let mut neighbours = [None; 6];
        for (index, face) in Face::ALL.into_iter().enumerate() {
            let neighbour_pos = pos.adjacent(face);
            let Some(neighbour) = self.nodes.get(&neighbour_pos).copied() else {
                continue;
            };
            if !self.active_chunks.contains(&neighbour_pos.chunk()) {
                continue;
            }
            if let Some(transform) = connection_transform(node, neighbour, face) {
                neighbours[index] = Some((neighbour_pos, transform));
            }
        }
        neighbours
    }

    fn cancel_active_job(&mut self) {
        let Some(job) = self.active_job.take() else {
            return;
        };
        self.enqueue_dirty(job.seed);
    }

    fn invalidate_networks_touching(&mut self, positions: &[BlockPos]) {
        let network_ids: HashSet<_> = positions
            .iter()
            .filter_map(|pos| self.node_networks.get(pos).copied())
            .collect();

        for network_id in network_ids {
            self.networks.remove(&network_id);
        }
    }

    fn enqueue_dirty(&mut self, pos: BlockPos) {
        if self.nodes.contains_key(&pos)
            && self.active_chunks.contains(&pos.chunk())
            && self.dirty_set.insert(pos)
        {
            self.dirty_queue.push_back(pos);
        }
    }
}

fn connection_transform(
    first: MechanicalNode,
    second: MechanicalNode,
    contact_face: Face,
) -> Option<MotionTransform> {
    if !first.ports.contains(contact_face) || !second.ports.contains(contact_face.opposite()) {
        return None;
    }

    let first_is_shaft = first.kind.is_shaft();
    let second_is_shaft = second.kind.is_shaft();
    let first_is_gear = first.kind.is_gear();
    let second_is_gear = second.kind.is_gear();

    if first_is_shaft && second_is_shaft {
        return (first.axis == second.axis && first.axis.contains_face(contact_face))
            .then_some(MotionTransform::IDENTITY);
    }

    if (first_is_shaft && second_is_gear) || (first_is_gear && second_is_shaft) {
        return (first.axis == second.axis && first.axis.contains_face(contact_face))
            .then_some(MotionTransform::IDENTITY);
    }

    if first_is_gear && second_is_gear {
        if first.axis.contains_face(contact_face) || second.axis.contains_face(contact_face) {
            return None;
        }
        let first_order = first.kind.gear_order()?;
        let second_order = second.kind.gear_order()?;
        return Some(MotionTransform::new(-1, first_order - second_order));
    }

    // Future machines define their own valid contact faces through `ports`.
    Some(MotionTransform::IDENTITY)
}

fn positions_with_neighbours(pos: BlockPos) -> Vec<BlockPos> {
    let mut positions = Vec::with_capacity(7);
    positions.push(pos);
    positions.extend(Face::ALL.map(|face| pos.adjacent(face)));
    positions
}

#[cfg(test)]
mod tests {
    use super::*;

    fn active_graph(chunks: impl IntoIterator<Item = ChunkPos>) -> MechanicalGraph {
        let mut graph = MechanicalGraph::new();
        for chunk in chunks {
            graph.activate_chunk(chunk);
        }
        graph
    }

    fn place_shaft(graph: &mut MechanicalGraph, x: i32, y: i32, z: i32, axis: Axis) {
        graph
            .upsert_node(BlockPos::new(x, y, z), WOODEN_SHAFT_ID, axis.orient())
            .unwrap();
    }

    fn place_gear(graph: &mut MechanicalGraph, pos: BlockPos, block_id: u32, axis: Axis) {
        graph.upsert_node(pos, block_id, axis.orient()).unwrap();
    }

    fn assert_close(actual: f32, expected: f32) {
        assert!(
            (actual - expected).abs() <= POWER_EPSILON,
            "expected {expected}, got {actual}"
        );
    }

    #[test]
    fn straight_shaft_chain_transfers_one_network() {
        let mut graph = active_graph([ChunkPos::new(-1, 0, 0), ChunkPos::new(0, 0, 0)]);
        let source_pos = BlockPos::new(-1, 0, 0);
        let consumer_pos = BlockPos::new(3, 0, 0);
        let source = MechanicalNode::custom(
            200,
            Axis::X,
            MechanicalRole::PowerSource,
            MechanicalPorts::axial(Axis::X),
            f32::MAX,
        )
        .with_source(16.0, 24.0, -1);
        let consumer = MechanicalNode::custom(
            201,
            Axis::X,
            MechanicalRole::PowerConsumer,
            MechanicalPorts::axial(Axis::X),
            f32::MAX,
        )
        .with_consumer(8.0);

        graph.upsert_component(source_pos, source).unwrap();
        for x in 0..=2 {
            place_shaft(&mut graph, x, 0, 0, Axis::X);
        }
        graph.upsert_component(consumer_pos, consumer).unwrap();
        graph.rebuild_all();

        let network = graph.network_at(BlockPos::new(1, 0, 0)).unwrap();
        assert_eq!(network.members.len(), 5);
        assert_eq!(network.sources, vec![source_pos]);
        assert_eq!(network.consumers, vec![consumer_pos]);
        assert_eq!(network.produced, 16.0);
        assert_eq!(network.consumed, 8.0);
        assert_eq!(network.rpm, 24.0);
        assert_eq!(network.direction, -1);
        assert!(!network.overloaded);
        assert_eq!(network.capacity, 32.0);
    }

    #[test]
    fn removing_shaft_splits_network() {
        let mut graph = active_graph([ChunkPos::new(0, 0, 0)]);
        for x in 0..5 {
            place_shaft(&mut graph, x, 0, 0, Axis::X);
        }
        graph.rebuild_all();
        assert_eq!(graph.network_count(), 1);

        graph.remove_node(BlockPos::new(2, 0, 0));
        graph.rebuild_all();

        let left = graph.network_at(BlockPos::new(0, 0, 0)).unwrap();
        let right = graph.network_at(BlockPos::new(4, 0, 0)).unwrap();
        assert_ne!(left.id, right.id);
        assert_eq!(left.members.len(), 2);
        assert_eq!(right.members.len(), 2);
        assert_eq!(graph.network_count(), 2);
    }

    #[test]
    fn added_shaft_merges_two_networks_with_new_id() {
        let mut graph = active_graph([ChunkPos::new(0, 0, 0)]);
        for x in [0, 1, 3, 4] {
            place_shaft(&mut graph, x, 0, 0, Axis::X);
        }
        graph.rebuild_all();
        let old_left = graph.network_id_at(BlockPos::new(0, 0, 0)).unwrap();
        let old_right = graph.network_id_at(BlockPos::new(4, 0, 0)).unwrap();
        assert_ne!(old_left, old_right);

        place_shaft(&mut graph, 2, 0, 0, Axis::X);
        graph.rebuild_all();

        let merged = graph.network_at(BlockPos::new(2, 0, 0)).unwrap();
        assert_eq!(merged.members.len(), 5);
        assert_ne!(merged.id, old_left);
        assert_ne!(merged.id, old_right);
        assert_eq!(graph.network_count(), 1);
    }

    #[test]
    fn cyclic_component_finishes_with_a_small_budget() {
        let mut graph = active_graph([ChunkPos::new(0, 0, 0)]);
        let cycle_node = MechanicalNode::custom(
            202,
            Axis::Z,
            MechanicalRole::PowerTransfer,
            MechanicalPorts::ALL,
            64.0,
        );
        for pos in [
            BlockPos::new(0, 0, 0),
            BlockPos::new(1, 0, 0),
            BlockPos::new(1, 1, 0),
            BlockPos::new(0, 1, 0),
        ] {
            graph.upsert_component(pos, cycle_node).unwrap();
        }

        let mut visits = 0;
        for _ in 0..8 {
            let report = graph.rebuild_with_budget(1);
            visits += report.processed_nodes;
            if !report.pending {
                break;
            }
        }

        assert!(!graph.has_pending_rebuild());
        assert_eq!(visits, 4);
        assert_eq!(graph.network_count(), 1);
        assert_eq!(
            graph
                .network_at(BlockPos::new(0, 0, 0))
                .unwrap()
                .members
                .len(),
            4
        );
    }

    #[test]
    fn chunk_unload_cleans_nodes_and_reload_merges_border_network() {
        let left_chunk = ChunkPos::new(0, 0, 0);
        let right_chunk = ChunkPos::new(1, 0, 0);
        let mut graph = active_graph([left_chunk, right_chunk]);
        for x in 14..=17 {
            place_shaft(&mut graph, x, 0, 0, Axis::X);
        }
        graph.rebuild_all();
        assert_eq!(graph.network_count(), 1);

        assert_eq!(graph.deactivate_chunk(right_chunk), 2);
        graph.rebuild_all();
        assert_eq!(graph.node_count(), 2);
        assert!(graph.node(BlockPos::new(16, 0, 0)).is_none());
        assert_eq!(
            graph
                .network_at(BlockPos::new(15, 0, 0))
                .unwrap()
                .members
                .len(),
            2
        );

        graph.activate_chunk(right_chunk);
        place_shaft(&mut graph, 16, 0, 0, Axis::X);
        place_shaft(&mut graph, 17, 0, 0, Axis::X);
        graph.rebuild_all();

        let reloaded = graph.network_at(BlockPos::new(16, 0, 0)).unwrap();
        assert_eq!(reloaded.members.len(), 4);
        assert_eq!(graph.network_count(), 1);
    }

    #[test]
    fn perpendicular_shafts_do_not_connect() {
        let mut graph = active_graph([ChunkPos::new(0, 0, 0)]);
        place_shaft(&mut graph, 0, 0, 0, Axis::X);
        place_shaft(&mut graph, 1, 0, 0, Axis::Y);
        graph.rebuild_all();

        assert!(!graph.are_connected(BlockPos::new(0, 0, 0), BlockPos::new(1, 0, 0)));
        assert_eq!(graph.network_count(), 2);
    }

    #[test]
    fn zero_budget_preserves_pending_job() {
        let mut graph = active_graph([ChunkPos::new(0, 0, 0)]);
        for x in 0..4 {
            place_shaft(&mut graph, x, 0, 0, Axis::X);
        }

        let report = graph.rebuild_with_budget(0);
        assert_eq!(report.processed_nodes, 0);
        assert!(report.pending);
        assert_eq!(graph.network_count(), 0);

        let report = graph.rebuild_with_budget(2);
        assert_eq!(report.processed_nodes, 2);
        assert!(report.pending);
        assert_eq!(graph.network_count(), 0);

        graph.rebuild_all();
        assert_eq!(graph.network_count(), 1);
    }

    #[test]
    fn stale_queue_housekeeping_respects_the_work_budget() {
        let mut graph = active_graph((0..=6).map(|x| ChunkPos::new(x, 0, 0)));
        for x in 0..32 {
            place_shaft(&mut graph, x, 0, 0, Axis::X);
        }
        place_shaft(&mut graph, 100, 0, 0, Axis::X);

        let first = graph.rebuild_with_budget(32);
        assert_eq!(first.processed_nodes, 32);
        assert!(first.pending);
        let queue_before = graph.dirty_queue.len();

        let housekeeping = graph.rebuild_with_budget(1);
        assert_eq!(housekeeping.processed_nodes, 0);
        assert!(housekeeping.pending);
        assert_eq!(graph.dirty_queue.len(), queue_before - 1);

        graph.rebuild_all();
        assert_eq!(graph.network_count(), 2);
    }

    #[test]
    fn topology_edit_during_rebuild_reseeds_every_split() {
        let mut graph = active_graph((0..=3).map(|x| ChunkPos::new(x, 0, 0)));
        for x in 0..48 {
            place_shaft(&mut graph, x, 0, 0, Axis::X);
        }
        assert_eq!(graph.rebuild_with_budget(8).processed_nodes, 8);

        graph.remove_node(BlockPos::new(24, 0, 0));
        graph.rebuild_all();

        let left = graph.network_at(BlockPos::new(0, 0, 0)).unwrap();
        let right = graph.network_at(BlockPos::new(47, 0, 0)).unwrap();
        assert_ne!(left.id, right.id);
        assert_eq!(left.members.len(), 24);
        assert_eq!(right.members.len(), 23);
    }

    #[test]
    fn invalidating_a_large_network_enqueues_only_local_seeds() {
        let mut graph = active_graph((0..=8).map(|x| ChunkPos::new(x, 0, 0)));
        for x in 0..128 {
            place_shaft(&mut graph, x, 0, 0, Axis::X);
        }
        graph.rebuild_all();
        assert_eq!(graph.network_count(), 1);

        graph
            .upsert_node(BlockPos::new(64, 0, 0), IRON_SHAFT_ID, Axis::X.orient())
            .unwrap();

        assert_eq!(graph.network_count(), 0);
        assert!(graph.dirty_queue.len() <= 3);
        assert!(graph.dirty_set.len() <= 3);
        assert!(graph.rebuild_with_budget(1).processed_nodes <= 1);
        graph.rebuild_all();
        assert_eq!(
            graph
                .network_at(BlockPos::new(64, 0, 0))
                .unwrap()
                .members
                .len(),
            128
        );
    }

    #[test]
    fn small_to_large_gear_halves_rpm_and_doubles_local_load() {
        let mut graph = active_graph([ChunkPos::new(0, 0, 0)]);
        let small_pos = BlockPos::new(0, 0, 0);
        let large_pos = BlockPos::new(1, 0, 0);
        let small = MechanicalNode::from_block(SMALL_WOODEN_GEAR_ID, Axis::Z.orient())
            .unwrap()
            .with_source(16.0, 20.0, 1);
        let large = MechanicalNode::from_block(LARGE_WOODEN_GEAR_ID, Axis::Z.orient())
            .unwrap()
            .with_consumer(4.0);
        graph.upsert_component(small_pos, small).unwrap();
        graph.upsert_component(large_pos, large).unwrap();
        graph.rebuild_all();

        let small_motion = graph.motion_at(small_pos).unwrap();
        let large_motion = graph.motion_at(large_pos).unwrap();
        assert_eq!(small_motion.transform, MotionTransform::IDENTITY);
        assert_eq!(large_motion.transform, MotionTransform::new(-1, -1));
        assert_close(small_motion.rpm, 20.0);
        assert_close(large_motion.rpm, 10.0);
        assert_eq!(small_motion.direction, 1);
        assert_eq!(large_motion.direction, -1);
        assert_close(small_motion.load, 2.0);
        assert_close(large_motion.load, 4.0);
        assert_close(
            large_motion.available_load,
            small_motion.available_load * 2.0,
        );
    }

    #[test]
    fn large_to_small_gear_doubles_rpm_and_halves_local_load() {
        let mut graph = active_graph([ChunkPos::new(0, 0, 0)]);
        let large_pos = BlockPos::new(0, 0, 0);
        let small_pos = BlockPos::new(1, 0, 0);
        let large = MechanicalNode::from_block(LARGE_WOODEN_GEAR_ID, Axis::Z.orient())
            .unwrap()
            .with_source(16.0, 20.0, 1);
        let small = MechanicalNode::from_block(SMALL_WOODEN_GEAR_ID, Axis::Z.orient())
            .unwrap()
            .with_consumer(4.0);
        graph.upsert_component(large_pos, large).unwrap();
        graph.upsert_component(small_pos, small).unwrap();
        graph.rebuild_all();

        let large_motion = graph.motion_at(large_pos).unwrap();
        let small_motion = graph.motion_at(small_pos).unwrap();
        assert_eq!(small_motion.transform, MotionTransform::new(-1, 1));
        assert_close(large_motion.rpm, 20.0);
        assert_close(small_motion.rpm, 40.0);
        assert_eq!(small_motion.direction, -1);
        assert_close(large_motion.load, 8.0);
        assert_close(small_motion.load, 4.0);
    }

    #[test]
    fn equal_order_gears_reverse_without_changing_speed() {
        let mut graph = active_graph([ChunkPos::new(0, 0, 0)]);
        let wooden_pos = BlockPos::new(0, 0, 0);
        let iron_pos = BlockPos::new(1, 0, 0);
        let wooden = MechanicalNode::from_block(SMALL_WOODEN_GEAR_ID, Axis::Z.orient())
            .unwrap()
            .with_source(12.0, 18.0, 1);
        graph.upsert_component(wooden_pos, wooden).unwrap();
        place_gear(&mut graph, iron_pos, IRON_GEAR_ID, Axis::Z);
        graph.rebuild_all();

        let iron_motion = graph.motion_at(iron_pos).unwrap();
        assert_eq!(iron_motion.transform, MotionTransform::new(-1, 0));
        assert_close(iron_motion.rpm, 18.0);
        assert_eq!(iron_motion.direction, -1);
    }

    #[test]
    fn shaft_connects_only_to_matching_gear_hub_axis() {
        let mut graph = active_graph([ChunkPos::new(0, 0, 0)]);
        let shaft_pos = BlockPos::new(0, 0, 0);
        let gear_pos = BlockPos::new(0, 0, 1);
        place_shaft(&mut graph, shaft_pos.x, shaft_pos.y, shaft_pos.z, Axis::Z);
        place_gear(&mut graph, gear_pos, SMALL_WOODEN_GEAR_ID, Axis::Z);
        graph.rebuild_all();

        assert!(graph.are_connected(shaft_pos, gear_pos));
        assert_eq!(
            graph.transform_between(shaft_pos, gear_pos),
            Some(MotionTransform::IDENTITY)
        );
        assert_eq!(graph.network_count(), 1);
    }

    #[test]
    fn gears_and_shafts_reject_wrong_contact_faces() {
        let mut graph = active_graph([ChunkPos::new(0, 0, 0)]);
        let lower_gear = BlockPos::new(0, 0, 0);
        let upper_gear = BlockPos::new(0, 0, 1);
        place_gear(&mut graph, lower_gear, SMALL_WOODEN_GEAR_ID, Axis::Z);
        place_gear(&mut graph, upper_gear, LARGE_WOODEN_GEAR_ID, Axis::Z);

        let shaft_pos = BlockPos::new(4, 0, 0);
        let side_gear = BlockPos::new(5, 0, 0);
        place_shaft(&mut graph, shaft_pos.x, shaft_pos.y, shaft_pos.z, Axis::Z);
        place_gear(&mut graph, side_gear, SMALL_WOODEN_GEAR_ID, Axis::Z);
        graph.rebuild_all();

        assert!(!graph.are_connected(lower_gear, upper_gear));
        assert!(!graph.are_connected(shaft_pos, side_gear));
        assert_eq!(graph.network_count(), 4);
    }

    #[test]
    fn perpendicular_gear_axes_transfer_across_their_common_tangent() {
        let mut graph = active_graph([ChunkPos::new(0, 0, 0)]);
        let first_pos = BlockPos::new(0, 0, 0);
        let second_pos = BlockPos::new(0, 0, 1);
        let first = MechanicalNode::from_block(SMALL_WOODEN_GEAR_ID, Axis::X.orient())
            .unwrap()
            .with_source(10.0, 14.0, 1);
        graph.upsert_component(first_pos, first).unwrap();
        place_gear(&mut graph, second_pos, SMALL_WOODEN_GEAR_ID, Axis::Y);
        graph.rebuild_all();

        assert!(graph.are_connected(first_pos, second_pos));
        let motion = graph.motion_at(second_pos).unwrap();
        assert_eq!(motion.transform, MotionTransform::new(-1, 0));
        assert_close(motion.rpm, 14.0);
        assert_eq!(motion.direction, -1);
    }

    #[test]
    fn ratio_inconsistent_cycle_stops_network() {
        let mut graph = active_graph([ChunkPos::new(0, 0, 0)]);
        let small_pos = BlockPos::new(0, 0, 0);
        let large_pos = BlockPos::new(1, 0, 0);
        let small = MechanicalNode::from_block(SMALL_WOODEN_GEAR_ID, Axis::Z.orient())
            .unwrap()
            .with_source(10.0, 20.0, 1);
        graph.upsert_component(small_pos, small).unwrap();
        place_gear(&mut graph, large_pos, LARGE_WOODEN_GEAR_ID, Axis::Z);

        let identity_link = MechanicalNode::custom(
            220,
            Axis::Z,
            MechanicalRole::PowerTransfer,
            MechanicalPorts::ALL,
            64.0,
        );
        graph
            .upsert_component(BlockPos::new(1, 1, 0), identity_link)
            .unwrap();
        graph
            .upsert_component(BlockPos::new(0, 1, 0), identity_link)
            .unwrap();
        graph.rebuild_all();

        let network = graph.network_at(small_pos).unwrap();
        assert!(network.kinematic_conflict);
        assert!(network.overloaded);
        assert_eq!(network.rpm, 0.0);
        assert_eq!(graph.motion_at(large_pos).unwrap().rpm, 0.0);
    }

    #[test]
    fn equivalent_demand_overload_stops_all_node_motion() {
        let mut graph = active_graph([ChunkPos::new(0, 0, 0)]);
        let source_pos = BlockPos::new(0, 0, 0);
        let consumer_pos = BlockPos::new(2, 0, 0);
        let source = MechanicalNode::custom(
            221,
            Axis::X,
            MechanicalRole::PowerSource,
            MechanicalPorts::axial(Axis::X),
            f32::MAX,
        )
        .with_source(64.0, 16.0, 1);
        let consumer = MechanicalNode::custom(
            222,
            Axis::X,
            MechanicalRole::PowerConsumer,
            MechanicalPorts::axial(Axis::X),
            f32::MAX,
        )
        .with_consumer(40.0);
        graph.upsert_component(source_pos, source).unwrap();
        place_shaft(&mut graph, 1, 0, 0, Axis::X);
        graph.upsert_component(consumer_pos, consumer).unwrap();
        graph.rebuild_all();

        let network = graph.network_at(source_pos).unwrap();
        assert!(network.overloaded);
        assert!(!network.kinematic_conflict);
        assert!(!network.source_conflict);
        assert_close(network.produced, 64.0);
        assert_close(network.consumed, 40.0);
        assert_close(network.capacity, 32.0);
        assert_eq!(network.available_load, 0.0);
        assert_eq!(graph.motion_at(source_pos).unwrap().rpm, 0.0);
        assert_eq!(graph.motion_at(consumer_pos).unwrap().direction, 0);
    }

    #[test]
    fn ratio_compatible_sources_combine_without_conflict() {
        let mut graph = active_graph([ChunkPos::new(0, 0, 0)]);
        let small_pos = BlockPos::new(0, 0, 0);
        let large_pos = BlockPos::new(1, 0, 0);
        let small = MechanicalNode::from_block(SMALL_WOODEN_GEAR_ID, Axis::Z.orient())
            .unwrap()
            .with_source(8.0, 20.0, 1);
        let large = MechanicalNode::from_block(LARGE_WOODEN_GEAR_ID, Axis::Z.orient())
            .unwrap()
            .with_source(8.0, 10.0, -1);
        graph.upsert_component(small_pos, small).unwrap();
        graph.upsert_component(large_pos, large).unwrap();
        graph.rebuild_all();

        let network = graph.network_at(small_pos).unwrap();
        assert!(!network.source_conflict);
        assert!(!network.overloaded);
        assert_close(network.produced, 12.0);
        assert_close(graph.motion_at(small_pos).unwrap().rpm, 20.0);
        assert_close(graph.motion_at(large_pos).unwrap().rpm, 10.0);
    }

    #[test]
    fn ratio_incompatible_sources_stop_deterministically() {
        let mut graph = active_graph([ChunkPos::new(0, 0, 0)]);
        let small_pos = BlockPos::new(0, 0, 0);
        let large_pos = BlockPos::new(1, 0, 0);
        let small = MechanicalNode::from_block(SMALL_WOODEN_GEAR_ID, Axis::Z.orient())
            .unwrap()
            .with_source(8.0, 20.0, 1);
        let large = MechanicalNode::from_block(LARGE_WOODEN_GEAR_ID, Axis::Z.orient())
            .unwrap()
            .with_source(8.0, 12.0, -1);
        graph.upsert_component(small_pos, small).unwrap();
        graph.upsert_component(large_pos, large).unwrap();
        graph.rebuild_all();

        let network = graph.network_at(small_pos).unwrap();
        assert!(network.source_conflict);
        assert!(network.overloaded);
        assert_eq!(network.rpm, 0.0);
        assert_eq!(graph.motion_at(small_pos).unwrap().rpm, 0.0);
        assert_eq!(graph.motion_at(large_pos).unwrap().rpm, 0.0);
    }

    #[test]
    fn chunk_unload_hides_stale_motion_until_remaining_network_rebuilds() {
        let left_chunk = ChunkPos::new(0, 0, 0);
        let right_chunk = ChunkPos::new(1, 0, 0);
        let mut graph = active_graph([left_chunk, right_chunk]);
        let source_pos = BlockPos::new(15, 0, 0);
        let shaft_pos = BlockPos::new(16, 0, 0);
        let source = MechanicalNode::custom(
            223,
            Axis::X,
            MechanicalRole::PowerSource,
            MechanicalPorts::axial(Axis::X),
            f32::MAX,
        )
        .with_source(8.0, 12.0, 1);
        graph.upsert_component(source_pos, source).unwrap();
        place_shaft(&mut graph, shaft_pos.x, shaft_pos.y, shaft_pos.z, Axis::X);
        graph.rebuild_all();
        assert!(graph.motion_at(source_pos).is_some());
        assert!(graph.motion_at(shaft_pos).is_some());

        assert_eq!(graph.deactivate_chunk(right_chunk), 1);
        assert!(graph.motion_at(source_pos).is_none());
        assert!(graph.motion_at(shaft_pos).is_none());

        graph.rebuild_all();
        assert!(graph.motion_at(source_pos).is_some());
        assert!(graph.motion_at(shaft_pos).is_none());
    }

    #[test]
    fn motion_publication_respects_rebuild_budget() {
        let mut graph = active_graph([ChunkPos::new(0, 0, 0)]);
        for x in 0..8 {
            place_gear(
                &mut graph,
                BlockPos::new(x, 0, 0),
                SMALL_WOODEN_GEAR_ID,
                Axis::Z,
            );
        }

        let report = graph.rebuild_with_budget(2);
        assert!(report.processed_nodes <= 2);
        assert!(report.pending);
        assert!(graph.motion_at(BlockPos::new(0, 0, 0)).is_none());
        assert!(graph.motion_at(BlockPos::new(7, 0, 0)).is_none());

        while graph.has_pending_rebuild() {
            let report = graph.rebuild_with_budget(1);
            assert!(report.processed_nodes <= 1);
        }
        assert!(graph.motion_at(BlockPos::new(0, 0, 0)).is_some());
        assert!(graph.motion_at(BlockPos::new(7, 0, 0)).is_some());
    }

    #[test]
    fn runtime_source_update_preserves_network_identity_and_topology() {
        let mut graph = active_graph([ChunkPos::new(0, 0, 0)]);
        let source_pos = BlockPos::new(0, 0, 0);
        let shaft_pos = BlockPos::new(1, 0, 0);
        graph
            .upsert_node(source_pos, WATER_WHEEL_ID, Axis::X.orient())
            .unwrap();
        place_shaft(&mut graph, shaft_pos.x, shaft_pos.y, shaft_pos.z, Axis::X);
        graph.rebuild_all();
        let network_id = graph.network_id_at(source_pos).unwrap();

        let update = graph.set_source_output(source_pos, 24.0, 18.0, -1).unwrap();
        assert!(update.changed);
        assert_eq!(update.network_id, Some(network_id));
        assert!(!update.overloaded);
        assert!(!graph.has_pending_rebuild());
        assert_eq!(graph.network_id_at(shaft_pos), Some(network_id));
        assert_close(graph.network(network_id).unwrap().produced, 24.0);
        assert_close(graph.motion_at(shaft_pos).unwrap().rpm, 18.0);
        assert_eq!(graph.motion_at(shaft_pos).unwrap().direction, -1);

        let stopped = graph.set_source_output(source_pos, 0.0, 0.0, 1).unwrap();
        assert_eq!(stopped.network_id, Some(network_id));
        assert_eq!(graph.motion_at(shaft_pos).unwrap().rpm, 0.0);
    }
}
