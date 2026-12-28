//! Ordering suggestions only. A hint never settles a value or proves a bound.
use super::{Config, Move, Position};
use std::{collections::HashMap, num::NonZeroU8};

#[derive(Default)]
pub(super) struct MoveHints {
    direct: HashMap<(Config, bool), Move>,
    // Two ko settings per node. Points 0..127 use point + 1, pass uses 255.
    graph: Vec<[Option<NonZeroU8>; 2]>,
}

impl MoveHints {
    fn resize(&mut self, nodes: usize) {
        self.graph.resize(nodes, [None; 2]);
    }

    pub(super) fn get(&self, p: Position) -> Option<Move> {
        if let Some(node) = p.node {
            let phase = usize::from(p.ko_enabled);
            let byte = self.graph.get(node as usize)?[phase]?.get();
            Some(if byte == u8::MAX {
                Move::Pass
            } else {
                Move::Play(usize::from(byte - 1))
            })
        } else {
            self.direct.get(&(p.config, p.ko_enabled)).copied()
        }
    }

    pub(super) fn record(&mut self, p: Position, m: Move) {
        if let Some(node) = p.node {
            let phase = usize::from(p.ko_enabled);
            let byte = match m {
                Move::Pass => u8::MAX,
                Move::Play(q) => (q as u8) + 1,
            };
            if self.graph.len() <= node as usize {
                self.resize(node as usize + 1);
            }
            self.graph[node as usize][phase] = NonZeroU8::new(byte);
        } else {
            self.direct.insert((p.config, p.ko_enabled), m);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solver::spec_engine::{Board, Side};

    #[test]
    fn hints_survive_graph_growth_and_are_scoped_to_the_ko_setting() {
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
        assert_eq!(hints.get(free_only), Some(Move::Play(127)));
    }
}
