//! Classifies revisits and consecutive passes after any board terminal has been handled.

use super::history::{FirstSeen, History};
use super::{BoardResult, Position};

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
    Repeat(FirstSeen),
    InfinitePass(usize, PassSpan),
    Adjudicate,
    BoardPlayOrSettle,
    Continue,
}

pub(super) fn classify_revisit<B: Clone + Eq>(
    position: &Position<B>,
    history: &History<B>,
    rule: PassRule,
) -> PositionStatus {
    if let Some(visit) = history
        .first_visits()
        .iter()
        .find(|visit| visit.matches(position))
    {
        return PositionStatus::Repeat(visit.first);
    }
    let passes = history.passes();
    let Some(index) = passes.iter().position(|visit| visit.matches(position)) else {
        return PositionStatus::Continue;
    };
    let first = passes[index].first;
    let cycle = &passes[index..];
    if rule == PassRule::FirstRevisit {
        return if cycle.len() == 2 {
            PositionStatus::Adjudicate
        } else {
            PositionStatus::Repeat(first)
        };
    }
    let after_interval = passes
        .iter()
        .rev()
        .enumerate()
        .find_map(|(elapsed, visit)| {
            history
                .wait_at(visit.first.ply)
                .map(|span| (span, elapsed + 1))
        });
    match after_interval {
        Some((PassSpan::Two, 2)) => PositionStatus::Continue,
        Some((PassSpan::Two, _)) => PositionStatus::BoardPlayOrSettle,
        Some((PassSpan::Four, 4 | 5)) => PositionStatus::Continue,
        Some((PassSpan::Four, _)) => PositionStatus::Adjudicate,
        None if cycle.len() == 2 => {
            // A clean pair restores the full core and balances the pass resources.
            if cycle.iter().all(|visit| visit.ko_free()) {
                PositionStatus::InfinitePass(first.ply, PassSpan::Two)
            } else if rule == PassRule::AttackDuty {
                PositionStatus::Repeat(first)
            } else {
                PositionStatus::Continue
            }
        }
        None if rule == PassRule::Infinite && cycle.len() == 4 => {
            PositionStatus::InfinitePass(first.ply, PassSpan::Four)
        }
        None => PositionStatus::Repeat(first),
    }
}
