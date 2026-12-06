//! Exact reference solver for tsumego-spec, using the full legal move set.
use std::{collections::HashMap, num::NonZeroU8};

use smallvec::SmallVec;

mod board_builder;
mod board_graph;
mod closed_dame;
mod cnn_order;
mod entry_cache;
mod finite_proof;
mod finish;
mod history;
use board_builder::BoardBuilder;
use board_graph::{BoardGraph, BoardProof};
use history::{Inspection, Position, Resources, Visit};
use cnn_order::MoveOrder;
use entry_cache::EntryCache;
use finish::FinishSearch;
pub use cnn_order::{MoveRanker, OrderExamples, DEFAULT_CNN_MIN_CANDIDATES};
pub use history::{Rat, Value};
pub(super) use history::Ending;

pub(super) type Bits = u128;
type Result<T> = std::result::Result<T, &'static str>;

fn optional_work<T>(result: Result<T>) -> Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err("work limit reached") => Ok(None),
        Err(error) => Err(error),
    }
}

pub(super) fn points(mut mask: Bits) -> impl Iterator<Item = usize> {
    std::iter::from_fn(move || {
        if mask == 0 {
            return None;
        }
        let p = mask.trailing_zeros() as usize;
        mask &= mask - 1;
        Some(p)
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Side {
    Attack,
    Defense,
}

impl Side {
    fn other(self) -> Self {
        match self {
            Self::Attack => Self::Defense,
            Self::Defense => Self::Attack,
        }
    }

    fn sign(self) -> i8 {
        match self {
            Self::Attack => -1,
            Self::Defense => 1,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct Board(pub(super) [Bits; 2]);

impl Board {
    fn stones(self, side: Side) -> Bits {
        self.0[side as usize]
    }

    fn occupied(self) -> Bits {
        self.0[0] | self.0[1]
    }
}

#[derive(Clone)]
pub(super) struct Grid {
    edges: Vec<Bits>,
    region: Bits,
    width: usize,
    on_board: Bits,
    has_west: Bits,
    has_east: Bits,
    walls: [Wall; 2],
    terminal_area: Option<Bits>,
}

#[derive(Clone, Copy, Default)]
struct Wall {
    stones: Bits,
    adjacent: Bits,
}

struct Placement {
    board: Board,
    // A chain meeting an outside wall may continue across it. Its local
    // segment suffices for a ko test and for recognizing a newly joined goal.
    local_chain: Bits,
    liberties: Bits,
    on_wall: bool,
}

#[derive(Default)]
struct OpponentCaptures {
    checked: Bits,
    capture_points: Bits,
    atari: SmallVec<[(Bits, Bits); 4]>,
}

impl OpponentCaptures {
    fn at(&mut self, grid: &Grid, board: Board, opponent: Side, point: usize) -> Bits {
        let wall = grid.walls[opponent as usize];
        let enemy = board.stones(opponent) & !wall.stones;
        let mut unchecked = grid.edges[point] & enemy & !wall.adjacent & !self.checked;
        let occupied = board.occupied();
        while let Some(q) = points(unchecked).next() {
            let chain = grid.block(q, enemy);
            self.checked |= chain;
            unchecked &= !chain;
            let liberties = grid.adjacent(chain) & !occupied;
            if chain & wall.adjacent == 0 && liberties.is_power_of_two() {
                self.capture_points |= liberties;
                self.atari.push((liberties, chain));
            }
        }
        let liberty = 1 << point;
        if self.capture_points & liberty == 0 {
            return 0;
        }
        self.atari
            .iter()
            .filter(|&&(last, _)| last == liberty)
            .fold(0, |all, &(_, chain)| all | chain)
    }
}

impl Grid {
    pub(super) fn new(width: usize, height: usize, region: Bits) -> Result<Self> {
        let size = width.checked_mul(height).ok_or("invalid size")?;
        if size == 0 || size > 128 || width > 26 || height > 26 {
            return Err("reference grid needs 1–128 intersections and SGF coordinates");
        }
        if size < 128 && region >> size != 0 {
            return Err("region is outside grid");
        }
        let mut edges = vec![0; size];
        let mut has_west = 0;
        let mut has_east = 0;
        for (i, neighbors) in edges.iter_mut().enumerate() {
            if i % width > 0 {
                *neighbors |= 1 << (i - 1);
                has_west |= 1 << i;
            }
            if i % width + 1 < width {
                *neighbors |= 1 << (i + 1);
                has_east |= 1 << i;
            }
            if i >= width {
                *neighbors |= 1 << (i - width);
            }
            if i + width < size {
                *neighbors |= 1 << (i + width);
            }
        }
        let on_board = Bits::MAX >> (Bits::BITS as usize - size);
        Ok(Self {
            edges,
            region,
            width,
            on_board,
            has_west,
            has_east,
            walls: [Wall::default(); 2],
            terminal_area: None,
        })
    }

    pub(super) fn anchor_walls(&mut self, board: Board, goals: Bits) {
        // These outside liberties can never be filled. Every initial chain
        // touching one is permanent, even at its points inside the move area.
        let outside_air = self.on_board & !self.region & !board.occupied();
        self.walls = board.0.map(|stones| {
            let permanent = self.connected(self.adjacent(outside_air) & stones, stones);
            Wall {
                stones: permanent,
                adjacent: self.adjacent(permanent),
            }
        });
        let permanent = self.walls[0].stones | self.walls[1].stones;
        let open = self.on_board & !(permanent | outside_air);
        let target_area = self.connected(goals & open, open);
        // A move in another component cannot touch a mutable target-side
        // chain. A chain spanning components through a wall is already safe.
        self.terminal_area = (self.region & open & !target_area != 0)
            .then_some(target_area | permanent);
    }

    fn terminal_key(&self, config: Config) -> (Board, Bits) {
        let area = self.terminal_area.unwrap_or(Bits::MAX);
        (Board(config.board.0.map(|stones| stones & area)), config.goals)
    }

    fn adjacent(&self, block: Bits) -> Bits {
        ((block & self.has_west) >> 1)
            | ((block & self.has_east) << 1)
            | (block >> self.width)
            | ((block << self.width) & self.on_board)
    }

    fn block(&self, p: usize, side: Bits) -> Bits {
        self.connected(1 << p, side)
    }

    fn connected(&self, mut block: Bits, side: Bits) -> Bits {
        let mut border = block;
        while border != 0 {
            border = self.adjacent(border) & side & !block;
            block |= border;
        }
        block
    }

    #[cfg(test)]
    fn place(&self, b: Board, side: Side, p: usize) -> Option<Board> {
        self.place_with_liberties(b, side, p)
            .map(|placement| placement.board)
    }

    #[cfg(test)]
    fn place_with_liberties(&self, mut b: Board, side: Side, p: usize) -> Option<Placement> {
        let bit = 1 << p;
        if bit & self.region & !b.occupied() == 0 {
            return None;
        }
        let own = side as usize;
        let opp = side.other() as usize;
        b.0[own] |= bit;
        let opponent_wall = self.walls[opp];
        let mut candidates =
            self.edges[p] & b.0[opp] & !opponent_wall.stones & !opponent_wall.adjacent;
        // All other opposing blocks keep their liberties on a valid board.
        while let Some(q) = points(candidates).next() {
            let block = self.block(q, b.0[opp] & !opponent_wall.stones);
            candidates &= !block;
            if block & opponent_wall.adjacent == 0 && self.adjacent(block) & !b.occupied() == 0 {
                b.0[opp] &= !block;
            }
        }
        self.finish_placement(b, side, p)
    }

    fn finish_placement(&self, b: Board, side: Side, p: usize) -> Option<Placement> {
        let own_wall = self.walls[side as usize];
        let local_chain = self.block(p, b.stones(side) & !own_wall.stones);
        let on_wall = local_chain & own_wall.adjacent != 0;
        let liberties = self.adjacent(local_chain) & !b.occupied();
        (on_wall || liberties != 0).then_some(Placement {
            board: b,
            local_chain,
            liberties,
            on_wall,
        })
    }

    fn has_two_sealed_pockets(&self, board: Board, target: Bits, liberties: Bits) -> bool {
        // Each pocket is bounded entirely by the target and the board edge.
        // While the target survives, filling the last liberty in either pocket
        // leaves the attackers inside it with no liberties.
        let inside = liberties | board.stones(Side::Attack);
        let mut remaining = liberties;
        let mut found = false;
        while let Some(point) = points(remaining).next() {
            let pocket = self.block(point, inside);
            remaining &= !pocket;
            if self.adjacent(pocket) & !(pocket | target) == 0 {
                if found {
                    return true;
                }
                found = true;
            }
        }
        false
    }

    // Test whether a defending chain can be captured before any other chain
    // needs to be removed. Consider the attacking blocks after filling its
    // liberties. Any block with no other liberty needs the final capture to
    // stay on the board, so at most one such block can be filled.
    fn can_fill_liberties(&self, board: Board, liberties: Bits) -> bool {
        if liberties.is_power_of_two() {
            return true;
        }
        let wall = self.walls[Side::Attack as usize];
        let attack_after = (board.stones(Side::Attack) | liberties) & !wall.stones;
        let empty_after = !board.occupied() & !liberties;
        let mut rest = liberties & !wall.adjacent;
        let mut sealed = false;
        while let Some(q) = points(rest).next() {
            let block = self.block(q, attack_after);
            rest &= !block;
            if block & wall.adjacent == 0 && self.adjacent(block) & empty_after == 0 {
                if sealed {
                    return false;
                }
                sealed = true;
            }
        }
        true
    }

    // Apply the result of the certified filling sequence. Defending chains
    // never gain stones, so they are removed whole and never split or merge.
    fn fill_liberties(&self, mut board: Board, liberties: Bits) -> Board {
        board.0[Side::Attack as usize] |= liberties;
        let empty_after = !board.occupied();
        let wall = self.walls[Side::Defense as usize];
        let mut affected =
            self.adjacent(liberties) & board.stones(Side::Defense) & !wall.stones & !wall.adjacent;
        while let Some(q) = points(affected).next() {
            let block = self.block(q, board.stones(Side::Defense) & !wall.stones);
            affected &= !block;
            if block & wall.adjacent == 0 && self.adjacent(block) & empty_after == 0 {
                board.0[Side::Defense as usize] &= !block;
            }
        }
        board
    }

    pub(super) fn validate(&self, b: Board, targets: Bits) -> Result<()> {
        let size = self.edges.len();
        if b.0[0] & b.0[1] != 0 || (size < 128 && b.occupied() >> size != 0) {
            return Err("invalid stone placement");
        }
        if targets == 0 || targets & !b.stones(Side::Defense) != 0 {
            return Err("targets must be nonempty defending stones");
        }
        for stones in b.0 {
            let mut unseen = stones;
            while let Some(q) = points(unseen).next() {
                let block = self.block(q, stones);
                unseen &= !block;
                if self.adjacent(block) & !b.occupied() == 0 {
                    return Err("initial block has no liberties");
                }
                if (block & targets).count_ones() > 1 {
                    return Err("a target block has multiple representatives");
                }
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Move {
    Pass,
    Play(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct Config {
    pub(super) board: Board,
    pub(super) turn: Side,
    pub(super) ban: Option<u8>,
    pub(super) goals: Bits,
}

struct Child {
    movement: Move,
    node: Option<u32>,
    config: Config,
    irreversible: bool,
    priority: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum CandidateOrder {
    ImmediateWin,
    CachedHint,
    TargetCapture,
    SiblingReply,
    Ordinary,
    IsolatedAtari,
    Pass,
}

fn move_slot(movement: Move) -> usize {
    match movement {
        Move::Play(point) => point,
        Move::Pass => 128,
    }
}

#[derive(Default)]
struct ReplyOrder {
    // A prior sibling can suggest a legal placement to read first.
    suggested: Option<Move>,
    // Set when this search establishes the side to move's best possible value.
    winning: Option<Move>,
}

impl ReplyOrder {
    fn record(&mut self, movement: Move) {
        if matches!(movement, Move::Play(_)) {
            self.winning = Some(movement);
        }
    }
}

struct BoardMove {
    movement: Move,
    config: Config,
    irreversible: bool,
    terminal: Option<Side>,
}

fn board_result(winner: Side) -> Value {
    match winner {
        Side::Defense => Value::Alive,
        Side::Attack => Value::Dead,
    }
}

const DEMAND_ROOT_PROVEN: &str = "on-demand root proven";
const DEMAND_COMPLETE_GRAPH: &str = "finish graph for on-demand trace";

struct DemandGuide {
    probe: finite_proof::Probe,
    work: u64,
    winner: Option<Side>,
}

struct DemandTraversal {
    rechecks: u64,
    work_at_closure: u64,
    trace: bool,
}

pub(super) struct Search<'a> {
    grid: Grid,
    remaining: u64,
    pub(super) rule_states: u64,
    pub(super) attack_states: u64,
    /* Only history-independent facts are cached. */
    end: HashMap<(Board, Bits), Option<Side>>,
    alpha_beta: bool,
    move_hints: HashMap<(Config, Resources), Move>,
    // Board points are 0–127. Store point + 1, with u8::MAX reserved for pass.
    graph_hints: Vec<[Option<NonZeroU8>; 4]>,
    entries: EntryCache,
    use_board_proofs: bool,
    on_demand: bool,
    pub(super) board_states: u64,
    board_graph: BoardGraph,
    pending_graph: Option<BoardBuilder>,
    demand_traversal: Option<DemandTraversal>,
    demand_guide: Option<DemandGuide>,
    move_order: Option<MoveOrder<'a>>,
    proof_order: Option<MoveOrder<'a>>,
}

#[derive(Default)]
struct Epoch {
    seen: HashMap<Config, Visit>,
    graph_seen: HashMap<u32, Visit>,
    // One epoch has a fixed ko phase. Track the least ancestor rank for each outcome.
    min_rank: [Option<u32>; 2],
}

impl Epoch {
    fn push(&mut self, p: Position, proof: Option<BoardProof>) -> [Option<u32>; 2] {
        let previous = self.min_rank;
        if let Some(proof) = proof {
            let min_rank = &mut self.min_rank[proof.outcome_index()];
            *min_rank = Some(min_rank.map_or(proof.distance, |rank| rank.min(proof.distance)));
        }
        if let Some(id) = p.node {
            self.graph_seen.insert(id, p.history.checkpoint());
        } else {
            self.seen.insert(p.config, p.history.checkpoint());
        }
        previous
    }

    fn pop(&mut self, p: Position, previous_min_rank: [Option<u32>; 2]) {
        if let Some(id) = p.node {
            self.graph_seen.remove(&id);
        } else {
            self.seen.remove(&p.config);
        }
        self.min_rank = previous_min_rank;
    }

    fn earlier(&self, p: Position) -> Option<&Visit> {
        match p.node {
            Some(id) => self.graph_seen.get(&id),
            None => self.seen.get(&p.config),
        }
    }

    fn accepts(&self, proof: BoardProof) -> bool {
        proof.avoids(self.min_rank[proof.outcome_index()])
    }

    fn pending_ranks<'a>(
        &'a self,
        graph: &'a BoardBuilder,
        ko: bool,
        winner: Side,
    ) -> impl Iterator<Item = u32> + 'a {
        // The graph can learn a proof after the position enters the history.
        self.graph_seen.keys().filter_map(move |&node| {
            graph.phase_proof(node as usize, ko)
                .filter(|proof| proof.winner == winner)
                .map(|proof| proof.distance)
        })
    }
}

pub const MAX_WORK: u64 = 1_000_000_000;

impl<'a> Search<'a> {
    pub(super) fn new(
        grid: Grid,
        remaining: u64,
        alpha_beta: bool,
        use_board_proofs: bool,
    ) -> Self {
        Self {
            grid,
            remaining,
            rule_states: 0,
            attack_states: 0,
            end: HashMap::new(),
            alpha_beta,
            move_hints: HashMap::new(),
            graph_hints: Vec::new(),
            entries: EntryCache::default(),
            use_board_proofs,
            on_demand: false,
            board_states: 0,
            board_graph: BoardGraph::default(),
            pending_graph: None,
            demand_traversal: None,
            demand_guide: None,
            move_order: None,
            proof_order: None,
        }
    }

    pub(super) fn configure_order(
        &mut self,
        model: Option<&'a MoveRanker>,
        minimum: usize,
        samples: usize,
    ) {
        if model.is_some() || samples != 0 {
            self.move_order = Some(MoveOrder::new(&self.grid, model, minimum, samples));
        }
    }

    pub(super) fn configure_shared_proof(&mut self, model: Option<&'a MoveRanker>, minimum: usize) {
        self.proof_order = Some(MoveOrder::new(&self.grid, model, minimum, 0));
    }

    pub(super) fn configure_on_demand(&mut self) {
        self.on_demand = true;
    }

    pub(super) fn take_order_examples(&mut self) -> OrderExamples {
        self.move_order.take().map_or_else(OrderExamples::default, MoveOrder::into_examples)
    }

    pub(super) fn prove_board_terminal(&mut self, root: Config) -> Result<Option<Value>> {
        finite_proof::prove(self, root).map(|winner| winner.map(board_result))
    }

    pub(super) fn collect_proof_costs(&mut self, root: Config, budget: u64) {
        let measured: Vec<_> = self.generate_children(root, true).filter_map(|child| {
            let Move::Play(point) = child.movement else { return None; };
            // Each candidate gets a fresh, unranked reference search with the
            // same cap. Only a completed board proof supplies a label.
            let mut reference = Search::new(self.grid.clone(), budget, true, true);
            let winner = match reference.inspect(Position::root(child.config), &Epoch::default()).ok()? {
                Inspection::Finish(Ending::Board(Value::Alive)) => Side::Defense,
                Inspection::Finish(Ending::Board(Value::Dead)) => Side::Attack,
                Inspection::Choose => reference.prepare_board_proofs(child.config, true).ok()??,
                _ => return None,
            };
            let work = reference.rule_states + reference.attack_states + reference.board_states;
            Some((point, (winner != root.turn, work)))
        }).collect();
        if let Some(ranker) = &mut self.move_order {
            ranker.record_proof_costs(Position::root(root), &measured, self.grid.region);
        }
    }

    fn charge(&mut self) -> Result<()> {
        self.remaining = self.remaining.checked_sub(1).ok_or("work limit reached")?;
        Ok(())
    }

    fn capturable(&mut self, mut board: Board, goal: usize) -> Result<bool> {
        let wall = self.grid.walls[Side::Defense as usize];
        loop {
            self.charge()?;
            self.attack_states += 1;
            if (1 << goal) & wall.stones != 0 {
                return Ok(false);
            }
            let defenders = board.stones(Side::Defense) & !wall.stones;
            let target = self.grid.block(goal, defenders);
            let liberties = self.grid.adjacent(target) & !board.occupied();
            if target & wall.adjacent != 0 || liberties & !self.grid.region != 0 {
                return Ok(false);
            }
            if self.grid.can_fill_liberties(board, liberties) {
                return Ok(true);
            }

            // In any successful attack there has to be a first chain that can
            // be captured by filling its liberties. Extra plays before the
            // first capture cannot give a sealed block a new liberty.
            let mut other = defenders & !target;
            let next_capture = loop {
                let Some(point) = points(other).next() else {
                    return Ok(false);
                };
                let block = self.grid.block(point, other);
                other &= !block;
                let liberties = self.grid.adjacent(block) & !board.occupied();
                if block & wall.adjacent == 0 && liberties & !self.grid.region == 0
                    && self.grid.can_fill_liberties(board, liberties)
                {
                    break liberties;
                }
            };
            // Taking any eligible chain preserves the other eligible captures.
            // Each added stone has a liberty in that removed chain, outside
            // the liberties of every remaining defending chain. A block it
            // joins therefore cannot become sealed. Filling the liberties of
            // another chain never occupies those freed intersections.
            board = self.grid.fill_liberties(board, next_capture);
            if board.stones(Side::Defense) & (1 << goal) == 0 {
                return Ok(true);
            }
        }
    }

    fn board_end(&mut self, c: Config, cache_life: bool) -> Result<Option<Side>> {
        // Enclosure checks the full board, including capturable attackers
        // outside the target's area. Only the life test can use a local key.
        if c.goals == 0
            || self.grid.enclosed_dead(c.board)
            || self.grid.has_closed_eyeless_target(c.board, c.goals)
        {
            return Ok(Some(Side::Attack));
        }
        let key = self.grid.terminal_key(c);
        if cache_life {
            if let Some(&value) = self.end.get(&key) {
                return Ok(value);
            }
        }
        let alive = self.evaluate_board_life(key.0, key.1)?;
        if cache_life {
            self.end.insert(key, alive);
        }
        Ok(alive)
    }

    fn evaluate_board_life(&mut self, board: Board, goals: Bits) -> Result<Option<Side>> {
        for goal in points(goals) {
            if !self.capturable(board, goal)? {
                return Ok(Some(Side::Defense));
            }
        }
        Ok(None)
    }

    fn inspect(&mut self, p: Position, epoch: &Epoch) -> Result<Inspection> {
        self.charge()?;
        self.rule_states += 1;
        let winner = match p.node {
            Some(id) => match &self.pending_graph {
                // Expansion already recorded this board as nonterminal. Only
                // terminal discoveries can change the pending root proof.
                Some(graph) if graph.expanded_nonterminal(id as usize) => None,
                Some(_) => self.with_pending_graph(|search, graph| {
                    let winner = graph.terminal(search, id as usize)?;
                    if let Some(winner) = winner {
                        graph.prove_terminal(id as usize, winner);
                        if search.demand_traversal.is_some() && graph.root_winner().is_some() {
                            return Err(DEMAND_ROOT_PROVEN);
                        }
                    }
                    Ok(winner)
                })?,
                None => self.board_graph.nodes[id as usize].terminal(),
            },
            None => self.board_end(p.config, true)?,
        };
        if let Some(winner) = winner {
            return Ok(Inspection::Finish(Ending::Board(board_result(winner))));
        }
        Ok(match epoch.earlier(p) {
            Some(&before) => p.revisit(before),
            None => Inspection::Choose,
        })
    }

    fn with_pending_graph<T>(
        &mut self,
        read: impl FnOnce(&mut Self, &mut BoardBuilder) -> Result<T>,
    ) -> Result<T> {
        let mut graph = self.pending_graph.take().expect("on-demand board graph");
        let result = read(self, &mut graph);
        self.pending_graph = Some(graph);
        result
    }

    fn advance_demand_guide(&mut self, graph: &mut BoardBuilder) -> Result<()> {
        let Some(mut guide) = self.demand_guide.take() else {
            return Ok(());
        };
        let result = if graph.root_winner().is_none()
            && guide.work <= self.board_states + self.attack_states
        {
            let mut order = self.proof_order.take();
            let before = self.remaining;
            let outcome = guide.probe.advance(self, graph, order.as_mut());
            self.proof_order = order;
            guide.work += (before - self.remaining).max(1);
            outcome.map(|winner| guide.winner = winner)
        } else {
            Ok(())
        };
        self.demand_guide = Some(guide);
        result
    }

    fn demand_winner(&self, graph: &BoardBuilder) -> Option<Side> {
        graph.root_winner().or_else(|| self.demand_guide.as_ref().and_then(|guide| guide.winner))
    }

    fn ensure_demand_edges(&mut self, id: usize) -> Result<()> {
        let Some(graph) = self.pending_graph.as_ref() else {
            return Ok(());
        };
        if !graph.nodes[id].expanded() {
            return self.with_pending_graph(|search, graph| {
                graph.expand(search, id)?;
                search.advance_demand_guide(graph)?;
                if search.demand_traversal.is_some() && search.demand_winner(graph).is_some() {
                    return Err(DEMAND_ROOT_PROVEN);
                }
                Ok(())
            });
        }
        if let Some(traversal) = &mut self.demand_traversal {
            if !graph.region_closed(id) {
                traversal.rechecks += 1;
                // When rechecks outpace new expansions, complete just this
                // region and resume the exact search at the same position.
                if traversal.rechecks > self.board_states - traversal.work_at_closure {
                    if traversal.trace {
                        return Err(DEMAND_COMPLETE_GRAPH);
                    }
                    if self.with_pending_graph(|search, graph| graph.complete_region(search, id))?.is_some() {
                        return Err(DEMAND_ROOT_PROVEN);
                    }
                    self.demand_traversal = Some(DemandTraversal {
                        rechecks: 0,
                        work_at_closure: self.board_states,
                        trace: false,
                    });
                }
            }
        }
        Ok(())
    }

    fn children(&mut self, p: Position) -> Result<Vec<Child>> {
        let c = p.config;
        let ko_enabled = p.resources.ko;
        let Some(id) = p.node.map(|id| id as usize) else {
            return Ok(self
                .generate_children(c, ko_enabled)
                .map(|child| {
                    let winner = child.terminal.or_else(|| {
                        self.end.get(&self.grid.terminal_key(child.config)).copied().flatten()
                    });
                    Child {
                        movement: child.movement,
                        node: None,
                        config: child.config,
                        irreversible: child.irreversible,
                        priority: Self::move_priority(c, child.config, winner),
                    }
                })
                .collect());
        };
        self.ensure_demand_edges(id)?;
        let (edges, pending) = if let Some(graph) = &self.pending_graph {
            (&graph.edges[graph.nodes[id].edges()], Some(graph))
        } else {
            (&self.board_graph.edges[self.board_graph.nodes[id].edges()], None)
        };
        Ok(edges
            .iter()
            .filter_map(|edge| {
                if !ko_enabled && edge.requires_ko(c.ban) {
                    return None;
                }
                let (config, winner) = if let Some(graph) = pending {
                    let child = &graph.nodes[edge.child() as usize];
                    (graph.config(edge.child() as usize), child.terminal())
                } else {
                    let child = &self.board_graph.nodes[edge.child() as usize];
                    (child.state.config(&self.board_graph.layouts), child.terminal())
                };
                Some(Child {
                    movement: edge.movement(),
                    node: Some(edge.child()),
                    config,
                    irreversible: edge.irreversible(),
                    priority: Self::move_priority(c, config, winner),
                })
            })
            .collect())
    }

    fn move_priority(parent: Config, child: Config, winner: Option<Side>) -> u8 {
        if winner == Some(parent.turn) || (child.goals == 0 && parent.turn == Side::Attack) {
            0
        } else if parent.goals != child.goals {
            2
        } else {
            3
        }
    }

    fn generate_children(&self, c: Config, ko_enabled: bool) -> impl Iterator<Item = BoardMove> + '_ {
        let turn = c.turn.other();
        // All candidate plays start from the same board. Different opposing
        // chains do not share edges, so one capture cannot open a liberty
        // for a different opposing chain.
        let mut captures = OpponentCaptures::default();
        let plays = points(self.grid.region & !c.board.occupied()).filter_map(move |q| {
            if !ko_enabled && c.ban == Some(q as u8) {
                return None;
            }
            let captured = captures.at(&self.grid, c.board, turn, q);
            let mut after = c.board;
            after.0[c.turn as usize] |= 1 << q;
            after.0[turn as usize] &= !captured;
            let Placement {
                board,
                local_chain: block,
                liberties,
                on_wall,
            } = self.grid.finish_placement(after, c.turn, q)?;
            // A restoring play removes only the newly placed stone. It must
            // stand alone with the captured point as its sole liberty. Other
            // friendly chains keep an old liberty because they did not join it.
            let ban = (!on_wall && block.is_power_of_two()
                && captured.is_power_of_two()
                && liberties == captured
                && captured & self.grid.region != 0)
                .then(|| captured.trailing_zeros() as u8);
            let goals = c.goals & board.stones(Side::Defense);
            let external_liberty = on_wall || liberties & !self.grid.region != 0;
            let joins_goal = c.turn == Side::Defense && block & goals != 0;
            let terminal = if goals == 0 {
                Some(Side::Attack)
            } else if joins_goal
                && (external_liberty
                    || !liberties.is_power_of_two()
                        && ((liberties & !self.grid.adjacent(self.grid.on_board & !block)).count_ones() >= 2
                            || self.grid.has_two_sealed_pockets(board, block, liberties)))
            {
                // An outside liberty or two sealed pockets keep the target alive.
                Some(Side::Defense)
            } else {
                None
            };
            Some(BoardMove {
                movement: Move::Play(q),
                config: Config {
                    board,
                    turn,
                    ban,
                    goals,
                },
                // A stone added to a goal's chain or to a chain with outside
                // stones can only leave with that chain. Lost goals and
                // captured outside stones cannot return to the configuration.
                irreversible: external_liberty
                    || goals != c.goals
                    || joins_goal
                    || (captured | block) & !self.grid.region != 0,
                terminal,
            })
        });
        plays.chain(std::iter::once(BoardMove {
            movement: Move::Pass,
            config: Config {
                turn,
                ban: None,
                ..c
            },
            irreversible: false,
            terminal: None,
        }))
    }

    fn prepare_board_proofs(&mut self, root: Config, value_only: bool) -> Result<Option<Side>> {
        let mut graph = if let Some(mut graph) = self.pending_graph.take() {
            graph.stop_phase_proofs();
            graph
        } else {
            BoardBuilder::new(self, root, value_only)?
        };
        let mut guide = if value_only { self.proof_order.take() } else { None };
        let mut probe = guide.as_ref().map(|_| finite_proof::Probe::new(root.turn));
        let (mut proof_work, mut breadth_work) = (0, 0);
        while let Some(next) = graph.fifo_next() {
            let before = self.remaining;
            // Wider roots leave proportionally more work to breadth-first
            // coverage. Both schedules use the same actual remaining budget.
            let root_choices = u64::from(graph.nodes[0].legal_count(true).max(1));
            if let Some(probe) = probe.as_mut().filter(|_| proof_work <= breadth_work / root_choices) {
                if let Some(winner) = probe.advance(self, &mut graph, guide.as_mut())? {
                    return Ok(Some(winner));
                }
                // A cached answer uses no evaluation budget but still yields
                // time to breadth-first expansion under the shared schedule.
                proof_work += (before - self.remaining).max(1);
            } else {
                match graph.expand(self, next) {
                    Err("work limit reached") if !value_only => {
                        // A partial graph can already prove a value for this trace request.
                        return graph.root_board_proof().map(Some).ok_or("work limit reached");
                    }
                    other => other?,
                }
                breadth_work += before - self.remaining;
            }
            if let Some(winner) = graph.root_winner().filter(|_| value_only) {
                return Ok(Some(winner));
            }
        }
        drop(probe);
        drop(guide);
        self.end = HashMap::new();
        self.board_graph = graph.finish();
        self.graph_hints.resize(self.board_graph.nodes.len(), [None; 4]);
        Ok(None)
    }

    fn hint(&self, p: Position) -> Option<Move> {
        if let Some(node) = p.node {
            let phase = p.resources.index();
            let byte = self.graph_hints.get(node as usize)?[phase]?.get();
            Some(if byte == u8::MAX {
                Move::Pass
            } else {
                Move::Play(usize::from(byte - 1))
            })
        } else {
            self.move_hints.get(&(p.config, p.resources)).copied()
        }
    }

    fn save_hint(&mut self, p: Position, m: Move) {
        if let Some(node) = p.node {
            let phase = p.resources.index();
            let byte = match m {
                Move::Pass => u8::MAX,
                Move::Play(q) => (q as u8) + 1,
            };
            if self.graph_hints.len() <= node as usize {
                self.graph_hints.resize(node as usize + 1, [None; 4]);
            }
            self.graph_hints[node as usize][phase] = NonZeroU8::new(byte);
        } else {
            self.move_hints.insert((p.config, p.resources), m);
        }
    }

    fn proof(&self, p: Position) -> Option<BoardProof> {
        if self.pending_graph.is_some() {
            return None;
        }
        self.board_graph.proof(p.node? as usize, p.resources.ko)
    }

    fn has_complete_graph(&self, p: Position) -> bool {
        p.node.is_some() && self.pending_graph.is_none()
    }

    fn accepted_proof(&self, p: Position, epoch: &Epoch) -> Option<BoardProof> {
        if let Some(graph) = &self.pending_graph {
            let proof = graph.phase_proof(p.node? as usize, p.resources.ko)?;
            return epoch.pending_ranks(graph, p.resources.ko, proof.winner)
                .all(|rank| proof.avoids(Some(rank)))
                .then_some(proof);
        }
        self.proof(p).filter(|&proof| epoch.accepts(proof))
    }

    // Use the same history check for both sides' proofs. Proven losses can
    // supply a child value without recursively entering the child.
    fn prove_children(
        &self,
        p: Position,
        epoch: &Epoch,
        children: &[Child],
        losses: &mut [bool; 129],
    ) -> Option<Move> {
        let mover = p.config.turn;
        let phase = p.resources.index();
        let graph = self.pending_graph.as_ref();
        let mut least_ancestor_ranks = [None; 2];
        for child in children {
            let Some(node) = child.node else { continue };
            if child.irreversible && self.entries.winner(node, phase) == Some(mover) {
                return Some(child.movement);
            }
            let proof = match graph {
                Some(graph) => graph.phase_proof(node as usize, p.resources.ko),
                None => self.board_graph.proof(node as usize, p.resources.ko),
            };
            let Some(proof) = proof else { continue };
            if !child.irreversible && proof.distance != 0 {
                // Adjudicate a revisit before using a nonterminal proof.
                if epoch.graph_seen.contains_key(&node) {
                    continue;
                }
                let index = proof.outcome_index();
                let rank = least_ancestor_ranks[index].get_or_insert_with(|| {
                    if let Some(graph) = graph {
                        epoch.pending_ranks(graph, p.resources.ko, proof.winner).min()
                    } else {
                        epoch.min_rank[index]
                    }
                });
                if !proof.avoids(*rank) {
                    continue;
                }
            }
            if proof.winner == mover {
                return Some(child.movement);
            }
            // Keep the entry cache lookup and bound updates on exits.
            if !child.irreversible {
                losses[move_slot(child.movement)] = true;
            }
        }
        None
    }

    fn child_value(
        &mut self,
        child: Position,
        irreversible: bool,
        epoch: &mut Epoch,
        replies: &mut ReplyOrder,
        alpha: Option<Value>,
        beta: Option<Value>,
    ) -> Result<Value> {
        if irreversible {
            // Past configurations cannot recur after a component exit or a
            // permanent board change. Keep the resource history at the new entry.
            self.entry_value(child, replies, alpha, beta)
        } else {
            self.value(child, epoch, replies, alpha, beta)
        }
    }

    // Only called when prior positions cannot trigger a revisit, after a
    // resource deactivation or a placement that made the prior boards unreachable.
    fn entry_value(
        &mut self,
        p: Position,
        replies: &mut ReplyOrder,
        alpha: Option<Value>,
        beta: Option<Value>,
    ) -> Result<Value> {
        if !self.alpha_beta {
            return self.value(p, &mut Epoch::default(), replies, alpha, beta);
        }
        if let Some(value) = self.entries.reuse(p, alpha, beta) {
            return Ok(value);
        }
        let value = self.value(p, &mut Epoch::default(), replies, alpha, beta)?;
        self.entries.record(p, value, alpha, beta);
        Ok(value)
    }

    fn candidate_order(
        &self,
        config: Config,
        child: &Child,
        hint: Option<Move>,
        reply: Option<Move>,
    ) -> CandidateOrder {
        let movement = child.movement;
        if child.priority == 0 {
            return CandidateOrder::ImmediateWin;
        }
        if hint == Some(movement) {
            return CandidateOrder::CachedHint;
        }
        if child.priority == 2 {
            return CandidateOrder::TargetCapture;
        }
        if reply == Some(movement) {
            return CandidateOrder::SiblingReply;
        }
        let Move::Play(point) = movement else { return CandidateOrder::Pass };
        if config.turn == Side::Defense {
            let neighbors = self.grid.edges[point];
            if neighbors & config.board.stones(Side::Defense) == 0
                && (neighbors & !child.config.board.occupied()).is_power_of_two()
            {
                return CandidateOrder::IsolatedAtari;
            }
        }
        CandidateOrder::Ordinary
    }

    fn value(
        &mut self,
        p: Position,
        epoch: &mut Epoch,
        replies: &mut ReplyOrder,
        mut alpha: Option<Value>,
        mut beta: Option<Value>,
    ) -> Result<Value> {
        let suggested_reply = replies.suggested.take();
        match self.inspect(p, epoch)? {
            Inspection::Finish(end) => return Ok(end.value()),
            Inspection::Retire(u) => return self.entry_value(u, replies, alpha, beta),
            Inspection::Choose => {}
        }
        let proof = self.proof(p);
        // When both resources are off, every repetition is Alive. Outside
        // the Dead attractor, the defender can keep the play outside it until
        // either board life or repetition. A Dead proof still checks history.
        if self.has_complete_graph(p)
            && !p.resources.pass
            && !p.resources.ko
            && proof.is_none_or(|p| p.winner == Side::Defense)
        {
            return Ok(Value::Alive);
        }
        if let Some(proof) = self.accepted_proof(p, epoch) {
            return Ok(board_result(proof.winner));
        }
        let maximize = p.config.turn == Side::Defense;
        let mut best = if maximize { Value::Dead } else { Value::Alive };
        let previous_min_rank = epoch.push(p, proof);
        let result = (|| {
            let mut children = self.children(p)?;
            let mut losses = [false; 129];
            if self.alpha_beta {
                if let Some(movement) = self.prove_children(p, epoch, &children, &mut losses) {
                    self.save_hint(p, movement);
                    replies.record(movement);
                    return Ok(board_result(p.config.turn));
                }
            }
            let hint = self.hint(p);
            let mut priorities = [CandidateOrder::Ordinary; 129];
            for child in &children {
                priorities[move_slot(child.movement)] =
                    self.candidate_order(p.config, child, hint, suggested_reply);
            }
            let tier = |child: &Child| priorities[move_slot(child.movement)];
            children.sort_by_key(tier);
            let rank_from = self.move_order.as_ref().filter(|order| order.ranks_moves())
                .and_then(|_| children.iter().position(|child| tier(child) == CandidateOrder::Ordinary));
            let mut best_move = None;
            let mut sibling_reply = None;
            for index in 0..children.len() {
                // A terminal move, cached hint or capture may already cut off.
                if rank_from == Some(index) {
                    let end = index + children[index..].iter()
                        .take_while(|child| tier(child) == CandidateOrder::Ordinary).count();
                    self.move_order.as_mut().unwrap().rank(p, &mut children[index..end], self.grid.region);
                }
                let child = &children[index];
                let m = child.movement;
                let mut child_replies = ReplyOrder { suggested: sibling_reply, winning: None };
                let val = if losses[move_slot(m)] {
                    board_result(p.config.turn.other())
                } else {
                    self.child_value(
                        p.child(child), child.irreversible, epoch, &mut child_replies, alpha, beta,
                    )?
                };
                // Re-evaluate the suggestion with the successor's own history.
                sibling_reply = child_replies.winning.or(sibling_reply);
                if best_move.is_none() || (maximize && val > best) || (!maximize && val < best) {
                    best_move = Some(m);
                }
                if maximize {
                    best = best.max(val);
                    alpha = Some(alpha.map_or(best, |bound| bound.max(best)));
                } else {
                    best = best.min(val);
                    beta = Some(beta.map_or(best, |bound| bound.min(best)));
                }
                if self.alpha_beta
                    && (matches!((alpha, beta), (Some(lo), Some(hi)) if lo >= hi)
                        || (maximize && best == Value::Alive)
                        || (!maximize && best == Value::Dead))
                {
                    if let Some(order) = &mut self.move_order {
                        order.record(p, &children[..=index], self.grid.region, hint, suggested_reply);
                    }
                    if best == board_result(p.config.turn) {
                        replies.record(m);
                    }
                    break;
                }
            }
            if let Some(m) = best_move {
                // The search result may be a bound and depends on the history.
                // Reuse only the move, as an ordering hint for another visit.
                self.save_hint(p, m);
            }
            Ok(best)
        })();
        epoch.pop(p, previous_min_rank);
        result
    }

    fn principal_line(&mut self, mut p: Position, target: Value) -> Result<Line> {
        let winner = match target {
            Value::Alive => Some(Side::Defense),
            Value::Dead => Some(Side::Attack),
            Value::Ko(_) => None,
        };
        let mut finish = if let Some(winner) = winner {
            let mut search = FinishSearch::new(winner);
            let distance = search.distance(self, p)?;
            Some((search, distance))
        } else {
            None
        };
        let mut epoch = Epoch::default();
        let mut steps = Vec::new();
        let mut deactivations = Vec::new();
        loop {
            match self.inspect(p, &epoch)? {
                Inspection::Finish(end) => {
                    assert_eq!(end.value(), target);
                    debug_assert!(finish.as_ref().is_none_or(|(_, distance)| *distance == 0));
                    return Ok(Line { steps, deactivations, end });
                }
                Inspection::Retire(next) => {
                    deactivations.push((p.history.ply, p.resources.pass));
                    p = next;
                    epoch = Epoch::default();
                }
                Inspection::Choose => {
                    epoch.push(p, self.proof(p));
                    let mut chosen = None;
                    for successor in self.children(p)? {
                        let child = p.child(&successor);
                        let matches = match &mut finish {
                            Some((search, distance)) => {
                                search.follows(self, p, &successor, &mut epoch, *distance)?
                            }
                            None => self.child_value(
                                child, successor.irreversible, &mut epoch,
                                &mut ReplyOrder::default(), None, None,
                            )? == target,
                        };
                        if matches {
                            if successor.irreversible {
                                epoch = Epoch::default();
                            }
                            steps.push(Step::new(p, successor.movement, child));
                            if let Some((_, distance)) = &mut finish {
                                *distance -= 1;
                            }
                            chosen = Some(child);
                            break;
                        }
                    }
                    p = chosen.expect("the minimax value has an attaining move");
                }
            }
        }
    }

    fn initial_values(&mut self, p: Position, value: Value) -> Result<Vec<(Move, Value)>> {
        let mut epoch = Epoch::default();
        epoch.push(p, self.proof(p));
        // If the side to move has the worst possible result, every legal move
        // has that same result.
        let forced = matches!((p.config.turn, value),
            (Side::Attack, Value::Alive) | (Side::Defense, Value::Dead));
        self.children(p)?.into_iter().map(|successor| {
            let value = if forced {
                value
            } else {
                self.child_value(
                    p.child(&successor), successor.irreversible, &mut epoch,
                    &mut ReplyOrder::default(), None, None,
                )?
            };
            Ok((successor.movement, value))
        }).collect()
    }

    pub(super) fn solve(&mut self, root: Config, trace: bool) -> Result<Output> {
        // MAX_WORK bounds the number of placements on a line and keeps the
        // moments and exact rational comparisons within i128.
        let mut p = Position::root(root);
        if let Inspection::Finish(end) = self.inspect(p, &Epoch::default())? {
            return Ok(Output {
                value: end.value(),
                initial: Vec::new(),
                line: trace.then(|| Line {
                    steps: Vec::new(),
                    deactivations: Vec::new(),
                    end,
                }),
            });
        }
        if !self.use_board_proofs {
            return self.complete(p, trace);
        }

        if self.on_demand {
            let mut graph = BoardBuilder::new(self, root, !trace)?;
            graph.enable_phase_proofs();
            self.pending_graph = Some(graph);
            p.node = Some(0);
            self.demand_traversal = Some(DemandTraversal { rechecks: 0, work_at_closure: 0, trace });
            self.demand_guide = self.proof_order.as_ref().map(|_| DemandGuide {
                probe: finite_proof::Probe::new(root.turn), work: 0, winner: None,
            });
            let value = self.value(p, &mut Epoch::default(), &mut ReplyOrder::default(), None, None);
            self.demand_traversal = None;
            match value {
                Err(DEMAND_COMPLETE_GRAPH) => {}
                Err(DEMAND_ROOT_PROVEN) => {
                    let graph = self.pending_graph.as_ref().expect("on-demand graph");
                    let winner = self.demand_winner(graph).expect("on-demand root proof");
                    self.demand_guide = None;
                    return self.report_value(p, board_result(winner), trace);
                }
                value => {
                    self.demand_guide = None;
                    return self.report_value(p, value?, trace);
                }
            }
        }

        if let Some(winner) = self.prepare_board_proofs(root, !trace)? {
            return Ok(Output::value_only(board_result(winner)));
        }
        p.node = Some(0);
        self.complete(p, trace)
    }

    fn complete(&mut self, p: Position, trace: bool) -> Result<Output> {
        let value = self.value(p, &mut Epoch::default(), &mut ReplyOrder::default(), None, None)?;
        self.report_value(p, value, trace)
    }

    fn report_value(&mut self, p: Position, value: Value, trace: bool) -> Result<Output> {
        let mut output = Output::value_only(value);
        if trace {
            output.line = optional_work(self.principal_line(p, value))?;
            output.initial = optional_work(self.initial_values(p, value))?.unwrap_or_default();
        }
        Ok(output)
    }
}

pub(super) struct Output {
    pub(super) value: Value,
    pub(super) initial: Vec<(Move, Value)>,
    pub(super) line: Option<Line>,
}

impl Output {
    fn value_only(value: Value) -> Self {
        Self { value, initial: Vec::new(), line: None }
    }
}

pub(super) struct Line {
    pub(super) steps: Vec<Step>,
    pub(super) deactivations: Vec<(usize, bool)>,
    pub(super) end: Ending,
}

pub(super) struct Step {
    pub(super) movement: Move,
    pub(super) paid_ko: bool,
    pub(super) board: Board,
    pub(super) goals: Bits,
}

impl Step {
    fn new(p: Position, movement: Move, child: Position) -> Self {
        let paid_ko = matches!(movement, Move::Play(q) if p.config.ban == Some(q as u8));
        Self {
            movement,
            paid_ko,
            board: child.config.board,
            goals: child.config.goals,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::{board_graph::BoardNode, history::History};

    #[test]
    fn an_isolated_defensive_atari_stays_ahead_of_pass_and_behind_other_plays() {
        let grid = Grid::new(3, 3, (1 << 9) - 1).unwrap();
        let search = Search::new(grid, 100, true, true);
        let config = Config {
            board: Board([(1 << 1) | (1 << 3) | (1 << 5), 1 << 8]),
            turn: Side::Defense,
            ban: None,
            goals: 1 << 8,
        };
        let order = |movement, reply| {
            let child = search.generate_children(config, true)
                .find(|child| child.movement == movement)
                .expect("the move is legal");
            let child = Child {
                movement,
                node: None,
                config: child.config,
                irreversible: child.irreversible,
                priority: Search::move_priority(config, child.config, child.terminal),
            };
            search.candidate_order(config, &child, None, reply)
        };

        let atari = Move::Play(4);
        assert_eq!(order(atari, None), CandidateOrder::IsolatedAtari);
        assert_eq!(order(Move::Play(7), None), CandidateOrder::Ordinary);
        assert!(order(atari, None) < order(Move::Pass, None));
        assert_eq!(order(atari, Some(atari)), CandidateOrder::SiblingReply);
    }

    #[test]
    fn ko_shape_matches_replaying_the_capture_on_small_boards() {
        let mut ko_count = 0;
        for layout in 0..3u32.pow(9) {
            let mut position = layout;
            let mut board = Board([0; 2]);
            for q in 0..9 {
                let cell = position % 3;
                position /= 3;
                if cell != 0 {
                    board.0[cell as usize - 1] |= 1 << q;
                }
            }
            let Some(goal) = points(board.stones(Side::Defense)).next() else {
                continue;
            };
            let domain = (layout.wrapping_mul(1_664_525) ^ (layout >> 3)) as Bits & 511;
            for region in [511, domain] {
                let grid = Grid::new(3, 3, region).unwrap();
                if grid.validate(board, 1 << goal).is_err() {
                    continue;
                }
                let mut reference = Search::new(grid.clone(), 100, true, true);
                let mut anchored = grid;
                anchored.anchor_walls(board, 1 << goal);
                let search = Search::new(anchored, 100, true, true);
                for turn in [Side::Attack, Side::Defense] {
                    let c = Config { board, turn, ban: None, goals: 1 << goal };
                    let expected: Vec<_> = reference.generate_children(c, true).collect();
                    let observed: Vec<_> = search.generate_children(c, true).collect();
                    assert_eq!(expected.len(), observed.len());
                    for (child, original) in observed.into_iter().zip(expected) {
                        assert_eq!(child.movement, original.movement);
                        assert_eq!(child.config, original.config);
                        assert_eq!(child.irreversible, original.irreversible);
                        if let Some(winner) = child.terminal {
                            assert_eq!(reference.board_end(child.config, false), Ok(Some(winner)));
                        }
                        let captured = board.stones(turn.other()) & !child.config.board.stones(turn.other());
                        let restored = points(captured)
                            .find(|&r| reference.grid.place(child.config.board, turn.other(), r) == Some(board));
                        assert_eq!(child.config.ban, restored.map(|r| r as u8));
                        ko_count += usize::from(restored.is_some());
                    }
                }
            }
        }
        assert!(ko_count > 0);
    }

    #[test]
    fn one_liberty_can_capture_two_distinct_opposing_chains() {
        let grid = Grid::new(5, 3, 0x7fff).unwrap();
        let root = Config {
            board: Board([
                (1 << 1) | (1 << 3) | (1 << 5) | (1 << 9) | (1 << 11) | (1 << 13),
                (1 << 6) | (1 << 8),
            ]),
            turn: Side::Attack,
            goals: (1 << 6) | (1 << 8),
            ban: None,
        };
        grid.validate(root.board, root.goals).unwrap();
        let expected = grid.place(root.board, root.turn, 7).unwrap();
        let search = Search::new(grid, 1_000, true, true);
        let child = search
            .generate_children(root, true)
            .find(|child| child.movement == Move::Play(7))
            .unwrap();
        assert_eq!(child.config.board, expected);
        assert_eq!(child.config.goals, 0);
        assert_eq!(child.config.ban, None);
        assert_eq!(child.terminal, Some(Side::Attack));
    }

    #[test]
    fn an_outside_liberty_proves_life_for_the_connected_target() {
        let grid = Grid::new(5, 1, 0b0_1010).unwrap();
        let mut search = Search::new(grid, 100, true, true);
        let root = Config {
            board: Board([0, 1]),
            turn: Side::Defense,
            ban: None,
            goals: 1,
        };
        let children: Vec<_> = search.generate_children(root, true).collect();
        assert_eq!(children[0].movement, Move::Play(1));
        assert_eq!(children[0].terminal, Some(Side::Defense));
        assert_eq!(search.board_end(children[0].config, false).unwrap(), Some(Side::Defense));
        assert_eq!(children[1].movement, Move::Play(3));
        assert!(children[1].irreversible);
        assert!(children[1].terminal.is_none());
    }

    #[test]
    fn extending_the_target_chain_is_irreversible_without_proving_life() {
        let search = Search::new(Grid::new(4, 2, 0xff).unwrap(), 100, true, true);
        let root = Config {
            board: Board([0, 1]),
            turn: Side::Defense,
            ban: None,
            goals: 1,
        };
        let children: Vec<_> = search.generate_children(root, true).collect();
        let attached = children.iter().find(|child| child.movement == Move::Play(1)).unwrap();
        assert_eq!(attached.config.goals, root.goals);
        assert_eq!(attached.terminal, None);
        assert!(attached.irreversible);
        let separate = children.iter().find(|child| child.movement == Move::Play(3)).unwrap();
        assert!(!separate.irreversible);
    }

    #[test]
    fn capturing_an_outside_stone_is_an_irreversible_change() {
        let search = Search::new(Grid::new(3, 2, 0b11_0110).unwrap(), 100, true, true);
        let root = Config {
            board: Board([1 << 3, (1 << 5) | 1]),
            turn: Side::Attack,
            ban: None,
            goals: 1 << 5,
        };
        let capture = search
            .generate_children(root, true)
            .find(|child| child.movement == Move::Play(1))
            .unwrap();
        assert_eq!(capture.config.board.stones(Side::Defense), root.goals);
        assert_eq!(capture.config.goals, root.goals);
        assert!(capture.irreversible);
    }

    #[test]
    fn an_upper_bound_of_dead_is_an_exact_cached_value() {
        let mut search = Search::new(Grid::new(2, 2, 15).unwrap(), 100, true, true);
        let config = Config {
            board: Board([0, 0]),
            turn: Side::Defense,
            ban: None,
            goals: 0,
        };
        search.pending_graph = Some(BoardBuilder::new(&mut search, config, true).unwrap());
        let p = Position { node: Some(0), ..Position::root(config) };
        let mut replies = ReplyOrder::default();
        assert_eq!(search.entry_value(p, &mut replies, Some(Value::Dead), None), Ok(Value::Dead));
        let evaluated = search.rule_states;
        assert_eq!(search.entry_value(p, &mut ReplyOrder::default(), None, None), Ok(Value::Dead));
        assert_eq!(search.rule_states, evaluated);
        assert_eq!(search.entries.winner(0, p.resources.index()), Some(Side::Attack));
    }

    #[test]
    fn a_permanent_wall_separates_board_terminal_facts_but_keeps_moves() {
        let wall = (0..5).fold(0, |stones, y| stones | (1 << (y * 5 + 2)));
        let root = Config {
            board: Board([wall, 1]),
            turn: Side::Attack,
            goals: 1,
            ban: None,
        };
        let grid = Grid::new(5, 5, ((1 << 25) - 1) & !(1 << 3)).unwrap();
        let mut reference = Search::new(grid.clone(), 100, true, true);
        let mut anchored = grid;
        anchored.anchor_walls(root.board, root.goals);
        assert_eq!(anchored.walls[Side::Attack as usize].stones, wall);
        let mut search = Search::new(anchored, 100, true, true);
        let remote = search
            .generate_children(root, true)
            .find(|child| child.movement == Move::Play(4))
            .unwrap()
            .config;
        assert_ne!(root.board, remote.board);
        let terminal = search.board_end(root, true).unwrap();
        let attack_states = search.attack_states;
        assert_eq!(search.board_end(remote, true), Ok(terminal));
        assert_eq!(search.attack_states, attack_states);
        assert_eq!(reference.board_end(root, true), Ok(terminal));
        assert_eq!(reference.board_end(remote, true), Ok(terminal));
        assert!(reference.attack_states > attack_states);
    }

    #[test]
    fn shifted_neighbors_match_point_adjacency_on_rectangles() {
        for width in 1..=26 {
            for height in 1..=26 {
                if width * height > 128 {
                    continue;
                }
                let grid = Grid::new(width, height, 0).unwrap();
                for (index, &neighbors) in grid.edges.iter().enumerate() {
                    assert_eq!(
                        grid.adjacent(1 << index),
                        neighbors,
                        "{width}x{height} at {index}"
                    );
                }
            }
        }
    }

    #[test]
    fn can_capture_a_chain_after_removing_another_chain_first() {
        let grid = Grid::new(4, 4, 0xffff).unwrap();
        let board = Board([27136, 1460]);
        let target = 2;
        grid.validate(board, 1 << target).unwrap();
        let chain = grid.block(target, board.stones(Side::Defense));
        let liberties = grid.adjacent(chain) & !board.occupied();
        assert!(!grid.can_fill_liberties(board, liberties));
        let mut search = Search::new(grid, 100, true, true);
        assert!(search.capturable(board, target).unwrap());
        assert!(search.attack_states > 1);
    }

    #[test]
    fn board_proof_checks_the_rank_and_ko_phase_of_prior_configurations() {
        let grid = Grid::new(3, 1, 0b111).unwrap();
        let mut search = Search::new(grid, 10, true, true);
        let config = Config {
            board: Board([0b001, 0b010]),
            turn: Side::Attack,
            ban: None,
            goals: 0b010,
        };
        let prior = Config {
            turn: Side::Defense,
            ..config
        };
        let p = Position {
            config,
            node: None,
            resources: Resources {
                pass: true,
                ko: true,
            },
            history: History::default(),
        };
        let proof = BoardProof {
            winner: Side::Attack,
            distance: 2,
        };
        let prior_proof = BoardProof {
            distance: 1,
            ..proof
        };
        search.board_graph.layouts.push(prior.layout());
        search.board_graph.nodes.push(BoardNode::new(prior, 0));
        search.board_graph.proofs = [vec![None], vec![Some(prior_proof)]];
        let mut epoch = Epoch::default();
        let prior_on = Position {
            config: prior,
            node: Some(0),
            ..p
        };
        assert!(epoch.accepts(proof));
        let previous = epoch.push(prior_on, search.proof(prior_on));
        assert!(!epoch.accepts(proof));
        assert!(epoch.accepts(BoardProof {
            winner: Side::Defense,
            ..proof
        }));
        assert!(epoch.accepts(prior_proof));
        epoch.pop(prior_on, previous);
        assert!(epoch.accepts(proof));
        assert!(epoch.earlier(prior_on).is_none());

        let prior_off = Position {
            resources: Resources {
                ko: false,
                ..p.resources
            },
            ..prior_on
        };
        let mut after_retirement = Epoch::default();
        after_retirement.push(prior_off, search.proof(prior_off));
        assert!(after_retirement.accepts(proof));
    }

    #[test]
    fn a_winning_move_cut_preserves_the_root_choices_and_trace() {
        let grid = Grid::new(3, 3, 0b111_111_111).unwrap();
        let root = Config {
            board: Board([(1 << 1) | (1 << 3) | (1 << 5), 1 << 4]),
            turn: Side::Defense,
            goals: 1 << 4,
            ban: None,
        };
        let expected = Search::new(grid.clone(), 2_000_000, true, false)
            .solve(root, true)
            .unwrap();
        let value = Search::new(grid.clone(), 2_000_000, true, true)
            .solve(root, false)
            .unwrap()
            .value;
        assert_eq!(value, expected.value);
        let mut search = Search::new(grid, 2_000_000, true, true);
        let actual = search.solve(root, true).unwrap();
        assert_eq!(actual.value, expected.value);
        assert_eq!(actual.initial, expected.initial);
        let moves = |line: Line| {
            line.steps.into_iter().map(|step| step.movement).collect::<Vec<_>>()
        };
        assert_eq!(moves(actual.line.unwrap()), moves(expected.line.unwrap()));

        let pass = search.board_graph.edges[..search.board_graph.nodes[1].first_edge()]
            .iter()
            .find(|edge| edge.movement() == Move::Pass)
            .unwrap();
        let id = pass.child() as usize;
        let node = &search.board_graph.nodes[id];
        let config = node.state.config(&search.board_graph.layouts);
        assert!(node.edges().len() < search.generate_children(config, true).count());
    }

    #[test]
    fn closing_two_separate_pockets_certifies_life_during_move_generation() {
        let region = (1 << 18) - 1;
        let opening = (1 << 7) | (1 << 8) | (1 << 9) | (1 << 10);
        let mut search = Search::new(Grid::new(6, 3, region).unwrap(), 100, true, true);
        for intruder in [0, 1 << 8] {
            let config = Config {
                board: Board([intruder, region & !opening]),
                turn: Side::Defense,
                ban: None,
                goals: 1,
            };
            assert_eq!(search.board_end(config, false), Ok(None));

            // Closing point 9 separates a two-point pocket from point 10.
            // The larger pocket can contain an attacker with one liberty.
            let child = search
                .generate_children(config, true)
                .find(|child| child.movement == Move::Play(9))
                .unwrap();
            assert_eq!(child.terminal, Some(Side::Defense));
            assert_eq!(search.board_end(child.config, false), Ok(Some(Side::Defense)));
        }
    }

    #[test]
    fn joining_a_target_with_two_isolated_eyes_certifies_life() {
        let grid = Grid::new(3, 3, 0b111_111_111).unwrap();
        let mut search = Search::new(grid, 100, true, true);
        let root = Config {
            board: Board([0, 0b101_101_101]),
            turn: Side::Defense,
            goals: 1,
            ban: None,
        };
        let child = search
            .generate_children(root, true)
            .find(|child| child.movement == Move::Play(4))
            .unwrap();
        assert_eq!(child.terminal, Some(Side::Defense));
        assert_eq!(search.board_end(child.config, false), Ok(Some(Side::Defense)));
    }

}

#[cfg(test)]
mod captures_against_oracle {
    use super::*;

    fn literal(grid: &Grid, board: Board, goal: usize, memo: &mut HashMap<Board, bool>) -> bool {
        if board.stones(Side::Defense) & (1 << goal) == 0 {
            return true;
        }
        if let Some(&answer) = memo.get(&board) {
            return answer;
        }
        let answer = points(grid.region & !board.occupied()).any(|q| {
            grid.place(board, Side::Attack, q)
                .is_some_and(|next| literal(grid, next, goal, memo))
        });
        memo.insert(board, answer);
        answer
    }

    fn compare_domains(size: usize, board: Board, domains: &[Bits], counts: &mut (usize, usize)) {
        let Some(target) = points(board.stones(Side::Defense)).next() else {
            return;
        };
        let full = (1 << (size * size)) - 1;
        if Grid::new(size, size, full)
            .unwrap()
            .validate(board, 1 << target)
            .is_err()
        {
            return;
        }
        for &region in domains {
            let oracle = Grid::new(size, size, region).unwrap();
            let mut grid = oracle.clone();
            grid.anchor_walls(board, 1 << target);
            let mut search = Search::new(grid, 1000000, true, true);
            let mut rest = board.stones(Side::Defense);
            while let Some(goal) = points(rest).next() {
                let target = search.grid.block(goal, rest);
                rest &= !target;
                let expected = literal(&oracle, board, goal, &mut HashMap::new());
                let observed = search.capturable(board, goal).unwrap();
                assert_eq!(
                    observed, expected,
                    "size {size} region={region:x} board={board:?} goal={goal}"
                );
                counts.0 += 1;
                let libs = search.grid.adjacent(target) & !board.occupied();
                if observed && !search.grid.can_fill_liberties(board, libs) {
                    counts.1 += 1;
                }
            }
        }
    }

    #[test]
    fn exhaustive_small_boards_and_restricted_move_domains() {
        let mut counts = (0, 0);
        for layout in 0..3u32.pow(9) {
            let mut n = layout;
            let mut b = Board([0; 2]);
            for i in 0..9 {
                if n % 3 > 0 {
                    b.0[(n % 3 - 1) as usize] |= 1 << i;
                }
                n /= 3;
            }
            let rand = layout.wrapping_mul(1_664_525) ^ layout.rotate_left(3);
            compare_domains(
                3,
                b,
                &[511, (rand & 511) as Bits, ((rand >> 9) & 511) as Bits],
                &mut counts,
            );
        }
        let mut rnd = 4u32;
        let mut next = || {
            rnd = rnd.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            rnd >> 8
        };
        for i in 0..4000 {
            let mut b = Board([0; 2]);
            for q in 0..16 {
                let n = next() % 3;
                if n > 0 {
                    b.0[(n - 1) as usize] |= 1 << q;
                }
            }
            let mask = Bits::from(next() & 65535);
            let d = if i % 10 == 0 { 65535 } else { mask };
            compare_domains(4, b, &[d], &mut counts);
        }
        println!(
            "compared {} capture queries; {} needed another chain first",
            counts.0, counts.1
        );
        assert!(counts.1 > 0);
    }
}
