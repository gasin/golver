//! Reconstruct one optimal line or follow a user-supplied legal prefix.
use super::{
    board_result, dfpn, Board, Child, Config, Ending, Epoch, Grid, Inspection, Line, Move, Output,
    OutputMode, Position, Result, Search, Side, Step, Stop, Value,
};
use crate::solver::tsumego_spec::{Resource, Revisit, RevisitReason};

impl Search<'_> {
    pub(super) fn line_in_history(
        &mut self,
        mut p: Position,
        target: Value,
        mut epoch: Epoch,
    ) -> Result<Line> {
        let start_ply = p.history.ply;
        let mut display = p.config.board;
        let mut steps = Vec::new();
        let mut deactivations = Vec::new();
        loop {
            match self.inspect(p, &epoch)? {
                Inspection::Finish(end) => {
                    assert_eq!(end.value(), target);
                    return Ok(Line {
                        steps,
                        deactivations,
                        end,
                    });
                }
                Inspection::Retire(next) => {
                    deactivations.push((p.history.ply - start_ply, p.resources.pass));
                    p = next;
                    epoch = Epoch::default();
                }
                Inspection::Choose => {
                    epoch.push(p);
                    let mut children = self.children(p)?;
                    // Proof propagation can finish a win before DFPN records
                    // a move. Try its witness first, still checking the history.
                    let hint = self.hints.get(p).or_else(|| {
                        if target != board_result(p.config.turn) {
                            return None;
                        }
                        self.prove_children(p, &epoch, &children, &mut [false; 129])
                    });
                    children
                        .sort_by_key(|child| (child.priority != 0, Some(child.movement) != hint));
                    let mut chosen = None;
                    for successor in children {
                        if self.preserves_value(p, &successor, &mut epoch, target)? {
                            let child = self.child_position(p, &successor)?;
                            if successor.resets_history(&epoch) {
                                epoch = Epoch::default();
                            }
                            let step = Step::replay(
                                &self.board.grid,
                                display,
                                p.config,
                                successor.movement,
                            )?;
                            debug_assert_eq!(step.goals, child.config.goals);
                            display = step.board;
                            steps.push(step);
                            chosen = Some(child);
                            break;
                        }
                    }
                    p = chosen.expect("the minimax value has an attaining move");
                }
            }
        }
    }

    fn preserves_value(
        &mut self,
        p: Position,
        child: &Child,
        epoch: &mut Epoch,
        target: Value,
    ) -> Result<bool> {
        // If the mover already has the worst value, every legal child attains it.
        if target == board_result(p.config.turn.other()) {
            return Ok(true);
        }
        // The parent's exact value already bounds every child on one side.
        // Check only the other side, keeping the actual history for this move.
        let q = dfpn::Question::attain(p.config.turn, target);
        let bound = self.compare_child(p, child, epoch, &q, &mut None)?;
        Ok(q.wins(p.config.turn, bound))
    }

    pub(in crate::solver) fn continuation(
        &mut self,
        root: Config,
        moves: &[Move],
        mode: Option<OutputMode>,
    ) -> Result<(Config, Vec<Move>, Option<Result<Output>>)> {
        self.continuation_with_revisits(root, moves, mode, &mut Vec::new())
    }

    pub(in crate::solver) fn continuation_with_revisits(
        &mut self,
        root: Config,
        moves: &[Move],
        mode: Option<OutputMode>,
        revisits: &mut Vec<Revisit>,
    ) -> Result<(Config, Vec<Move>, Option<Result<Output>>)> {
        let (p, epoch, end) = self.replay(root, moves, revisits)?;
        if let Some(end) = end {
            let output = Output::terminal(end, mode.unwrap_or(OutputMode::Value));
            return Ok((p.config, Vec::new(), Some(Ok(output))));
        }
        let legal = self
            .board
            .generate_legal_children_in(p.config, p.resources.ko, self.board.grid.region)
            .map(|child| child.movement)
            .collect();
        let result = mode.map(|mode| self.solve_open_position(p, epoch, mode));
        Ok((p.config, legal, result))
    }

    #[cfg(test)]
    pub(in crate::solver) fn candidates_after(
        &mut self,
        root: Config,
        moves: &[Move],
    ) -> Vec<Move> {
        let (p, _, end) = self.replay(root, moves, &mut Vec::new()).unwrap();
        assert!(end.is_none());
        self.board
            .generate_children(p.config, p.resources.ko)
            .map(|child| child.movement)
            .collect()
    }

    fn replay(
        &mut self,
        root: Config,
        moves: &[Move],
        revisits: &mut Vec<Revisit>,
    ) -> Result<(Position, Epoch, Option<Ending>)> {
        let mut p = Position::root(root);
        let mut epoch = Epoch::default();
        let mut remaining = moves.iter();
        loop {
            match self.inspect(p, &epoch)? {
                Inspection::Retire(next) => {
                    let before = epoch.earlier(p).expect("retirement follows a revisit");
                    let resource = if p.resources.pass {
                        Resource::Pass
                    } else {
                        Resource::Ko
                    };
                    revisits.push(Revisit {
                        first_seen_at: before.ply,
                        after: p.history.ply,
                        reason: RevisitReason::Exhausted(resource),
                    });
                    p = next;
                    epoch = Epoch::default();
                }
                Inspection::Finish(end) => {
                    if remaining.next().is_some() {
                        return Err(Stop::Error("move after the end of the game"));
                    }
                    if let Ending::Cycle(value, first_seen_at, [pass, ko]) = end {
                        let reason = match (pass, ko) {
                            (n, _) if n != 0 => RevisitReason::PassBalance(n),
                            (_, n) if n != 0 => RevisitReason::KoBalance(n),
                            _ if matches!(value, Value::Ko(_)) => RevisitReason::BalancedKo,
                            _ if moves[first_seen_at..].contains(&Move::Pass) => {
                                RevisitReason::BothExhausted
                            }
                            _ => RevisitReason::NoPassOrThreat,
                        };
                        revisits.push(Revisit {
                            first_seen_at,
                            after: p.history.ply,
                            reason,
                        });
                    }
                    return Ok((p, epoch, Some(end)));
                }
                Inspection::Choose => {
                    let Some(movement) = remaining.next() else {
                        return Ok((p, epoch, None));
                    };
                    let child = self
                        .board
                        .legal_child(p.config, p.resources.ko, *movement)
                        .ok_or(Stop::Error("illegal continuation move"))?;
                    if child.resets_history(&epoch) {
                        epoch = Epoch::default();
                    } else {
                        epoch.push(p);
                    }
                    p = p.child(&child);
                }
            }
        }
    }
}

impl Step {
    /// Keep the line on the original stones even when the graph merges
    /// layouts behind a wall. A pass also preserves the displayed board.
    pub(super) fn replay(
        grid: &Grid,
        display: Board,
        parent: Config,
        movement: Move,
    ) -> Result<Self> {
        let board = match movement {
            Move::Pass => display,
            Move::Play(q) => grid
                .place(display, parent.turn, q)
                .ok_or(Stop::Error("illegal move in solution line"))?,
        };
        Ok(Self {
            movement,
            paid_ko: matches!(movement, Move::Play(q) if parent.ban == Some(q as u8)),
            board,
            goals: parent.goals & board.stones(Side::Defense),
        })
    }
}
