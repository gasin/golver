//! Visits on one path since the last irreversible move or resource retirement.
//! The graph is shared across paths. Its IDs never replace the visit checkpoints.
use std::collections::HashMap;

use super::{history::Visit, Bits, BoardBuilder, BoardProof, Config, Position, Result};

#[derive(Clone, Default)]
pub(super) struct Epoch {
    seen: HashMap<Config, Visit>,
    // Entries within one epoch are pushed and popped in path order.
    // Scan the short suffix newest first, retaining the exact visit.
    graph_seen: Vec<(u32, Visit)>,
    occupied: Bits,
}

impl Epoch {
    pub(super) fn from_seen(seen: HashMap<Config, Visit>) -> Self {
        let occupied = seen.keys().fold(0, |bits, c| bits | c.board.occupied());
        Self {
            seen,
            occupied,
            ..Self::default()
        }
    }

    pub(super) fn push(&mut self, p: Position) -> Bits {
        let previous = self.occupied;
        self.occupied |= p.config.board.occupied();
        if let Some(id) = p.node {
            self.graph_seen.push((id, p.history.checkpoint()));
        } else {
            self.seen.insert(p.config, p.history.checkpoint());
        }
        previous
    }

    pub(super) fn pop(&mut self, p: Position, previous: Bits) {
        if let Some(id) = p.node {
            let last = self.graph_seen.pop();
            debug_assert_eq!(last.map(|x| x.0), Some(id));
        } else {
            self.seen.remove(&p.config);
        }
        self.occupied = previous;
    }

    pub(super) fn earlier(&self, p: Position) -> Option<&Visit> {
        self.visit(p.config, p.node)
    }

    pub(super) fn visit(&self, config: Config, node: Option<u32>) -> Option<&Visit> {
        match node {
            Some(id) => self
                .graph_seen
                .iter()
                .rev()
                .find(|e| e.0 == id)
                .map(|e| &e.1),
            None => self.seen.get(&config),
        }
    }

    pub(super) fn proofs<'a>(&'a self, graph: &'a BoardBuilder, ko: bool) -> ProofCheck<'a> {
        ProofCheck {
            epoch: self,
            graph,
            ko,
            ranks: [None; 2],
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.graph_seen.is_empty() && self.seen.is_empty()
    }

    pub(super) fn has_ancestors(&self) -> bool {
        // Called after pushing the current position.
        self.graph_seen.len() + self.seen.len() > 1
    }

    pub(super) fn was_occupied(&self, point: usize) -> bool {
        self.occupied & (1 << point) != 0
    }

    // Replay starts without graph IDs. Preserve the checkpoints and occupancy
    // union when the displayed position becomes the root of the new graph.
    pub(super) fn register_prefix(
        &mut self,
        mut register: impl FnMut(Config) -> Result<u32>,
    ) -> Result<()> {
        let mut visits: Vec<_> = self.seen.drain().collect();
        visits.sort_unstable_by_key(|(_, visit)| visit.ply);
        for (config, visit) in visits {
            self.graph_seen.push((register(config)?, visit));
        }
        Ok(())
    }

    pub(super) fn snapshot(&self, config: impl Fn(u32) -> Config) -> HashMap<Config, Visit> {
        let mut seen = self.seen.clone();
        for &(id, visit) in &self.graph_seen {
            seen.insert(config(id), visit);
        }
        seen
    }
}

/// A single inspection or sibling scan. The shared borrows prevent graph
/// propagation or a change of history while ancestor ranks are reused.
pub(super) struct ProofCheck<'a> {
    epoch: &'a Epoch,
    graph: &'a BoardBuilder,
    ko: bool,
    // Outer None means unexamined. Inner None means no matching ancestor.
    ranks: [Option<Option<u32>>; 2],
}

impl ProofCheck<'_> {
    // An ancestor may gain a proof after entry. Read the latest ranks
    // once per winner for the duration of this scan.
    fn accepts(&mut self, proof: BoardProof) -> bool {
        let index = proof.outcome_index();
        let rank = self.ranks[index].get_or_insert_with(|| {
            self.epoch
                .graph_seen
                .iter()
                .filter_map(|&(id, _)| self.graph.phase_proof(id as usize, self.ko))
                .filter(|ancestor| ancestor.winner == proof.winner)
                .map(|ancestor| ancestor.distance)
                .min()
        });
        proof.avoids(*rank)
    }

    // Inspection already ruled out a revisit of the current position.
    pub(super) fn current(&mut self, node: u32) -> Option<BoardProof> {
        let proof = self.graph.phase_proof(node as usize, self.ko)?;
        self.accepts(proof).then_some(proof)
    }

    // Children have not yet been inspected. A board terminal precedes a
    // revisit, and an irreversible move starts an empty interval.
    pub(super) fn child(&mut self, node: u32, reset: bool) -> Option<BoardProof> {
        let proof = self.graph.phase_proof(node as usize, self.ko)?;
        if reset || proof.distance == 0 {
            return Some(proof);
        }
        if self.epoch.graph_seen.iter().any(|&(id, _)| id == node) {
            return None;
        }
        self.accepts(proof).then_some(proof)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solver::spec_engine::{Board, Side};

    #[test]
    fn replay_keeps_visit_order_occupancy_and_checkpoints_when_ids_change() {
        let a = Position::root(Config {
            board: Board([1, 2]),
            goals: 2,
            ban: None,
            turn: Side::Defense,
        });
        let mut b = a;
        b.config.board = Board([0, 6]);
        b.config.turn = Side::Attack;
        b.history.ply = 1;
        let mut epoch = Epoch::default();
        epoch.push(a);
        epoch.push(b);
        let mut configs = Vec::new();
        epoch
            .register_prefix(|config| {
                configs.push(config);
                Ok(configs.len() as u32)
            })
            .unwrap();

        assert_eq!(configs, [a.config, b.config]);
        assert!(epoch.was_occupied(0));
        assert!(epoch.was_occupied(2));
        assert!(!epoch.was_occupied(3));
        assert_eq!(epoch.visit(b.config, Some(2)).unwrap().ply, 1);
        let snapshot = epoch.snapshot(|id| configs[id as usize - 1]);
        assert_eq!(snapshot[&a.config].ply, 0);
        assert_eq!(snapshot[&b.config].ply, 1);
    }
}
