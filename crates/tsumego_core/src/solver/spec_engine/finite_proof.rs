//! Demand-driven finite board proofs over the shared reachable board graph.
use std::{collections::HashMap, ops::Range};

use super::{BoardBuilder, Config, Move, MoveOrder, Position, Result, Search, Side};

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
    moves: Vec<u32>,
    candidates: Vec<usize>,
    stack: Vec<Frame>,
    root_side: Side,
    winner: Side,
    horizon: usize,
    request: (usize, usize),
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
        }
    }

    fn inspect(
        &mut self,
        search: &mut Search<'_>,
        graph: &mut BoardBuilder,
        order: Option<&mut MoveOrder<'_>>,
    ) -> Result<Step> {
        let (id, depth) = self.request;
        if let Some(proof) = graph.proof(id) {
            if proof.winner != self.winner {
                return Ok(Step::Decided(false));
            }
            if proof.distance as usize <= depth {
                return Ok(Step::Decided(true));
            }
        }
        if let Some(state) = self.states.get(&id) {
            if let Some(answer) = state.horizons[self.winner as usize].answer(depth) {
                return Ok(Step::Decided(answer));
            }
        }
        search.charge()?;
        search.rule_states += 1;
        if let Some(actual) = graph.terminal(search, id)? {
            graph.prove_terminal(id, actual);
            return Ok(Step::Decided(actual == self.winner));
        }
        if depth == 0 {
            return Ok(Step::Decided(false));
        }
        let config = graph.config(id);
        let pending = if let Some(state) = self.states.get(&id) {
            state.moves.clone()
        } else {
            graph.expand(search, id)?;
            self.candidates.clear();
            self.candidates.extend(graph.nodes[id].edges());
            let movement = |&i: &usize| graph.edges[i].movement();
            self.candidates.sort_by_key(|&i| {
                let child = graph.edges[i].child() as usize;
                (
                    movement(&i) == Move::Pass,
                    Search::move_priority(config, graph.config(child), graph.nodes[child].terminal()),
                )
            });
            if let Some(ranker) = order {
                ranker.rank_candidates(
                    Position::root(config),
                    &mut self.candidates,
                    search.grid.region,
                    movement,
                );
            }
            let start = self.moves.len();
            self.moves
                .extend(self.candidates.iter().map(|&i| graph.edges[i].child()));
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
        search: &mut Search<'_>,
        graph: &mut BoardBuilder,
        order: Option<&mut MoveOrder<'_>>,
    ) -> Result<Option<Side>> {
        let answer = match self.inspect(search, graph, order)? {
            Step::Decided(answer) => answer,
            Step::Read(mut frame) => {
                let first = frame
                    .pending
                    .next()
                    .expect("pass or a winning move is present");
                self.request = (self.moves[first] as usize, frame.depth - 1);
                self.stack.push(frame);
                return Ok(None);
            }
        };
        while let Some(frame) = self.stack.last_mut() {
            if answer != frame.cutoff {
                if let Some(next) = frame.pending.next() {
                    self.request = (self.moves[next] as usize, frame.depth - 1);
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

pub(super) fn prove(search: &mut Search<'_>, root: Config) -> Result<Option<Side>> {
    search.charge()?;
    search.rule_states += 1;
    if let Some(winner) = search.board_end(root, true)? {
        return Ok(Some(winner));
    }
    let mut order = search.move_order.take();
    let mut graph = BoardBuilder::new(search, root, true)?;
    let mut probe = Probe::new(root.turn);
    loop {
        if let Some(winner) = probe
            .advance(search, &mut graph, order.as_mut())?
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
