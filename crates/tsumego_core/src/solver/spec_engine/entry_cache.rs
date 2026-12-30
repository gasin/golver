//! Bounds for entries where earlier configurations cannot recur.
use std::collections::HashMap;

use super::{board_result, dfpn::Question, Config, Position, Side, Value};

#[derive(Clone, Copy)]
enum Bound {
    Exact(Value),
    Upper(Value),
    Lower(Value),
}

#[derive(Default)]
pub(super) struct EntryCache {
    config_bounds: HashMap<Config, Bound>,
    // Node IDs include the turn and ko ban and survive graph finalization.
    graph_bounds: HashMap<u32, Bound>,
    graph_winners: Vec<Option<Side>>,
}

impl EntryCache {
    pub(super) fn winner(&self, node: u32) -> Option<Side> {
        self.graph_winners.get(node as usize).copied().flatten()
    }

    pub(super) fn reuse(&self, p: Position, q: &Question) -> Option<Value> {
        if !p.allows_paid_ko() {
            return None;
        }
        let restore = |value| p.history.rebase(value, true);
        let cached = if let Some(node) = p.node {
            if let Some(winner) = self.winner(node) {
                return Some(board_result(winner));
            }
            self.graph_bounds.get(&node)
        } else {
            self.config_bounds.get(&p.config)
        };
        // An upper bound can only refute the comparison, a lower bound
        // can only prove it. Equality depends on the comparison's strictness.
        match *cached? {
            Bound::Exact(v) => Some(restore(v)),
            Bound::Upper(v) => Some(restore(v)).filter(|&v| !q.yes(v)),
            Bound::Lower(v) => Some(restore(v)).filter(|&v| q.yes(v)),
        }
    }

    pub(super) fn record(&mut self, p: Position, value: Value, q: &Question) {
        if !p.allows_paid_ko() {
            return;
        }
        let relative = p.history.rebase(value, false);
        let bound = if matches!(value, Value::Dead | Value::Alive) {
            Bound::Exact(relative)
        } else if q.yes(value) {
            Bound::Lower(relative)
        } else {
            Bound::Upper(relative)
        };
        let prior = if let Some(node) = p.node {
            // Store an outcome byte per node instead of five fractions.
            if matches!(value, Value::Dead | Value::Alive) {
                let winner = if value == Value::Dead {
                    Side::Attack
                } else {
                    Side::Defense
                };
                let index = node as usize;
                if self.graph_winners.len() <= index {
                    self.graph_winners.resize(index + 1, None);
                }
                self.graph_winners[index] = Some(winner);
                self.graph_bounds.remove(&node);
                return;
            }
            self.graph_bounds.entry(node).or_insert(bound)
        } else {
            self.config_bounds.entry(p.config).or_insert(bound)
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
    fn ko_equality_needs_the_bound_in_the_right_direction() {
        let p = Position::root(Config {
            board: Board([1, 2]),
            turn: Side::Attack,
            ban: None,
            goals: 2,
        });
        let ko = Value::Ko([super::super::Rat::ZERO; super::super::history::WIDTH]);
        let ge = Question::attain(Side::Defense, ko);
        let gt = Question::attain(Side::Attack, ko);
        for (first, other) in [(&ge, &gt), (&gt, &ge)] {
            let mut cache = EntryCache::default();
            cache.record(p, ko, first);
            assert_eq!(cache.reuse(p, first), Some(ko));
            assert_eq!(cache.reuse(p, other), None);
            cache.record(p, ko, other);
            assert_eq!(cache.reuse(p, first), Some(ko));
            assert_eq!(cache.reuse(p, other), Some(ko));
        }
    }

    #[test]
    fn exact_winners_for_one_node_keep_ko_settings_separate() {
        let config = Config {
            board: Board([1, 2]),
            turn: Side::Attack,
            ban: None,
            goals: 2,
        };
        let mut p = Position {
            node: Some(4),
            ..Position::root(config)
        };
        let mut cache = EntryCache::default();
        let q = Question::attain(Side::Defense, Value::Alive);
        cache.record(p, Value::Dead, &q);
        p.ko_enabled = false;
        assert_eq!(cache.reuse(p, &q), None);
        cache.record(p, Value::Alive, &q);
        assert_eq!(cache.winner(4), Some(Side::Attack));
        assert_eq!(cache.winner(3), None);
    }
}
