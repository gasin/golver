//! Distance to a forced Alive or Dead result, including resistance from the losing side.

use super::proof_cache::PathCache;

use super::move_order::{order_moves, ContinuingOrder};
use super::{
    Advance, BoardResult, Comparison, Game, History, Mode, Move, Position, PositionStatus,
    Resources, Search, SearchLine, SolveError, Strategy, TraceEnd, Value,
};

// This lower bound denotes a branch that cannot force the goal at any depth.
const UNREACHABLE: usize = usize::MAX;

enum Bound {
    AtMost(usize),
    AtLeast(usize),
}

impl Bound {
    fn leaf(matches_goal: bool) -> Self {
        if matches_goal {
            Self::AtMost(0)
        } else {
            Self::AtLeast(UNREACHABLE)
        }
    }
}

// The largest u32 represents unreachable in the lower bound and no upper bound.
struct DistanceBounds {
    minimum: u32,
    maximum: u32,
}

impl Default for DistanceBounds {
    fn default() -> Self {
        Self {
            minimum: 0,
            maximum: u32::MAX,
        }
    }
}

impl DistanceBounds {
    fn minimum(&self) -> usize {
        if self.minimum == u32::MAX {
            UNREACHABLE
        } else {
            self.minimum as usize
        }
    }

    fn maximum(&self) -> Option<usize> {
        (self.maximum != u32::MAX).then_some(self.maximum as usize)
    }

    fn record(&mut self, result: &Bound) {
        match *result {
            Bound::AtMost(distance) => {
                if let Ok(distance) = u32::try_from(distance) {
                    self.maximum = self.maximum.min(distance);
                }
            }
            Bound::AtLeast(UNREACHABLE) => self.minimum = u32::MAX,
            Bound::AtLeast(distance) => {
                let compact = distance.min((u32::MAX - 1) as usize) as u32;
                self.minimum = self.minimum.max(compact);
            }
        }
    }
}

struct ExtremeTrace<'s, 'g, G: Game> {
    search: &'s Search<'g, G>,
    goal: BoardResult,
    distances: PathCache<DistanceBounds>,
}

impl<G: Game> Search<'_, G> {
    pub(super) fn forced_extreme_line(
        &self,
        root: &Position<G::Board>,
        goal: BoardResult,
    ) -> Result<SearchLine, SolveError> {
        let mut trace = ExtremeTrace {
            search: self,
            goal,
            distances: PathCache::default(),
        };
        let mut history = History::default();
        let mut lower = 0;
        let mut upper = 1;
        loop {
            // Finding the value already proved that the goal is reachable.
            match trace.within(root, Resources::default(), &mut history, upper)? {
                Bound::AtMost(bound) => {
                    upper = bound;
                    break;
                }
                Bound::AtLeast(bound) => {
                    debug_assert_ne!(bound, UNREACHABLE);
                    lower = bound;
                    upper = upper.saturating_mul(2).max(bound);
                }
            }
        }
        while lower < upper {
            let depth = lower + (upper - lower) / 2;
            match trace.within(root, Resources::default(), &mut history, depth)? {
                Bound::AtMost(bound) => upper = bound,
                Bound::AtLeast(bound) => lower = bound,
            }
        }
        trace.line_at_distance(root, upper)
    }
}

impl<G: Game> ExtremeTrace<'_, '_, G> {
    fn settlement_matches_goal(
        &self,
        position: &Position<G::Board>,
        resources: Resources,
        history: &mut History<G::Board>,
    ) -> Result<bool, SolveError> {
        let comparison = Strategy::Compare(match self.goal {
            BoardResult::Alive => Comparison::AtLeast(Value::Alive),
            BoardResult::Dead => Comparison::GreaterThan(Value::Dead),
        });
        Ok(self
            .search
            .settle_after_passes(position, resources, history, Mode::Opening(&comparison))?
            .value
            == Value::from(self.goal))
    }

