//! Storage and comparison of bounds keyed by exact move sequences.

use std::borrow::Borrow;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::rc::Rc;

use smallvec::SmallVec;

use super::{Bounds, Comparison, Move, Side, Strategy, Value};

pub(super) struct ValueBounds<T = Value> {
    pub(super) lower: Option<T>,
    pub(super) upper: Option<T>,
}

impl<T> Default for ValueBounds<T> {
    fn default() -> Self {
        Self {
            lower: None,
            upper: None,
        }
    }
}

// Equality for the pool keeps the exact sequence representation, including
// the position of infinite-pass markers. Search still compares values by Ord.
struct KoValue(Rc<Value>);

impl PartialEq for KoValue {
    fn eq(&self, other: &Self) -> bool {
        match (self.0.as_ref(), other.0.as_ref()) {
            (
                Value::Ko {
                    entry_resources: left,
                    tie_break: left_order,
                },
                Value::Ko {
                    entry_resources: right,
                    tie_break: right_order,
                },
            ) => {
                left == right
                    && left_order.passes == right_order.passes
                    && left_order.ko_threats == right_order.ko_threats
            }
            _ => unreachable!("only ko values enter the pool"),
        }
    }
}

impl Eq for KoValue {}

impl Hash for KoValue {
    fn hash<H: Hasher>(&self, state: &mut H) {
        match self.0.as_ref() {
            Value::Ko {
                entry_resources,
                tie_break,
            } => {
                entry_resources.hash(state);
                tie_break.passes.hash(state);
                tie_break.ko_threats.hash(state);
            }
            _ => unreachable!("only ko values enter the pool"),
        }
    }
}

struct Values {
    dead: Rc<Value>,
    alive: Rc<Value>,
    ko: HashSet<KoValue>,
}

impl Default for Values {
    fn default() -> Self {
        Self {
            dead: Rc::new(Value::Dead),
            alive: Rc::new(Value::Alive),
            ko: HashSet::new(),
        }
    }
}

impl Values {
    fn intern(&mut self, value: Value) -> Rc<Value> {
        match value {
            Value::Dead => Rc::clone(&self.dead),
            Value::Alive => Rc::clone(&self.alive),
            ko @ Value::Ko { .. } => {
                let candidate = KoValue(Rc::new(ko));
                if let Some(shared) = self.ko.get(&candidate) {
                    return Rc::clone(&shared.0);
                }
                let value = Rc::clone(&candidate.0);
                self.ko.insert(candidate);
                value
            }
        }
    }
}

#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) struct GrowthKey {
    board_id: usize,
    turn: Side,
    // All positions in a search use the same point domain. Storing the banned
    // indices avoids allocating and hashing the entire mask at every lookup.
    banned_points: SmallVec<[usize; 1]>,
}

impl GrowthKey {
    pub(super) fn new(board_id: usize, turn: Side, ko_bans: &[bool]) -> Self {
        Self {
            board_id,
            turn,
            banned_points: ko_bans
                .iter()
                .enumerate()
                .filter_map(|(point, &banned)| banned.then_some(point))
                .collect(),
        }
    }
}

#[derive(PartialEq, Eq, Hash)]
pub(super) enum ProofKey {
    FromRoot(Box<[u8]>),
    AfterGrowth { start: GrowthKey, moves: Box<[u8]> },
}

pub(super) struct PathCache<T> {
    from_root: HashMap<Box<[u8]>, T>,
    after_growth: HashMap<GrowthKey, HashMap<Box<[u8]>, T>>,
}

impl<T> Default for PathCache<T> {
    fn default() -> Self {
        Self {
            from_root: HashMap::new(),
            after_growth: HashMap::new(),
        }
    }
}

impl<T> PathCache<T> {
    pub(super) fn get(&self, key: &ProofKey) -> Option<&T> {
        match key {
            ProofKey::FromRoot(moves) => self.from_root.get(moves),
            ProofKey::AfterGrowth { start, moves } => self.after_growth.get(start)?.get(moves),
        }
    }

    pub(super) fn entry(
        &mut self,
        key: ProofKey,
    ) -> std::collections::hash_map::Entry<'_, Box<[u8]>, T> {
        match key {
            ProofKey::FromRoot(moves) => self.from_root.entry(moves),
            ProofKey::AfterGrowth { start, moves } => {
                self.after_growth.entry(start).or_default().entry(moves)
            }
        }
    }
}

#[derive(Default)]
pub(super) struct ProofCache {
    paths: PathCache<ValueBounds<Rc<Value>>>,
    values: Values,
}

impl ProofCache {
    pub(super) fn is_empty(&self) -> bool {
        self.paths.from_root.is_empty() && self.paths.after_growth.is_empty()
    }

    pub(super) fn get(&self, key: &ProofKey) -> Option<ValueBounds<&Value>> {
        let bounds = self.paths.get(key)?;
        Some(ValueBounds {
            lower: bounds.lower.as_deref(),
            upper: bounds.upper.as_deref(),
        })
    }

    pub(super) fn record(&mut self, key: ProofKey, is_lower: bool, value: Value) {
        let bounds = self.paths.entry(key).or_default();
        if let Some(slot) = bounds.slot_to_improve(is_lower, &value) {
            let previous = slot.replace(self.values.intern(value));
            if let Some(previous) = previous {
                // The pool and this local reference are the only owners after
                // replacing the last bound that used this Ko value.
                if Rc::strong_count(&previous) == 2 && matches!(previous.as_ref(), Value::Ko { .. })
                {
                    self.values.ko.remove(&KoValue(previous));
                }
            }
        }
    }
}

