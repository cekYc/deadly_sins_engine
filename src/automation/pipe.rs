//! Event-driven fluid-pipe connectivity for loaded chunks.
//!
//! Pipe networks are derived runtime state. Topology edits invalidate only the
//! affected connected components, while [`PipeGraph::rebuild_with_budget`]
//! bounds traversal work performed by one frame.

use std::collections::{HashMap, HashSet, VecDeque};

use serde::{Deserialize, Serialize};

use super::mechanical::{BlockPos, ChunkPos, Face};

/// Stable identity of one currently valid connected pipe component.
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq, Serialize, Deserialize)]
pub struct PipeNetworkId(pub u64);

/// A connected component made exclusively from loaded pipe blocks.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PipeNetwork {
    pub id: PipeNetworkId,
    pub members: Vec<BlockPos>,
}

#[derive(Debug)]
struct RebuildJob {
    frontier: VecDeque<BlockPos>,
    discovered: HashSet<BlockPos>,
    members: Vec<BlockPos>,
}

/// Result of one budgeted topology update.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct PipeRebuildReport {
    pub processed_nodes: usize,
    pub completed_networks: usize,
    pub pending: bool,
}

/// Loaded-only, event-driven graph of fluid pipe blocks.
#[derive(Debug, Default)]
pub struct PipeGraph {
    active_chunks: HashSet<ChunkPos>,
    nodes: HashSet<BlockPos>,
    chunk_nodes: HashMap<ChunkPos, HashSet<BlockPos>>,
    networks: HashMap<PipeNetworkId, PipeNetwork>,
    node_networks: HashMap<BlockPos, PipeNetworkId>,
    dirty_queue: VecDeque<BlockPos>,
    dirty_set: HashSet<BlockPos>,
    active_job: Option<RebuildJob>,
    next_network_id: u64,
}

impl PipeGraph {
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

    /// Drops all derived pipe nodes owned by an unloaded chunk.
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

    /// Registers a pipe block in an active chunk.
    pub fn upsert_pipe(&mut self, pos: BlockPos) -> bool {
        if !self.active_chunks.contains(&pos.chunk()) {
            return false;
        }
        if self.nodes.contains(&pos) {
            return false;
        }
        self.cancel_active_job();
        let affected: HashSet<_> = Face::ALL
            .iter()
            .filter_map(|face| self.node_networks.get(&pos.adjacent(*face)).copied())
            .collect();
        for network in affected {
            self.invalidate_network(network);
        }
        self.nodes.insert(pos);
        self.chunk_nodes.entry(pos.chunk()).or_default().insert(pos);
        self.enqueue(pos);
        for face in Face::ALL {
            self.enqueue(pos.adjacent(face));
        }
        true
    }

    /// Removes a pipe block and schedules any resulting split components.
    pub fn remove_pipe(&mut self, pos: BlockPos) -> bool {
        if !self.nodes.contains(&pos) {
            return false;
        }
        self.cancel_active_job();
        if let Some(network) = self.node_networks.get(&pos).copied() {
            self.invalidate_network(network);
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

    /// Advances component reconstruction by at most `node_budget` pipe visits.
    pub fn rebuild_with_budget(&mut self, node_budget: usize) -> PipeRebuildReport {
        let mut report = PipeRebuildReport::default();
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
                    self.nodes.contains(neighbor) && !self.node_networks.contains_key(neighbor)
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

    pub fn network_at(&self, pos: BlockPos) -> Option<&PipeNetwork> {
        let id = self.node_networks.get(&pos)?;
        self.networks.get(id)
    }

    pub fn contains_pipe(&self, pos: BlockPos) -> bool {
        self.nodes.contains(&pos)
    }

    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    pub fn network_count(&self) -> usize {
        self.networks.len()
    }

    pub fn has_pending_work(&self) -> bool {
        self.active_job.is_some() || !self.dirty_queue.is_empty()
    }

    fn start_next_job(&mut self) -> bool {
        while let Some(seed) = self.dirty_queue.pop_front() {
            self.dirty_set.remove(&seed);
            if !self.nodes.contains(&seed) || self.node_networks.contains_key(&seed) {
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
        let id = PipeNetworkId(self.next_network_id);
        self.next_network_id = self.next_network_id.wrapping_add(1).max(1);
        for &member in &job.members {
            self.node_networks.insert(member, id);
        }
        self.networks.insert(
            id,
            PipeNetwork {
                id,
                members: job.members,
            },
        );
    }

    fn invalidate_network(&mut self, id: PipeNetworkId) {
        let Some(network) = self.networks.remove(&id) else {
            return;
        };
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
        if self.nodes.contains(&pos)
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

    fn active_graph() -> PipeGraph {
        let mut graph = PipeGraph::new();
        graph.activate_chunk(ChunkPos::new(0, 0, 0));
        graph
    }

    #[test]
    fn chain_and_cycle_form_one_network_without_recursion() {
        let mut graph = active_graph();
        for pos in [
            BlockPos::new(0, 0, 0),
            BlockPos::new(1, 0, 0),
            BlockPos::new(1, 1, 0),
            BlockPos::new(0, 1, 0),
        ] {
            assert!(graph.upsert_pipe(pos));
        }
        graph.rebuild_all();
        assert_eq!(graph.node_count(), 4);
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
    fn removing_and_restoring_bridge_splits_then_merges_networks() {
        let mut graph = active_graph();
        for x in 0..5 {
            graph.upsert_pipe(BlockPos::new(x, 0, 0));
        }
        graph.rebuild_all();
        assert_eq!(graph.network_count(), 1);

        graph.remove_pipe(BlockPos::new(2, 0, 0));
        graph.rebuild_all();
        assert_eq!(graph.network_count(), 2);

        graph.upsert_pipe(BlockPos::new(2, 0, 0));
        graph.rebuild_all();
        assert_eq!(graph.network_count(), 1);
    }

    #[test]
    fn rebuild_respects_node_budget() {
        let mut graph = active_graph();
        for x in 0..10 {
            graph.upsert_pipe(BlockPos::new(x, 0, 0));
        }
        let report = graph.rebuild_with_budget(3);
        assert_eq!(report.processed_nodes, 3);
        assert!(report.pending);
        assert!(graph.network_at(BlockPos::new(0, 0, 0)).is_none());
        graph.rebuild_all();
        assert_eq!(graph.network_count(), 1);
    }

    #[test]
    fn unloading_chunk_removes_owned_nodes_and_rebuilds_neighbor() {
        let mut graph = PipeGraph::new();
        graph.activate_chunk(ChunkPos::new(0, 0, 0));
        graph.activate_chunk(ChunkPos::new(1, 0, 0));
        graph.upsert_pipe(BlockPos::new(15, 0, 0));
        graph.upsert_pipe(BlockPos::new(16, 0, 0));
        graph.rebuild_all();
        assert_eq!(graph.network_count(), 1);

        assert_eq!(graph.deactivate_chunk(ChunkPos::new(0, 0, 0)), 1);
        graph.rebuild_all();
        assert_eq!(graph.node_count(), 1);
        assert_eq!(
            graph.network_at(BlockPos::new(16, 0, 0)).unwrap().members,
            vec![BlockPos::new(16, 0, 0)]
        );
    }
}
