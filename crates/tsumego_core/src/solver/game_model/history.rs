//! Revisit state and the compact move log needed for bounds and resource order.

use smallvec::SmallVec;

use super::proof_cache::GrowthKey;
use super::{Move, PassConsumption, PassSpan, Position, Resources, Side, TieBreak};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct FirstSeen {
    pub(super) ply: usize,
    pub(super) resources: Resources,
}

#[derive(Clone)]
pub(super) struct Visit<B> {
    pub(super) board: B,
    pub(super) turn: Side,
    pub(super) ko_points: SmallVec<[usize; 1]>,
    pub(super) first: FirstSeen,
}

impl<B: Clone + Eq> Visit<B> {
    fn new(position: &Position<B>, first: FirstSeen) -> Self {
        Self {
            board: position.board.clone(),
            turn: position.turn,
            ko_points: position
                .ko_bans
                .iter()
                .enumerate()
                .filter_map(|(point, &banned)| banned.then_some(point))
                .collect(),
            first,
        }
    }

    pub(super) fn matches(&self, position: &Position<B>) -> bool {
        self.board == position.board
            && self.turn == position.turn
            && self.ko_points.iter().copied().eq(position
                .ko_bans
                .iter()
                .enumerate()
                .filter_map(|(point, &banned)| banned.then_some(point)))
    }

    pub(super) fn ko_free(&self) -> bool {
        self.ko_points.is_empty()
    }

    pub(super) fn position(&self, point_count: usize) -> Position<B> {
        let mut position = Position::initial(self.board.clone(), self.turn, point_count);
        for &point in &self.ko_points {
            position.ko_bans[point] = true;
        }
        position
    }
}

pub(super) struct Boundary {
    pub(super) ply: usize,
    pub(super) key: GrowthKey,
    pub(super) resources: Resources,
}

struct Segment<B> {
    boundary: Option<Boundary>,
    first_visits: Vec<Visit<B>>,
    passes: Vec<Visit<B>>,
}

impl<B> Segment<B> {
    fn new(boundary: Option<Boundary>) -> Self {
        Self {
            boundary,
            first_visits: Vec::new(),
            passes: Vec::new(),
        }
    }
}

#[derive(Clone, Copy)]
enum Charge {
    Free,
    Pass(Side),
    Ko(Side),
}

struct RecordedMove {
    played: Move,
    charge: Charge,
    wait: Option<PassSpan>,
}

pub(super) struct History<B> {
    segment: Segment<B>,
    moves: Vec<RecordedMove>,
}

pub(super) struct HistoryUndo<B>(Undo<B>);

enum Undo<B> {
    Pass,
    Play {
        first_visits: usize,
        passes: Vec<Visit<B>>,
    },
    Boundary(Box<Segment<B>>),
}

pub(super) struct LastPass<B>(Visit<B>, RecordedMove);

impl<B> Default for History<B> {
    fn default() -> Self {
        Self {
            segment: Segment::new(None),
            moves: Vec::new(),
        }
    }
}

impl<B: Clone + Eq> History<B> {
    pub(super) fn maximum_plies() -> usize {
        isize::MAX as usize / std::mem::size_of::<RecordedMove>()
    }

    pub(super) fn len(&self) -> usize {
        self.moves.len()
    }

    pub(super) fn boundary(&self) -> Option<&Boundary> {
        self.segment.boundary.as_ref()
    }