    /// Returns a proved distance at most `depth`, or a lower bound strictly
    /// above it. The winner needs one successful choice and the loser can
    /// force any legal reply.
    fn within(
        &mut self,
        position: &Position<G::Board>,
        resources: Resources,
        history: &mut History<G::Board>,
        depth: usize,
    ) -> Result<Bound, SolveError> {
        let search = self.search;
        let goal = Value::from(self.goal);
        let status = search.inspect_position(position, history, Mode::Normal);
        let winner = position.turn.is_best_possible(&goal);
        let may_settle = matches!(status, PositionStatus::BoardPlayOrSettle);
        if may_settle {
            let has_play = search.plays(position).next().is_some();
            // A resisting player can exceed depth zero by choosing any board move.
            if !winner && depth == 0 && has_play {
                return Ok(Bound::AtLeast(1));
            }
            let settled = self.settlement_matches_goal(position, resources, history)?;
            if !has_play || settled == winner {
                return Ok(Bound::leaf(settled));
            }
        }
        match status {
            PositionStatus::Board(result) => return Ok(Bound::leaf(result == self.goal)),
            PositionStatus::Repeat(earlier) => {
                // A zero-difference repetition is Ko for every initial resource balance.
                // Do not build an irrelevant (and potentially overflowing) Ko tuple.
                if resources == earlier.resources {
                    return Ok(Bound::AtLeast(UNREACHABLE));
                }
                return Ok(Bound::leaf(
                    search
                        .repetition_value(resources, history, earlier, Mode::Normal)?
                        .value
                        == goal,
                ));
            }
            PositionStatus::Adjudicate => {
                return Ok(Bound::leaf(
                    search.after_pass_revisit(&position.board)? == goal,
                ))
            }
            _ if depth == 0 => return Ok(Bound::AtLeast(1)),
            _ => {}
        }
        // An already known board win fits any positive depth. Search the
        // actual moves separately when reconstructing the ordered trace.
        if winner
            && search
                .game
                .cached_winning_play(&position.board, position.turn)
                .is_some()
        {
            return Ok(Bound::AtMost(1));
        }
        let key = search.proof_key(history);
        if let Some(bounds) = self.distances.get(&key) {
            if depth < bounds.minimum() {
                return Ok(Bound::AtLeast(bounds.minimum()));
            }
            if let Some(maximum) = bounds.maximum().filter(|&maximum| depth >= maximum) {
                return Ok(Bound::AtMost(maximum));
            }
        }
        if let Some(bounds) = search.proof_bounds.borrow().get(&key) {
            // The full identity of a Ko bound is immaterial when testing an extreme.
            let excluded = match self.goal {
                BoardResult::Alive => bounds.upper.is_some_and(|value| value < &goal),
                BoardResult::Dead => bounds.lower.is_some_and(|value| value > &goal),
            };
            if excluded {
                return Ok(Bound::AtLeast(UNREACHABLE));
            }
        }
        if history.passes().is_empty() {
            if let (Some(guarded), Some(core)) = (&search.guarded, search.history_core(position)) {
                let guarded = guarded.borrow();
                if let Some(bound) = guarded.distance(core, self.goal, search, history, resources) {
                    if bound <= depth {
                        return Ok(Bound::AtMost(bound));
                    }
                }
                if guarded.excludes(core, self.goal, search, history, resources) {
                    return Ok(Bound::AtLeast(UNREACHABLE));
                }
            }
        }
        if matches!(status, PositionStatus::Continue) && search.can_rebase_bounds {
            let mut earlier = history.earlier();
            if let Some((result, distance)) = search.game.cached_terminal_certificate(
                &position.board,
                position.turn,
                &mut earlier,
            ) {
                if result != self.goal {
                    return Ok(Bound::AtLeast(UNREACHABLE));
                }
                if distance <= depth {
                    return Ok(Bound::AtMost(distance));
                }
            }
        }

        let pass = (!may_settle).then(|| (Move::Pass, position.board.clone()));
        let hint_key = search
            .game
            .move_order_key(&position.board)
            .map(|key| (key, position.turn));
        let hint = hint_key.and_then(|key| search.move_hints.borrow().get(&key).copied());
        let moves = order_moves(
            search.game,
            position,
            search.plays(position).chain(pass),
            ContinuingOrder::Heuristic,
            hint,
        );
        let restore = match status {
            PositionStatus::InfinitePass(earlier, span) => {
                Some((earlier, history.set_wait(earlier, Some(span))))
            }
            _ => None,
        };
        let mut cutoff_move = None;
        let result: Result<Bound, SolveError> = (|| {
            let mut longest = 0;
            let mut shortest = UNREACHABLE;
            for (played, board) in moves {
                search.count_child(Mode::Normal)?;
                let advance = search.advance(position, resources, played, board)?;
                match self.child_within(
                    &advance,
                    position,
                    resources,
                    history,
                    played,
                    depth - 1,
                )? {
                    Bound::AtMost(bound) if winner => {
                        cutoff_move = Some(played);
                        return Ok(Bound::AtMost(bound + 1));
                    }
                    Bound::AtMost(bound) => longest = longest.max(bound + 1),
                    Bound::AtLeast(bound) if !winner => {
                        cutoff_move = Some(played);
                        return Ok(Bound::AtLeast(bound.saturating_add(1)));
                    }
                    Bound::AtLeast(bound) => shortest = shortest.min(bound.saturating_add(1)),
                }
            }
            Ok(if winner {
                Bound::AtLeast(shortest)
            } else {
                Bound::AtMost(longest)
            })
        })();
        if let Some((earlier, previous)) = restore {
            history.set_wait(earlier, previous);
        }
        let result = result?;
        let bounds = self.distances.entry(key).or_default();
        if let (Some(key), Some(played @ Move::Play(_))) = (hint_key, cutoff_move) {
            search.move_hints.borrow_mut().insert(key, played);
        }
        bounds.record(&result);
        Ok(result)
    }

