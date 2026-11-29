//! Evaluation order for already legal moves. This policy does not select a line.

use std::cmp::Reverse;

use super::{BoardResult, Game, Move, Position, Side};

#[derive(Clone, Copy)]
pub(super) enum ContinuingOrder {
    InputOrder,
    Heuristic,
    Comparison,
    ComparisonWithCaptureProofs,
}

impl ContinuingOrder {
    pub(super) fn with_capture_proofs(self) -> Self {
        match self {
            Self::Comparison => Self::ComparisonWithCaptureProofs,
            other => other,
        }
    }
}

/// Earlier variants are tried first. A favorable board terminal must precede
/// every other move because the search may stop after a one-move win.
#[derive(PartialEq, Eq, PartialOrd, Ord)]
enum Priority {
    FavorableTerminal,
    TerminalProof(usize),
    Hint,
    Continuing(ContinuingPriority),
    UnfavorableTerminal,
    Pass,
}

/// The mover's eye preference, then fewer missing replies, then the mover's board
/// score and greater permanent growth. Keep this field order when deriving Ord.
#[derive(Default, PartialEq, Eq, PartialOrd, Ord)]
struct ContinuingPriority {
    eyes: i32,
    missing_replies: usize,
    board_score: i32,
    permanent_stones: Reverse<usize>,
}

/// Sort once using a key for each move. Equal keys preserve input order, which
/// is point-index order at the solver's call sites. Pass goes last here even
/// though it comes first when comparing equal principal variations.
pub(super) fn order_moves<G: Game>(
    game: &G,
    position: &Position<G::Board>,
    moves: impl Iterator<Item = (Move, G::Board)>,
    continuing_order: ContinuingOrder,
    preferred: Option<Move>,
) -> std::vec::IntoIter<(Move, G::Board)> {
    let turn = position.turn;
    let favorable = match turn {
        Side::Attack => BoardResult::Dead,
        Side::Defense => BoardResult::Alive,
    };
    let next_turn = turn.opponent();
    let rank_min = if matches!(
        continuing_order,
        ContinuingOrder::Comparison | ContinuingOrder::ComparisonWithCaptureProofs
    ) {
        game.min_ranked_candidates()
    } else {
        None
    };
    let mut moves: Vec<_> = moves.collect();
    if rank_min.is_some()
        && matches!(
            continuing_order,
            ContinuingOrder::ComparisonWithCaptureProofs
        )
        && turn == Side::Attack
        && game.point_count() >= 16
        && game.move_order_score(&position.board, Side::Attack) == 2
    {
        let permanent = game.permanent_stone_measure(&position.board);
        for (played, board) in &moves {
            if *played != Move::Pass
                && game.move_order_score(board, Side::Attack) == 1
                && game.permanent_stone_measure(board) > permanent
            {
                game.prepare_capture_proof(board);
            }
        }
    }
    let mut leading = 0;
    let mut continuing = 0;
    moves.sort_by_cached_key(|(played, board)| {
        let priority = if *played == Move::Pass {
            Priority::Pass
        } else {
            match game.terminal(board) {
                Some(result) if result == favorable => Priority::FavorableTerminal,
                Some(_) => Priority::UnfavorableTerminal,
                None => {
                    if let Some(distance) =
                        game.cached_terminal_proof_distance(board, next_turn, favorable)
                    {
                        Priority::TerminalProof(distance)
                    } else if Some(*played) == preferred {
                        Priority::Hint
                    } else {
                        Priority::Continuing(match continuing_order {
                            ContinuingOrder::InputOrder => ContinuingPriority::default(),
                            ContinuingOrder::Heuristic
                            | ContinuingOrder::Comparison
                            | ContinuingOrder::ComparisonWithCaptureProofs => ContinuingPriority {
                                eyes: -i32::from(game.move_order_eyes(board))
                                    * turn.defender_sign() as i32,
                                missing_replies: game.remaining_replies(board, next_turn),
                                board_score: game.move_order_score(board, turn),
                                permanent_stones: Reverse(game.permanent_stone_measure(board)),
                            },
                        })
                    }
                }
            }
        };
        if rank_min.is_some() {
            match priority {
                Priority::FavorableTerminal | Priority::TerminalProof(_) | Priority::Hint => {
                    leading += 1;
                }
                Priority::Continuing(_) => continuing += 1,
                Priority::UnfavorableTerminal | Priority::Pass => {}
            }
        }
        priority
    });
    if rank_min.is_some_and(|minimum| continuing >= minimum.max(2)) {
        let candidates = &mut moves[leading..leading + continuing];
        let points: Vec<_> = candidates
            .iter()
            .map(|(played, _)| play_point(*played))
            .collect();
        if let Some(scores) = game.continuing_scores(position, &points) {
            if points
                .iter()
                .all(|&point| scores.get(point).is_some_and(|score| score.is_finite()))
            {
                candidates.sort_by(|(left, _), (right, _)| {
                    scores[play_point(*right)].total_cmp(&scores[play_point(*left)])
                });
            }
        }
    }
    moves.into_iter()
}