    pub(super) fn moves_from(&self, ply: usize) -> impl ExactSizeIterator<Item = Move> + '_ {
        self.moves[ply..].iter().map(|entry| entry.played)
    }

    pub(super) fn first_visits(&self) -> &[Visit<B>] {
        &self.segment.first_visits
    }

    pub(super) fn passes(&self) -> &[Visit<B>] {
        &self.segment.passes
    }

    pub(super) fn earlier(&self) -> impl Iterator<Item = (&B, Side)> {
        self.first_visits()
            .iter()
            .chain(self.passes())
            .map(|p| (&p.board, p.turn))
    }

    pub(super) fn push(
        &mut self,
        position: &Position<B>,
        resources: Resources,
        played: Move,
        boundary: Option<Boundary>,
    ) -> HistoryUndo<B> {
        let first = FirstSeen {
            ply: self.len(),
            resources,
        };
        let charge = match played {
            Move::Pass => Charge::Pass(position.turn),
            Move::Play(point) if position.ko_bans[point] => Charge::Ko(position.turn),
            Move::Play(_) => Charge::Free,
        };
        self.moves.push(RecordedMove {
            played,
            charge,
            wait: None,
        });

        if let Some(boundary) = boundary {
            let old = std::mem::replace(&mut self.segment, Segment::new(Some(boundary)));
            return HistoryUndo(Undo::Boundary(Box::new(old)));
        }
        let visit = Visit::new(position, first);
        if played == Move::Pass {
            self.segment.passes.push(visit);
            return HistoryUndo(Undo::Pass);
        }

        let length = self.segment.first_visits.len();
        let passes = std::mem::take(&mut self.segment.passes);
        // Continuing moves can only revisit a core inside the open pass run.
        // A match in the closed runs would already have ended the branch.
        for pass in &passes {
            if !self.segment.first_visits[length..].iter().any(|old| {
                old.board == pass.board && old.turn == pass.turn && old.ko_points == pass.ko_points
            }) {
                self.segment.first_visits.push(pass.clone());
            }
        }
        if !self.segment.first_visits[length..]
            .iter()
            .any(|pass| pass.matches(position))
        {
            self.segment.first_visits.push(visit);
        }
        HistoryUndo(Undo::Play {
            first_visits: length,
            passes,
        })
    }

    pub(super) fn undo(&mut self, undo: HistoryUndo<B>) {
        match undo.0 {
            Undo::Pass => {
                self.segment.passes.pop();
            }
            Undo::Play {
                first_visits,
                passes,
            } => {
                self.segment.first_visits.truncate(first_visits);
                self.segment.passes = passes;
            }
            Undo::Boundary(old) => self.segment = *old,
        }
        self.moves.pop();
    }

    pub(super) fn take_last_pass(
        &mut self,
        point_count: usize,
    ) -> (Position<B>, Resources, LastPass<B>) {
        let visit = self
            .segment
            .passes
            .pop()
            .expect("settlement follows the extra pass");
        let recorded = self.moves.pop().expect("missing pass move");
        let position = visit.position(point_count);
        (position, visit.first.resources, LastPass(visit, recorded))
    }

    pub(super) fn restore_last_pass(&mut self, pass: LastPass<B>) {
        self.segment.passes.push(pass.0);
        self.moves.push(pass.1);
    }

    pub(super) fn wait_at(&self, ply: usize) -> Option<PassSpan> {
        self.moves[ply].wait
    }

    pub(super) fn set_wait(&mut self, ply: usize, span: Option<PassSpan>) -> Option<PassSpan> {
        std::mem::replace(&mut self.moves[ply].wait, span)
    }

    pub(super) fn has_spent_resource(&self) -> bool {
        self.moves
            .iter()
            .any(|entry| !matches!(entry.charge, Charge::Free))
    }

    pub(super) fn consumption(&self, end: usize) -> TieBreak {
        let mut result = TieBreak::default();
        let mut entries = self.moves[..end].iter();
        while let Some(entry) = entries.next() {
            match entry.charge {
                Charge::Free => {}
                Charge::Ko(side) => result.ko_threats.push(side),
                Charge::Pass(side) => match entry.wait {
                    Some(span) => {
                        result.passes.push(PassConsumption::Infinite(side));
                        entries.nth(span.len() - 2);
                    }
                    None => result.passes.push(PassConsumption::Once(side)),
                },
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solver::game_model::repetition::{classify_revisit, PassRule, PositionStatus};

    #[test]
    fn closing_a_wait_keeps_its_first_visits_and_undo_restores_the_wait() {
        let attack = Position::initial(0, Side::Attack, 1);
        let defense = Position::initial(0, Side::Defense, 1);
        let zero = Resources::default();
        let after_attack_pass = Resources {
            passes: -1,
            ko_threats: 0,
        };
        let mut history = History::default();
        history.push(&attack, zero, Move::Pass, None);
        history.push(&defense, after_attack_pass, Move::Pass, None);
        history.set_wait(0, Some(PassSpan::Two));
        history.push(&attack, zero, Move::Pass, None);

        let undo = history.push(&defense, after_attack_pass, Move::Play(0), None);
        assert_eq!(history.first_visits().len(), 2);
        let revisit = classify_revisit(&attack, &history, PassRule::AttackDuty);
        assert!(
            matches!(revisit, PositionStatus::Repeat(first) if first.ply == 0 && first.resources == zero)
        );
        assert_eq!(
            history.consumption(history.len()).passes,
            [
                PassConsumption::Infinite(Side::Attack),
                PassConsumption::Once(Side::Attack)
            ]
        );

        history.undo(undo);
        assert!(history.first_visits().is_empty());
        assert!(matches!(
            classify_revisit(&defense, &history, PassRule::AttackDuty),
            PositionStatus::BoardPlayOrSettle
        ));
    }
}
