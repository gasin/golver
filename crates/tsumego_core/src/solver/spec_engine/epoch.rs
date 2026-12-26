//! Visits on one path since the last irreversible move or resource retirement.
//! The graph is shared across paths. Its IDs never replace the visit checkpoints.
use std::collections::HashMap;

use super::{history::Visit, Bits, BoardBuilder, BoardProof, Config, Position, Result, Side};

#[derive(Clone, Copy, Default)]
pub(super) struct EpochPrefix {
    // Union over positions in this branch of the epoch.
    occupied: Bits,
    // One epoch has a fixed ko phase. Track the least ancestor rank for each outcome.
    min_rank: [Option<u32>; 2],
}

#[derive(Clone, Default)]
pub(super) struct Epoch {
    seen: HashMap<Config, Visit>,
    // Entries within one epoch are pushed and popped in path order.
    // Scan the short suffix newest first, retaining the exact visit.
    graph_seen: Vec<(u32, Visit)>,
    prefix: EpochPrefix,
}

impl Epoch {
    pub(super) fn from_seen(seen: HashMap<Config, Visit>) -> Self {
        let occupied = seen.keys().fold(0, |bits, c| bits | c.board.occupied());
        Self {
            seen,
            prefix: EpochPrefix {
                occupied,
                ..EpochPrefix::default()
            },
            ..Self::default()
        }
    }

    pub(super) fn push(&mut self, p: Position, proof: Option<BoardProof>) -> EpochPrefix {
        let previous = self.prefix;
        self.prefix.occupied |= p.config.board.occupied();
        if let Some(proof) = proof {
            let min_rank = &mut self.prefix.min_rank[proof.outcome_index()];
            *min_rank = Some(min_rank.map_or(proof.distance, |rank| rank.min(proof.distance)));
        }
        if let Some(id) = p.node {
            self.graph_seen.push((id, p.history.checkpoint()));
        } else {
            self.seen.insert(p.config, p.history.checkpoint());
        }
        previous
    }

    pub(super) fn pop(&mut self, p: Position, previous: EpochPrefix) {
        if let Some(id) = p.node {
            let last = self.graph_seen.pop();
            debug_assert_eq!(last.map(|x| x.0), Some(id));
        } else {
            self.seen.remove(&p.config);
        }
        self.prefix = previous;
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

    pub(super) fn accepts(&self, proof: BoardProof) -> bool {
        proof.avoids(self.prefix.min_rank[proof.outcome_index()])
    }

    fn pending_ranks<'a>(
        &'a self,
        graph: &'a BoardBuilder,
        ko: bool,
        winner: Side,
    ) -> impl Iterator<Item = u32> + 'a {
        // The graph can learn a proof after the position enters the history.
        self.graph_seen.iter().filter_map(move |&(node, _)| {
            graph
                .phase_proof(node as usize, ko)
                .filter(|proof| proof.winner == winner)
                .map(|proof| proof.distance)
        })
    }

    pub(super) fn is_empty(&self) -> bool {
        self.graph_seen.is_empty() && self.seen.is_empty()
    }

    pub(super) fn has_ancestors(&self) -> bool {
        // Called after pushing the current position.
        self.graph_seen.len() + self.seen.len() > 1
    }

    pub(super) fn was_occupied(&self, point: usize) -> bool {
        self.prefix.occupied & (1 << point) != 0
    }

    pub(super) fn contains_node(&self, node: u32) -> bool {
        self.graph_seen.iter().any(|&(id, _)| id == node)
    }

    // Check a single proof lazily. Sibling scans instead reuse the minimum
    // for each winner, computed once per set of children.
    pub(super) fn accepts_pending(
        &self,
        graph: &BoardBuilder,
        ko: bool,
        proof: BoardProof,
    ) -> bool {
        self.pending_ranks(graph, ko, proof.winner)
            .all(|rank| proof.avoids(Some(rank)))
    }

    pub(super) fn minimum_rank(
        &self,
        graph: Option<&BoardBuilder>,
        ko: bool,
        winner: Side,
    ) -> Option<u32> {
        match graph {
            Some(graph) => self.pending_ranks(graph, ko, winner).min(),
            None => self.prefix.min_rank[winner as usize],
        }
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

    // A pass preserves the whole board. A placement adds one defender,
    // removes no defenders and may only remove attackers. Ignore the ko
    // ban and legality here: false positives just keep searching.
    pub(super) fn possible_defense_return(
        &self,
        c: Config,
        config: impl Fn(u32) -> Config,
    ) -> bool {
        let possible = |old: Config| {
            if old.turn != Side::Attack || old.goals != c.goals {
                return false;
            }
            let defenders = c.board.stones(Side::Defense);
            let previous = old.board.stones(Side::Defense);
            old.board == c.board
                || (defenders & !previous == 0
                    && (previous ^ defenders).is_power_of_two()
                    && old.board.stones(Side::Attack) & !c.board.stones(Side::Attack) == 0)
        };
        self.seen.keys().copied().any(possible)
            || self.graph_seen.iter().any(|&(id, _)| possible(config(id)))
    }

    pub(super) fn snapshot(&self, config: impl Fn(u32) -> Config) -> HashMap<Config, Visit> {
        let mut seen = self.seen.clone();
        for &(id, visit) in &self.graph_seen {
            seen.insert(config(id), visit);
        }
        seen
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solver::spec_engine::Board;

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
        epoch.push(a, None);
        epoch.push(b, None);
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
