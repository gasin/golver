//! Ordering suggestions only. A hint never settles a value or proves a bound.
use super::{Config, Move, Position, Resources};
use std::{collections::HashMap, num::NonZeroU8};

#[derive(Default)]
pub(super) struct MoveHints {
    direct: HashMap<(Config, Resources), Move>,
    // Four resource phases per node. Points 0..127 use point + 1, pass uses 255.
    graph: Vec<[Option<NonZeroU8>; 4]>,
}

impl MoveHints {
    pub(super) fn resize(&mut self, nodes: usize) {
        self.graph.resize(nodes, [None; 4]);
    }

    pub(super) fn get(&self, p: Position) -> Option<Move> {
        if let Some(node) = p.node {
            let phase = p.resources.index();
            let byte = self.graph.get(node as usize)?[phase]?.get();
            Some(if byte == u8::MAX {
                Move::Pass
            } else {
                Move::Play(usize::from(byte - 1))
            })
        } else {
            self.direct.get(&(p.config, p.resources)).copied()
        }
    }

    pub(super) fn record(&mut self, p: Position, m: Move) {
        if let Some(node) = p.node {
            let phase = p.resources.index();
            let byte = match m {
                Move::Pass => u8::MAX,
                Move::Play(q) => (q as u8) + 1,
            };
            if self.graph.len() <= node as usize {
                self.resize(node as usize + 1);
            }
            self.graph[node as usize][phase] = NonZeroU8::new(byte);
        } else {
            self.direct.insert((p.config, p.resources), m);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solver::spec_engine::{Board, Side};

    #[test]
    fn hints_survive_graph_growth_and_are_scoped_to_the_resource_phase() {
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
        let mut retired = node;
        retired.resources.pass = false;
        assert_eq!(hints.get(retired), None);
        hints.record(retired, Move::Play(127));
        hints.resize(16);
        assert_eq!(hints.get(root), Some(Move::Play(0)));
        assert_eq!(hints.get(node), Some(Move::Pass));
        assert_eq!(hints.get(retired), Some(Move::Play(127)));
    }
}