fn play_point(played: Move) -> usize {
    match played {
        Move::Play(point) => point,
        Move::Pass => unreachable!("a pass belongs to its own priority"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_and_proof_tiers_precede_hints_and_preserve_ties() {
        struct RankedGame(usize);

        impl Game for RankedGame {
            type Board = (Option<BoardResult>, Option<usize>);

            fn point_count(&self) -> usize {
                12
            }

            fn terminal(&self, board: &Self::Board) -> Option<BoardResult> {
                board.0
            }

            fn place(&self, _: &Self::Board, _: Side, _: usize) -> Option<Self::Board> {
                None
            }

            fn cached_terminal_proof_distance(
                &self,
                board: &Self::Board,
                turn: Side,
                result: BoardResult,
            ) -> Option<usize> {
                if turn == Side::Attack && result == BoardResult::Alive {
                    board.1
                } else {
                    None
                }
            }

            fn min_ranked_candidates(&self) -> Option<usize> {
                Some(self.0)
            }

            fn continuing_scores(
                &self,
                _: &Position<Self::Board>,
                points: &[usize],
            ) -> Option<Vec<f32>> {
                assert_eq!(points, &[0, 6]);
                let mut scores = vec![0.0; self.point_count()];
                scores[6] = 1.0;
                Some(scores)
            }
        }

        use BoardResult::{Alive, Dead};
        use Move::{Pass, Play};
        let moves = [
            (Pass, (None, None)),
            (Play(7), (None, None)),
            (Play(5), (Some(Dead), None)),
            (Play(8), (Some(Alive), None)),
            (Play(2), (None, Some(4))),
            (Play(9), (None, Some(1))),
            (Play(3), (None, Some(1))),
            (Play(0), (None, None)),
            (Play(1), (Some(Alive), None)),
            (Play(6), (None, None)),
        ];
        let order = |hint, policy, minimum| {
            order_moves(
                &RankedGame(minimum),
                &Position::initial((None, None), Side::Defense, 12),
                moves.into_iter(),
                policy,
                Some(hint),
            )
            .map(|(played, _)| played)
            .collect::<Vec<_>>()
        };
        let expected = [
            Play(8),
            Play(1),
            Play(9),
            Play(3),
            Play(2),
            Play(7),
            Play(0),
            Play(6),
            Play(5),
            Pass,
        ];
        assert_eq!(order(Play(7), ContinuingOrder::Heuristic, 2), expected);
        assert_eq!(order(Play(2), ContinuingOrder::Heuristic, 2), expected);
        assert_eq!(order(Play(5), ContinuingOrder::Heuristic, 2), expected);
        assert_eq!(order(Play(7), ContinuingOrder::Comparison, 4), expected);
        let mut ranked = expected;
        ranked.swap(6, 7);
        assert_eq!(order(Play(7), ContinuingOrder::Comparison, 2), ranked);
        assert_eq!(
            order(Play(7), ContinuingOrder::ComparisonWithCaptureProofs, 2),
            ranked
        );

        assert!(Pass < Play(0), "equal lines still prefer pass lexically");
    }

    #[test]
    fn continuing_moves_use_eyes_replies_liberties_and_permanent_growth() {
        struct EyeGame;

        impl Game for EyeGame {
            type Board = (u8, i32, usize, usize);

            fn point_count(&self) -> usize {
                5
            }

            fn terminal(&self, _: &Self::Board) -> Option<BoardResult> {
                None
            }

            fn place(&self, _: &Self::Board, _: Side, _: usize) -> Option<Self::Board> {
                None
            }

            fn move_order_eyes(&self, board: &Self::Board) -> u8 {
                board.0
            }

            fn permanent_stone_measure(&self, board: &Self::Board) -> usize {
                board.2
            }

            fn remaining_replies(&self, board: &Self::Board, _: Side) -> usize {
                board.3
            }

            fn move_order_score(&self, board: &Self::Board, side: Side) -> i32 {
                -board.1 * side.defender_sign() as i32
            }
        }

        use Move::{Pass, Play};
        let order = |side, policy, preferred| {
            let moves = [
                (Play(0), (0, 5, 5, 0)),
                (Play(1), (1, 2, 4, 0)),
                (Play(2), (1, 4, 2, 0)),
                (Play(3), (1, 4, 3, 0)),
                (Play(4), (1, 1, 6, 1)),
                (Pass, (0, 0, 0, 0)),
            ];
            order_moves(
                &EyeGame,
                &Position::initial((0, 0, 0, 0), side, 5),
                moves.into_iter(),
                policy,
                preferred,
            )
            .map(|(played, _)| played)
            .collect::<Vec<_>>()
        };

        assert_eq!(
            order(Side::Defense, ContinuingOrder::Heuristic, None),
            [Play(3), Play(2), Play(1), Play(4), Play(0), Pass]
        );
        assert_eq!(
            order(Side::Attack, ContinuingOrder::Heuristic, None),
            [Play(0), Play(1), Play(3), Play(2), Play(4), Pass]
        );
        assert_eq!(
            order(Side::Defense, ContinuingOrder::Heuristic, Some(Play(0))),
            [Play(0), Play(3), Play(2), Play(1), Play(4), Pass]
        );
        assert_eq!(
            order(Side::Defense, ContinuingOrder::InputOrder, None),
            [Play(0), Play(1), Play(2), Play(3), Play(4), Pass]
        );
    }
}
