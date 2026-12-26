//! Demand-driven finite board proofs over the shared reachable board graph.
use std::{collections::HashMap, ops::Range};

use super::{BoardBuilder, BoardContext, Config, Move, MoveOrder, Position, Result, Side};

/// Interleave a finite probe with on-demand expansion. The graph and the
/// optional probe share the same work limit, including during region closure.
#[derive(Default)]
pub(super) struct Guidance<'a> {
    pub(super) order: Option<MoveOrder<'a>>,
    active: Option<ActiveProbe>,
}

struct ActiveProbe {
    probe: Probe,
    work: u64,
    winner: Option<Side>,
}

impl Guidance<'_> {
    pub(super) fn start(&mut self, turn: Side) {
        self.active = self.order.as_ref().map(|_| ActiveProbe {
            probe: Probe::new(turn),
            work: 0,
            winner: None,
        });
    }

    pub(super) fn stop(&mut self) {
        self.active = None;
    }

    pub(super) fn advance(
        &mut self,
        ctx: &mut BoardContext,
        graph: &mut BoardBuilder,
    ) -> Result<()> {
        let Some(active) = &mut self.active else {
            return Ok(());
        };
        if graph.root_winner().is_none()
            && active.work <= ctx.metrics.board_states + ctx.metrics.attack_states
        {
            let before = ctx.remaining;
            let result = active.probe.advance(ctx, graph, self.order.as_mut());
            active.work += (before - ctx.remaining).max(1);
            active.winner = result?;
        }
        Ok(())
    }

    pub(super) fn winner(&self, graph: &BoardBuilder) -> Option<Side> {
        graph
            .root_winner()
            .or_else(|| self.active.as_ref().and_then(|probe| probe.winner))
    }
}

#[derive(Default)]
struct Horizons {
    disproved: Option<usize>,
    proved: Option<usize>,
}

impl Horizons {
    fn answer(&self, depth: usize) -> Option<bool> {
        if self.proved.is_some_and(|d| d <= depth) {
            Some(true)
        } else if self.disproved.is_some_and(|d| d >= depth) {
            Some(false)
        } else {
            None
        }
    }

    fn record(&mut self, depth: usize, answer: bool) {
        if answer {
            self.proved = Some(self.proved.map_or(depth, |known| known.min(depth)));
        } else {
            self.disproved = Some(self.disproved.map_or(depth, |known| known.max(depth)));
        }
    }
}

struct State {
    moves: Range<usize>,
    horizons: [Horizons; 2],
}

struct Frame {
    id: usize,
    depth: usize,
    // Any successful child is enough on the winning side's turn. On the
    // other turn, a single unsuccessful child disproves the given horizon.
    cutoff: bool,
    pending: Range<usize>,
}

enum Step {
    Decided(bool),
    Read(Frame),
}

pub(super) struct Probe {
    states: HashMap<usize, State>,
    // At most 128 placements and one pass per node. Child IDs may not exist yet.
    moves: Vec<u8>,
    candidates: Vec<usize>,
    stack: Vec<Frame>,
    root_side: Side,
    winner: Side,
    horizon: usize,
    request: (usize, usize),
    proof_revision: usize,
}

impl Probe {
    pub(super) fn new(root_side: Side) -> Self {
        Self {
            states: HashMap::new(),
            moves: Vec::new(),
            candidates: Vec::new(),
            stack: Vec::new(),
            root_side,
            winner: root_side,
            horizon: 1,
            request: (0, 1),
            proof_revision: 0,
        }
    }

    fn board_answer(graph: &BoardBuilder, winner: Side, id: usize, depth: usize) -> Option<bool> {
        let proof = graph.proof(id)?;
        if proof.winner != winner {
            Some(false)
        } else {
            (proof.distance as usize <= depth).then_some(true)
        }
    }

    fn resolved_frame(&mut self, graph: &BoardBuilder) -> Option<bool> {
        let revision = graph.proof_revision();
        if self.proof_revision == revision {
            return None;
        }
        self.proof_revision = revision;
        // Exact search can establish a proof while this probe is suspended.
        // Resume at the parent of the shallowest pending query that it answers.
        let (index, answer) = self.stack.iter().enumerate().find_map(|(index, frame)| {
            Self::board_answer(graph, self.winner, frame.id, frame.depth)
                .map(|answer| (index, answer))
        })?;
        self.stack.truncate(index);
        Some(answer)
    }

