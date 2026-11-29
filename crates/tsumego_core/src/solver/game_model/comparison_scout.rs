//! Fair work allocation across difficult siblings of a precise comparison.

use super::{
    accumulate_guard, Bounds, Comparison, Evaluation, Game, History, Mode, Move, Position,
    Resources, Search, Side, SolveError, Value,
};

const INITIAL_WORK: usize = 16_384;
const WORK_GROWTH: usize = 4;
const MAX_SCOUT_PLY: usize = 4;

impl<G: Game> Search<'_, G> {
    pub(super) fn scout_work(&self, comparison: &Comparison, depth: usize) -> Option<usize> {
        if !self.uses_wide_search()
            || !self.can_rebase_bounds
            || self.pass_rule != super::PassRule::AttackDuty
            || depth > MAX_SCOUT_PLY
            || matches!(comparison, Comparison::AtLeast(Value::Alive))
        {
            return None;
        }
        let start = self.stats.get().total_moves();
        // At a deeper frontier, give each reply a shorter initial turn so
        // a parent's quota leaves room to visit multiple replies.
        let work = INITIAL_WORK >> (2 * depth.saturating_sub(1));
        let finish = start.saturating_add(work);
        (finish < self.move_budget? && self.scout_limit.get().is_none_or(|limit| finish < limit))
            .then_some(work)
    }

    pub(super) fn scout_choices(
        &self,
        position: &Position<G::Board>,
        resources: Resources,
        history: &mut History<G::Board>,
        comparison: &Comparison,
        mut work: usize,
        mut pending: Vec<(Move, G::Board)>,
    ) -> Result<Option<Evaluation>, SolveError> {
        let outer = self.scout_limit.get();
        let mut best: Option<Evaluation> = None;
        let mut all = None;
        let mut universal = self.tracks_guards(Mode::Normal);
        while !pending.is_empty() {
            let only_one = pending.len() == 1;
            let mut deferred = Vec::new();
            for (played, board) in pending {
                let start = self.stats.get().total_moves();
                if self
                    .move_budget
                    .into_iter()
                    .chain(outer)
                    .any(|limit| start >= limit)
                {
                    return Err(SolveError::BudgetExceeded);
                }
                let cap = if only_one {
                    usize::MAX
                } else {
                    start.saturating_add(work)
                };
                self.scout_limit
                    .set(Some(outer.map_or(cap, |limit| cap.min(limit))));
                let result = self.child_value(
                    position,
                    resources,
                    played,
                    board.clone(),
                    history,
                    Mode::Normal,
                    Bounds::default(),
                );
                self.scout_limit.set(outer);
                let answer = match result {
                    Ok(answer) => answer,
                    Err(SolveError::BudgetExceeded) => {
                        // Completed descendants retain their ordinary exact-path
                        // bounds. A deferred child supplies no bound of its own.
                        deferred.push((played, board));
                        continue;
                    }
                    Err(error) => return Err(error),
                };
                if comparison.holds(&answer.value) == (position.turn == Side::Defense) {
                    if played != Move::Pass {
                        if let Some(key) = self.game.move_order_key(&position.board) {
                            self.move_hints
                                .borrow_mut()
                                .insert((key, position.turn), played);
                        }
                    }
                    return Ok(Some(answer));
                }
                if universal {
                    universal = accumulate_guard(&mut all, &answer, position.turn);
                }
                if best
                    .as_ref()
                    .is_none_or(|old| answer.is_preferred_to(old, position.turn))
                {
                    best = Some(answer);
                }
            }
            pending = deferred;
            work = work.saturating_mul(WORK_GROWTH);
        }
        if let Some(answer) = &mut best {
            answer.proof = if universal { all } else { None };
        }
        Ok(best)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solver::game_model::{BoardResult, PassRule, Strategy};

    struct GameWithDelayedReply;

    impl Game for GameWithDelayedReply {
        type Board = usize;

        fn point_count(&self) -> usize {
            2
        }

        fn terminal(&self, board: &usize) -> Option<BoardResult> {
            match board {
                2 => Some(BoardResult::Dead),
                3 => Some(BoardResult::Alive),
                _ => None,
            }
        }

        fn place(&self, board: &usize, _: Side, point: usize) -> Option<usize> {
            (*board == 1 && point == 0).then_some(3)
        }
    }

    #[test]
    fn pending_reply_does_not_hide_a_later_decisive_sibling() {
        let game = GameWithDelayedReply;
        let resources = Resources::default();
        let mut search = Search::new(&game, resources, Some(2), false, PassRule::AttackDuty);
        search.strategy = Strategy::Compare(Comparison::AtLeast(Value::NEUTRAL_KO));
        let root = Position::initial(0, Side::Attack, 2);
        let mut history = History::default();
        let comparison = Comparison::AtLeast(Value::NEUTRAL_KO);
        let answer = search
            .scout_choices(
                &root,
                resources,
                &mut history,
                &comparison,
                1,
                vec![(Move::Play(0), 1), (Move::Play(1), 2)],
            )
            .unwrap()
            .unwrap();
        assert_eq!(answer.value, Value::Dead);
        assert_eq!(search.stats.get().total_moves(), 2);
        assert_eq!(search.scout_limit.get(), None);
        assert_eq!(history.len(), 0);
    }

    #[test]
    fn universal_comparison_requires_the_pending_reply() {
        let game = GameWithDelayedReply;
        let resources = Resources::default();
        let mut search = Search::new(&game, resources, Some(2), false, PassRule::AttackDuty);
        search.strategy = Strategy::Compare(Comparison::AtLeast(Value::NEUTRAL_KO));
        let root = Position::initial(0, Side::Attack, 2);
        let mut history = History::default();
        let comparison = Comparison::AtLeast(Value::NEUTRAL_KO);
        let result = search.scout_choices(
            &root,
            resources,
            &mut history,
            &comparison,
            1,
            vec![(Move::Play(0), 1), (Move::Play(1), 3)],
        );
        assert!(matches!(result, Err(SolveError::BudgetExceeded)));
        assert_eq!(search.stats.get().total_moves(), 2);
        assert_eq!(search.scout_limit.get(), None);
        assert_eq!(history.len(), 0);
    }
}
