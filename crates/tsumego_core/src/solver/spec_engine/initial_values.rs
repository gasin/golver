//! Evaluate every legal first move, including replies omitted by interior search.

use super::{
    board_result, dfpn::Question, move_slot, optional_work, Child, Config, Epoch, Inspection, Move,
    Output, Position, Result, Search, Side, Stop, Value,
};

impl Search<'_> {
    // Puzzle generation needs just the unique best placement. First ask
    // whether each move wins outright. With two wins (or a winning pass)
    // no other result, including a ko, can change the rejection.
    pub(in crate::solver) fn unique_placement(
        &mut self,
        root: Config,
    ) -> Result<Option<(usize, Value)>> {
        let mut p = Position::root(root);
        let mut epoch = Epoch::default();
        if let Inspection::Finish(_) = self.inspect(p, &epoch)? {
            return Ok(None);
        }
        self.prepare_demand(&mut p, &mut epoch, super::RootGoal::AllMoves)?;
        epoch.push(p, self.graph.fixed_proof(p));
        let moves = self.opening_moves(p)?;
        let side = root.turn;
        let win = board_result(side);
        let question = Question::attain(side, win);
        let mut sibling = None;
        let mut winner = None;
        let mut undecided = Vec::new();
        for child in &moves {
            let bound = self.compare_child(p, child, &mut epoch, &question, &mut sibling)?;
            if question.wins(side, bound) {
                let Move::Play(q) = child.movement else {
                    return Ok(None);
                };
                if winner.replace(q).is_some() {
                    return Ok(None);
                }
            } else if bound != board_result(side.other()) {
                undecided.push(child);
            }
        }
        // The restricted graph can omit legal placements outside the walls.
        self.evaluate_extra_moves(p, &mut epoch)?;
        let mut values = std::mem::take(&mut self.initial_progress);
        if let Some(q) = winner {
            return Ok((!values.iter().any(|&(_, v)| v == win)).then_some((q, win)));
        }
        // No outright win on the graph. Only ko moves can improve on a
        // loss. A sole ko still needs its exact value for later filters.
        let other = side.other();
        let lost = Question::attain(other, board_result(other));
        for child in undecided {
            let bound = self.compare_child(p, child, &mut epoch, &lost, &mut sibling)?;
            if !lost.wins(other, bound) {
                let value = self.dfpn_initial(p, child, &mut epoch, &mut sibling)?;
                values.push((child.movement, value));
            }
        }
        // A losing placement can never be unique because pass is legal.
        let best = values.iter().map(|&(_, v)| v);
        let best = match side {
            Side::Attack => best.min(),
            Side::Defense => best.max(),
        };
        let Some(best) = best.filter(|&v| v != board_result(other)) else {
            return Ok(None);
        };
        let mut winners = values.into_iter().filter(|&(_, v)| v == best);
        Ok(match (winners.next(), winners.next()) {
            (Some((Move::Play(q), value)), None) => Some((q, value)),
            _ => None,
        })
    }

    fn opening_moves(&mut self, p: Position) -> Result<Vec<Child>> {
        self.initial_progress.clear();
        let mut moves = self.children(p)?;
        // Interior points first. Other moves reuse their proofs and reply hints.
        moves.sort_by_key(|c| {
            std::cmp::Reverse(match c.movement {
                Move::Play(q) => self.board.grid.edges[q].count_ones(),
                Move::Pass => 0,
            })
        });
        Ok(moves)
    }

    pub(super) fn initial_in_history(&mut self, p: Position, mut epoch: Epoch) -> Result<Output> {
        let prefix = epoch.push(p, self.graph.fixed_proof(p));
        let result = self.evaluate_initial_moves(p, &mut epoch);
        // Partial results can still prove the root against the original prefix.
        epoch.pop(p, prefix);
        if optional_work(result)?.is_none() {
            // One exact winning move settles the root even when other
            // legal moves still have to be read.
            let win = board_result(p.config.turn);
            let has_win = self.initial_progress.iter().any(|&(_, value)| value == win);
            let proved = self.accepted_proof(p, &epoch).map(|proof| proof.winner);
            return if has_win || proved == Some(p.config.turn) {
                Ok(Output::value_only(win))
            } else {
                Err(Stop::Limit)
            };
        }
        // Notifications and partial reports follow discovery order. Only a
        // complete report uses legal generation order (row-major, then pass).
        let mut initial = std::mem::take(&mut self.initial_progress);
        initial.sort_unstable_by_key(|&(m, _)| move_slot(m));
        let values = initial.iter().map(|&(_, value)| value);
        let value = match p.config.turn {
            Side::Attack => values.min(),
            Side::Defense => values.max(),
        }
        .expect("pass is a legal first move");
        Ok(Output {
            value,
            initial: Some(initial),
            line: None,
        })
    }

    fn record_initial_value(&mut self, movement: Move, value: Value) {
        self.initial_progress.push((movement, value));
        #[cfg(target_arch = "wasm32")]
        if let Some((origin, width, notify)) = self.initial_value_observer {
            let point = match movement {
                Move::Pass => None,
                Move::Play(q) => {
                    let width = usize::from(width);
                    Some(crate::Point::new(
                        origin.x + (q % width) as u8,
                        origin.y + (q / width) as u8,
                    ))
                }
            };
            notify(point, value);
        }
    }

    fn evaluate_initial_moves(&mut self, p: Position, epoch: &mut Epoch) -> Result<()> {
        let moves = self.opening_moves(p)?;
        self.initial_progress.reserve(moves.len());
        let mut sibling_reply = None;
        for child in &moves {
            let value = self.dfpn_initial(p, child, epoch, &mut sibling_reply)?;
            self.record_initial_value(child.movement, value);
        }
        self.evaluate_extra_moves(p, epoch)
    }

    // Both opening searches enter with the root already in the history.
    fn evaluate_extra_moves(&mut self, p: Position, epoch: &mut Epoch) -> Result<()> {
        let c = p.config;
        let walls = self.board.grid.current_walls(c.board);
        let search_region = self.board.candidate_region(c, walls);
        let extra_region = self.board.grid.region & !search_region & !c.board.occupied();
        if extra_region == 0 {
            return Ok(());
        }
        let moves: Vec<_> = self
            .board
            .plays_with_walls(c, p.resources.ko, extra_region, walls, false)
            .take_while(|child| child.movement != Move::Pass)
            .collect();
        for movement in moves {
            // Register the successor without extending the restricted root's
            // edges. A later return to that position uses the search rules.
            let node =
                if let Some(graph) = self.graph.builder_mut() {
                    Some(graph.register_position(
                        movement.config,
                        &mut self.board.metrics.board_layouts,
                    )?)
                } else {
                    None
                };
            let child = self.board.generated_child(c, movement, node);
            let value = self.dfpn_initial(p, &child, epoch, &mut None)?;
            self.record_initial_value(child.movement, value);
        }
        Ok(())
    }
}