    fn inspect(
        &mut self,
        ctx: &mut BoardContext,
        graph: &mut BoardBuilder,
        order: Option<&mut MoveOrder<'_>>,
    ) -> Result<Step> {
        let (id, depth) = self.request;
        if let Some(answer) = Self::board_answer(graph, self.winner, id, depth) {
            return Ok(Step::Decided(answer));
        }
        if let Some(state) = self.states.get(&id) {
            if let Some(answer) = state.horizons[self.winner as usize].answer(depth) {
                return Ok(Step::Decided(answer));
            }
        }
        ctx.charge_rule()?;
        if let Some(actual) = graph.terminal(ctx, id)? {
            graph.prove_terminal(id, actual)?;
            return Ok(Step::Decided(actual == self.winner));
        }
        if depth == 0 {
            return Ok(Step::Decided(false));
        }
        let config = graph.config(id);
        let pending = if let Some(state) = self.states.get(&id) {
            state.moves.clone()
        } else {
            graph.expand(ctx, id)?;
            self.candidates.clear();
            self.candidates.extend(graph.nodes[id].edges());
            let movement = |&i: &usize| graph.edges[i].movement();
            self.candidates.sort_by_key(|&i| {
                let edge = &graph.edges[i];
                let (child, terminal) = if edge.deferred() {
                    (edge.deferred_config(config), None)
                } else {
                    let child = edge.child() as usize;
                    (graph.config(child), graph.nodes[child].terminal())
                };
                (
                    movement(&i) == Move::Pass,
                    BoardContext::move_priority(config, child, terminal),
                )
            });
            if let Some(ranker) = order {
                ranker.rank_candidates(
                    Position::root(config),
                    &mut self.candidates,
                    ctx.grid.region,
                    movement,
                );
            }
            let start = self.moves.len();
            let first = graph.nodes[id].first_edge();
            self.moves
                .extend(self.candidates.iter().map(|&i| (i - first) as u8));
            let moves = start..self.moves.len();
            self.states.insert(
                id,
                State {
                    moves: moves.clone(),
                    horizons: Default::default(),
                },
            );
            moves
        };
        Ok(Step::Read(Frame {
            id,
            depth,
            cutoff: config.turn == self.winner,
            pending,
        }))
    }

    /// Read one pending bounded query and resume at its next unresolved child.
    pub(super) fn advance(
        &mut self,
        ctx: &mut BoardContext,
        graph: &mut BoardBuilder,
        order: Option<&mut MoveOrder<'_>>,
    ) -> Result<Option<Side>> {
        let step = match self.resolved_frame(graph) {
            Some(answer) => Step::Decided(answer),
            None => self.inspect(ctx, graph, order)?,
        };
        let answer = match step {
            Step::Decided(answer) => answer,
            Step::Read(mut frame) => {
                let first = frame
                    .pending
                    .next()
                    .expect("pass or a winning move is present");
                self.request = (
                    graph.probe_child(
                        frame.id,
                        self.moves[first],
                        &mut ctx.metrics.board_layouts,
                    )?,
                    frame.depth - 1,
                );
                self.stack.push(frame);
                return Ok(None);
            }
        };
        while let Some(frame) = self.stack.last_mut() {
            if answer != frame.cutoff {
                if let Some(next) = frame.pending.next() {
                    self.request = (
                        graph.probe_child(
                            frame.id,
                            self.moves[next],
                            &mut ctx.metrics.board_layouts,
                        )?,
                        frame.depth - 1,
                    );
                    return Ok(None);
                }
            }
            let frame = self.stack.pop().unwrap();
            self.states.get_mut(&frame.id).unwrap().horizons[self.winner as usize]
                .record(frame.depth, answer);
        }
        if answer {
            // A strategy can use strictly decreasing least winning horizons.
            // It cannot encounter a repeat before reaching the terminal.
            return Ok(Some(self.winner));
        }
        self.winner = self.winner.other();
        if self.winner == self.root_side {
            self.horizon = self.horizon.checked_mul(2).ok_or("work limit reached")?;
        }
        self.request = (0, self.horizon);
        Ok(None)
    }
}

