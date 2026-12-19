//! Use earlier cutoffs as move-ordering evidence within one search.
use super::{move_slot, Child, Move, Side};

// One row per side and preceding move, including a pass. The entries are
// bounded scores, never game values or reasons for skipping legal moves.
#[derive(Default)]
pub(super) struct ReplyHistory {
    rows: Vec<[i16; 128]>,
}

impl ReplyHistory {
    fn row(side: Side, previous: Move) -> usize {
        side as usize * 129 + move_slot(previous)
    }

    pub(super) fn record(
        &mut self,
        side: Side,
        previous: Option<Move>,
        tried: &[Child],
        costs: &[u8],
    ) {
        debug_assert_eq!(tried.len(), costs.len());
        let Some(previous) = previous else { return };
        if self.rows.is_empty() {
            self.rows.resize(2 * 129, [0; 128]);
        }
        let row = &mut self.rows[Self::row(side, previous)];
        for (i, child) in tried.iter().enumerate() {
            if let Move::Play(q) = child.movement {
                // One eighth of the old score decays on each observation.
                // A failed reply costs more if it took a large subtree to refute.
                let reward = if i + 1 == tried.len() {
                    128
                } else {
                    -32 * (1 + i16::from(costs[i])).min(8)
                };
                row[q] += reward - row[q] / 8;
            }
        }
    }

    pub(super) fn order(&self, side: Side, previous: Option<Move>, candidates: &mut [Child]) {
        let Some(previous) = previous else { return };
        if candidates.len() < 2 || self.rows.is_empty() {
            return;
        }
        Self::order_scores(&self.rows[Self::row(side, previous)], candidates);
    }

    pub(super) fn scores(&self, side: Side, previous: Move) -> Option<&[i16; 128]> {
        self.rows.get(Self::row(side, previous))
    }

    pub(super) fn order_scores(row: &[i16; 128], candidates: &mut [Child]) {
        // A score of 256 is worth one place in the existing order. Stable
        // insertion retains the original order on ties and needs no buffer.
        let mut keys = [0_i32; 128];
        for i in 0..candidates.len() {
            let Move::Play(q) = candidates[i].movement else {
                unreachable!()
            };
            let key = (i as i32) * 256 - i32::from(row[q]);
            let mut j = i;
            while j > 0 && key < keys[j - 1] {
                keys[j] = keys[j - 1];
                j -= 1;
            }
            keys[j] = key;
            if j != i {
                candidates[j..=i].rotate_right(1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Board, Config};
    use super::*;

    fn child(movement: Move) -> Child {
        Child {
            movement,
            config: Config {
                board: Board([0, 1]),
                turn: Side::Attack,
                ban: None,
                goals: 1,
            },
            node: None,
            irreversible: false,
            irreversible_if_fresh: false,
            priority: 3,
            large_atari: false,
        }
    }

    #[test]
    fn expensive_refutations_only_change_the_matching_reply_order() {
        let mut history = ReplyHistory::default();
        let moves = [child(Move::Play(0)), child(Move::Play(127))];
        let previous = Some(Move::Pass);
        history.record(Side::Defense, previous, &moves, &[7, 0]);
        for (side, prior) in [
            (Side::Attack, previous),
            (Side::Defense, Some(Move::Play(0))),
            (Side::Defense, None),
        ] {
            let mut candidates = [child(Move::Play(0)), child(Move::Play(127))];
            history.order(side, prior, &mut candidates);
            assert_eq!(
                candidates.map(|c| c.movement),
                [Move::Play(0), Move::Play(127)]
            );
        }
        let mut candidates = [child(Move::Play(0)), child(Move::Play(127))];
        history.order(Side::Defense, previous, &mut candidates);
        assert_eq!(
            candidates.map(|c| c.movement),
            [Move::Play(127), Move::Play(0)]
        );
    }

    #[test]
    fn ties_are_stable_and_repeated_cutoffs_stay_bounded() {
        let mut history = ReplyHistory::default();
        let mut moves = [child(Move::Play(5)), child(Move::Play(3))];
        let previous = Some(Move::Play(127));
        history.record(Side::Defense, previous, &moves, &[3, 0]);
        history.order(Side::Defense, previous, &mut moves);
        assert_eq!(moves[0].movement, Move::Play(5));
        for _ in 0..1000 {
            history.record(Side::Defense, previous, &moves, &[30, 1]);
        }
        let row = &history.rows[ReplyHistory::row(Side::Defense, previous.unwrap())];
        assert_eq!((row[5], row[3]), (-2048, 1024));
        history.record(Side::Defense, previous, &[child(Move::Pass)], &[0]);
    }
}
