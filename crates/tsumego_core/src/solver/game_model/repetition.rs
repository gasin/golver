//! Classifies revisits and consecutive passes after any board terminal has been handled.

use super::{BoardResult, HistoryEntry, Move, Position};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PassRule {
    #[default]
    AttackDuty,
    Infinite,
    FirstRevisit,
}

#[derive(Clone, Copy)]
pub(super) enum PassSpan {
    Two,
    Four,
}

impl PassSpan {
    pub(super) fn len(self) -> usize {
        match self {
            Self::Two => 2,
            Self::Four => 4,
        }
    }

    pub(super) fn trace_index(self, earlier: usize) -> usize {
        earlier + self.len() - 2
    }
}

pub(super) enum PositionStatus {
    Board(BoardResult),
    Repeat(usize),
    InfinitePass(usize, PassSpan),
    Adjudicate,
    BoardPlayOrSettle,
    Continue,
}

pub(super) fn classify_revisit<B: Eq>(
    position: &Position<B>,
    history: &[HistoryEntry<B>],
    rule: PassRule,
) -> PositionStatus {
    let start = history
        .last()
        .and_then(|entry| entry.boundary)
        .map_or(0, |boundary| boundary.ply);
    let Some(earlier) = history[start..]
        .iter()
        .position(|entry| entry.position == *position)
    else {
        return PositionStatus::Continue;
    };
    let earlier = start + earlier;
    let cycle = &history[earlier..];
    if cycle.iter().any(|entry| entry.played != Move::Pass) {
        return PositionStatus::Repeat(earlier);
    }
    if rule == PassRule::FirstRevisit {
        return if cycle.len() == 2 {
            PositionStatus::Adjudicate
        } else {
            PositionStatus::Repeat(earlier)
        };
    }
    let after_interval = history
        .iter()
        .rev()
        .take_while(|entry| entry.played == Move::Pass)
        .enumerate()
        .find_map(|(elapsed, entry)| entry.starts_infinite_pass.map(|span| (span, elapsed + 1)));
    match after_interval {
        Some((PassSpan::Two, 2)) => PositionStatus::Continue,
        Some((PassSpan::Two, _)) => PositionStatus::BoardPlayOrSettle,
        Some((PassSpan::Four, 4 | 5)) => PositionStatus::Continue,
        Some((PassSpan::Four, _)) => PositionStatus::Adjudicate,
        None if cycle.len() == 2 => {
            // A clean pair restores the full core and balances the pass
            // resources. A preceding ko-clearing pass stays finite and
            // does not count towards the three clean passes.
            let ko_free = cycle
                .iter()
                .all(|entry| !entry.position.ko_bans.iter().any(|&banned| banned));
            if ko_free {
                PositionStatus::InfinitePass(earlier, PassSpan::Two)
            } else if rule == PassRule::AttackDuty {
                PositionStatus::Repeat(earlier)
            } else {
                PositionStatus::Continue
            }
        }
        None if rule == PassRule::Infinite && cycle.len() == 4 => {
            PositionStatus::InfinitePass(earlier, PassSpan::Four)
        }
        None => PositionStatus::Repeat(earlier),
    }
}
