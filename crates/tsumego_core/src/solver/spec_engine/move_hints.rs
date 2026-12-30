//! Ordering suggestions only. A hint never settles a value or proves a bound.
use super::{Config, Move, Position};
use std::{collections::HashMap, num::NonZeroU8};

#[derive(Default)]
pub(super) struct MoveHints {
    direct: HashMap<Config, Move>,
    // Points 0..127 use point + 1, pass uses 255.
    graph: Vec<Option<NonZeroU8>>,
}

impl MoveHints {
    fn resize(&mut self, nodes: usize) {
        self.graph.resize(nodes, None);
    }

    pub(super) fn get(&self, p: Position) -> Option<Move> {
        if !p.allows_paid_ko() {
            return None;
        }
        if let Some(node) = p.node {
            let byte = self.graph.get(node as usize)?.as_ref()?.get();
            Some(if byte == u8::MAX {
                Move::Pass
            } else {
                Move::Play(usize::from(byte - 1))
            })
        } else {
            self.direct.get(&p.config).copied()
        }
    }

    pub(super) fn record(&mut self, p: Position, m: Move) {
        if !p.allows_paid_ko() {
            return;
        }
        if let Some(node) = p.node {
            let byte = match m {
                Move::Pass => u8::MAX,
                Move::Play(q) => (q as u8) + 1,
            };
            if self.graph.len() <= node as usize {
                self.resize(node as usize + 1);
            }
            self.graph[node as usize] = NonZeroU8::new(byte);
        } else {
            self.direct.insert(p.config, m);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solver::spec_engine::{Board, Side};

    #[test]
    fn main_game_hints_survive_graph_growth_and_ignore_free_only_probes() {
        let root = Position::root(Config {
            board: Board([0, 2]),
            goals: 2,
            ban: None,
            turn: Side::Defense,
        });
        let mut hints = MoveHints::default();
        let node = Position {
            node: Some(0),
            ..root
        };
        hints.record(root, Move::Play(0));
        assert_eq!(hints.get(node), None);
        hints.record(node, Move::Pass);
        let mut free_only = node;
        free_only.ko_enabled = false;
        assert_eq!(hints.get(free_only), None);
        hints.record(free_only, Move::Play(127));
        hints.resize(16);
        assert_eq!(hints.get(root), Some(Move::Play(0)));
        assert_eq!(hints.get(node), Some(Move::Pass));
        assert_eq!(hints.get(free_only), None);
        hints.record(node, Move::Play(127));
        assert_eq!(hints.get(node), Some(Move::Play(127)));
    }
}
