//! Evaluate every legal first move, including replies omitted by interior search.

use super::{
    board_result, optional_work, BoardBuilder, Epoch, Move, Output, Position, ReplyOrder, Result, Search,
    Side, Value,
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
    pub(super) fn initial_in_history(&mut self, mut p: Position, mut epoch: Epoch) -> Result<Output> {
        // Only node 0 retains all siblings after a free winning terminal.
        // Its ancestors are still eligible for first-revisit adjudication.
        let mut graph = BoardBuilder::for_initial_values(&mut self.board, &p, self.alpha_beta)?;
        epoch.register_prefix(|c| graph.register_position(c, &mut self.board.metrics.board_layouts))?;
        p.node = Some(0);
        self.pending_graph = Some(Box::new(graph));
        let initial = self
            .initial_values(p, None, epoch.clone())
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

    fn record_initial_value(&mut self, movement: Move, value: Value) {
        if !self.record_initial_values {
            return;
        }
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
        value: Option<Value>,
        mut epoch: Epoch,
    ) -> Result<Vec<(Move, Value)>> {
        epoch.push(p, self.proof(p));
        // If the side to move has the worst possible result, every legal move
        // has that same result.
        let forced = value.filter(|&value| value == board_result(p.config.turn.other()));
        let moves = self.children(p)?;
        // In all-moves mode, try interior points before edge points. Earlier
        // searches populate the graph and proofs shared by the other moves.
        // Stream values as found, but keep the original order in the result.
        let mut order: Vec<_> = (0..moves.len()).collect();
        if value.is_none() {
            order.sort_by_key(|&i| match moves[i].movement {
                Move::Play(q) => std::cmp::Reverse(self.board.grid.edges[q].count_ones()),
                Move::Pass => std::cmp::Reverse(0),
            });
        }
        let mut results = Vec::with_capacity(order.len());
        let mut sibling_reply = None;
        for i in order {
            let successor = &moves[i];
            let value = if let Some(value) = forced {
                value
            } else if value.is_none() {
                Self::value_with_endpoint_checks(p.config.turn.other(), |alpha, beta| {
                    // Share just a move, never its value or the prior history.
                    let mut replies = ReplyOrder {
                        suggested: sibling_reply,
                        ..ReplyOrder::default()
                    };
                    let score = self.child_value(p, successor, &mut epoch, &mut replies, alpha, beta)?;
                    sibling_reply = replies.winning.or(sibling_reply);
                    Ok(score)
                })?
            } else {
                self.child_value(p, successor, &mut epoch, &mut ReplyOrder::default(), None, None)?
            };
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
            .board.plays_with_walls(c, p.resources.ko, extra_region, walls, false)
            .take_while(|child| child.movement != Move::Pass)
            .collect();
        let previous_prefix = epoch.push(p, self.proof(p));
        let values = moves
            .into_iter()
            .map(|movement| {
                // Register the successor without extending the restricted root's
                // edges. A later return to that position uses the search rules.
                let node = if let Some(graph) = &mut self.pending_graph {
                    Some(graph.register_position(movement.config, &mut self.board.metrics.board_layouts)?)
                } else {
                    None
                };
                let child = self.board.generated_child(c, movement, node);
                let mut replies = ReplyOrder::default();
                let value = if node.is_none() && p.node.is_some() {
                    let mut past = Epoch::from_seen(self.reference_history(epoch));
                    self.child_value(p, &child, &mut past, &mut replies, None, None)?
                } else {
                    self.child_value(p, &child, epoch, &mut replies, None, None)?
                };
                self.record_initial_value(child.movement, value);
                Ok((child.movement, value))
            })
            .collect();
        epoch.pop(p, previous_prefix);
        values
    }

    // A value already known for the restricted graph may be improved by
    // a legal move outside its candidate region. Resolve those moves first.
    pub(super) fn initial_from_graph_value(
        &mut self,
        p: Position,
        value: Value,
        mut epoch: Epoch,
    ) -> Result<Output> {
        let Some(extras) = optional_work(self.extra_initial_values(p, &mut epoch))? else {
            return if value == board_result(p.config.turn) {
                Ok(Output::value_only(value))
            } else {
                Err("work limit reached")
            };
        };
        let best = extras.iter().fold(value, |best, &(_, next)| match p.config.turn {
            Side::Defense => best.max(next),
            Side::Attack => best.min(next),
        });
        let mut output = Output::value_only(best);
        output.initial = optional_work(self.initial_values(p, Some(value), epoch))?.map(|mut values| {
            merge_initial_moves(&mut values, extras);
            values
        });
        Ok(output)
    }
}
