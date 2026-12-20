//! Evaluate every legal first move, including replies omitted by interior search.

use super::{
    board_result, optional_work, BoardBuilder, Epoch, Move, Output, Position, Result, Search, Side,
    Value,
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
    pub(super) fn initial_in_history(
        &mut self,
        mut p: Position,
        mut epoch: Epoch,
    ) -> Result<Output> {
        // Only node 0 retains all siblings after a free winning terminal.
        // Its ancestors are still eligible for first-revisit adjudication.
        if self.use_board_proofs {
            let mut graph = BoardBuilder::for_initial_values(&mut self.board, &p)?;
            epoch.register_prefix(|c| {
                graph.register_position(c, &mut self.board.metrics.board_layouts)
            })?;
            p.node = Some(0);
            self.pending_graph = Some(Box::new(graph));
        }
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
        order.sort_by_key(|&i| match moves[i].movement {
            Move::Play(q) => std::cmp::Reverse(self.board.grid.edges[q].count_ones()),
            Move::Pass => std::cmp::Reverse(0),
        });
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
