//! Root comparison scheduling and bounded searches for terminal certificates.

use std::collections::HashMap;

use super::move_order::{order_moves, ContinuingOrder};
use super::proof_numbers::{Numbers, ReplyChoice};
use super::{
    BoardResult, Bounds, Comparison, Evaluation, Game, Mode, Move, PassRule, Position, Replayed,
    Search, Side, SolveError, Strategy, TraceEnd, Value,
};

const MIN_WIDE_PROOF_BUDGET: usize = 10_000_000;
const MAX_PROOF_WORK: usize = 8_000_000;
const WIDE_PROOF_SAMPLE: usize = MIN_WIDE_PROOF_BUDGET / 32;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum InitialProof {
    Wide,
    AttackReplies,
}

impl InitialProof {
    pub(super) fn choose(turn: Side, work: usize, boards: usize) -> Option<Self> {
        if boards >= work.div_ceil(2) {
            Some(Self::Wide)
        } else if turn == Side::Attack && boards >= work.div_ceil(3) {
            Some(Self::AttackReplies)
        } else {
            None
        }
    }
}

struct Reading {
    numbers: Numbers,
    hint: Move,
}

struct Probe {
    goal: BoardResult,
    other: BoardResult,
    readings: HashMap<(usize, Side, u8), Reading>,
}

