//! Bounds for entries where earlier configurations cannot recur.
use std::collections::HashMap;

use super::{board_result, Config, Position, Resources, Side, Value};

#[derive(Clone, Copy)]
enum Bound {
    Exact(Value),
    Upper(Value),
    Lower(Value),
}

#[derive(Default)]
pub(super) struct EntryCache {
    config_bounds: HashMap<(Config, Resources), Bound>,
    // Node IDs include the turn and ko ban and survive graph finalization.
    graph_bounds: HashMap<(u32, Resources), Bound>,
    // Each of the four resource phases needs two bits for an exact winner.
    graph_winners: Vec<u8>,
}

impl EntryCache {
    pub(super) fn winner(&self, node: u32, phase: usize) -> Option<Side> {
        match (self.graph_winners.get(node as usize)? >> (2 * phase)) & 0b11 {
            1 => Some(Side::Attack),
            2 => Some(Side::Defense),
            _ => None,
        }
    }

    pub(super) fn reuse(
        &self,
        p: Position,
        alpha: Option<Value>,
        beta: Option<Value>,
    ) -> Option<Value> {
        let restore = |value| p.history.rebase(value, p.resources, true);
        let cached = if let Some(node) = p.node {
            if let Some(winner) = self.winner(node, p.resources.index()) {
                return Some(board_result(winner));
            }
            self.graph_bounds.get(&(node, p.resources))
        } else {
            self.config_bounds.get(&(p.config, p.resources))
        };
        if let Some(&bound) = cached {
            match bound {
                Bound::Exact(v) => return Some(restore(v)),
                Bound::Upper(v) => {
                    let v = restore(v);
                    if alpha.is_some_and(|a| v.fails_low(a)) {
                        return Some(v);
                    }
                }
                Bound::Lower(v) => {
                    let v = restore(v);
                    if beta.is_some_and(|b| v.fails_high(b)) {
                        return Some(v);
                    }
                }
            }
        }
        None
    }

    pub(super) fn record(
        &mut self,
        p: Position,
        value: Value,
        alpha: Option<Value>,
        beta: Option<Value>,
    ) {
        let relative = p.history.rebase(value, p.resources, false);
        let bound = if alpha.is_some_and(|a| value.fails_low(a)) {
            Bound::Upper(relative)
        } else if beta.is_some_and(|b| value.fails_high(b)) {
            Bound::Lower(relative)
        } else {
            Bound::Exact(relative)
        };
        let prior = if let Some(node) = p.node {
            // An upper bound of Dead or a lower bound of Alive is exact.
            // Store an outcome byte for each phase instead of four fractions.
            match bound {
                Bound::Exact(Value::Dead)
                | Bound::Upper(Value::Dead)
                | Bound::Exact(Value::Alive)
                | Bound::Lower(Value::Alive) => {
                    let winner = if value == Value::Dead {
                        Side::Attack
                    } else {
                        Side::Defense
                    };
                    let index = node as usize;
                    if self.graph_winners.len() <= index {
                        self.graph_winners.resize(index + 1, 0);
                    }
                    let shift = 2 * p.resources.index();
                    let slots = &mut self.graph_winners[index];
                    *slots = (*slots & !(0b11 << shift)) | ((winner as u8 + 1) << shift);
                    self.graph_bounds.remove(&(node, p.resources));
                    return;
                }
                Bound::Lower(Value::Dead) | Bound::Upper(Value::Alive) => return,
                _ => {}
            }
            self.graph_bounds
                .entry((node, p.resources))
                .or_insert(bound)
        } else {
            self.config_bounds
                .entry((p.config, p.resources))
                .or_insert(bound)
        };
        *prior = match (*prior, bound) {
            (Bound::Lower(a), Bound::Lower(b)) => Bound::Lower(a.max(b)),
            (Bound::Upper(a), Bound::Upper(b)) => Bound::Upper(a.min(b)),
            (Bound::Lower(a), Bound::Upper(b)) | (Bound::Upper(b), Bound::Lower(a)) if a == b => {
                Bound::Exact(a)
            }
            (_, new) => new,
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solver::spec_engine::Board;

    #[test]
    fn exact_winners_for_one_node_keep_the_resource_phases_separate() {
        let config = Config {
            board: Board([1, 2]),
            turn: Side::Attack,
            ban: None,
            goals: 2,
        };
        let mut p = Position { node: Some(4), ..Position::root(config) };
        let mut cache = EntryCache::default();
        for (pass, ko, value) in [(false, false, Value::Alive), (true, false, Value::Dead),
            (true, true, Value::Alive)]
        {
            p.resources = Resources { pass, ko };
            cache.record(p, value, None, None);
        }
        assert_eq!(cache.winner(4, 0), Some(Side::Defense));
        assert_eq!(cache.winner(4, 1), Some(Side::Attack));
        assert_eq!(cache.winner(4, 2), None);
        assert_eq!(cache.winner(4, 3), Some(Side::Defense));
        assert_eq!(cache.winner(3, 0), None);
    }
}
