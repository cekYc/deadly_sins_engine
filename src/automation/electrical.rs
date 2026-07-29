//! Event-driven, loaded-only electrical connectivity.
//!
//! Topology is rebuilt only after block/chunk events. Generator output changes
//! republish the existing component in place and enqueue only lamps whose
//! powered state may have changed.

use std::collections::{HashMap, HashSet, VecDeque};

use serde::{Deserialize, Serialize};

use super::mechanical::{BlockPos, ChunkPos, Face};
use crate::blocks::{COPPER_CABLE_ID, ELECTRIC_LAMP_ID, MECHANICAL_GENERATOR_ID};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
pub struct ElectricalNetworkId(pub u64);

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum ElectricalNodeKind {
    Generator,
    Cable,
    Lamp,
}

impl ElectricalNodeKind {
    pub const fn from_block_id(block_id: u32) -> Option<Self> {
        match block_id {
            MECHANICAL_GENERATOR_ID => Some(Self::Generator),
            COPPER_CABLE_ID => Some(Self::Cable),
            ELECTRIC_LAMP_ID => Some(Self::Lamp),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct ElectricalNode {
    kind: ElectricalNodeKind,
    generator_active: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ElectricalNetwork {
    pub id: ElectricalNetworkId,
    pub members: Vec<BlockPos>,
    pub generators: Vec<BlockPos>,
    pub lamps: Vec<BlockPos>,
    pub energized: bool,
}

#[derive(Debug)]
struct RebuildJob {
    frontier: VecDeque<BlockPos>,
    discovered: HashSet<BlockPos>,
    members: Vec<BlockPos>,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct ElectricalRebuildReport {
    pub processed_nodes: usize,
    pub completed_networks: usize,
    pub pending: bool,
}

#[derive(Debug, Default)]
pub struct ElectricalGraph {
    active_chunks: HashSet<ChunkPos>,
    nodes: HashMap<BlockPos, ElectricalNode>,
    chunk_nodes: HashMap<ChunkPos, HashSet<BlockPos>>,
    networks: HashMap<ElectricalNetworkId, ElectricalNetwork>,
    node_networks: HashMap<BlockPos, ElectricalNetworkId>,
    dirty_queue: VecDeque<BlockPos>,
    dirty_set: HashSet<BlockPos>,
    active_job: Option<RebuildJob>,
    pending_lamp_updates: HashMap<BlockPos, bool>,
    next_network_id: u64,
}

impl ElectricalGraph {
    pub fn new() -> Self {
        Self {
            next_network_id: 1,
            ..Self::default()
        }
    }

    pub fn activate_chunk(&mut self, chunk: ChunkPos) -> bool {
        self.active_chunks.insert(chunk)
    }

    pub fn is_chunk_active(&self, chunk: ChunkPos) -> bool {
        self.active_chunks.contains(&chunk)
    }

    pub fn deactivate_chunk(&mut self, chunk: ChunkPos) -> usize {
        if !self.active_chunks.remove(&chunk) {
            return 0;
        }
        self.cancel_active_job();
        let positions = self.chunk_nodes.remove(&chunk).unwrap_or_default();
        let removed_count = positions.len();
        let affected_networks: HashSet<_> = positions
            .iter()
            .filter_map(|pos| self.node_networks.get(pos).copied())
            .collect();
        let mut neighboring = Vec::new();
        for pos in positions {
            if self
                .nodes
                .get(&pos)
                .is_some_and(|node| node.kind == ElectricalNodeKind::Lamp)
            {
                self.pending_lamp_updates.insert(pos, false);
            }
            self.nodes.remove(&pos);
            self.node_networks.remove(&pos);
            neighboring.extend(Face::ALL.map(|face| pos.adjacent(face)));
        }
        for network in affected_networks {
            self.invalidate_network(network);
        }
        for pos in neighboring {
            self.enqueue(pos);
        }
        removed_count
    }

    pub fn upsert_node(&mut self, pos: BlockPos, kind: ElectricalNodeKind) -> bool {
        if !self.active_chunks.contains(&pos.chunk()) {
            return false;
        }
        if self.nodes.get(&pos).is_some_and(|node| node.kind == kind) {
            return false;
        }
        if self.nodes.contains_key(&pos) {
            self.remove_node(pos);
        }
        self.cancel_active_job();
        let affected: HashSet<_> = Face::ALL
            .iter()
            .filter_map(|face| self.node_networks.get(&pos.adjacent(*face)).copied())
            .collect();
        for network in affected {
            self.invalidate_network(network);
        }
        self.nodes.insert(
            pos,
            ElectricalNode {
                kind,
                generator_active: false,
            },
        );
        self.chunk_nodes.entry(pos.chunk()).or_default().insert(pos);
        self.enqueue(pos);
        for face in Face::ALL {
            self.enqueue(pos.adjacent(face));
        }
        true
    }

    pub fn remove_node(&mut self, pos: BlockPos) -> bool {
        let Some(node) = self.nodes.get(&pos).copied() else {
            return false;
        };
        self.cancel_active_job();
        if let Some(network) = self.node_networks.get(&pos).copied() {
            self.invalidate_network(network);
        }
        if node.kind == ElectricalNodeKind::Lamp {
            self.pending_lamp_updates.insert(pos, false);
        }
        self.nodes.remove(&pos);
        self.node_networks.remove(&pos);
        if let Some(positions) = self.chunk_nodes.get_mut(&pos.chunk()) {
            positions.remove(&pos);
            if positions.is_empty() {
                self.chunk_nodes.remove(&pos.chunk());
            }
        }
        self.dirty_set.remove(&pos);
        for face in Face::ALL {
            self.enqueue(pos.adjacent(face));
        }
        true
    }

    pub fn rebuild_with_budget(&mut self, node_budget: usize) -> ElectricalRebuildReport {
        let mut report = ElectricalRebuildReport::default();
        while report.processed_nodes < node_budget {
            if self.active_job.is_none() && !self.start_next_job() {
                break;
            }
            let next = self
                .active_job
                .as_mut()
                .and_then(|job| job.frontier.pop_front());
            let Some(pos) = next else {
                self.finish_active_job();
                report.completed_networks += 1;
                continue;
            };
            report.processed_nodes += 1;
            let neighbors: Vec<_> = Face::ALL
                .iter()
                .map(|face| pos.adjacent(*face))
                .filter(|neighbor| {
                    self.nodes.contains_key(neighbor) && !self.node_networks.contains_key(neighbor)
                })
                .collect();
            if let Some(job) = self.active_job.as_mut() {
                job.members.push(pos);
                for neighbor in neighbors {
                    if job.discovered.insert(neighbor) {
                        job.frontier.push_back(neighbor);
                    }
                }
            }
        }
        if self
            .active_job
            .as_ref()
            .is_some_and(|job| job.frontier.is_empty())
        {
            self.finish_active_job();
            report.completed_networks += 1;
        }
        report.pending = self.active_job.is_some() || !self.dirty_queue.is_empty();
        report
    }

    pub fn rebuild_all(&mut self) {
        while self.rebuild_with_budget(usize::MAX).pending {}
    }

    /// Updates generator output without invalidating or renumbering topology.
    pub fn set_generator_active(&mut self, pos: BlockPos, active: bool) -> bool {
        let Some(node) = self.nodes.get_mut(&pos) else {
            return false;
        };
        if node.kind != ElectricalNodeKind::Generator || node.generator_active == active {
            return false;
        }
        node.generator_active = active;
        let Some(network_id) = self.node_networks.get(&pos).copied() else {
            return true;
        };
        let Some(network) = self.networks.get(&network_id) else {
            return true;
        };
        let energized = network.generators.iter().any(|generator| {
            self.nodes
                .get(generator)
                .is_some_and(|node| node.generator_active)
        });
        if energized == network.energized {
            return true;
        }
        let lamps = network.lamps.clone();
        if let Some(network) = self.networks.get_mut(&network_id) {
            network.energized = energized;
        }
        for lamp in lamps {
            self.pending_lamp_updates.insert(lamp, energized);
        }
        true
    }

    pub fn generator_demand(&self, pos: BlockPos) -> usize {
        self.network_at(pos)
            .map_or(0, |network| network.lamps.len())
    }

    pub fn network_at(&self, pos: BlockPos) -> Option<&ElectricalNetwork> {
        let id = self.node_networks.get(&pos)?;
        self.networks.get(id)
    }

    pub fn node_kind(&self, pos: BlockPos) -> Option<ElectricalNodeKind> {
        self.nodes.get(&pos).map(|node| node.kind)
    }

    pub fn nodes(&self) -> impl Iterator<Item = (BlockPos, ElectricalNodeKind)> + '_ {
        self.nodes.iter().map(|(&pos, node)| (pos, node.kind))
    }

    /// Six-bit neighbor mask in [`Face::ALL`] order for cable rendering.
    pub fn connection_mask(&self, pos: BlockPos) -> u8 {
        Face::ALL
            .iter()
            .enumerate()
            .fold(0_u8, |mask, (index, face)| {
                if self.nodes.contains_key(&pos.adjacent(*face)) {
                    mask | (1 << index)
                } else {
                    mask
                }
            })
    }

    pub fn take_lamp_updates(&mut self) -> Vec<(BlockPos, bool)> {
        let mut updates: Vec<_> = self.pending_lamp_updates.drain().collect();
        updates.sort_unstable_by_key(|(pos, _)| *pos);
        updates
    }

    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    pub fn network_count(&self) -> usize {
        self.networks.len()
    }

    fn start_next_job(&mut self) -> bool {
        while let Some(seed) = self.dirty_queue.pop_front() {
            self.dirty_set.remove(&seed);
            if !self.nodes.contains_key(&seed) || self.node_networks.contains_key(&seed) {
                continue;
            }
            let mut frontier = VecDeque::new();
            let mut discovered = HashSet::new();
            frontier.push_back(seed);
            discovered.insert(seed);
            self.active_job = Some(RebuildJob {
                frontier,
                discovered,
                members: Vec::new(),
            });
            return true;
        }
        false
    }

    fn finish_active_job(&mut self) {
        let Some(mut job) = self.active_job.take() else {
            return;
        };
        if job.members.is_empty() {
            return;
        }
        job.members.sort_unstable();
        let mut generators = Vec::new();
        let mut lamps = Vec::new();
        for &member in &job.members {
            match self.nodes[&member].kind {
                ElectricalNodeKind::Generator => generators.push(member),
                ElectricalNodeKind::Lamp => lamps.push(member),
                ElectricalNodeKind::Cable => {}
            }
        }
        let energized = generators.iter().any(|generator| {
            self.nodes
                .get(generator)
                .is_some_and(|node| node.generator_active)
        });
        let id = ElectricalNetworkId(self.next_network_id);
        self.next_network_id = self.next_network_id.wrapping_add(1).max(1);
        for &member in &job.members {
            self.node_networks.insert(member, id);
        }
        for &lamp in &lamps {
            self.pending_lamp_updates.insert(lamp, energized);
        }
        self.networks.insert(
            id,
            ElectricalNetwork {
                id,
                members: job.members,
                generators,
                lamps,
                energized,
            },
        );
    }

    fn invalidate_network(&mut self, id: ElectricalNetworkId) {
        let Some(network) = self.networks.remove(&id) else {
            return;
        };
        for lamp in network.lamps {
            self.pending_lamp_updates.insert(lamp, false);
        }
        for pos in network.members {
            self.node_networks.remove(&pos);
            self.enqueue(pos);
        }
    }

    fn cancel_active_job(&mut self) {
        let Some(job) = self.active_job.take() else {
            return;
        };
        for pos in job.discovered {
            self.enqueue(pos);
        }
    }

    fn enqueue(&mut self, pos: BlockPos) {
        if self.nodes.contains_key(&pos)
            && !self.node_networks.contains_key(&pos)
            && self.dirty_set.insert(pos)
        {
            self.dirty_queue.push_back(pos);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn active_graph() -> ElectricalGraph {
        let mut graph = ElectricalGraph::new();
        graph.activate_chunk(ChunkPos::new(0, 0, 0));
        graph
    }

    #[test]
    fn generator_cable_lamp_form_one_network() {
        let mut graph = active_graph();
        graph.upsert_node(BlockPos::new(0, 0, 0), ElectricalNodeKind::Generator);
        graph.upsert_node(BlockPos::new(1, 0, 0), ElectricalNodeKind::Cable);
        graph.upsert_node(BlockPos::new(2, 0, 0), ElectricalNodeKind::Lamp);
        graph.rebuild_all();
        assert_eq!(graph.network_count(), 1);
        assert_eq!(graph.generator_demand(BlockPos::new(0, 0, 0)), 1);
        assert!(!graph.network_at(BlockPos::new(2, 0, 0)).unwrap().energized);
    }

    #[test]
    fn runtime_power_update_preserves_network_identity_and_targets_lamp() {
        let mut graph = active_graph();
        let generator = BlockPos::new(0, 0, 0);
        let lamp = BlockPos::new(1, 0, 0);
        graph.upsert_node(generator, ElectricalNodeKind::Generator);
        graph.upsert_node(lamp, ElectricalNodeKind::Lamp);
        graph.rebuild_all();
        graph.take_lamp_updates();
        let id = graph.network_at(generator).unwrap().id;

        assert!(graph.set_generator_active(generator, true));
        assert_eq!(graph.network_at(generator).unwrap().id, id);
        assert!(graph.network_at(generator).unwrap().energized);
        assert_eq!(graph.take_lamp_updates(), vec![(lamp, true)]);
    }

    #[test]
    fn cable_removal_deenergizes_and_splits_network() {
        let mut graph = active_graph();
        let generator = BlockPos::new(0, 0, 0);
        let cable = BlockPos::new(1, 0, 0);
        let lamp = BlockPos::new(2, 0, 0);
        graph.upsert_node(generator, ElectricalNodeKind::Generator);
        graph.upsert_node(cable, ElectricalNodeKind::Cable);
        graph.upsert_node(lamp, ElectricalNodeKind::Lamp);
        graph.rebuild_all();
        graph.set_generator_active(generator, true);
        graph.take_lamp_updates();

        graph.remove_node(cable);
        assert_eq!(graph.take_lamp_updates(), vec![(lamp, false)]);
        graph.rebuild_all();
        assert_eq!(graph.network_count(), 2);
        assert!(!graph.network_at(lamp).unwrap().energized);
    }

    #[test]
    fn rebuild_and_chunk_unload_are_bounded_and_loaded_only() {
        let mut graph = ElectricalGraph::new();
        graph.activate_chunk(ChunkPos::new(0, 0, 0));
        graph.activate_chunk(ChunkPos::new(1, 0, 0));
        for x in 0..=16 {
            graph.upsert_node(BlockPos::new(x, 0, 0), ElectricalNodeKind::Cable);
        }
        assert_eq!(graph.rebuild_with_budget(4).processed_nodes, 4);
        graph.rebuild_all();
        assert_eq!(graph.deactivate_chunk(ChunkPos::new(1, 0, 0)), 1);
        graph.rebuild_all();
        assert_eq!(graph.node_count(), 16);
    }
}