// Pass and common board points take one byte. The distinct escape byte
// precedes a fixed-width point index, so larger games retain exact keys.
pub(super) fn encode_bound_path(moves: impl ExactSizeIterator<Item = Move>) -> Box<[u8]> {
    let mut path = Vec::with_capacity(moves.len());
    for played in moves {
        match played {
            Move::Pass => path.push(0),
            Move::Play(point) if point < 127 => path.push((point + 1) as u8),
            Move::Play(point) => {
                path.push(128);
                path.extend_from_slice(&point.to_le_bytes());
            }
        }
    }
    path.into_boxed_slice()
}

impl<T: Borrow<Value>> ValueBounds<T> {
    pub(super) fn comparison_cutoff(&self, comparison: &Comparison) -> Option<&Value> {
        self.lower
            .as_ref()
            .map(Borrow::borrow)
            .filter(|value| comparison.holds(value))
            .or_else(|| {
                self.upper
                    .as_ref()
                    .map(Borrow::borrow)
                    .filter(|value| !comparison.holds(value))
            })
    }

    pub(super) fn cutoff(&self, strategy: &Strategy, window: &Bounds) -> Option<&Value> {
        let lower = self.lower.as_ref().map(Borrow::borrow);
        let upper = self.upper.as_ref().map(Borrow::borrow);
        match strategy {
            Strategy::Compare(comparison) => self.comparison_cutoff(comparison),
            Strategy::Refine => lower
                .filter(|value| window.upper.as_ref().is_some_and(|bound| *value > bound))
                .or_else(|| {
                    upper.filter(|value| window.lower.as_ref().is_some_and(|bound| *value < bound))
                }),
            Strategy::Direct => None,
        }
    }

    fn slot_to_improve(&mut self, is_lower: bool, value: &Value) -> Option<&mut Option<T>> {
        let (slot, improvement) = if is_lower {
            (&mut self.lower, std::cmp::Ordering::Greater)
        } else {
            (&mut self.upper, std::cmp::Ordering::Less)
        };
        slot.as_ref()
            .is_none_or(|previous| value.cmp(previous.borrow()) == improvement)
            .then_some(slot)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn growth_keys_distinguish_bans_at_large_point_indices() {
        let mut mask = vec![false; 134];
        mask[0] = true;
        mask[133] = true;
        let both = GrowthKey::new(4, Side::Attack, &mask);
        mask[133] = false;
        assert!(both != GrowthKey::new(4, Side::Attack, &mask));
        mask[133] = true;
        assert!(both != GrowthKey::new(4, Side::Defense, &mask));
        assert!(both == GrowthKey::new(4, Side::Attack, &mask));
    }

    #[test]
    fn the_value_pool_preserves_the_exact_representation_of_infinite_passes() {
        use super::super::{PassConsumption, Resources, TieBreak};

        let ko = |passes| Value::Ko {
            entry_resources: Resources::default(),
            tie_break: TieBreak {
                passes,
                ko_threats: Vec::new(),
            },
        };
        let first = ko(vec![PassConsumption::Infinite(Side::Attack)]);
        let second = ko(vec![
            PassConsumption::Once(Side::Attack),
            PassConsumption::Once(Side::Defense),
            PassConsumption::Infinite(Side::Attack),
        ]);
        assert_eq!(first, second);

        let mut values = Values::default();
        let shared = values.intern(first.clone());
        assert!(Rc::ptr_eq(&shared, &values.intern(first)));
        assert!(!Rc::ptr_eq(&shared, &values.intern(second)));
    }

    #[test]
    fn replacing_bounds_releases_a_ko_after_its_last_use() {
        let key = |point| ProofKey::FromRoot(encode_bound_path([Move::Play(point)].into_iter()));
        let mut cache = ProofCache::default();
        cache.record(key(0), true, Value::NEUTRAL_KO);
        cache.record(key(1), true, Value::NEUTRAL_KO);
        assert_eq!(cache.values.ko.len(), 1);
        cache.record(key(0), true, Value::Alive);
        assert_eq!(cache.get(&key(1)).unwrap().lower, Some(&Value::NEUTRAL_KO));
        cache.record(key(1), true, Value::Alive);
        assert!(cache.values.ko.is_empty());
        assert_eq!(cache.get(&key(0)).unwrap().lower, Some(&Value::Alive));
        assert_eq!(cache.get(&key(1)).unwrap().lower, Some(&Value::Alive));
    }

    #[test]
    fn path_encoding_distinguishes_passes_small_points_and_large_points() {
        let paths = [
            vec![Move::Pass, Move::Play(126)],
            vec![Move::Play(126), Move::Pass],
            vec![Move::Play(127), Move::Pass],
            vec![Move::Play(128), Move::Pass],
            vec![Move::Play(usize::MAX)],
            vec![Move::Play(usize::MAX), Move::Pass],
        ];
        let keys: HashSet<_> = paths
            .iter()
            .map(|moves| encode_bound_path(moves.iter().copied()))
            .collect();
        assert_eq!(keys.len(), paths.len());
    }
}
