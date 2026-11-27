//! Distance to a forced Alive or Dead result, including resistance from the losing side.

use std::collections::HashMap;

use super::move_order::order_moves;
use super::{
    Advance, BoardResult, Comparison, Game, HistoryEntry, Mode, Move, Position, PositionStatus,
    ProofKey, Resources, Search, SearchLine, SolveError, Strategy, TraceEnd, Value,
};

#[derive(Default)]
struct DistanceBounds {
    minimum: usize,
    maximum: Option<usize>,
}

struct ExtremeTrace<'s, 'g, G: Game> {
    search: &'s Search<'g, G>,
    goal: BoardResult,
    distances: HashMap<ProofKey, DistanceBounds>,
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
            distances: HashMap::new(),
        };
        let mut history = Vec::new();
        let mut lower = 0;
        let mut upper = 1;
        while !trace.within(root, Resources::default(), &mut history, upper)? {
            lower = upper + 1;
            upper = upper.saturating_mul(2);
        }
        while lower < upper {
            let depth = lower + (upper - lower) / 2;
            if trace.within(root, Resources::default(), &mut history, depth)? {
                upper = depth;
            } else {
                lower = depth + 1;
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
        history: &mut Vec<HistoryEntry<G::Board>>,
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

    /// Can the winner force the specified outcome in at most `depth` more moves?
    /// A win meets the bound if any choice does; a loss meets it only if every reply does.
    fn within(
        &mut self,
        position: &Position<G::Board>,
        resources: Resources,
        history: &mut Vec<HistoryEntry<G::Board>>,
        depth: usize,
    ) -> Result<bool, SolveError> {
        let search = self.search;
        let goal = Value::from(self.goal);
        let status = search.inspect_position(position, history, Mode::Normal);
        let winner = position.turn.is_best_possible(&goal);
        let may_settle = matches!(status, PositionStatus::BoardPlayOrSettle);
        if may_settle {
            let has_play = search.plays(position).next().is_some();
            // A resisting player can exceed depth zero by choosing any board move.
            if !winner && depth == 0 && has_play {
                return Ok(false);
            }
            let settled = self.settlement_matches_goal(position, resources, history)?;
            if !has_play || settled == winner {
                return Ok(settled);
            }
        }
        match status {
            PositionStatus::Board(result) => return Ok(result == self.goal),
            PositionStatus::Repeat(earlier) => {
                // A zero-difference repetition is Ko for every initial resource balance.
                // Do not build an irrelevant (and potentially overflowing) Ko tuple.
                if resources == history[earlier].resources {
                    return Ok(false);
                }
                return Ok(search
                    .repetition_value(resources, history, earlier, Mode::Normal)?
                    .value
                    == goal);
            }
            PositionStatus::Adjudicate => {
                return Ok(search.after_pass_revisit(&position.board)? == goal)
            }
            _ if depth == 0 => return Ok(false),
            _ => {}
        }
        let boundary = history
            .last()
            .and_then(|entry| entry.boundary)
            .filter(|_| search.can_rebase_bounds);
        let key = search.proof_key(position, history, boundary);
        if let Some(bounds) = self.distances.get(&key) {
            if depth < bounds.minimum {
                return Ok(false);
            }
            if bounds.maximum.is_some_and(|maximum| depth >= maximum) {
                return Ok(true);
            }
        }
        if let Some(bounds) = search.proof_bounds.borrow().get(&key) {
            // The full identity of a Ko bound is immaterial when testing an extreme.
            let excluded = match self.goal {
                BoardResult::Alive => bounds.upper.is_some_and(|value| value < &goal),
                BoardResult::Dead => bounds.lower.is_some_and(|value| value > &goal),
            };
            if excluded {
                return Ok(false);
            }
        }
        if matches!(status, PositionStatus::Continue) && search.can_rebase_bounds {
            let start = boundary.map_or(0, |boundary| boundary.ply);
            let mut earlier = history[start..]
                .iter()
                .map(|entry| (&entry.position.board, entry.position.turn));
            if let Some((result, distance)) = search.game.cached_terminal_certificate(
                &position.board,
                position.turn,
                &mut earlier,
            ) {
                if result != self.goal {
                    return Ok(false);
                }
                if distance <= depth {
                    return Ok(true);
                }
            }
        }

        let pass = (!may_settle).then(|| (Move::Pass, position.board.clone()));
        let hint = search.game.move_order_key(&position.board).and_then(|key| {
            search
                .move_hints
                .borrow()
                .get(&(key, position.turn))
                .copied()
        });
        let moves = order_moves(
            search.game,
            position.turn,
            search.plays(position).chain(pass),
            Mode::Normal,
            &search.strategy,
            hint,
        );
        let restore = match status {
            PositionStatus::InfinitePass(earlier, span) => {
                Some((earlier, history[earlier].starts_infinite_pass.replace(span)))
            }
            _ => None,
        };
        let result: Result<bool, SolveError> = (|| {
            for (played, board) in moves {
                search.count_child(Mode::Normal)?;
                let advance = search.advance(position, resources, played, board)?;
                if self.child_within(&advance, position, resources, history, played, depth - 1)?
                    == winner
                {
                    return Ok(winner);
                }
            }
            Ok(!winner)
        })();
        if let Some((earlier, previous)) = restore {
            history[earlier].starts_infinite_pass = previous;
        }
        let result = result?;
        let bounds = self.distances.entry(key).or_default();
        if result {
            bounds.maximum = Some(bounds.maximum.map_or(depth, |old| old.min(depth)));
        } else {
            bounds.minimum = bounds.minimum.max(depth + 1);
        }
        Ok(result)
    }

    fn child_within(
        &mut self,
        advance: &Advance<G::Board>,
        position: &Position<G::Board>,
        resources: Resources,
        history: &mut Vec<HistoryEntry<G::Board>>,
        played: Move,
        depth: usize,
    ) -> Result<bool, SolveError> {
        match advance {
            Advance::Done(result) => Ok(*result == self.goal),
            Advance::Next(next, updated) => {
                self.search
                    .record_move(history, position.clone(), resources, played, next);
                let result = self.within(next, *updated, history, depth);
                history.pop();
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
        let mut history = Vec::new();
        let mut position = root.clone();
        let mut resources = Resources::default();
        loop {
            let status = search.inspect_position(&position, &history, Mode::Normal);
            let may_settle = matches!(status, PositionStatus::BoardPlayOrSettle);
            match status {
                PositionStatus::Board(_) => break,
                PositionStatus::Repeat(earlier) => {
                    line.end = TraceEnd::Repetition {
                        first_seen_at: earlier,
                    };
                    break;
                }
                PositionStatus::Adjudicate => {
                    line.end = TraceEnd::PassAdjudication;
                    break;
                }
                PositionStatus::InfinitePass(earlier, span) => {
                    history[earlier].starts_infinite_pass = Some(span);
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
                    self.child_within(
                        &advance,
                        &position,
                        resources,
                        &mut history,
                        played,
                        distance - 1,
                    )?
                } else if distance == 1 {
                    true
                } else {
                    !self.child_within(
                        &advance,
                        &position,
                        resources,
                        &mut history,
                        played,
                        distance - 2,
                    )?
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
                    search.record_move(&mut history, position, resources, played, &next);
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
