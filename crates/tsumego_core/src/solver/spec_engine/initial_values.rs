//! Evaluate every legal first move, including replies omitted by interior search.

use super::{
    board_result, dfpn::Question, optional_work, BoardBuilder, Config, Epoch, Inspection, Move,
    Output, Position, Result, Search, Side, Value,
};

// Keep the same order as unrestricted legal generation, even when some
// first moves were evaluated separately from the search graph.
fn merge_initial_moves(values: &mut Vec<(Move, Value)>, extras: Vec<(Move, Value)>) {
    if !extras.is_empty() {
        values.extend(extras);
        values.sort_unstable_by_key(|&(movement, _)| match movement {
            Move::Play(q) => q,
            Move::Pass => usize::MAX,
        });
    }
}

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
        self.prepare_initial(&mut p, &mut epoch)?;
        let mut active = epoch.clone();
        active.push(p, self.proof(p));
        let mut moves = self.children(p)?;
        moves.sort_by_key(|c| self.opening_order(c.movement));
        let side = root.turn;
        let win = board_result(side);
        let question = Question::attain(side, win);
        let mut sibling = None;
        let mut winner = None;
        let mut undecided = Vec::new();
        for child in &moves {
            let bound = self.compare_child(p, child, &mut active, &question, &mut sibling)?;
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
        let mut values = self.extra_initial_values(p, &mut epoch)?;
        if let Some(q) = winner {
            return Ok((!values.iter().any(|&(_, v)| v == win)).then_some((q, win)));
        }
        // No outright win on the graph. Only ko moves can improve on a
        // loss. A sole ko still needs its exact value for later filters.
        let other = side.other();
        let lost = Question::attain(other, board_result(other));
        for child in undecided {
            let bound = self.compare_child(p, child, &mut active, &lost, &mut sibling)?;
            if !lost.wins(other, bound) {
                let value = self.dfpn_initial(p, child, &mut active, &mut sibling)?;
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

    fn opening_order(&self, movement: Move) -> std::cmp::Reverse<u32> {
        std::cmp::Reverse(match movement {
            Move::Play(q) => self.board.grid.edges[q].count_ones(),
            Move::Pass => 0,
        })
    }

    pub(super) fn initial_in_history(
        &mut self,
        mut p: Position,
        mut epoch: Epoch,
    ) -> Result<Output> {
        self.prepare_initial(&mut p, &mut epoch)?;
        let initial = self
            .initial_values(p, epoch.clone())
            .and_then(|mut initial| {
                merge_initial_moves(&mut initial, self.extra_initial_values(p, &mut epoch)?);
                Ok(initial)
            });
        let Some(initial) = optional_work(initial)? else {
            // One exact winning move settles the root even when other
            // legal moves still have to be read.
            let win = board_result(p.config.turn);
            let has_win = self.initial_progress.iter().any(|&(_, value)| value == win);
            let proved = self.accepted_proof(p, &epoch).map(|proof| proof.winner);
            return if has_win || proved == Some(p.config.turn) {
                Ok(Output::value_only(win))
            } else {
                Err("work limit reached")
            };
        };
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

    fn prepare_initial(&mut self, p: &mut Position, epoch: &mut Epoch) -> Result<()> {
        // Only node 0 retains all siblings after a free winning terminal.
        // Its ancestors are still eligible for first-revisit adjudication.
        if self.use_board_proofs {
            let mut graph = BoardBuilder::for_initial_values(&mut self.board, p)?;
            epoch.register_prefix(|c| {
                graph.register_position(c, &mut self.board.metrics.board_layouts)
            })?;
            p.node = Some(0);
            self.pending_graph = Some(Box::new(graph));
        }
        Ok(())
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

    pub(super) fn initial_values(
        &mut self,
        p: Position,
        mut epoch: Epoch,
    ) -> Result<Vec<(Move, Value)>> {
        epoch.push(p, self.proof(p));
        let moves = self.children(p)?;
        // In all-moves mode, try interior points before edge points. Earlier
        // searches populate the graph and proofs shared by the other moves.
        // Stream values as found, but keep the original order in the result.
        let mut order: Vec<_> = (0..moves.len()).collect();
        order.sort_by_key(|&i| self.opening_order(moves[i].movement));
        let mut results = Vec::with_capacity(order.len());
        let mut sibling_reply = None;
        for i in order {
            let successor = &moves[i];
            let value = self.dfpn_initial(p, successor, &mut epoch, &mut sibling_reply)?;
            self.record_initial_value(successor.movement, value);
            results.push((i, (successor.movement, value)));
        }
        results.sort_unstable_by_key(|&(i, _)| i);
        Ok(results.into_iter().map(|(_, pair)| pair).collect())
    }

    pub(super) fn extra_initial_values(
        &mut self,
        p: Position,
        epoch: &mut Epoch,
    ) -> Result<Vec<(Move, Value)>> {
        let c = p.config;
        let walls = self.board.grid.current_walls(c.board);
        let search_region = self.board.candidate_region(c, walls);
        let extra_region = self.board.grid.region & !search_region & !c.board.occupied();
        if extra_region == 0 {
            return Ok(Vec::new());
        }
        let moves: Vec<_> = self
            .board
            .plays_with_walls(c, p.resources.ko, extra_region, walls, false)
            .take_while(|child| child.movement != Move::Pass)
            .collect();
        let previous_prefix = epoch.push(p, self.proof(p));
        let values = moves
            .into_iter()
            .map(|movement| {
                // Register the successor without extending the restricted root's
                // edges. A later return to that position uses the search rules.
                let node = if let Some(graph) = &mut self.pending_graph {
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
                Ok((child.movement, value))
            })
            .collect();
        epoch.pop(p, previous_prefix);
        values
    }
}