impl<G: Game> Search<'_, G> {
    pub(super) fn initial_comparison(
        &mut self,
        root: &Position<G::Board>,
    ) -> Result<Evaluation, SolveError> {
        let Some(budget) = self.move_budget.filter(|budget| {
            self.can_rebase_bounds
                && self.uses_wide_search()
                && self.game.proof_board_id(&root.board).is_some()
                && *budget / 32 >= self.game.point_count()
        }) else {
            return self.continuation(root, &[], Bounds::default());
        };

        // Measure width at the same point for every large budget.
        if self.pass_rule == PassRule::AttackDuty
            && budget >= MIN_WIDE_PROOF_BUDGET
            && self.game.point_count() < usize::from(u16::MAX) - 1
        {
            self.proof_number_checkpoint = Some((WIDE_PROOF_SAMPLE, root.turn));
        }
        self.move_budget = Some(budget / 32);
        let first = self.continuation(root, &[], Bounds::default());
        self.move_budget = Some(budget);
        self.proof_number_checkpoint = None;
        let initial_proof = self.initial_proof_requested.take();
        if !matches!(first, Err(SolveError::BudgetExceeded)) {
            return first;
        }

        let spent = self.stats.get().total_moves();
        let initial_boards = self.game.cached_board_count();
        let remaining = budget - spent;
        let proof_deadline = spent + (remaining - remaining / 4).min(MAX_PROOF_WORK);
        match initial_proof {
            Some(InitialProof::Wide) => {
                // An attacker tries to certify Dead without narrowing Ko values.
                let previous = (root.turn == Side::Attack).then(|| {
                    std::mem::replace(
                        &mut self.strategy,
                        Strategy::Compare(Comparison::GreaterThan(Value::Dead)),
                    )
                });
                self.proof_number_deadline = Some(proof_deadline);
                match self.try_proof_number_comparison(root) {
                    // The next comparison uses the threshold that produced this bound.
                    Ok(Some(line)) => return Ok(line),
                    result => {
                        if let Some(previous) = previous {
                            self.strategy = previous;
                        }
                        let _ = result?;
                    }
                }
            }
            Some(InitialProof::AttackReplies) => {
                let previous = std::mem::replace(
                    &mut self.strategy,
                    Strategy::Compare(Comparison::GreaterThan(Value::Dead)),
                );
                let result = self.probe_first_attack_replies(root, proof_deadline);
                self.strategy = previous;
                self.move_budget = Some(budget);
                if let Some(line) = result? {
                    return Ok(line);
                }
            }
            None => {}
        }
        // An attacking search that repeatedly visits a small set of boards
        // is unlikely to benefit from expanding a separate board-only reading.
        let probe_budget = if let Some(boards) =
            initial_boards.filter(|&boards| root.turn == Side::Attack && boards < spent / 2)
        {
            self.cache_rebased_alive_exclusions = boards < spent / 4;
            if budget >= MIN_WIDE_PROOF_BUDGET {
                return self.continuation(root, &[], Bounds::default());
            }
            // At smaller budgets, a short board-only read can still finish
            // a local capture even if warm-up registered few distinct boards.
            budget / 32
        } else {
            budget / 8
        };
        self.move_budget = Some((self.stats.get().total_moves() + probe_budget).min(budget));
        let probe = self.probe_terminal(root);
        self.move_budget = Some(budget);
        match probe {
            Ok(Some(result)) => Ok(Evaluation::leaf(result.into(), TraceEnd::Board)),
            Ok(None) | Err(SolveError::BudgetExceeded) => {
                self.continuation(root, &[], Bounds::default())
            }
            Err(error) => Err(error),
        }
    }

    fn probe_first_attack_replies(
        &mut self,
        root: &Position<G::Board>,
        deadline: usize,
    ) -> Result<Option<Evaluation>, SolveError> {
        let hint_key = self
            .game
            .move_order_key(&root.board)
            .map(|id| (id, root.turn));
        let preferred = hint_key.and_then(|key| self.move_hints.borrow().get(&key).copied());
        let (attack, _) = order_moves(
            self.game,
            root,
            self.plays(root)
                .chain(Some((Move::Pass, root.board.clone()))),
            ContinuingOrder::Comparison,
            preferred,
        )
        .next()
        .expect("pass is available at the root");
        self.count_child(Mode::Normal)?;
        let Replayed::Position {
            position, history, ..
        } = self.replay(root, &[attack])?
        else {
            return Ok(None);
        };
        let mut replies: Vec<_> = order_moves(
            self.game,
            &position,
            self.plays(&position)
                .chain(Some((Move::Pass, position.board.clone()))),
            ContinuingOrder::Comparison,
            None,
        )
        .map(|(played, _)| played)
        .collect();
        let mut allowance = (deadline - self.stats.get().total_moves()) / 3;
        while !replies.is_empty() {
            let mut deferred = Vec::new();
            for reply in replies {
                let used = self.stats.get().total_moves();
                if used >= deadline {
                    return Ok(None);
                }
                let limit = deadline.min(used.saturating_add(allowance.max(1)));
                self.move_budget = Some(limit);
                let answer = self
                    .count_child(Mode::Normal)
                    .and_then(|()| self.prove_dead_reply(root, &[attack, reply]));
                match answer {
                    Ok(true) => {}
                    Ok(false) => return Ok(None),
                    Err(SolveError::BudgetExceeded) if self.stats.get().total_moves() == limit => {
                        deferred.push(reply);
                    }
                    Err(SolveError::BudgetExceeded) => return Ok(None),
                    Err(error) => return Err(error),
                }
            }
            replies = deferred;
            allowance = allowance.saturating_mul(4);
        }
        if let Some(key) = hint_key {
            self.move_hints.borrow_mut().insert(key, attack);
        }
        self.proof_bounds
            .borrow_mut()
            .record(self.proof_key(&history), false, Value::Dead);
        Ok(Some(Evaluation::leaf(Value::Dead, TraceEnd::Board)))
    }

    fn probe_terminal(&self, root: &Position<G::Board>) -> Result<Option<BoardResult>, SolveError> {
        let (goal, other) = match root.turn {
            Side::Attack => (BoardResult::Dead, BoardResult::Alive),
            Side::Defense => (BoardResult::Alive, BoardResult::Dead),
        };
        let limit = Numbers::UNLIMITED;
        for (goal, other) in [(goal, other), (other, goal)] {
            let mut probe = Probe {
                goal,
                other,
                readings: HashMap::new(),
            };
            for depth in [24, 48] {
                self.probe_within(root, depth, limit, &mut probe)?;
                // A proof-number result only guides expansion. The ordinary
                // board certificate is the authority for the returned value.
                if let Some((result, _)) = self.game.cached_terminal_certificate(
                    &root.board,
                    root.turn,
                    &mut std::iter::empty(),
                ) {
                    return Ok(Some(result));
                }
            }
        }
        Ok(None)
    }

    fn probe_numbers(&self, board: &G::Board, turn: Side, depth: u8, probe: &Probe) -> Numbers {
        if let Some(result) = self.game.terminal(board) {
            return if result == probe.goal {
                Numbers::PROVEN
            } else {
                Numbers::DISPROVEN
            };
        }
        if self
            .game
            .cached_terminal_proof_distance(board, turn, probe.goal)
            .is_some()
        {
            return Numbers::PROVEN;
        }
        if depth == 0
            || self
                .game
                .cached_terminal_proof_distance(board, turn, probe.other)
                .is_some()
        {
            return Numbers::DISPROVEN;
        }
        let id = self.game.proof_board_id(board).unwrap();
        probe
            .readings
            .get(&(id, turn, depth))
            .map_or(Numbers::OPEN, |reading| reading.numbers)
    }

    fn probe_within(
        &self,
        position: &Position<G::Board>,
        depth: u8,
        limit: Numbers,
        probe: &mut Probe,
    ) -> Result<(), SolveError> {
        let turn = position.turn;
        if self
            .probe_numbers(&position.board, turn, depth, probe)
            .reaches(limit)
        {
            return Ok(());
        }
        let id = self.game.proof_board_id(&position.board).unwrap();
        let key = (id, turn, depth);
        let wins_at_this_turn = matches!(
            (turn, probe.goal),
            (Side::Attack, BoardResult::Dead) | (Side::Defense, BoardResult::Alive)
        );
        let moves = order_moves(
            self.game,
            position,
            self.plays(position)
                .chain(Some((Move::Pass, position.board.clone()))),
            ContinuingOrder::Comparison,
            probe.readings.get(&key).map(|reading| reading.hint),
        );
        let moves = moves.as_slice();
        let relative_limit = limit.relative(wins_at_this_turn);
        loop {
            let choice = ReplyChoice::new(moves.iter().enumerate().map(|(index, (_, board))| {
                let numbers = self.probe_numbers(board, turn.opponent(), depth - 1, probe);
                (index, numbers.relative(wins_at_this_turn))
            }));
            let (played, board) = &moves[choice.index];
            probe.readings.insert(
                key,
                Reading {
                    numbers: choice.numbers.relative(wins_at_this_turn),
                    hint: *played,
                },
            );
            if choice.numbers.reaches(relative_limit) {
                return Ok(());
            }
            let next_limit = choice
                .next_limits(relative_limit)
                .relative(wins_at_this_turn);
            self.count_child(Mode::Normal)?;
            self.game.record_board_visit(board);
            // The board certificate admits recapture by spending a ko threat.
            // Its decreasing rank excludes repetitions, including pass cycles.
            let next = Position::initial(board.clone(), turn.opponent(), self.game.point_count());
            self.probe_within(&next, depth - 1, next_limit, probe)?;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solver::game_model::{PassRule, Resources};

    struct PassCycle;

    impl Game for PassCycle {
        type Board = usize;

        fn point_count(&self) -> usize {
            0
        }

        fn terminal(&self, _board: &usize) -> Option<BoardResult> {
            None
        }

        fn place(&self, _board: &usize, _side: Side, _point: usize) -> Option<usize> {
            None
        }

        fn proof_board_id(&self, board: &usize) -> Option<usize> {
            Some(*board)
        }
    }

    #[test]
    fn first_attack_must_prove_every_defender_reply() {
        struct Replies {
            pass_loses: bool,
        }

        impl Game for Replies {
            type Board = u8;

            fn point_count(&self) -> usize {
                1
            }

            fn terminal(&self, board: &Self::Board) -> Option<BoardResult> {
                (*board == 2).then_some(BoardResult::Dead)
            }

            fn place(&self, board: &Self::Board, turn: Side, _: usize) -> Option<Self::Board> {
                match (*board, turn) {
                    (0, Side::Attack) => Some(1),
                    (1, Side::Defense) => Some(2),
                    (1, Side::Attack) if self.pass_loses => Some(2),
                    _ => None,
                }
            }
        }

        // The board reply immediately loses in every case. The later pass
        // can save the group or can remain unproved when the budget ends.
        for (pass_loses, deadline, expected) in [
            (false, 64, None),
            (true, 64, Some(Value::Dead)),
            (true, 2, None),
        ] {
            let game = Replies { pass_loses };
            let root = Position::initial(0, Side::Attack, game.point_count());
            let mut search = Search::new(
                &game,
                super::super::Resources::default(),
                Some(64),
                false,
                PassRule::AttackDuty,
            );
            search.strategy = Strategy::Compare(Comparison::GreaterThan(Value::Dead));
            let result = search.probe_first_attack_replies(&root, deadline).unwrap();
            assert_eq!(result.as_ref().map(|line| &line.value), expected.as_ref());
        }
    }

    #[test]
    fn pass_cycle_uses_the_budget_without_certifying_a_terminal() {
        let root = Position::initial(0, Side::Attack, 0);
        let mut search = Search::new(
            &PassCycle,
            Resources::default(),
            Some(10),
            false,
            PassRule::AttackDuty,
        );
        assert_eq!(
            search.probe_terminal(&root),
            Err(SolveError::BudgetExceeded)
        );
        assert_eq!(search.stats.get().total_moves(), 10);

        search.move_budget = Some(1_000);
        assert_eq!(search.probe_terminal(&root), Ok(None));
    }
}
