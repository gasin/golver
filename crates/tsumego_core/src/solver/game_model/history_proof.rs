//! Conditions under which one comparison proof also applies to another history.
use std::collections::HashMap;
use std::num::NonZeroUsize;
use std::rc::Rc;

use super::{BoardResult, Game, History, Resources, Search, Side, Strategy, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Claim {
    Dead,
    NotAlive,
    NotDead,
    Alive,
}

impl Claim {
    pub(super) fn for_comparison(value: &Value, strategy: &Strategy) -> Option<Self> {
        let Strategy::Compare(test) = strategy else {
            return None;
        };
        match (test.holds(value), value) {
            (true, Value::Alive) => Some(Self::Alive),
            (true, Value::Ko { .. }) => Some(Self::NotDead),
            (false, Value::Dead) => Some(Self::Dead),
            (false, Value::Ko { .. }) => Some(Self::NotAlive),
            _ => None,
        }
    }

    pub(super) fn favorable_to(self, side: Side) -> bool {
        matches!(
            (self, side),
            (Self::Alive | Self::NotDead, Side::Defense)
                | (Self::Dead | Self::NotAlive, Side::Attack)
        )
    }

    pub(super) fn weaker(self, other: Self) -> Self {
        match (self, other) {
            (Self::Alive | Self::NotDead, Self::Alive | Self::NotDead) => {
                if self == Self::Alive && other == Self::Alive {
                    Self::Alive
                } else {
                    Self::NotDead
                }
            }
            (Self::Dead | Self::NotAlive, Self::Dead | Self::NotAlive) => {
                if self == Self::Dead && other == Self::Dead {
                    Self::Dead
                } else {
                    Self::NotAlive
                }
            }
            _ => unreachable!("universal children require the same direction"),
        }
    }

    fn index(self) -> usize {
        self as usize
    }

    pub(super) fn result(self) -> Option<BoardResult> {
        match self {
            Self::Alive => Some(BoardResult::Alive),
            Self::Dead => Some(BoardResult::Dead),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Condition {
    core: Core,
    limit: Resources,
    absent: bool,
    strict: bool,
}

impl Condition {
    fn accepts(self, earlier: Resources, lower: bool) -> bool {
        if lower {
            earlier > self.limit || (!self.strict && earlier == self.limit)
        } else {
            earlier < self.limit || (!self.strict && earlier == self.limit)
        }
    }

    fn intersect(mut self, other: Self, lower: bool) -> Self {
        self.absent &= other.absent;
        let tighter = if lower {
            self.limit < other.limit
        } else {
            self.limit > other.limit
        };
        if tighter || (self.limit == other.limit && other.strict) {
            self.limit = other.limit;
            self.strict = other.strict;
        }
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub(super) struct Core(u64);

pub(super) fn core_id(points: usize, board: usize, side: Side, banned: Option<usize>) -> Core {
    // Only one move can restore the preceding board. Its newly placed stone
    // distinguishes it from every other placement.
    Core(
        (2 * board as u64 + u64::from(side == Side::Defense)) * (points as u64 + 1)
            + banned.map_or(0, |point| point as u64 + 1),
    )
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct HistoryProof {
    pub(super) claim: Claim,
    // An upper bound on moves to the claimed result, used for Alive and Dead.
    pub(super) maximum: usize,
    terminal_depths: [usize; 2],
    conditions: Option<Rc<Vec<Condition>>>,
}

impl HistoryProof {
    pub(super) fn new(claim: Claim) -> Self {
        Self {
            claim,
            maximum: 0,
            terminal_depths: [0; 2],
            conditions: None,
        }
    }

    pub(super) fn terminal(claim: Claim, result: BoardResult, depth: usize) -> Self {
        let mut proof = Self::new(claim);
        proof.maximum = depth;
        // Include equality to exclude an earlier copy of the certificate root.
        // Proper descendants all have strictly smaller certificate distances.
        proof.terminal_depths[usize::from(result == BoardResult::Alive)] = depth + 1;
        proof
    }

    fn tests(&self) -> &[Condition] {
        self.conditions
            .as_deref()
            .map_or(&[], |tests| tests.as_slice())
    }

    pub(super) fn inspect(&mut self, core: Core, requires_old_visit: bool) {
        self.add(Condition {
            core,
            limit: Resources::default(),
            absent: !requires_old_visit,
            strict: matches!(self.claim, Claim::Alive | Claim::Dead),
        });
    }

    fn add(&mut self, condition: Condition) {
        let index = self
            .tests()
            .binary_search_by_key(&condition.core, |c| c.core);
        let lower = self.claim.favorable_to(Side::Attack);
        match index {
            Ok(index) => {
                let old = self.tests()[index];
                let merged = old.intersect(condition, lower);
                if merged != old {
                    Rc::make_mut(self.conditions.as_mut().unwrap())[index] = merged;
                }
            }
            Err(index) => Rc::make_mut(self.conditions.get_or_insert_with(Rc::default))
                .insert(index, condition),
        }
    }

    pub(super) fn combine(&mut self, mut other: Self) {
        self.claim = self.claim.weaker(other.claim);
        self.maximum = self.maximum.max(other.maximum);
        for (ours, theirs) in self.terminal_depths.iter_mut().zip(other.terminal_depths) {
            *ours = (*ours).max(theirs);
        }
        if self.tests().len() < other.tests().len() {
            std::mem::swap(&mut self.conditions, &mut other.conditions);
        }
        for &condition in other.tests() {
            self.add(condition);
        }
    }

    pub(super) fn rebase(&mut self, shift: Resources) -> Option<()> {
        if shift != Resources::default() {
            if let Some(conditions) = &mut self.conditions {
                for condition in Rc::make_mut(conditions) {
                    condition.limit = condition.limit.add(shift).ok()?;
                }
            }
        }
        Some(())
    }

    pub(super) fn insert_closed(&mut self, core: Core, offset: Resources) {
        if let Ok(index) = self.tests().binary_search_by_key(&core, |c| c.core) {
            let cond = self.tests()[index];
            let absent = cond.accepts(offset, self.claim.favorable_to(Side::Attack));
            if cond.absent != absent {
                Rc::make_mut(self.conditions.as_mut().unwrap())[index].absent = absent;
            }
        }
    }

    fn matches<G: Game>(
        &self,
        search: &Search<'_, G>,
        history: &History<G::Board>,
        balance: Resources,
    ) -> bool {
        let tests = self.tests();
        let lower = self.claim.favorable_to(Side::Attack);
        let mut blocked_absences = tests.iter().filter(|a| !a.absent).count();
        for visit in history.first_visits() {
            for (result, min) in [BoardResult::Dead, BoardResult::Alive]
                .into_iter()
                .zip(self.terminal_depths)
            {
                if min != 0
                    && search
                        .game
                        .cached_terminal_proof_distance(&visit.board, visit.turn, result)
                        .is_some_and(|d| d < min)
                {
                    return false;
                }
            }
            let id = search.game.proof_board_id(&visit.board).unwrap();
            let key = core_id(
                search.game.point_count(),
                id,
                visit.turn,
                visit.ko_points.first().copied(),
            );
            if let Ok(index) = tests.binary_search_by_key(&key, |c| c.core) {
                let allowed = tests[index];
                let Ok(offset) = visit.first.resources.sub(balance) else {
                    return false;
                };
                if !allowed.accepts(offset, lower) {
                    return false;
                }
                blocked_absences -= usize::from(!allowed.absent);
            }
        }
        blocked_absences == 0
    }
}

#[derive(Default)]
pub(super) struct HistoryProofs {
    by_core: HashMap<Core, [Option<NonZeroUsize>; 4]>,
    proofs: Vec<HistoryProof>,
    keep_partial: bool,
    reuse_not_alive: bool,
}

impl HistoryProofs {
    pub(super) fn new(keep_partial: bool, reuse_not_alive: bool) -> Self {
        Self {
            keep_partial,
            reuse_not_alive,
            ..Self::default()
        }
    }

    pub(super) fn lookup<G: Game>(
        &self,
        key: Core,
        search: &Search<'_, G>,
        history: &History<G::Board>,
        balance: Resources,
    ) -> Option<(BoardResult, HistoryProof)> {
        let proof = self
            .by_core
            .get(&key)?
            .iter()
            .flatten()
            .map(|id| &self.proofs[id.get() - 1])
            .find(|p| p.claim.result().is_some() && p.matches(search, history, balance))?;
        Some((proof.claim.result()?, proof.clone()))
    }

    pub(super) fn lookup_not_alive<G: Game>(
        &self,
        key: Core,
        search: &Search<'_, G>,
        history: &History<G::Board>,
        balance: Resources,
    ) -> Option<HistoryProof> {
        if !self.reuse_not_alive {
            return None;
        }
        let id = self.by_core.get(&key)?[Claim::NotAlive.index()]?;
        let proof = &self.proofs[id.get() - 1];
        proof
            .matches(search, history, balance)
            .then(|| proof.clone())
    }

    pub(super) fn distance<G: Game>(
        &self,
        key: Core,
        result: BoardResult,
        search: &Search<'_, G>,
        history: &History<G::Board>,
        balance: Resources,
    ) -> Option<usize> {
        let suitable = self
            .by_core
            .get(&key)
            .and_then(|p| {
                p[if result == BoardResult::Alive {
                    Claim::Alive.index()
                } else {
                    Claim::Dead.index()
                }]
            })
            .map(|id| &self.proofs[id.get() - 1]);
        suitable
            .filter(|proof| proof.matches(search, history, balance))
            .map(|proof| proof.maximum)
    }

    pub(super) fn excludes<G: Game>(
        &self,
        key: Core,
        goal: BoardResult,
        search: &Search<'_, G>,
        history: &History<G::Board>,
        balance: Resources,
    ) -> bool {
        let Some(proofs) = self.by_core.get(&key) else {
            return false;
        };
        let claims = match goal {
            BoardResult::Alive => [Claim::Dead, Claim::NotAlive],
            BoardResult::Dead => [Claim::Alive, Claim::NotDead],
        };
        claims.into_iter().any(|claim| {
            proofs[claim.index()]
                .is_some_and(|id| self.proofs[id.get() - 1].matches(search, history, balance))
        })
    }

    pub(super) fn add(&mut self, key: Core, proof: HistoryProof) {
        let retain = proof.claim.result().is_some()
            || self.keep_partial
            || (self.reuse_not_alive && proof.claim == Claim::NotAlive);
        if !retain {
            return;
        }
        let slot = &mut self.by_core.entry(key).or_default()[proof.claim.index()];
        // Keep one witness per outcome. Choosing a smaller guard only changes
        // which histories can reuse the proof, never the value they receive.
        if let Some(id) = slot {
            let old = &mut self.proofs[id.get() - 1];
            if (proof.tests().len(), proof.maximum) < (old.tests().len(), old.maximum) {
                *old = proof;
            }
        } else {
            self.proofs.push(proof);
            *slot = NonZeroUsize::new(self.proofs.len());
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;
    use crate::solver::game_model::{
        solve_with_stats, solve_with_trace, Bounds, Comparison, Mode, Move, PassRule, Position,
    };

    struct ImmediateWin;

    impl Game for ImmediateWin {
        type Board = usize;

        fn point_count(&self) -> usize {
            1
        }

        fn terminal(&self, board: &Self::Board) -> Option<BoardResult> {
            (*board == 1).then_some(BoardResult::Alive)
        }

        fn place(&self, board: &Self::Board, side: Side, point: usize) -> Option<Self::Board> {
            (*board == 0 && side == Side::Defense && point == 0).then_some(1)
        }

        fn proof_board_id(&self, board: &Self::Board) -> Option<usize> {
            Some(*board)
        }
    }

    #[test]
    fn a_new_revisit_can_use_an_alive_proof_only_if_it_still_guarantees_alive() {
        let mut search = Search::new(
            &ImmediateWin,
            Resources::default(),
            None,
            false,
            PassRule::AttackDuty,
        );
        search.strategy = Strategy::Compare(Comparison::AtLeast(Value::Alive));
        search.guarded = Some(Default::default());
        let position = Position::initial(0, Side::Defense, 1);
        let mut history = History::default();
        let zero = Resources::default();
        assert_eq!(
            search
                .value(
                    &position,
                    zero,
                    &mut history,
                    Mode::Normal,
                    Bounds::default()
                )
                .unwrap()
                .value,
            Value::Alive
        );
        let evaluated = search.stats.get().total_moves();
        let favorable = Resources {
            passes: -1,
            ko_threats: 0,
        };
        let undo = history.push(&position, favorable, Move::Play(0), None);
        let core = search.history_core(&position).unwrap();
        let check = |history: &History<usize>| {
            search
                .guarded
                .as_ref()
                .unwrap()
                .borrow()
                .lookup(core, &search, history, zero)
                .map(|(result, _)| result)
        };
        assert_eq!(check(&history), Some(BoardResult::Alive));
        assert_eq!(
            search.guarded.as_ref().unwrap().borrow().distance(
                core,
                BoardResult::Alive,
                &search,
                &history,
                zero
            ),
            Some(1),
        );
        assert_eq!(
            search
                .value(
                    &position,
                    zero,
                    &mut history,
                    Mode::Normal,
                    Bounds::default()
                )
                .unwrap()
                .value,
            Value::Alive
        );
        assert_eq!(search.stats.get().total_moves(), evaluated);
        history.undo(undo);
        history.push(&position, zero, Move::Play(0), None);
        assert_eq!(check(&history), None);
        assert!(matches!(
            search
                .value(
                    &position,
                    zero,
                    &mut history,
                    Mode::Normal,
                    Bounds::default()
                )
                .unwrap()
                .value,
            Value::Ko { .. }
        ));
    }

    #[test]
    fn a_not_alive_proof_only_answers_the_alive_comparison() {
        let zero = Resources::default();
        let mut search = Search::new(&ImmediateWin, zero, None, false, PassRule::AttackDuty);
        let position = Position::initial(0, Side::Defense, 1);
        let core = search.history_core(&position).unwrap();
        let mut proof = HistoryProof::new(Claim::NotAlive);
        proof.inspect(core, true);
        let mut guarded = HistoryProofs::new(false, true);
        guarded.add(core, proof);
        search.guarded = Some(RefCell::new(guarded));

        let mut history = History::default();
        let earlier = history.push(&position, zero, Move::Play(0), None);
        search.strategy = Strategy::Compare(Comparison::AtLeast(Value::Alive));
        assert_eq!(
            search
                .value(
                    &position,
                    zero,
                    &mut history,
                    Mode::Normal,
                    Bounds::default()
                )
                .unwrap()
                .value,
            Value::KO_CEILING
        );

        search.strategy = Strategy::Compare(Comparison::AtLeast(Value::NEUTRAL_KO));
        assert_eq!(
            search
                .value(
                    &position,
                    zero,
                    &mut history,
                    Mode::Normal,
                    Bounds::default()
                )
                .unwrap()
                .value,
            Value::NEUTRAL_KO
        );

        history.undo(earlier);
        search.proof_bounds = RefCell::default();
        history.push(
            &position,
            Resources {
                passes: -1,
                ko_threats: 0,
            },
            Move::Play(0),
            None,
        );
        search.strategy = Strategy::Compare(Comparison::AtLeast(Value::Alive));
        assert_eq!(
            search
                .value(
                    &position,
                    zero,
                    &mut history,
                    Mode::Normal,
                    Bounds::default()
                )
                .unwrap()
                .value,
            Value::Alive
        );
    }

    struct CaptureAfterPass;

    impl Game for CaptureAfterPass {
        type Board = usize;

        fn point_count(&self) -> usize {
            2
        }

        fn terminal(&self, board: &usize) -> Option<BoardResult> {
            (*board == 2).then_some(BoardResult::Dead)
        }

        fn place(&self, board: &usize, side: Side, point: usize) -> Option<usize> {
            (point == 0 && side == Side::Attack && *board < 2).then(|| board + 1)
        }

        fn proof_board_id(&self, board: &usize) -> Option<usize> {
            Some(*board)
        }
    }

    #[test]
    fn an_alive_exclusion_at_the_root_still_requires_an_exact_value() {
        let root = Position::initial(0, Side::Attack, CaptureAfterPass.point_count());
        let mut search = Search::new(
            &CaptureAfterPass,
            Resources::default(),
            Some(100),
            false,
            PassRule::AttackDuty,
        );
        let mut guarded = HistoryProofs::new(false, true);
        guarded.add(
            search.history_core(&root).unwrap(),
            HistoryProof::new(Claim::NotAlive),
        );
        search.guarded = Some(RefCell::new(guarded));

        assert_eq!(search.evaluate(&root, &[]).unwrap().value, Value::Dead);
        assert!(search.stats.get().total_moves() > 0);
    }

    #[test]
    fn a_root_with_multiple_ko_bans_uses_the_full_history() {
        let root = Position {
            board: 0,
            turn: Side::Attack,
            ko_bans: vec![true, true],
        };
        let resources = Resources::default();
        assert_eq!(
            solve_with_stats(&CaptureAfterPass, &root, resources, 100).0,
            Ok(Value::Dead),
        );
        let line = solve_with_trace(&CaptureAfterPass, &root, resources, 100).unwrap();
        assert_eq!(line.value, Value::Dead);
        assert_eq!(line.moves, [Move::Play(0), Move::Pass, Move::Play(0)]);
    }
}
