//! Collect ranking examples with independent searches and budgets.
use super::{
    board_order, board_result, dfpn, history::Visit, move_targets, optional_work, BoardBuilder,
    BoardExamples, Child, Config, Ending, Epoch, Inspection, Move, MoveOrder, OrderExamples,
    Position, ProofMode, Result, RootGoal, Search, Side, Stop, Value,
};
use smallvec::SmallVec;
use std::collections::HashMap;

impl Search<'_> {
    pub(in crate::solver) fn enable_board_examples(&mut self) {
        self.board_examples = Some(BoardExamples::default());
    }

    pub(in crate::solver) fn enable_move_targets(
        &mut self,
        root: Config,
        values_only: bool,
    ) -> Result<()> {
        self.move_targets = Some(move_targets::MoveTargets::new(values_only));
        let root = Position::root(root);
        let mut reference = Self::new(self.board.grid.clone(), 2_048, ProofMode::Disabled);
        if !matches!(
            optional_work(reference.inspect(root, &Epoch::default()))?,
            Some(Inspection::Choose)
        ) {
            return Ok(());
        }
        let children = self.children(root)?;
        let mut past = Epoch::default();
        past.push(root);
        self.collect_move_targets(root, &past, &children)
    }

    pub(in crate::solver) fn take_order_examples(&mut self) -> OrderExamples {
        let mut examples = self
            .move_order
            .take()
            .map_or_else(OrderExamples::default, MoveOrder::into_examples);
        examples.board = self.board_examples.take();
        examples.targets = self.move_targets.take();
        examples
    }

    pub(in crate::solver) fn collect_proof_costs(
        &mut self,
        root: Config,
        budget: u64,
    ) -> Result<()> {
        let p = Position::root(root);
        if !matches!(
            optional_work(self.inspect(p, &Epoch::default()))?,
            Some(Inspection::Choose)
        ) {
            return Ok(());
        }

        let mut measured = Vec::new();
        for child in self.board.generate_children(root, true) {
            let Move::Play(point) = child.movement else {
                continue;
            };
            // An unfinished proof has no label. Other errors must reach the caller.
            let mut reference = Search::new(self.board.grid.clone(), budget, ProofMode::Disabled);
            let result = reference.reference_winner(child.config);
            if let Some(Some(winner)) = optional_work(result)? {
                measured.push((
                    point,
                    (winner != root.turn, reference.metrics().evaluations()),
                ));
            }
        }
        if let Some(ranker) = &mut self.move_order {
            ranker.record_proof_costs(p, &measured, self.board.grid.region);
        }
        Ok(())
    }

    fn reference_winner(&mut self, root: Config) -> Result<Option<Side>> {
        match self.inspect(Position::root(root), &Epoch::default())? {
            Inspection::Finish(Ending::Board(Value::Alive)) => Ok(Some(Side::Defense)),
            Inspection::Finish(Ending::Board(Value::Dead)) => Ok(Some(Side::Attack)),
            Inspection::Choose => {
                // The training label counts evaluations in FIFO order. Stop at a
                // finite proof and leave positions needing repetition unlabeled.
                let mut graph = BoardBuilder::new(&mut self.board, root, RootGoal::BestValue)?;
                let mut next = 0;
                while next < graph.nodes.len() {
                    graph.expand(&mut self.board, next)?;
                    if let Some(winner) = graph.root_winner() {
                        return Ok(Some(winner));
                    }
                    next += 1;
                }
                Ok(None)
            }
            _ => unreachable!("a fresh root has no previous visits"),
        }
    }

    fn reference_history(&self, epoch: &Epoch) -> HashMap<Config, Visit> {
        epoch.snapshot(|id| self.graph().config(id as usize))
    }

    pub(super) fn collect_move_targets(
        &mut self,
        p: Position,
        past: &Epoch,
        children: &[Child],
    ) -> Result<()> {
        const REFERENCE_WORK: u64 = 2_048;
        const PROOF_WORK: u64 = 8_192;
        let candidates: SmallVec<[_; 16]> = children
            .iter()
            .filter(|child| matches!(child.movement, Move::Play(_)))
            .collect();
        if candidates.len() < 2
            || !self
                .move_targets
                .as_mut()
                .is_some_and(|targets| targets.take_sample(p.history.ply))
        {
            return Ok(());
        }
        let values_only = self.move_targets.as_ref().unwrap().values_only();
        let mut seen = self.reference_history(past);
        let parent = Position { node: None, ..p };
        let board = board_order::BoardInput::new(&self.board.grid, parent, self.board.grid.region);
        let mut parent_value = None;
        if !values_only {
            // A direct reference search of the parent starts before its own visit.
            let parent_visit = seen.remove(&p.config);
            let mut reference =
                Self::new(self.board.grid.clone(), REFERENCE_WORK, ProofMode::Disabled);
            parent_value =
                optional_work(reference.dfpn_value(parent, &mut Epoch::from_seen(seen.clone())))?;
            if let Some(visit) = parent_visit {
                seen.insert(p.config, visit);
            }
        }
        let count = if p.history.ply == 0 {
            candidates.len()
        } else {
            candidates.len().min(6)
        };
        let mut measured = SmallVec::<[(usize, Value, Option<u64>, u64); 16]>::new();
        let win = board_result(p.config.turn);
        for i in 0..count {
            let child = candidates[i * (candidates.len() - 1) / (count - 1)];
            let Move::Play(point) = child.movement else {
                unreachable!()
            };
            let child = Child {
                node: None,
                ..*child
            };
            let previous = if child.resets_history(past) {
                HashMap::new()
            } else {
                seen.clone()
            };
            let mut exact = Self::new(self.board.grid.clone(), REFERENCE_WORK, ProofMode::Disabled);
            let next = parent.child(&child);
            let Some(value) =
                optional_work(exact.dfpn_value(next, &mut Epoch::from_seen(previous.clone())))?
            else {
                continue;
            };
            if values_only {
                let after =
                    board_order::BoardInput::new(&self.board.grid, next, self.board.grid.region);
                self.move_targets.as_mut().unwrap().record_value(
                    board,
                    after,
                    p.history.ply,
                    point,
                    value,
                );
                continue;
            }
            let size = if value == win {
                if parent_value.is_some_and(|parent| parent != win) {
                    return Err(Stop::Error(
                        "winning move contradicts the reference parent value",
                    ));
                }
                parent_value = Some(win);
                let mut proof = Self::new(self.board.grid.clone(), PROOF_WORK, ProofMode::Disabled);
                match optional_work(move_targets::minimum_winning_proof(
                    &mut proof,
                    next,
                    &mut Epoch::from_seen(previous),
                    p.config.turn,
                ))? {
                    Some(Some(size)) => Some(size),
                    Some(None) => return Err(Stop::Error("winning reference result has no proof")),
                    None => None,
                }
            } else {
                None
            };
            measured.push((point, value, size, REFERENCE_WORK - exact.board.remaining));
        }
        for (point, value, size, work) in measured {
            self.move_targets.as_mut().unwrap().record(
                board,
                p.history.ply,
                point,
                parent_value,
                value,
                size,
                work,
            );
        }
        Ok(())
    }

    pub(super) fn probe_order(
        &mut self,
        p: Position,
        epoch: &Epoch,
        children: &[Child],
        q: &dfpn::Question,
    ) {
        const PROBE_WORK: u64 = 2_048;
        const MAX_CANDIDATES: usize = 6;
        if children.len() < 2
            || !self
                .board_examples
                .as_mut()
                .is_some_and(|examples| examples.take_probe(p))
        {
            return;
        }
        // Isolate the work for each candidate, retaining the actual prior visits.
        // The probes never add graph nodes, hints, or proof entries to the main run.
        let seen = self.reference_history(epoch);
        let parent = Position { node: None, ..p };
        let mut observations = SmallVec::<[board_order::Observation; MAX_CANDIDATES]>::new();
        let count = children.len().min(MAX_CANDIDATES);
        for i in 0..count {
            let child = &children[i * (children.len() - 1) / (count - 1)];
            let child = Child {
                node: None,
                ..*child
            };
            let mut reference = Self::new(self.board.grid.clone(), PROBE_WORK, ProofMode::Disabled);
            let mut past = Epoch::from_seen(seen.clone());
            if let Ok(value) = reference.compare_child(parent, &child, &mut past, q, &mut None) {
                let work = PROBE_WORK - reference.board.remaining;
                observations.extend(board_order::Observation::new(
                    child.movement,
                    value,
                    q,
                    work,
                ));
            }
        }
        self.board_examples.as_mut().unwrap().record(
            board_order::BoardInput::new(&self.board.grid, p, self.board.grid.region),
            p,
            &observations,
            Some(q),
        );
    }
}