    fn child_within(
        &mut self,
        advance: &Advance<G::Board>,
        position: &Position<G::Board>,
        resources: Resources,
        history: &mut History<G::Board>,
        played: Move,
        depth: usize,
    ) -> Result<Bound, SolveError> {
        match advance {
            Advance::Done(result) => Ok(Bound::leaf(*result == self.goal)),
            Advance::Next(next, updated) => {
                let undo = self
                    .search
                    .record_move(history, position, resources, played, next, *updated);
                let result = self.within(next, *updated, history, depth);
                history.undo(undo);
                result
            }
        }
    }

    /// The parent distance is exact. At a winning turn take the first reply
    /// that fits D-1; at a losing turn all fit D-1, so take the first that
    /// does not fit D-2. The selected child then has exact distance D-1.
    fn line_at_distance(
        &mut self,
        root: &Position<G::Board>,
        mut distance: usize,
    ) -> Result<SearchLine, SolveError> {
        let search = self.search;
        let goal = Value::from(self.goal);
        let mut line = SearchLine::leaf(goal.clone(), TraceEnd::Board);
        let mut history = History::default();
        let mut position = root.clone();
        let mut resources = Resources::default();
        loop {
            let status = search.inspect_position(&position, &history, Mode::Normal);
            let may_settle = matches!(status, PositionStatus::BoardPlayOrSettle);
            match status {
                PositionStatus::Board(_) => break,
                PositionStatus::Repeat(earlier) => {
                    line.end = TraceEnd::Repetition {
                        first_seen_at: earlier.ply,
                    };
                    break;
                }
                PositionStatus::Adjudicate => {
                    line.end = TraceEnd::PassAdjudication;
                    break;
                }
                PositionStatus::InfinitePass(earlier, span) => {
                    history.set_wait(earlier, Some(span));
                    line.infinite_passes.push(span.trace_index(earlier));
                }
                PositionStatus::BoardPlayOrSettle | PositionStatus::Continue => {}
            }
            if may_settle && distance == 0 {
                line.end = TraceEnd::PassAdjudication;
                break;
            }
            let winner = position.turn.is_best_possible(&goal);
            let pass = (!may_settle).then(|| (Move::Pass, position.board.clone()));
            let mut selected = None;
            for (played, board) in pass.into_iter().chain(search.plays(&position)) {
                search.count_child(Mode::Normal)?;
                let advance = search.advance(&position, resources, played, board)?;
                let optimal = if winner {
                    matches!(
                        self.child_within(
                            &advance,
                            &position,
                            resources,
                            &mut history,
                            played,
                            distance - 1,
                        )?,
                        Bound::AtMost(_)
                    )
                } else if distance == 1 {
                    true
                } else {
                    matches!(
                        self.child_within(
                            &advance,
                            &position,
                            resources,
                            &mut history,
                            played,
                            distance - 2,
                        )?,
                        Bound::AtLeast(_)
                    )
                };
                if optimal {
                    selected = Some((played, advance));
                    break;
                }
            }
            let (played, advance) = selected.expect("a proved distance has an optimal move");
            line.moves.push_back(played);
            distance -= 1;
            match advance {
                Advance::Done(_) => break,
                Advance::Next(next, updated) => {
                    search.record_move(&mut history, &position, resources, played, &next, updated);
                    position = next;
                    resources = updated;
                }
            }
        }
        debug_assert_eq!(distance, 0);
        Ok(line)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solver::game_model::{PassRule, Side};

    struct PassOrPlay {
        can_play: Option<Side>,
        board_result: BoardResult,
    }

    impl Game for PassOrPlay {
        type Board = bool;

        fn point_count(&self) -> usize {
            1
        }

        fn terminal(&self, played: &bool) -> Option<BoardResult> {
            played.then_some(self.board_result)
        }

        fn place(&self, played: &bool, turn: Side, point: usize) -> Option<bool> {
            (!played && self.can_play == Some(turn) && point == 0).then_some(true)
        }
    }

    #[test]
    fn forced_distance_treats_settlement_as_a_zero_move_alternative() {
        use BoardResult::{Alive, Dead};
        use Move::{Pass, Play};
        use Side::{Attack, Defense};
        use TraceEnd::{Board, PassAdjudication};

        // No exit, a losing placement the winner can decline, and a placement
        // the loser can use to prolong a result are three different choices.
        for (can_play, board_result, first, expected) in [
            (
                None,
                Dead,
                Defense,
                [
                    (&[Pass; 3][..], PassAdjudication),
                    (&[Pass; 4][..], PassAdjudication),
                ],
            ),
            (
                Some(Defense),
                Dead,
                Attack,
                [
                    (&[Pass; 3][..], PassAdjudication),
                    (&[Pass; 4][..], PassAdjudication),
                ],
            ),
            (
                Some(Attack),
                Alive,
                Defense,
                [
                    (&[Pass, Pass, Pass, Play(0)][..], Board),
                    // After the initial ko-clearing pass, Attack's fourth
                    // pass and a losing play both end at distance four.
                    (&[Pass; 4][..], PassAdjudication),
                ],
            ),
        ] {
            let game = PassOrPlay {
                can_play,
                board_result,
            };
            for (clearing_passes, (expected_moves, expected_end)) in
                expected.into_iter().enumerate()
            {
                let search = Search::new(
                    &game,
                    Resources::default(),
                    Some(1_000),
                    true,
                    PassRule::Infinite,
                );
                let root = Position {
                    board: false,
                    turn: first,
                    ko_bans: vec![clearing_passes == 1],
                };
                let line = search.forced_extreme_line(&root, Alive).unwrap();
                assert_eq!(Vec::from(line.moves).as_slice(), expected_moves);
                assert_eq!(line.end, expected_end);
                assert_eq!(line.infinite_passes, [clearing_passes]);
            }
        }
    }
}

#[cfg(test)]
mod bound_tests {
    use super::*;

    #[test]
    fn distance_bounds_preserve_sentinels_and_the_tightest_finite_bounds() {
        let mut bounds = DistanceBounds::default();
        assert_eq!((bounds.minimum(), bounds.maximum()), (0, None));
        bounds.record(&Bound::AtMost(31));
        bounds.record(&Bound::AtMost(23));
        bounds.record(&Bound::AtMost(27));
        bounds.record(&Bound::AtLeast(19));
        bounds.record(&Bound::AtLeast(15));
        assert_eq!((bounds.minimum(), bounds.maximum()), (19, Some(23)));

        let mut large = DistanceBounds::default();
        large.record(&Bound::AtMost(u32::MAX as usize));
        assert_eq!(large.maximum(), None);
        large.record(&Bound::AtLeast(UNREACHABLE));
        assert_eq!(large.minimum(), UNREACHABLE);
    }
}