pub(super) fn prove(
    ctx: &mut BoardContext,
    root: Config,
    mut order: Option<&mut MoveOrder<'_>>,
) -> Result<Option<Side>> {
    ctx.charge_rule()?;
    if let Some(winner) = ctx.terminal(root, true)? {
        return Ok(Some(winner));
    }
    let mut graph = BoardBuilder::new(ctx, root, true)?;
    let mut probe = Probe::new(root.turn);
    loop {
        if let Some(winner) = probe
            .advance(ctx, &mut graph, order.as_deref_mut())?
            .or_else(|| graph.root_winner())
        {
            return Ok(Some(winner));
        }
        if graph.fifo_next().is_none() {
            // All reachable configurations have been read and the attractor
            // propagation found no finite win for either side.
            return Ok(None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solver::spec_engine::{board_graph::BoardNode, Board, Grid};

    #[test]
    fn probe_orders_without_registering_and_follows_a_late_attachment() {
        use crate::solver::spec_engine::RootGoal;
        for turn in [Side::Attack, Side::Defense] {
            let root = Config {
                board: Board([0, 1 << 12]),
                goals: 1 << 12,
                turn,
                ban: None,
            };
            let mut ctx = BoardContext::new(Grid::new(5, 5, (1 << 25) - 1).unwrap(), 10_000);
            let mut graph =
                BoardBuilder::on_demand(&mut ctx, &Position::root(root), RootGoal::BestValue)
                    .unwrap();
            let parent = Config {
                turn: turn.other(),
                ..root
            };
            let id = graph
                .register_position(parent, &mut ctx.metrics.board_layouts)
                .unwrap();
            let mut probe = Probe::new(turn);
            probe.request = (id as usize, 1);
            let Step::Read(frame) = probe.inspect(&mut ctx, &mut graph, None).unwrap() else {
                panic!("the position is open")
            };
            let first = graph.nodes[frame.id].first_edge();
            let slots: Vec<_> = probe.moves[frame.pending]
                .iter()
                .copied()
                .filter(|&slot| graph.edges[first + slot as usize].deferred())
                .collect();
            assert!(slots.len() >= 2);
            let before = graph.layout_count();
            let expected = |graph: &BoardBuilder, slot: u8| {
                let m = graph.edges[first + slot as usize].movement();
                ctx.generate_children(parent, true)
                    .find(|c| c.movement == m)
                    .unwrap()
                    .config
            };
            let a = expected(&graph, slots[0]);
            let b = expected(&graph, slots[1]);
            let movement = graph.edges[first + slots[0] as usize].movement();
            let attached = graph
                .materialize(id, movement, a, &mut ctx.metrics.board_layouts)
                .unwrap();
            let mut visit = |slot| {
                graph
                    .probe_child(frame.id, slot, &mut ctx.metrics.board_layouts)
                    .unwrap()
            };
            assert_eq!(visit(slots[0]), attached as usize);
            let child = visit(slots[1]);
            assert_eq!(visit(slots[1]), child);
            assert_eq!(graph.config(child), b);
            assert_eq!(graph.layout_count(), before + 2);
        }
    }

    #[test]
    fn resumes_at_the_parent_of_a_proven_pending_frame() {
        let config = Config {
            board: Board([1, 2]),
            turn: Side::Attack,
            ban: None,
            goals: 2,
        };
        let mut ctx = BoardContext::new(Grid::new(2, 2, 15).unwrap(), 100);
        let mut graph = BoardBuilder::new(&mut ctx, config, true).unwrap();
        for _ in 0..2 {
            graph.nodes.push(BoardNode::new(config, 0)).unwrap();
        }
        let mut probe = Probe::new(Side::Attack);
        probe.stack = (0..3)
            .map(|id| Frame {
                id,
                depth: 3 - id,
                cutoff: true,
                pending: 0..0,
            })
            .collect();
        assert_eq!(probe.resolved_frame(&graph), None);
        assert_eq!(probe.stack.len(), 3);

        graph.prove_terminal(2, Side::Attack).unwrap();
        graph.prove_terminal(1, Side::Defense).unwrap();
        assert_eq!(probe.resolved_frame(&graph), Some(false));
        assert_eq!(probe.stack.len(), 1);
        assert_eq!(probe.stack[0].id, 0);
        assert_eq!(probe.resolved_frame(&graph), None);
    }
}
