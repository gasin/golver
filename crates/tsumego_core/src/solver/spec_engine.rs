//! Tsumego-spec search with a live target-region rule for legal moves.
use std::{collections::HashMap, num::NonZeroU8};

use smallvec::SmallVec;

mod attack_order;
mod board_builder;
mod board_graph;
mod board_order;
mod board_terminal;
mod closed_dame;
mod cnn_order;
mod defense_order;
mod entry_cache;
mod eye_order;
mod finite_proof;
mod finish;
mod history;
mod initial_values;
mod move_generation;
mod move_targets;
mod reply_history;
mod similar_order;
mod spatial_order;
use board_builder::BoardBuilder;
use board_graph::{BoardGraph, BoardProof};
use history::{Inspection, Position, Resources, Visit};
use cnn_order::MoveOrder;
use entry_cache::EntryCache;
use finish::FinishSearch;
use board_order::BoardExamples;
pub use cnn_order::{MoveRanker, OrderExamples, DEFAULT_CNN_MIN_CANDIDATES};
pub use history::{Rat, Value};
pub(super) use history::Ending;

pub(super) type Bits = u128;
type Result<T> = std::result::Result<T, &'static str>;

#[cfg(target_arch = "wasm32")]
thread_local! {
    static MEMORY_STOP_PAGES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Set the linear-memory threshold for searches in this Wasm instance.
#[cfg(target_arch = "wasm32")]
pub fn set_wasm_memory_stop(pages: usize) {
    MEMORY_STOP_PAGES.set(pages);
}

#[cfg(target_arch = "wasm32")]
pub fn wasm_memory_stop_enabled() -> bool {
    MEMORY_STOP_PAGES.get() != 0
}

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
    fn at(&mut self, grid: &Grid, board: Board, opponent: Side, point: usize, permanent: Bits) -> Bits {
        let wall = grid.walls[opponent as usize];
        let enemy = board.stones(opponent) & !permanent;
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
    pub(super) fn contains_move_point(&self, point: usize) -> bool {
        point < Bits::BITS as usize && self.region & (1 << point) != 0
    }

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

    fn current_walls(&self, board: Board) -> [Bits; 2] {
        let empty = self.on_board & !board.occupied();
        [Side::Attack, Side::Defense].map(|side| self.external_stones(board, empty, side))
    }

    fn search_region(&self, config: Config) -> Bits {
        self.region_with_walls(config, self.current_walls(config.board))
    }

    fn region_with_walls(&self, config: Config, walls: [Bits; 2]) -> Bits {
        let outside = self.on_board & !config.board.occupied() & !self.region;
        if outside == 0 {
            return self.region;
        }
        let walls = walls[0] | walls[1];
        // Removable stones can leave a path open once they are captured.
        let open = self.on_board & !(outside | walls);
        self.region & self.connected(config.goals & open, open)
    }

    fn external_stones(&self, board: Board, empty: Bits, side: Side) -> Bits {
        let stones = board.stones(side);
        let anchored = self.walls[side as usize].stones;
        if stones == anchored {
            return anchored;
        }
        self.connected(anchored | (self.adjacent(empty & !self.region) & stones), stones)
    }

    fn forced_connections(&self, c: Config, walls: [Bits; 2]) -> Bits {
        let empty = self.on_board & !c.board.occupied();
        let defense = walls[Side::Defense as usize]
            | self.connected(c.goals, c.board.stones(Side::Defense));
        let attack = walls[Side::Attack as usize];
        let protected = [attack, defense];
        let own = protected[c.turn as usize];
        let opponent = protected[c.turn.other() as usize];
        if own == 0 || opponent == 0 {
            return 0;
        }

        // Look backwards from our protected chains through empty points
        // bordering the opposing protected chains. Capturing a chain that
        // touches this set must extend a protected chain or fill a path to ours.
        let forced = self.region & empty & self.adjacent(opponent);
        let connected = self.connected(self.adjacent(own) & forced, forced);
        connected | self.adjacent(connected)
    }

    #[inline(always)]
    fn adjacent(&self, block: Bits) -> Bits {
        if self.on_board <= u64::MAX as Bits {
            return Bits::from(self.neighbors64(block as u64) & self.on_board as u64);
        }
        ((block & self.has_west) >> 1)
            | ((block & self.has_east) << 1)
            | (block >> self.width)
            | ((block << self.width) & self.on_board)
    }

    // The caller masks out the row below the board.
    #[inline]
    fn neighbors64(&self, block: u64) -> u64 {
        ((block & self.has_west as u64) >> 1)
            | ((block & self.has_east as u64) << 1)
            | (block >> self.width)
            | (block << self.width)
    }

    fn block(&self, p: usize, side: Bits) -> Bits {
        self.connected(1 << p, side)
    }

    #[inline]
    fn connected(&self, mut block: Bits, side: Bits) -> Bits {
        // Most cropped problems fit in one word. Avoid multiword shifts
        // in each flood-fill step, particularly on wasm32.
        if self.on_board <= u64::MAX as Bits {
            let mut reached = block as u64;
            let allowed = (side & self.on_board) as u64;
            loop {
                let next = reached | (self.neighbors64(reached) & allowed);
                if next == reached {
                    return Bits::from(reached);
                }
                reached = next;
            }
        }
        loop {
            let next = block | (self.adjacent(block) & side);
            if next == block {
                return block;
            }
            block = next;
        }
    }

    #[cfg(test)]
    fn place(&self, b: Board, side: Side, p: usize) -> Option<Board> {
        self.place_with_liberties(b, side, p)
            .map(|placement| placement.board)
    }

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

    fn touches_multiple_edges(&self, region: Bits) -> bool {
        let top = (1 << self.width) - 1;
        let bottom = top << (self.edges.len() - self.width);
        [!self.has_west, !self.has_east, top, bottom]
            .into_iter()
            .filter(|&edge| edge & region != 0)
            .nth(1)
            .is_some()
    }

    fn shared_eye_joins(
        &self, board: Board, target: Bits, liberties: Bits,
    ) -> impl Iterator<Item = Placement> + '_ {
        let empty = self.on_board & !board.occupied();
        let defenders = board.stones(Side::Defense);
        let pairs = liberties & self.adjacent(liberties) & self.region;
        points(pairs).filter_map(move |first| {
            let second = self.edges[first] & empty;
            if !second.is_power_of_two() || second & pairs == 0 || second < 1 << first {
                return None;
            }
            let second_point = second.trailing_zeros() as usize;
            let pair = (1 << first) | second;
            if self.edges[second_point] & empty != 1 << first || self.touches_multiple_edges(pair) {
                return None;
            }
            let partner_boundary = self.adjacent(pair) & !(pair | target);
            if partner_boundary == 0 || partner_boundary & !defenders != 0 {
                return None;
            }
            let partner = self.block(partner_boundary.trailing_zeros() as usize, defenders);
            if partner_boundary & !partner != 0 || pair & !self.adjacent(partner) != 0 {
                return None;
            }

            // One attacking move cannot remove either chain or occupy both
            // points. The defender can join at the other point, capturing an
            // intruder if present and preserving the shared eye.
            self.place_with_liberties(board, Side::Defense, first)
        })
    }

    fn joined_chain_has_board_life(&self, joined: Placement) -> bool {
        joined.on_wall
            || joined.liberties & !self.region != 0
            || self.has_two_sealed_pockets(joined.board, joined.local_chain, joined.liberties)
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
    irreversible_if_fresh: bool,
    priority: u8,
    large_atari: bool,
}

impl Child {
    fn resets_history(&self, epoch: &Epoch) -> bool {
        self.irreversible
            || (self.irreversible_if_fresh
                && matches!(self.movement, Move::Play(point) if epoch.prefix.occupied & (1 << point) == 0))
    }

    fn can_be_captured_in_reply(&self, grid: &Grid, resources: Resources) -> bool {
        let Move::Play(point) = self.movement else {
            return false;
        };
        let board = self.config.board;
        let mover = self.config.turn.other();
        let wall = grid.walls[mover as usize];
        let chain = grid.connected(1 << point, board.stones(mover) & !wall.stones);
        let liberties = grid.adjacent(chain) & !board.occupied();
        chain & (wall.stones | wall.adjacent) == 0
            && liberties.is_power_of_two()
            && liberties & grid.region != 0
            && (resources.ko || self.config.ban != Some(liberties.trailing_zeros() as u8))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum CandidateOrder {
    ImmediateWin,
    ImmediateRevisit,
    CachedHint,
    TargetCapture,
    Capture,
    SiblingReply,
    Ordinary,
    FillOwnEye,
    DameRegion,
    IsolatedAtari,
    CapturableDefense,
    Pass,
    LargeAtari,
}

fn move_slot(movement: Move) -> usize {
    match movement {
        Move::Play(point) => point,
        Move::Pass => 128,
    }
}

#[derive(Default)]
struct ReplyOrder {
    previous: Option<Move>,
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
    irreversible_if_fresh: bool,
    terminal: Option<Side>,
    large_atari: bool,
}

fn board_result(winner: Side) -> Value {
    match winner {
        Side::Defense => Value::Alive,
        Side::Attack => Value::Dead,
    }
}

const DEMAND_ROOT_PROVEN: &str = "on-demand root proven";
const DEMAND_COMPLETE_GRAPH: &str = "finish graph for on-demand trace";

/// Detail to compute in addition to the minimax value.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OutputMode {
    Value,
    /// One line in which both sides preserve the minimax value.
    ValueLine,
    /// The minimax value after each legal first move.
    InitialValues,
    /// The first-move values and a representative line with optimal length for Alive or Dead.
    FullTrace,
}

impl OutputMode {
    fn includes_line(self) -> bool {
        matches!(self, Self::ValueLine | Self::FullTrace)
    }

    fn includes_initial(self) -> bool {
        matches!(self, Self::InitialValues | Self::FullTrace)
    }
}

impl From<bool> for OutputMode {
    fn from(trace: bool) -> Self {
        if trace { Self::FullTrace } else { Self::Value }
    }
}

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
    reply_history: reply_history::ReplyHistory,
    move_hints: HashMap<(Config, Resources), Move>,
    // Board points are 0–127. Store point + 1, with u8::MAX reserved for pass.
    graph_hints: Vec<[Option<NonZeroU8>; 4]>,
    entries: EntryCache,
    use_board_proofs: bool,
    on_demand: bool,
    eye_order: Option<eye_order::EyeOrder>,
    similar_order: Option<similar_order::SimilarOrder>,
    pub(super) threat_order: bool,
    full_trace: bool,
    pub(super) board_states: u64,
    pub(super) generated_moves: std::cell::Cell<u64>,
    pub(super) board_layouts: u64,
    pub(super) initial_progress: Vec<(Move, Value)>,
    record_initial_values: bool,
    #[cfg(target_arch = "wasm32")]
    pub(super) initial_value_observer: Option<(crate::Point, u8, &'a super::tsumego_spec::InitialValueObserver)>,
    board_graph: BoardGraph,
    // with_pending_graph repeatedly moves this out of the search.
    pending_graph: Option<Box<BoardBuilder>>,
    demand_traversal: Option<DemandTraversal>,
    demand_guide: Option<DemandGuide>,
    move_order: Option<MoveOrder<'a>>,
    proof_order: Option<MoveOrder<'a>>,
    board_examples: Option<BoardExamples>,
    move_targets: Option<move_targets::MoveTargets>,
}

#[derive(Clone, Copy, Default)]
struct EpochPrefix {
    // Union over positions in this branch of the epoch.
    occupied: Bits,
    // One epoch has a fixed ko phase. Track the least ancestor rank for each outcome.
    min_rank: [Option<u32>; 2],
}

#[derive(Clone, Default)]
struct Epoch {
    seen: HashMap<Config, Visit>,
    // Entries within one epoch are pushed and popped in path order.
    // Scan the short suffix newest first, retaining the exact visit.
    graph_seen: Vec<(u32, Visit)>,
    prefix: EpochPrefix,
}

impl Epoch {
    fn from_seen(seen: HashMap<Config, Visit>) -> Self {
        let occupied = seen.keys().fold(0, |bits, c| bits | c.board.occupied());
        Self {
            seen,
            prefix: EpochPrefix { occupied, ..EpochPrefix::default() },
            ..Self::default()
        }
    }

    fn push(&mut self, p: Position, proof: Option<BoardProof>) -> EpochPrefix {
        let previous = self.prefix;
        self.prefix.occupied |= p.config.board.occupied();
        if let Some(proof) = proof {
            let min_rank = &mut self.prefix.min_rank[proof.outcome_index()];
            *min_rank = Some(min_rank.map_or(proof.distance, |rank| rank.min(proof.distance)));
        }
        if let Some(id) = p.node {
            self.graph_seen.push((id, p.history.checkpoint()));
        } else {
            self.seen.insert(p.config, p.history.checkpoint());
        }
        previous
    }

    fn pop(&mut self, p: Position, previous: EpochPrefix) {
        if let Some(id) = p.node {
            let last = self.graph_seen.pop();
            debug_assert_eq!(last.map(|x| x.0), Some(id));
        } else {
            self.seen.remove(&p.config);
        }
        self.prefix = previous;
    }

    fn earlier(&self, p: Position) -> Option<&Visit> {
        self.visit(p.config, p.node)
    }

    fn visit(&self, config: Config, node: Option<u32>) -> Option<&Visit> {
        match node {
            Some(id) => self.graph_seen.iter().rev().find(|e| e.0 == id).map(|e| &e.1),
            None => self.seen.get(&config),
        }
    }

    fn accepts(&self, proof: BoardProof) -> bool {
        proof.avoids(self.prefix.min_rank[proof.outcome_index()])
    }

    fn pending_ranks<'a>(
        &'a self,
        graph: &'a BoardBuilder,
        ko: bool,
        winner: Side,
    ) -> impl Iterator<Item = u32> + 'a {
        // The graph can learn a proof after the position enters the history.
        self.graph_seen.iter().filter_map(move |&(node, _)| {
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
            reply_history: reply_history::ReplyHistory::default(),
            move_hints: HashMap::new(),
            graph_hints: Vec::new(),
            entries: EntryCache::default(),
            use_board_proofs,
            on_demand: false,
            eye_order: None,
            similar_order: None,
            threat_order: false,
            full_trace: false,
            board_states: 0,
            generated_moves: std::cell::Cell::new(0),
            board_layouts: 0,
            initial_progress: Vec::new(),
            record_initial_values: false,
            #[cfg(target_arch = "wasm32")]
            initial_value_observer: None,
            board_graph: BoardGraph::default(),
            pending_graph: None,
            demand_traversal: None,
            demand_guide: None,
            move_order: None,
            proof_order: None,
            board_examples: None,
            move_targets: None,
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

    pub(super) fn enable_similar_order(&mut self) {
        self.similar_order = Some(similar_order::SimilarOrder::new(self.grid.region));
    }

    pub(super) fn enable_eye_order(&mut self, origin: [usize; 2], size: usize) {
        self.eye_order = Some(eye_order::EyeOrder::new(&self.grid, origin, [size; 2]));
    }

    pub(super) fn configure_on_demand(&mut self) {
        self.on_demand = true;
    }

    pub(super) fn enable_board_examples(&mut self) {
        self.board_examples = Some(BoardExamples::default());
    }

    pub(super) fn enable_move_targets(&mut self, root: Config, values_only: bool) -> Result<()> {
        self.move_targets = Some(move_targets::MoveTargets::new(values_only));
        let root = Position::root(root);
        let mut reference = Self::new(self.grid.clone(), 2_048, true, false);
        if !matches!(optional_work(reference.inspect(root, &Epoch::default()))?, Some(Inspection::Choose)) {
            return Ok(());
        }
        let children = self.children(root)?;
        let mut past = Epoch::default();
        past.push(root, None);
        self.collect_move_targets(root, &past, &children)
    }

    pub(super) fn take_order_examples(&mut self) -> OrderExamples {
        let mut examples = self.move_order.take().map_or_else(OrderExamples::default, MoveOrder::into_examples);
        examples.board = self.board_examples.take();
        examples.targets = self.move_targets.take();
        examples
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
        #[cfg(target_arch = "wasm32")]
        {
            let stop = MEMORY_STOP_PAGES.get();
            if stop != 0 && core::arch::wasm32::memory_size::<0>() >= stop {
                return Err("work limit reached");
            }
        }
        self.remaining = self.remaining.checked_sub(1).ok_or("work limit reached")?;
        Ok(())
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
                        graph.prove_terminal(id as usize, winner)?;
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

    fn prefer_threat_points(&self, config: Config, children: &mut [Child]) -> usize {
        if children.len() < 2 {
            return 0;
        }
        let threats = self.opponent_terminal_points(config, children.iter().fold(0, |bits, child| {
            match child.movement {
                Move::Play(point) => bits | (1 << point),
                Move::Pass => bits,
            }
        }));
        if threats != 0 {
            children.sort_by_key(|child| match child.movement {
                Move::Play(point) => threats & (1 << point) == 0,
                Move::Pass => true,
            });
        }
        threats.count_ones() as usize
    }

    fn prepare_board_proofs(&mut self, root: Config, value_only: bool) -> Result<Option<Side>> {
        let mut graph = if let Some(mut graph) = self.pending_graph.take() {
            graph.stop_phase_proofs();
            *graph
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

    // Only the shared initial-values search can discard a one-ply witness.
    // Full traces and the graph completion path need all concrete edges.
    fn expand_initial_reply(&mut self, p: Position) -> Result<Option<Move>> {
        let (Some(id), Some(graph)) = (p.node, &self.pending_graph) else {
            return Ok(None);
        };
        if !graph.can_shortcut(id as usize) {
            return Ok(None);
        }
        self.with_pending_graph(|search, graph| graph.expand_or_win(search, id as usize, true))
    }

    fn record_immediate_win(&mut self, p: Position, replies: &mut ReplyOrder, movement: Move) -> Value {
        self.save_hint(p, movement);
        if let Some(order) = &mut self.similar_order {
            order.record(p, movement);
        }
        replies.record(movement);
        board_result(p.config.turn)
    }

    fn immediate_board_win(&mut self, mover: Side, children: &[Child]) -> Result<Option<Move>> {
        if let Some(child) = children.iter().find(|child| child.priority == 0) {
            return Ok(Some(child.movement));
        }
        if self.pending_graph.is_none() {
            return Ok(None);
        }
        // The completed graph already has every terminal. The unfinished
        // graph can inspect an edge's board without entering its history.
        self.with_pending_graph(|search, graph| {
            for child in children {
                // Existing nodes still get the full early terminal check.
                // A deferred placement has already been ruled out as a one-ply win.
                let Some(id) = child.node.map(|node| node as usize) else { continue };
                let Some(winner) = graph.inspect_child_terminal(search, id)? else {
                    continue;
                };
                if search.demand_traversal.is_some() && graph.root_winner().is_some() {
                    return Err(DEMAND_ROOT_PROVEN);
                }
                if winner == mover {
                    return Ok(Some(child.movement));
                }
            }
            Ok(None)
        })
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
            let resets_history = child.resets_history(epoch);
            if resets_history && self.entries.winner(node, phase) == Some(mover) {
                return Some(child.movement);
            }
            let proof = match graph {
                Some(graph) => graph.phase_proof(node as usize, p.resources.ko),
                None => self.board_graph.proof(node as usize, p.resources.ko),
            };
            let Some(proof) = proof else { continue };
            if !resets_history && proof.distance != 0 {
                // Adjudicate a revisit before using a nonterminal proof.
                if epoch.graph_seen.iter().any(|e| e.0 == node) {
                    continue;
                }
                let index = proof.outcome_index();
                let rank = least_ancestor_ranks[index].get_or_insert_with(|| {
                    if let Some(graph) = graph {
                        epoch.pending_ranks(graph, p.resources.ko, proof.winner).min()
                    } else {
                        epoch.prefix.min_rank[index]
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
            if !resets_history {
                losses[move_slot(child.movement)] = true;
            }
        }
        None
    }

    fn child_value(
        &mut self,
        parent: Position,
        child: &Child,
        epoch: &mut Epoch,
        replies: &mut ReplyOrder,
        alpha: Option<Value>,
        beta: Option<Value>,
    ) -> Result<Value> {
        replies.previous = Some(child.movement);
        let mut next = parent.child(child);
        if let (None, Some(parent_id), Some(graph)) =
            (next.node, parent.node, self.pending_graph.as_mut())
        {
            // Resolve before looking up a value, checking a revisit or entering a new epoch.
            next.node = Some(graph.materialize(
                parent_id, child.movement, next.config, &mut self.board_layouts,
            )?);
        }
        if child.resets_history(epoch) {
            // Past configurations cannot recur after a component exit or a
            // permanent board change. Keep the resource history at the new entry.
            return self.entry_value(next, replies, alpha, beta);
        }

        let maximize = next.config.turn == Side::Defense;
        let cutoff = if maximize { beta } else { alpha };
        if self.alpha_beta
            && cutoff.is_some_and(|limit| matches!(limit, Value::Ko(_))
                || (maximize && limit == Value::Dead) || (!maximize && limit == Value::Alive))
            && parent.resources.ko
            && matches!(child.movement, Move::Play(point) if parent.config.ban == Some(point as u8))
        {
            if let Some((movement, bound)) = epoch.earlier(parent)
                .and_then(|&before| next.paid_ko_return(parent, before))
                .filter(|&(_, bound)| {
                    cutoff.is_some_and(|limit| {
                        if maximize { bound.fails_high(limit) } else { bound.fails_low(limit) }
                    })
                })
            {
                // The restoring recapture supplies a bound before we register
                // the other moves. Resolve terminal and revisit rules first.
                return match self.inspect(next, epoch)? {
                    Inspection::Finish(end) => Ok(end.value()),
                    Inspection::Retire(position) => self.entry_value(position, replies, alpha, beta),
                    Inspection::Choose => {
                        self.save_hint(next, movement);
                        Ok(bound)
                    }
                };
            }
        }
        self.value(next, epoch, replies, alpha, beta)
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
        dame: Bits,
    ) -> CandidateOrder {
        let movement = child.movement;
        if child.priority == 0 {
            return CandidateOrder::ImmediateWin;
        }
        if child.large_atari {
            return CandidateOrder::LargeAtari;
        }
        // Filling a single attacking chain's own eye can turn a winning
        // capturing race into seki. Keep the play, but read other plays first.
        if let (Side::Attack, Move::Play(q)) = (config.turn, movement) {
            if attack_order::fills_own_eye(&self.grid, config.board, q) {
                return CandidateOrder::FillOwnEye;
            }
        }
        if hint == Some(movement) {
            return CandidateOrder::CachedHint;
        }
        if child.priority == 2 {
            return CandidateOrder::TargetCapture;
        }
        let opponent = config.turn.other();
        if child.config.ban.is_none()
            && config.board.stones(opponent) & !child.config.board.stones(opponent) != 0
        {
            return CandidateOrder::Capture;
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
            if dame & (1 << point) != 0 {
                return CandidateOrder::DameRegion;
            }
        }
        CandidateOrder::Ordinary
    }

    fn reference_history(&self, epoch: &Epoch) -> HashMap<Config, Visit> {
        let mut seen = epoch.seen.clone();
        for &(id, visit) in &epoch.graph_seen {
            let config = match &self.pending_graph {
                Some(graph) => graph.config(id as usize),
                None => self.board_graph.nodes[id as usize].config(&self.board_graph.layouts),
            };
            seen.insert(config, visit);
        }
        seen
    }

    fn collect_move_targets(&mut self, p: Position, past: &Epoch, children: &[Child]) -> Result<()> {
        const REFERENCE_WORK: u64 = 2_048;
        const PROOF_WORK: u64 = 8_192;
        let candidates: SmallVec<[_; 16]> = children.iter()
            .filter(|child| matches!(child.movement, Move::Play(_)))
            .collect();
        if candidates.len() < 2 || !self.move_targets.as_mut().is_some_and(|targets| targets.take_sample(p.history.ply)) {
            return Ok(());
        }
        let values_only = self.move_targets.as_ref().unwrap().values_only();
        let mut seen = self.reference_history(past);
        let parent = Position { node: None, ..p };
        let board = board_order::BoardInput::new(&self.grid, parent, self.grid.region);
        let mut parent_value = None;
        if !values_only {
            // A direct reference search of the parent starts before its own visit.
            let parent_visit = seen.remove(&p.config);
            let mut reference = Self::new(self.grid.clone(), REFERENCE_WORK, true, false);
            parent_value = optional_work(reference.value(
                parent, &mut Epoch::from_seen(seen.clone()),
                &mut ReplyOrder::default(), None, None,
            ))?;
            if let Some(visit) = parent_visit {
                seen.insert(p.config, visit);
            }
        }
        let count = if p.history.ply == 0 { candidates.len() } else { candidates.len().min(6) };
        let mut measured = SmallVec::<[(usize, Value, Option<u64>, u64); 16]>::new();
        let win = board_result(p.config.turn);
        for i in 0..count {
            let child = candidates[i * (candidates.len() - 1) / (count - 1)];
            let Move::Play(point) = child.movement else { unreachable!() };
            let child = Child { node: None, ..*child };
            let previous = if child.resets_history(past) { HashMap::new() } else { seen.clone() };
            let mut exact = Self::new(self.grid.clone(), REFERENCE_WORK, true, false);
            let next = parent.child(&child);
            let Some(value) = optional_work(exact.value(
                next, &mut Epoch::from_seen(previous.clone()),
                &mut ReplyOrder::default(), None, None,
            ))? else { continue };
            if values_only {
                let after = board_order::BoardInput::new(&self.grid, next, self.grid.region);
                self.move_targets.as_mut().unwrap().record_value(board, after, p.history.ply, point, value);
                continue;
            }
            let size = if value == win {
                if parent_value.is_some_and(|parent| parent != win) {
                    return Err("winning move contradicts the reference parent value");
                }
                parent_value = Some(win);
                let mut proof = Self::new(self.grid.clone(), PROOF_WORK, true, false);
                match optional_work(move_targets::minimum_winning_proof(
                    &mut proof, next, &mut Epoch::from_seen(previous), p.config.turn,
                ))? {
                    Some(Some(size)) => Some(size),
                    Some(None) => return Err("winning reference result has no proof"),
                    None => None,
                }
            } else {
                None
            };
            measured.push((point, value, size, REFERENCE_WORK - exact.remaining));
        }
        for (point, value, size, work) in measured {
            self.move_targets.as_mut().unwrap().record(
                board, p.history.ply, point, parent_value, value, size, work,
            );
        }
        Ok(())
    }

    fn probe_order(
        &mut self,
        p: Position,
        epoch: &Epoch,
        children: &[Child],
        alpha: Option<Value>,
        beta: Option<Value>,
    ) {
        const PROBE_WORK: u64 = 2_048;
        const MAX_CANDIDATES: usize = 6;
        if children.len() < 2 || !self.board_examples.as_mut().is_some_and(|examples| examples.take_probe(p)) {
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
            let child = Child { node: None, ..*child };
            let mut reference = Self::new(self.grid.clone(), PROBE_WORK, true, false);
            let mut past = Epoch::from_seen(seen.clone());
            if let Ok(value) = reference.child_value(
                parent, &child, &mut past, &mut ReplyOrder::default(), alpha, beta,
            ) {
                let work = PROBE_WORK - reference.remaining;
                observations.extend(board_order::Observation::new(child.movement, value, alpha, beta, work));
            }
        }
        self.board_examples.as_mut().unwrap().record(
            board_order::BoardInput::new(&self.grid, p, self.grid.region),
            p, &observations, Some((alpha, beta)),
        );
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
        // A preceding pass can change the value of the same bent four.
        // Only skip the value search at the start of a fresh revisit interval.
        if self.alpha_beta && epoch.graph_seen.is_empty() && epoch.seen.is_empty()
            && self.grid.x2_bent_four_dead(p.config)
        {
            return Ok(Value::Dead);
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
        let original_window = (alpha, beta);
        let mut best = if maximize { Value::Dead } else { Value::Alive };
        let previous_prefix = epoch.push(p, proof);
        let result = (|| {
            if let Some(movement) = self.expand_initial_reply(p)? {
                return Ok(self.record_immediate_win(p, replies, movement));
            }
            let mut children = self.children(p)?;
            let mut losses = [false; 129];
            if self.alpha_beta {
                let winning_move = match self.immediate_board_win(p.config.turn, &children)? {
                    Some(movement) => Some(movement),
                    None => self.prove_children(p, epoch, &children, &mut losses),
                };
                if let Some(movement) = winning_move {
                    return Ok(self.record_immediate_win(p, replies, movement));
                }
            }
            let hint = self.hint(p);
            let rank_moves = self.move_order.as_ref().is_some_and(MoveOrder::ranks_moves);
            let dame = if p.config.turn == Side::Defense {
                defense_order::dame_regions(&self.grid, p.config.board)
            } else {
                0
            };
            // The only entry in a new epoch is this mover's position.
            let can_revisit = self.alpha_beta && epoch.graph_seen.len() + epoch.seen.len() > 1;
            let mut priorities = [CandidateOrder::Ordinary; 129];
            for child in &children {
                let slot = move_slot(child.movement);
                if can_revisit && child.priority != 0 && !child.irreversible
                    && epoch.visit(child.config, child.node).is_some_and(|&before| {
                        matches!(p.child(child).revisit(before), Inspection::Finish(_))
                    })
                {
                    // The normal child evaluation still checks board terminals
                    // before using this history-dependent result.
                    priorities[slot] = CandidateOrder::ImmediateRevisit;
                    continue;
                }
                // A reply that won against a sibling can be exposed to immediate capture
                // on this board. In that case read it with the ordinary candidates.
                let reply = suggested_reply.filter(|&movement| {
                    movement != child.movement
                        || Some(movement) == hint
                        || p.config.turn != Side::Attack
                        || !rank_moves
                        || !child.can_be_captured_in_reply(&self.grid, p.resources)
                });
                let mut priority = self.candidate_order(p.config, child, hint, reply, dame);
                // A capturable defending chain can turn a useful reply on a
                // sibling board into a wasted move here.
                if p.config.turn == Side::Defense
                    && matches!(priority, CandidateOrder::SiblingReply | CandidateOrder::Capture | CandidateOrder::Ordinary | CandidateOrder::DameRegion)
                    && child.can_be_captured_in_reply(&self.grid, p.resources)
                {
                    priority = CandidateOrder::CapturableDefense;
                }
                priorities[slot] = priority;
            }
            let tier = |child: &Child| priorities[move_slot(child.movement)];
            children.sort_by_key(tier);
            let mut threats_pending = self.threat_order;
            let mut similar_pending = self.similar_order.is_some();
            let mut order_at = (rank_moves || self.eye_order.is_some() || similar_pending || threats_pending)
                .then(|| children.iter().position(|child| tier(child) == CandidateOrder::Ordinary))
                .flatten();
            if self.move_targets.is_some() && p.history.ply > 0 {
                self.collect_move_targets(p, epoch, &children)?;
            }
            let mut best_move = None;
            let mut sibling_reply = None;
            let collect = self.board_examples.as_ref().is_some_and(|samples| samples.wants_observations(p));
            let mut observations = collect.then(Vec::new);
            if self.board_examples.is_some() {
                let start = children.partition_point(|child| tier(child) < CandidateOrder::Ordinary);
                let end = children.partition_point(|child| tier(child) <= CandidateOrder::Ordinary);
                self.probe_order(p, epoch, &children[start..end], alpha, beta);
            }
            let mut reply_costs = [0u8; 129];
            for index in 0..children.len() {
                // A terminal move, cached hint or capture may already cut off.
                if order_at == Some(index) {
                    let end = index + children[index..].iter()
                        .take_while(|child| tier(child) == CandidateOrder::Ordinary).count();
                    let candidates = &mut children[index..end];
                    let mut promoted = 0;
                    if std::mem::take(&mut threats_pending) {
                        promoted = self.prefer_threat_points(p.config, candidates);
                    }
                    if promoted == 0 && std::mem::take(&mut similar_pending)
                        && self.similar_order.as_ref().is_some_and(|order| {
                            order.prefer(&self.grid, p, candidates, &losses)
                        })
                    {
                        promoted = 1;
                    }
                    if promoted > 0 {
                        // Check urgent points and hints before running the CNN on the rest.
                        order_at = (index + promoted < end).then_some(index + promoted);
                    } else {
                        if let Some(order) = self.move_order.as_mut().filter(|_| rank_moves) {
                            if !order.rank(p, candidates, self.grid.region) || order.uses_tactical_correction() {
                                match p.config.turn {
                                    Side::Attack => attack_order::prefer_supported_attacks(&self.grid, p.config, candidates),
                                    Side::Defense => defense_order::prefer_defensive_progress(&self.grid, candidates),
                                }
                            }
                        }
                        if rank_moves {
                            self.reply_history.order(p.config.turn, replies.previous, candidates);
                        }
                        if let Some(order) = &self.eye_order {
                            order.prefer(&self.grid, p.config, candidates);
                        }
                    }
                }
                let child = &children[index];
                let m = child.movement;
                let before = self.rule_states;
                let boards_before = self.board_states;
                let mut child_replies = ReplyOrder { suggested: sibling_reply, ..ReplyOrder::default() };
                let val = if losses[move_slot(m)] {
                    board_result(p.config.turn.other())
                } else {
                    self.child_value(
                        p, child, epoch, &mut child_replies, alpha, beta,
                    )?
                };
                if rank_moves {
                    reply_costs[index] = (self.rule_states - before + 1).ilog2() as u8;
                }
                if let Some(observations) = &mut observations {
                    if tier(child) == CandidateOrder::Ordinary {
                        observations.extend(board_order::Observation::new(m, val, alpha, beta, 0));
                    }
                }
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
                    && (matches!((alpha, beta), (Some(lo), Some(hi)) if lo > hi || (lo == hi && matches!(lo, Value::Ko(_))))
                        || (maximize && best == Value::Alive)
                        || (!maximize && best == Value::Dead))
                {
                    // Across first moves, a warm graph can produce the same
                    // cutoff repeatedly. Only count the reply when searching
                    // its branch actually expanded a new position.
                    if rank_moves && (!self.record_initial_values || self.board_states != boards_before) {
                        self.reply_history.record(
                            p.config.turn, replies.previous, &children[..=index], &reply_costs[..=index],
                        );
                    }
                    if let Some(order) = &mut self.move_order {
                        order.record(p, &children[..=index], self.grid.region, hint, suggested_reply);
                    }
                    if best == board_result(p.config.turn) {
                        replies.record(m);
                    }
                    break;
                }
            }
            if let Some((examples, observations)) = self.board_examples.as_mut().zip(observations) {
                examples.record(
                    board_order::BoardInput::new(&self.grid, p, self.grid.region),
                    p, &observations, None,
                );
            }
            if let Some(m) = best_move {
                // The search result may be a bound and depends on the history.
                // Reuse only the move, as an ordering hint for another visit.
                self.save_hint(p, m);
                if let Some(order) = &mut self.similar_order {
                    let (lower, upper) = original_window;
                    let exact_ko = matches!(best, Value::Ko(_))
                        && lower.is_none_or(|bound| best > bound)
                        && upper.is_none_or(|bound| best < bound);
                    if best == board_result(p.config.turn) || exact_ko {
                        order.record(p, m);
                    }
                }
            }
            Ok(best)
        })();
        epoch.pop(p, previous_prefix);
        result
    }

    #[cfg(test)]
    fn principal_line(&mut self, p: Position, target: Value, mode: OutputMode) -> Result<Line> {
        self.line_in_history(p, target, mode, Epoch::default())
    }

    fn line_in_history(&mut self, mut p: Position, target: Value, mode: OutputMode, mut epoch: Epoch) -> Result<Line> {
        let start_ply = p.history.ply;
        let winner = match (mode, target) {
            (OutputMode::FullTrace, Value::Alive) => Some(Side::Defense),
            (OutputMode::FullTrace, Value::Dead) => Some(Side::Attack),
            _ => None,
        };
        let mut finish = if let Some(winner) = winner {
            let mut search = FinishSearch::new(winner);
            let distance = search.distance(self, p)?;
            Some((search, distance))
        } else {
            None
        };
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
                    deactivations.push((p.history.ply - start_ply, p.resources.pass));
                    p = next;
                    epoch = Epoch::default();
                }
                Inspection::Choose => {
                    epoch.push(p, self.proof(p));
                    let mut children = self.children(p)?;
                    if mode == OutputMode::ValueLine {
                        let hint = self.hint(p);
                        children.sort_by_key(|child| (child.priority != 0, Some(child.movement) != hint));
                    }
                    let mut chosen = None;
                    for successor in children {
                        let child = p.child(&successor);
                        let matches = match &mut finish {
                            Some((search, distance)) => {
                                search.follows(self, p, &successor, &mut epoch, *distance)?
                            }
                            None if mode == OutputMode::ValueLine => {
                                self.preserves_value(p, &successor, &mut epoch, target)?
                            }
                            None => self.child_value(
                                p, &successor, &mut epoch,
                                &mut ReplyOrder::default(), None, None,
                            )? == target,
                        };
                        if matches {
                            if successor.resets_history(&epoch) {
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

    fn preserves_value(
        &mut self, p: Position, child: &Child, epoch: &mut Epoch, target: Value,
    ) -> Result<bool> {
        // If the mover already has the worst value, every legal child attains it.
        if target == board_result(p.config.turn.other()) {
            return Ok(true);
        }
        // The parent's exact value already bounds every child on one side.
        // Check only the other side, keeping the actual history for this move.
        let mut replies = ReplyOrder::default();
        match p.config.turn {
            Side::Defense => Ok(self.child_value(p, child, epoch, &mut replies, None, Some(target))? >= target),
            Side::Attack => Ok(self.child_value(p, child, epoch, &mut replies, Some(target), None)? <= target),
        }
    }

    pub(super) fn solve(&mut self, root: Config, mode: OutputMode) -> Result<Output> {
        self.full_trace = mode == OutputMode::FullTrace;
        self.record_initial_values = mode == OutputMode::InitialValues;
        self.solve_position(Position::root(root), mode)
    }

    pub(super) fn continuation(
        &mut self, root: Config, moves: &[Move], mode: Option<OutputMode>,
    ) -> Result<(Config, Vec<Move>, Option<Result<Output>>)> {
        self.full_trace = mode == Some(OutputMode::FullTrace);
        self.record_initial_values = mode == Some(OutputMode::InitialValues);
        let mut p = Position::root(root);
        let mut epoch = Epoch::default();
        let mut remaining = moves.iter();
        loop {
            match self.inspect(p, &epoch)? {
                Inspection::Retire(next) => {
                    p = next;
                    epoch = Epoch::default();
                }
                Inspection::Finish(end) => {
                    if remaining.next().is_some() {
                        return Err("move after the end of the game");
                    }
                    let output = Output::terminal(end, mode.unwrap_or(OutputMode::Value));
                    return Ok((p.config, Vec::new(), Some(Ok(output))));
                }
                Inspection::Choose => {
                    let children = self.generate_legal_children_in(
                        p.config, p.resources.ko, self.grid.region,
                    );
                    if let Some(movement) = remaining.next() {
                        let child = children.into_iter().find(|child| child.movement == *movement)
                            .ok_or("illegal continuation move")?;
                        let child = self.generated_child(p.config, child, None);
                        if child.resets_history(&epoch) {
                            epoch = Epoch::default();
                        } else {
                            epoch.push(p, None);
                        }
                        p = p.child(&child);
                    } else {
                        let legal = children.map(|child| child.movement).collect();
                        let result = mode.map(|mode| {
                            if mode == OutputMode::Value {
                                self.bounded_continuation_value(root, p, epoch)
                            } else if mode == OutputMode::InitialValues && self.on_demand {
                                self.initial_in_history(p, epoch)
                            } else if epoch.seen.is_empty() && p.resources.ko {
                                self.solve_position(p, mode)
                            } else {
                                let value = self.value(p, &mut epoch, &mut ReplyOrder::default(), None, None)?;
                                self.report_value_in_history(p, value, mode, epoch)
                            }
                        });
                        return Ok((p.config, legal, result));
                    }
                }
            }
        }
    }

    // Translate the replay prefix once. Keep its original resource checkpoints
    // and occupancy union, even when the displayed position is graph node 0.
    fn register_prefix(&mut self, graph: &mut BoardBuilder, epoch: &mut Epoch) -> Result<()> {
        let mut visits: Vec<_> = epoch.seen.drain().collect();
        visits.sort_unstable_by_key(|(_, visit)| visit.ply);
        for (config, visit) in visits {
            let id = graph.register_position(config, &mut self.board_layouts)?;
            epoch.graph_seen.push((id, visit));
        }
        Ok(())
    }

    fn bounded_continuation_value(
        &mut self, root: Config, mut p: Position, mut epoch: Epoch,
    ) -> Result<Output> {
        // The replayed positions and the continuation share IDs for revisit
        // detection and for checking whether a board proof crosses the prefix.
        let mut graph = BoardBuilder::new(self, root, false)?;
        graph.enable_phase_proofs(false);
        self.register_prefix(&mut graph, &mut epoch)?;
        p.node = Some(graph.register_position(p.config, &mut self.board_layouts)?);
        self.pending_graph = Some(Box::new(graph));

        Self::value_with_endpoint_checks(p.config.turn, |alpha, beta| {
            self.value(p, &mut epoch, &mut ReplyOrder::default(), alpha, beta)
        }).map(Output::value_only)
    }

    fn value_with_endpoint_checks(
        turn: Side, mut evaluate: impl FnMut(Option<Value>, Option<Value>) -> Result<Value>,
    ) -> Result<Value> {
        // Equality at the window boundary keeps the search open. A result at
        // either extreme then determines the exact value.
        let alive = (Some(Value::Alive), None);
        let dead = (None, Some(Value::Dead));
        // At a child of the displayed position, first test the win for
        // the side that just played. A single refutation can close this
        // window and guide the next search through the shared graph.
        let windows = if turn == Side::Defense { [dead, alive] } else { [alive, dead] };
        for (alpha, beta) in windows {
            let value = evaluate(alpha, beta)?;
            if matches!(value, Value::Alive | Value::Dead) {
                return Ok(value);
            }
        }
        evaluate(None, None)
    }

    fn solve_position(&mut self, mut p: Position, mode: OutputMode) -> Result<Output> {
        // MAX_WORK bounds the number of placements on a line and keeps the
        // moments and exact rational comparisons within i128.
        let trace = mode == OutputMode::FullTrace;
        let root = p.config;
        if let Inspection::Finish(end) = self.inspect(p, &Epoch::default())? {
            return Ok(Output::terminal(end, mode));
        }
        if !self.use_board_proofs {
            return self.complete(p, mode);
        }

        if self.on_demand {
            // Initial-move output needs every root edge, even after a winning move is found.
            if mode == OutputMode::InitialValues {
                return self.initial_in_history(p, Epoch::default());
            }
            let mut graph = BoardBuilder::new(self, root, !mode.includes_initial())?;
            graph.enable_phase_proofs(true);
            self.pending_graph = Some(Box::new(graph));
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
                    return self.report_value(p, board_result(winner), mode);
                }
                value => {
                    self.demand_guide = None;
                    return self.report_value(p, value?, mode);
                }
            }
        }

        if let Some(winner) = self.prepare_board_proofs(root, !trace)? {
            return Ok(Output::value_only(board_result(winner)));
        }
        p.node = Some(0);
        self.complete(p, mode)
    }

    fn complete(&mut self, p: Position, mode: OutputMode) -> Result<Output> {
        let value = self.value(p, &mut Epoch::default(), &mut ReplyOrder::default(), None, None)?;
        self.report_value(p, value, mode)
    }

    fn report_value(&mut self, p: Position, value: Value, mode: OutputMode) -> Result<Output> {
        self.report_value_in_history(p, value, mode, Epoch::default())
    }

    fn report_value_in_history(
        &mut self, p: Position, value: Value, mode: OutputMode, epoch: Epoch,
    ) -> Result<Output> {
        if mode == OutputMode::InitialValues {
            return self.initial_from_graph_value(p, value, epoch);
        }
        let mut output = Output::value_only(value);
        if mode.includes_line() {
            output.line = optional_work(self.line_in_history(p, value, mode, epoch.clone()))?;
        }
        if mode.includes_initial() {
            output.initial = optional_work(self.initial_values(p, Some(value), epoch))?;
        }
        Ok(output)
    }
}

pub(super) struct Output {
    pub(super) value: Value,
    pub(super) initial: Option<Vec<(Move, Value)>>,
    pub(super) line: Option<Line>,
}

impl Output {
    fn terminal(end: Ending, mode: OutputMode) -> Self {
        Self {
            value: end.value(),
            initial: mode.includes_initial().then(Vec::new),
            line: mode.includes_line().then(|| Line {
                steps: Vec::new(),
                deactivations: Vec::new(),
                end,
            }),
        }
    }

    fn value_only(value: Value) -> Self {
        Self { value, initial: None, line: None }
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
mod tests;

#[cfg(test)]
mod captures_against_oracle;
