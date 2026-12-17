//! Tsumego-spec search with a live target-region rule for legal moves.
use std::{collections::HashMap, num::NonZeroU8};

use smallvec::SmallVec;

mod attack_order;
mod board_builder;
mod board_graph;
mod board_order;
mod closed_dame;
mod cnn_order;
mod defense_order;
mod entry_cache;
mod eye_order;
mod finite_proof;
mod finish;
mod history;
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

    fn capturable(&mut self, board: Board, goal: usize) -> Result<bool> {
        let target = self.grid.block(goal, board.stones(Side::Defense));
        let liberties = self.grid.adjacent(target) & !board.occupied();
        self.capturable_chain(board, target, liberties)
    }

    fn capturable_chain(&mut self, mut board: Board, target: Bits, mut liberties: Bits) -> Result<bool> {
        let wall = self.grid.walls[Side::Defense as usize];
        loop {
            self.charge()?;
            self.attack_states += 1;
            let defenders = board.stones(Side::Defense) & !wall.stones;
            if target & (wall.adjacent | wall.stones) != 0 || liberties & !self.grid.region != 0 {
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
            // Filling liberties only removes whole chains, so a surviving
            // target cannot change shape during this test.
            if board.stones(Side::Defense) & target == 0 {
                return Ok(true);
            }
            liberties = self.grid.adjacent(target) & !board.occupied();
        }
    }

    fn board_end(&mut self, c: Config, cache_life: bool) -> Result<Option<Side>> {
        // Enclosure derives the current wall from the full board. Only
        // the life test uses a local cache key.
        if c.goals == 0 || self.grid.enclosed_target_is_dead(c.board, c.goals) {
            return Ok(Some(Side::Attack));
        }
        self.board_life(c, cache_life)
    }

    fn board_life(&mut self, c: Config, cache_life: bool) -> Result<Option<Side>> {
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
            let target = self.grid.block(goal, board.stones(Side::Defense));
            let liberties = self.grid.adjacent(target) & !board.occupied();
            let mut joined = SmallVec::<[Board; 2]>::new();
            for placement in self.grid.shared_eye_joins(board, target, liberties) {
                let virtual_board = placement.board;
                if self.grid.joined_chain_has_board_life(placement) {
                    return Ok(Some(Side::Defense));
                }
                joined.push(virtual_board);
            }
            if !self.capturable_chain(board, target, liberties)? {
                return Ok(Some(Side::Defense));
            }
            for virtual_board in joined {
                if !self.capturable(virtual_board, goal)? {
                    return Ok(Some(Side::Defense));
                }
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

    fn children(&mut self, p: Position) -> Result<Vec<Child>> {
        let c = p.config;
        let ko_enabled = p.resources.ko;
        let Some(id) = p.node.map(|id| id as usize) else {
            return Ok(self
                .generate_children(c, ko_enabled)
                .map(|child| self.generated_child(c, child, None))
                .collect());
        };
        self.ensure_demand_edges(id)?;
        let (edges, pending) = if let Some(graph) = &self.pending_graph {
            (&graph.edges[graph.nodes[id].edges()], Some(graph))
        } else {
            (&self.board_graph.edges[self.board_graph.nodes[id].edges()], None)
        };
        let mut children = Vec::with_capacity(edges.len());
        children.extend(edges.iter()
            .filter_map(|edge| {
                if !ko_enabled && edge.requires_ko(c.ban) {
                    return None;
                }
                if edge.deferred() {
                    // Only plain, non-capturing placements are deferred.
                    // Their stones, surviving goals and next ban are determined here.
                    let Move::Play(q) = edge.movement() else { unreachable!() };
                    let mut config = Config { turn: c.turn.other(), ban: None, ..c };
                    config.board.0[c.turn as usize] |= 1 << q;
                    return Some(Child {
                        movement: edge.movement(),
                        node: None,
                        config,
                        irreversible: edge.irreversible(),
                        irreversible_if_fresh: edge.irreversible_if_fresh(),
                        priority: 3,
                        large_atari: edge.large_atari(),
                    });
                }
                let (config, winner) = if let Some(graph) = pending {
                    let child = edge.child() as usize;
                    (graph.config(child), graph.known_terminal(child).flatten())
                } else {
                    let child = &self.board_graph.nodes[edge.child() as usize];
                    (child.config(&self.board_graph.layouts), child.terminal())
                };
                Some(Child {
                    movement: edge.movement(),
                    node: Some(edge.child()),
                    config,
                    irreversible: edge.irreversible(),
                    irreversible_if_fresh: edge.irreversible_if_fresh(),
                    priority: Self::move_priority(c, config, winner),
                    large_atari: edge.large_atari(),
                })
            }));
        Ok(children)
    }

    fn generated_child(&self, parent: Config, child: BoardMove, node: Option<u32>) -> Child {
        let winner = child.terminal.or_else(|| {
            self.end.get(&self.grid.terminal_key(child.config)).copied().flatten()
        });
        Child {
            movement: child.movement,
            node,
            config: child.config,
            irreversible: child.irreversible,
            irreversible_if_fresh: child.irreversible_if_fresh,
            priority: Self::move_priority(parent, child.config, winner),
            large_atari: child.large_atari,
        }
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
        self.graph_children(c, ko_enabled, false)
    }

    fn graph_children(
        &self, c: Config, ko_enabled: bool, check_death: bool,
    ) -> impl Iterator<Item = BoardMove> + '_ {
        let walls = self.grid.current_walls(c.board);
        let region = self.grid.region_with_walls(c, walls);
        let omitted = self.omitted_target_dame(c, region, walls[Side::Attack as usize]);
        self.plays_with_walls(c, ko_enabled, region & !omitted, walls, check_death)
    }

    fn omitted_target_dame(&self, c: Config, region: Bits, attack: Bits) -> Bits {
        if c.turn == Side::Defense {
            return defense_order::target_dame_regions(&self.grid, c.board, c.goals, attack);
        }
        if self.full_trace || !c.goals.is_power_of_two() {
            return 0;
        }

        // Every target dame touches a permanent attack stone. Its placement
        // is legal, but the current ko ban may price it differently.
        let ban = c.ban.map_or(0, |point| 1 << point);
        let free = region & !c.board.occupied() & !ban;
        if free == 0 || free.is_power_of_two() {
            return 0;
        }
        let dame = free & defense_order::target_dame_regions(&self.grid, c.board, c.goals, attack);
        dame & dame.saturating_sub(1)
    }

    #[cfg(test)]
    fn generate_children_in(
        &self, c: Config, ko_enabled: bool, region: Bits,
    ) -> impl Iterator<Item = BoardMove> + '_ {
        let walls = self.grid.current_walls(c.board);
        let omitted = self.omitted_target_dame(c, region, walls[Side::Attack as usize]);
        self.plays_with_walls(c, ko_enabled, region & !omitted, walls, false)
    }

    fn generate_legal_children_in(
        &self, c: Config, ko_enabled: bool, region: Bits,
    ) -> impl Iterator<Item = BoardMove> + '_ {
        self.plays_with_walls(c, ko_enabled, region, self.grid.current_walls(c.board), false)
    }

    fn plays_with_walls(
        &self, c: Config, ko_enabled: bool, region: Bits, walls: [Bits; 2], check_death: bool,
    ) -> impl Iterator<Item = BoardMove> + '_ {
        let turn = c.turn.other();
        // All candidate plays start from the same board. Different opposing
        // chains do not share edges, so one capture cannot open a liberty
        // for a different opposing chain.
        let mut captures = OpponentCaptures::default();
        let mut forced_connections = None;
        let mut room = closed_dame::AttackRoom::default();
        let plays = points(region & !c.board.occupied()).filter_map(move |q| {
            if !ko_enabled && c.ban == Some(q as u8) {
                return None;
            }
            let captured = captures.at(&self.grid, c.board, turn, q, walls[turn as usize]);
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
                            || self.grid.has_two_sealed_pockets(board, block, liberties)
                            || self.grid.shared_eye_joins(board, block, liberties)
                                .any(|joined| self.grid.joined_chain_has_board_life(joined))))
            {
                // An outside liberty or two sealed pockets keep the target alive.
                Some(Side::Defense)
            } else {
                None
            };
            let large_atari = if on_wall && liberties.count_ones() <= 1 {
                // Placement uses only the local segment of a chain on a wall.
                let chain = self.grid.block(q, board.stones(c.turn));
                chain.count_ones() >= 3
                    && (self.grid.adjacent(chain) & !board.occupied()).is_power_of_two()
            } else {
                liberties.is_power_of_two() && block.count_ones() >= 3
            };
            // A stone added to a goal's chain or to a chain with outside
            // stones can only leave with that chain. Lost goals and captured
            // outside stones cannot return to the configuration.
            let irreversible = external_liberty
                || goals != c.goals
                || joins_goal
                || (captured | block) & !self.grid.region != 0;
            // For a remaining move the protected chains survive. All
            // originally empty connection points other than q are still
            // empty, and q is now in block.
            let irreversible_if_fresh = !irreversible
                && block & *forced_connections.get_or_insert_with(|| self.grid.forced_connections(c, walls)) != 0;
            let terminal = if check_death && terminal.is_none() {
                debug_assert_eq!(c.turn, Side::Attack);
                // Only the played chain can join the existing wall, unless a
                // capture opened new exterior liberties for other chains too.
                let wall = if captured & !self.grid.region != 0 {
                    self.grid.external_stones(board, self.grid.on_board & !board.occupied(), c.turn)
                } else {
                    walls[c.turn as usize] | if external_liberty { block } else { 0 }
                };
                #[cfg(any(test, debug_assertions))]
                assert_eq!(wall, self.grid.current_walls(board)[Side::Attack as usize]);
                self.grid.attack_encloses(board, goals, wall, walls[0], &mut room)
                    .then_some(Side::Attack)
            } else {
                terminal
            };
            Some(BoardMove {
                movement: Move::Play(q),
                config: Config {
                    board,
                    turn,
                    ban,
                    goals,
                },
                irreversible,
                irreversible_if_fresh,
                terminal,
                large_atari,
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
            irreversible_if_fresh: false,
            terminal: None,
            large_atari: false,
        })).inspect(|_| self.generated_moves.set(self.generated_moves.get() + 1))
    }

    fn opponent_terminal_points(&self, config: Config, candidates: Bits) -> Bits {
        let opponent = config.turn.other();
        let targets = self.grid.connected(config.goals, config.board.stones(Side::Defense));
        let liberties = self.grid.adjacent(targets) & !config.board.occupied();
        // A single capture must fill the last liberty of every surviving goal.
        if opponent == Side::Attack && !liberties.is_power_of_two() {
            return 0;
        }
        // The current ban restricts this mover. The hypothetical extra play
        // belongs to the other side and is neither a pass nor a resource use.
        let hypothetical = Config { turn: opponent, ban: None, ..config };
        let region = liberties & candidates;
        let walls = self.grid.current_walls(config.board);
        let omitted = if opponent == Side::Defense {
            self.omitted_target_dame(hypothetical, region, walls[0])
        } else {
            0
        };
        self.plays_with_walls(hypothetical, false, region & !omitted, walls, false)
            .filter_map(|reply| match reply.movement {
                Move::Play(point) if reply.terminal == Some(opponent) => Some(1 << point),
                _ => None,
            })
            .fold(0, |threats, point| threats | point)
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
        if !graph.defer_placements || id == 0 || graph.nodes[id as usize].expanded() {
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
            let before = graph.layout_count();
            next.node = Some(graph.materialize(parent_id, child.movement, next.config)?);
            self.board_layouts += (graph.layout_count() - before) as u64;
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
                    Some(crate::Point::new(origin.x + (q % width) as u8, origin.y + (q / width) as u8))
                }
            };
            notify(point, value);
        }
    }

    fn initial_values(&mut self, p: Position, value: Option<Value>, mut epoch: Epoch) -> Result<Vec<(Move, Value)>> {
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
                Move::Play(q) => std::cmp::Reverse(self.grid.edges[q].count_ones()),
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
                    let mut replies = ReplyOrder { suggested: sibling_reply, ..ReplyOrder::default() };
                    let score = self.child_value(p, successor, &mut epoch, &mut replies, alpha, beta)?;
                    sibling_reply = replies.winning.or(sibling_reply);
                    Ok(score)
                })?
            } else {
                self.child_value(
                    p, successor, &mut epoch,
                    &mut ReplyOrder::default(), None, None,
                )?
            };
            self.record_initial_value(successor.movement, value);
            results.push((i, (successor.movement, value)));
        }
        results.sort_unstable_by_key(|&(i, _)| i);
        Ok(results.into_iter().map(|(_, pair)| pair).collect())
    }

    fn extra_initial_values(&mut self, p: Position, epoch: &mut Epoch) -> Result<Vec<(Move, Value)>> {
        let c = p.config;
        let walls = self.grid.current_walls(c.board);
        let search_region = self.grid.region_with_walls(c, walls);
        let search_region = search_region & !self.omitted_target_dame(c, search_region, walls[0]);
        let extra_region = self.grid.region & !search_region & !c.board.occupied();
        if extra_region == 0 {
            return Ok(Vec::new());
        }
        let moves: Vec<_> = self.generate_legal_children_in(c, p.resources.ko, extra_region)
            .take_while(|child| child.movement != Move::Pass).collect();
        let previous_prefix = epoch.push(p, self.proof(p));
        let values = moves.into_iter().map(|movement| {
            // Register the successor without extending the restricted root's
            // edges. A later return to that position uses the search rules.
            let node = if let Some(graph) = &mut self.pending_graph {
                let before = graph.layout_count();
                let node = graph.register_position(movement.config)?;
                self.board_layouts += (graph.layout_count() - before) as u64;
                Some(node)
            } else {
                None
            };
            let child = self.generated_child(c, movement, node);
            let mut replies = ReplyOrder::default();
            let value = if node.is_none() && p.node.is_some() {
                let mut past = Epoch::from_seen(self.reference_history(epoch));
                self.child_value(p, &child, &mut past, &mut replies, None, None)?
            } else {
                self.child_value(p, &child, epoch, &mut replies, None, None)?
            };
            self.record_initial_value(child.movement, value);
            Ok((child.movement, value))
        }).collect();
        epoch.pop(p, previous_prefix);
        values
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
        let before = graph.layout_count();
        let mut visits: Vec<_> = epoch.seen.drain().collect();
        visits.sort_unstable_by_key(|(_, visit)| visit.ply);
        for (config, visit) in visits {
            let id = graph.register_position(config)?;
            epoch.graph_seen.push((id, visit));
        }
        self.board_layouts += (graph.layout_count() - before) as u64;
        Ok(())
    }

    fn initial_in_history(&mut self, mut p: Position, mut epoch: Epoch) -> Result<Output> {
        // Only node 0 retains all siblings after a free winning terminal.
        // Its ancestors are still eligible for first-revisit adjudication.
        let mut graph = BoardBuilder::new(self, p.config, false)?;
        graph.enable_phase_proofs(!p.resources.ko);
        graph.defer_placements = self.alpha_beta;
        self.register_prefix(&mut graph, &mut epoch)?;
        p.node = Some(0);
        self.pending_graph = Some(Box::new(graph));
        let initial = self.initial_values(p, None, epoch.clone())
            .and_then(|mut initial| {
                initial.extend(self.extra_initial_values(p, &mut epoch)?);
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
        }.expect("pass is a legal first move");
        Ok(Output { value, initial: Some(initial), line: None })
    }

    fn bounded_continuation_value(
        &mut self, root: Config, mut p: Position, mut epoch: Epoch,
    ) -> Result<Output> {
        // The replayed positions and the continuation share IDs for revisit
        // detection and for checking whether a board proof crosses the prefix.
        let mut graph = BoardBuilder::new(self, root, false)?;
        graph.enable_phase_proofs(false);
        self.register_prefix(&mut graph, &mut epoch)?;
        let before = graph.layout_count();
        p.node = Some(graph.register_position(p.config)?);
        self.board_layouts += (graph.layout_count() - before) as u64;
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
        &mut self, p: Position, value: Value, mode: OutputMode, mut epoch: Epoch,
    ) -> Result<Output> {
        if mode == OutputMode::InitialValues {
            let Some(mut extras) = optional_work(self.extra_initial_values(p, &mut epoch))? else {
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
                values.append(&mut extras);
                values
            });
            return Ok(output);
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
mod tests {
    use super::*;
    use super::{board_graph::BoardNode, history::History};

    #[test]
    fn defending_dame_is_excluded_only_when_bound_by_a_target_chain() {
        let domain = 0x7fff << 5;
        let grid = Grid::new(5, 5, domain).unwrap();
        let wall = (1 << 5) | (1 << 6);
        let defenders = (0b11 << 7) | (0b11 << 12) | (0b1111 << 15) | (1 << 24);
        let search = Search::new(grid, 100, true, false);
        let config = Config {
            board: Board([wall, defenders]),
            turn: Side::Defense,
            ban: None,
            goals: 1 << 7,
        };
        let searched = |position, movement| {
            search.generate_children_in(position, true, domain)
                .any(|child| child.movement == movement)
        };
        for point in [10, 11] {
            let movement = Move::Play(point);
            assert!(!searched(config, movement));
            assert!(searched(Config { goals: 1 << 24, ..config }, movement));
        }
        assert!(searched(config, Move::Pass));
    }

    #[test]
    fn attack_tightens_shared_liberties_before_filling_its_own_eye() {
        // White to play after 16 moves. A7 fills the white chain's own eye.
        // C8 and A4 both put the black target in atari.
        let mut board = Board([0, 0]);
        let rows = [
            "WW.BWWW.", ".WBBWWW.", "WWBW....", "WBBW....",
            ".BW.....", "BBW.....", "WW......", "........",
        ];
        for (q, stone) in rows.into_iter().flat_map(str::bytes).enumerate() {
            match stone {
                b'W' => board.0[0] |= 1 << q,
                b'B' => board.0[1] |= 1 << q,
                _ => {}
            }
        }
        let c = Config { board, goals: 1 << 11, turn: Side::Attack, ban: None };
        let mut grid = Grid::new(8, 8, 0x03030f070f3f).unwrap();
        grid.validate(board, c.goals).unwrap();
        grid.anchor_walls(board, c.goals);
        let search = Search::new(grid, 10_000, true, false);
        let order = |q| {
            let mv = search.generate_children(c, true)
                .find(|m| m.movement == Move::Play(q)).unwrap();
            let child = search.generated_child(c, mv, None);
            search.candidate_order(c, &child, None, None, 0)
        };
        assert!(order(2) < order(8));
        assert!(order(32) < order(8));
    }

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
                irreversible_if_fresh: child.irreversible_if_fresh,
                priority: Search::move_priority(config, child.config, child.terminal),
                large_atari: child.large_atari,
            };
            search.candidate_order(config, &child, None, reply, 0)
        };

        let atari = Move::Play(4);
        assert_eq!(order(atari, None), CandidateOrder::IsolatedAtari);
        assert_eq!(order(Move::Play(7), None), CandidateOrder::Ordinary);
        assert!(order(atari, None) < order(Move::Pass, None));
        assert_eq!(order(atari, Some(atari)), CandidateOrder::SiblingReply);
    }

    #[test]
    fn a_three_stone_chain_with_one_liberty_is_ordered_after_pass() {
        let grid = Grid::new(4, 2, 0xff).unwrap();
        let mut search = Search::new(grid, 100, true, false);
        let play = Move::Play(2);
        // Before the move, the upper row has the played side's stones at a
        // and b. The opposing stones below leave d as the only liberty.
        for (mover_stones, opponent_stones, large_atari) in [
            (0b0011, 0b0111_0000, true),
            (0b0010, 0b0111_0001, false),
            (0b0011, 0b0011_0000, false),
        ] {
            for turn in [Side::Attack, Side::Defense] {
                let board = if turn == Side::Attack {
                    Board([mover_stones, opponent_stones])
                } else {
                    Board([opponent_stones, mover_stones])
                };
                let config = Config {
                    board,
                    turn,
                    ban: None,
                    goals: 1 << board.stones(Side::Defense).trailing_zeros(),
                };
                let children = search.children(Position::root(config)).unwrap();
                let child = children.iter().find(|child| child.movement == play).unwrap();
                let pass = children.iter().find(|child| child.movement == Move::Pass).unwrap();
                assert_eq!(child.large_atari, large_atari);
                let pass_order = search.candidate_order(config, pass, Some(play), Some(play), 0);
                let play_order = search.candidate_order(config, child, Some(play), Some(play), 0);
                assert_eq!(play_order > pass_order, large_atari);
            }
        }
    }

    #[test]
    fn captures_rank_between_hints_and_ordinary_moves() {
        let grid = Grid::new(4, 4, 0xffff).unwrap();
        let mut search = Search::new(grid, 100, true, false);
        let capture = Move::Play(4);
        let hint = Move::Play(6);
        let ordinary = Move::Play(8);
        let atari = 1 | (1 << 15);
        for (turn, board, goals) in [
            (Side::Attack, Board([2, atari]), 1 << 15),
            (Side::Defense, Board([atari, 2]), 2),
        ] {
            let config = Config { board, turn, goals, ban: None };
            let children = search.children(Position::root(config)).unwrap();
            let rank = |movement, reply| {
                let child = children.iter().find(|child| child.movement == movement).unwrap();
                search.candidate_order(config, child, Some(hint), reply, 0)
            };
            let capture_rank = rank(capture, Some(capture));
            let hint_rank = rank(hint, None);
            let reply_rank = rank(ordinary, Some(ordinary));
            assert_eq!(capture_rank, CandidateOrder::Capture);
            assert_eq!(hint_rank, CandidateOrder::CachedHint);
            assert_eq!(reply_rank, CandidateOrder::SiblingReply);
            assert_eq!(rank(ordinary, None), CandidateOrder::Ordinary);
            assert!(hint_rank < capture_rank && capture_rank < reply_rank);
        }
    }

    #[test]
    fn a_capture_creating_a_ko_keeps_its_usual_order() {
        let grid = Grid::new(5, 5, (1 << 25) - 1).unwrap();
        let mut search = Search::new(grid, 100, true, false);
        let attackers = (1 << 7) | (1 << 11) | (1 << 13) | (1 << 17);
        let goal = 1 << 24;
        let defenders = (1 << 2) | (1 << 6) | (1 << 8) | goal;
        let config = Config {
            board: Board([attackers, defenders]),
            goals: goal,
            turn: Side::Defense,
            ban: None,
        };
        search.grid.validate(config.board, config.goals).unwrap();
        let children = search.children(Position::root(config)).unwrap();
        let capture = children.iter().find(|child| child.movement == Move::Play(12)).unwrap();
        assert_eq!(capture.config.ban, Some(7));
        assert_eq!(
            search.candidate_order(config, capture, None, None, 0),
            CandidateOrder::IsolatedAtari,
        );
    }

    #[test]
    fn attack_siblings_agree_with_separate_enclosure_checks() {
        // Cover partial move regions, including captures that expose new
        // exterior air. Test both a single goal and all defending stones.
        let mut exposed = false;
        let mut grew = false;
        for layout in 0..3u32.pow(9) {
            let mut cells = layout;
            let mut board = Board([0; 2]);
            for point in 0..9 {
                let stone = cells % 3;
                cells /= 3;
                if stone != 0 {
                    board.0[stone as usize - 1] |= 1 << point;
                }
            }
            let defense = board.stones(Side::Defense);
            if defense == 0 {
                continue;
            }
            let region = (layout.wrapping_mul(1_664_525) ^ (layout >> 3)) as Bits & 511;
            let mut grid = Grid::new(3, 3, region).unwrap();
            let goal = defense & defense.wrapping_neg();
            if grid.validate(board, goal).is_err() {
                continue;
            }
            grid.anchor_walls(board, goal);
            let search = Search::new(grid, 100, true, true);
            let walls = search.grid.current_walls(board);
            for goals in [goal, defense] {
                let c = Config { board, goals, turn: Side::Attack, ban: None };
                for child in search.plays_with_walls(c, true, region, walls, true) {
                    if child.movement == Move::Pass || child.config.goals == 0 {
                        continue;
                    }
                    let after = child.config.board;
                    let new_wall = search.grid.current_walls(after)[Side::Attack as usize];
                    exposed |= defense & !after.occupied() & !region != 0;
                    grew |= new_wall != walls[Side::Attack as usize];
                    let dead = search.grid.enclosed_target_is_dead(after, child.config.goals);
                    assert_eq!(child.terminal, dead.then_some(Side::Attack));
                }
            }
        }
        assert!(exposed && grew);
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
                    let expected: Vec<_> = reference.generate_children_in(c, true, region).collect();
                    let observed: Vec<_> = search.generate_children_in(c, true, region).collect();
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
    fn an_immediate_paid_ko_return_closes_the_window_without_expanding_the_reply_node() {
        let grid = Grid::new(5, 5, (1 << 25) - 1).unwrap();
        let ko_stones = (1 << 12) | (1 << 16) | (1 << 18) | (1 << 22);
        let other_stones = (1 << 7) | (1 << 11) | (1 << 13);
        for (mover, board, goals, expected) in [
            (
                Side::Defense, Board([ko_stones, other_stones]), 1 << 7, "Ko(0,-1/2,0,-1/4)",
            ),
            (
                Side::Attack, Board([other_stones, ko_stones]), 1 << 16, "Ko(0,1/2,0,1/4)",
            ),
        ] {
            let config = Config { board, turn: mover, ban: Some(17), goals };
            grid.validate(board, goals).unwrap();
            let mut search = Search::new(grid.clone(), 1000, true, true);
            search.pending_graph = Some(Box::new(BoardBuilder::new(&mut search, config, true).unwrap()));
            let parent = Position { node: Some(0), ..Position::root(config) };
            let child = search.children(parent).unwrap().into_iter()
                .find(|child| child.movement == Move::Play(17)).unwrap();
            assert!(!child.irreversible);
            let next = parent.child(&child);
            let node = next.node.unwrap() as usize;
            let reply = search.generate_children(next.config, true)
                .find(|reply| reply.movement == Move::Play(12)).unwrap();
            assert_eq!(reply.config, parent.config);
            assert!(!reply.irreversible);
            let mut epoch = Epoch::default();
            epoch.push(parent, None);
            let (_, bound) = next.paid_ko_return(parent, parent.history.checkpoint()).unwrap();
            assert_eq!(bound.to_string(), expected);
            let (alpha, beta) = match mover {
                Side::Defense => (Some(bound), None),
                Side::Attack => (None, Some(bound)),
            };
            let expanded = search.board_states;
            assert_eq!(
                search.child_value(parent, &child, &mut epoch, &mut ReplyOrder::default(), alpha, beta),
                Ok(bound),
            );
            assert_eq!(search.board_states, expanded);
            assert!(!search.pending_graph.as_ref().unwrap().nodes[node].expanded());

            // Resolve board terminals separately to count only recursive reads.
            let children = search.children(next).unwrap();
            assert_eq!(search.immediate_board_win(next.config.turn, &children), Ok(None));
            let expanded = search.board_states;
            let evaluated = search.rule_states;
            assert_eq!(search.value(next, &mut epoch, &mut ReplyOrder::default(), alpha, beta), Ok(bound));
            assert_eq!(search.rule_states - evaluated, 2);
            assert_eq!(search.board_states, expanded);
        }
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
        let children: Vec<_> = search.generate_children_in(root, true, search.grid.region).collect();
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
    fn two_forced_connections_cut_only_a_fresh_point() {
        // The black wall has an outside liberty at (4, 0). White can
        // reach its target through (1, 1) and (2, 1), both under that wall.
        let domain = ((1 << 10) - 1) & !(1 << 4);
        let board = Board([0b0_1110, 1 << 8]);
        let goals = 1 << 8;
        let mut grid = Grid::new(5, 2, domain).unwrap();
        grid.anchor_walls(board, goals);
        let mut search = Search::new(grid, 1_000, true, true);
        let config = Config { board, goals, turn: Side::Defense, ban: None };
        let p = Position::root(config);
        let play = Move::Play(5);
        let child = search.children(p).unwrap().into_iter()
            .find(|candidate| candidate.movement == play).unwrap();
        assert!(!child.irreversible);
        assert!(child.irreversible_if_fresh);

        // Allow all legal replies and paid ko recaptures. Without an
        // already-known irreversible move, the new stone must persist.
        let after = child.config;
        let mut visited = std::collections::HashSet::from([after]);
        let mut pending = vec![after];
        while let Some(config) = pending.pop() {
            assert_ne!(config.board.stones(Side::Defense) & (1 << 5), 0);
            for next in search.generate_legal_children_in(config, true, domain) {
                if !next.irreversible && visited.insert(next.config) {
                    pending.push(next.config);
                }
            }
        }

        let mut epoch = Epoch::default();
        epoch.push(p, None);
        assert!(child.resets_history(&epoch));
        let earlier = Config {
            board: Board([board.0[0], board.0[1] | (1 << 5)]),
            ..config
        };
        let visited = Position::root(earlier);
        let saved = epoch.push(visited, None);
        assert!(!child.resets_history(&epoch));
        epoch.pop(visited, saved);
        assert!(child.resets_history(&epoch));
        assert!(!child.resets_history(&Epoch::from_seen(
            [(earlier, visited.history.checkpoint())].into(),
        )));

        let with_gap = Config { board: Board([board.0[0] & !(1 << 1), board.0[1]]), ..config };
        let mut grid = Grid::new(5, 2, domain).unwrap();
        grid.anchor_walls(with_gap.board, goals);
        let mut search = Search::new(grid, 1_000, true, true);
        let child = search.children(Position::root(with_gap)).unwrap().into_iter()
            .find(|candidate| candidate.movement == play).unwrap();
        assert!(!child.irreversible_if_fresh);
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
    fn endpoint_search_matches_exact_search_after_a_replayed_move() {
        for layout in 0..3_u32.pow(6) {
            let mut cells = layout;
            let mut board = Board([0; 2]);
            for point in 0..6 {
                let stone = cells % 3;
                if stone != 0 {
                    board.0[(stone - 1) as usize] |= 1 << point;
                }
                cells /= 3;
            }
            let Some(target) = points(board.stones(Side::Defense)).next() else {
                continue;
            };
            let goals = 1 << target;
            let mut grid = Grid::new(3, 2, 63).unwrap();
            if grid.validate(board, goals).is_err() {
                continue;
            }
            grid.anchor_walls(board, goals);

            for turn in [Side::Attack, Side::Defense] {
                let config = Config { board, goals, turn, ban: None };
                let root = Position::root(config);
                let mut reference = Search::new(grid.clone(), 100_000, true, true);
                if reference.board_end(config, true).unwrap().is_some() {
                    continue;
                }
                let children: Vec<_> = reference.generate_legal_children_in(
                    config, true, reference.grid.region,
                ).collect();
                for child in children {
                    let movement = child.movement;
                    let child = reference.generated_child(config, child, None);
                    let after = root.child(&child);
                    let mut epoch = Epoch::default();
                    if !child.irreversible {
                        epoch.push(root, None);
                    }

                    let mut exact = Search::new(grid.clone(), 100_000, true, true);
                    let expected = exact.value(
                        after, &mut epoch.clone(), &mut ReplyOrder::default(), None, None,
                    ).unwrap();
                    let mut bounded = Search::new(grid.clone(), 100_000, true, true);
                    let actual = bounded.bounded_continuation_value(config, after, epoch);
                    assert_eq!(actual.unwrap().value, expected, "{config:?}, {movement:?}");
                }
            }
        }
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
        search.pending_graph = Some(Box::new(BoardBuilder::new(&mut search, config, true).unwrap()));
        let p = Position { node: Some(0), ..Position::root(config) };
        let mut replies = ReplyOrder::default();
        assert_eq!(search.entry_value(p, &mut replies, Some(Value::Dead), None), Ok(Value::Dead));
        let evaluated = search.rule_states;
        assert_eq!(search.entry_value(p, &mut ReplyOrder::default(), None, None), Ok(Value::Dead));
        assert_eq!(search.rule_states, evaluated);
        assert_eq!(search.entries.winner(0, p.resources.index()), Some(Side::Attack));
    }

    #[test]
    fn a_permanent_wall_separates_moves_and_board_terminal_facts() {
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
            .generate_children_in(root, true, search.grid.region)
            .find(|child| child.movement == Move::Play(4))
            .unwrap()
            .config;
        assert!(!search.generate_children(root, true)
            .any(|child| child.movement == Move::Play(4)));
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
    fn first_move_values_include_legal_moves_outside_the_search_region() {
        let wall = (0..5).fold(0, |stones, y| stones | (1 << (y * 5 + 2)));
        let root = Config {
            board: Board([wall, 1]),
            turn: Side::Attack,
            goals: 1,
            ban: None,
        };
        let domain = ((1 << 25) - 1) & !(1 << 3);
        let mut grid = Grid::new(5, 5, domain).unwrap();
        grid.anchor_walls(root.board, root.goals);
        let mut search = Search::new(grid.clone(), 100_000, true, true);
        search.configure_on_demand();
        let (_, legal, output) = search.continuation(root, &[], Some(OutputMode::InitialValues)).unwrap();
        let output = output.unwrap().unwrap();
        let values = output.initial.unwrap();
        assert_eq!(values.len(), legal.len());
        assert!(legal.iter().all(|movement| values.iter().any(|(m, _)| m == movement)));
        assert_eq!(values.iter().map(|&(_, value)| value).min(), Some(output.value));

        let remote = Move::Play(4);
        assert!(legal.contains(&remote));
        assert!(!search.children(Position { node: Some(0), ..Position::root(root) }).unwrap()
            .iter().any(|child| child.movement == remote));
        let mut replay = Search::new(grid, 100_000, true, true);
        let (position, _, _) = replay.continuation(root, &[remote], None).unwrap();
        assert_ne!(position.board.stones(Side::Attack) & (1 << 4), 0);
    }

    #[test]
    fn attack_dame_is_reduced_in_search_but_each_first_move_is_reported() {
        let root = Config {
            board: Board([(1 << 5) | (1 << 6), (0b11 << 7) | (0b11 << 12) | (0b1111 << 15)]),
            turn: Side::Attack,
            goals: 1 << 7,
            ban: None,
        };
        let mut grid = Grid::new(5, 5, ((1 << 25) - 1) & !0b11).unwrap();
        grid.anchor_walls(root.board, root.goals);
        let first = Move::Play(10);
        let second = Move::Play(11);
        let search = Search::new(grid.clone(), 100_000, true, true);
        let moves = |config, ko| search.generate_children(config, ko)
            .map(|child| child.movement).collect::<Vec<_>>();
        let regular = moves(root, true);
        assert!(regular.contains(&first) && !regular.contains(&second));
        let with_ban = Config { ban: Some(10), ..root };
        let paid = moves(with_ban, true);
        assert!(paid.contains(&first) && paid.contains(&second));
        let no_ko = moves(with_ban, false);
        assert!(!no_ko.contains(&first) && no_ko.contains(&second));

        let before_pass = Config { turn: Side::Defense, ..root };
        for (initial, replay) in [(root, &[][..]), (before_pass, &[Move::Pass][..])] {
            let mut search = Search::new(grid.clone(), 100_000, true, true);
            search.configure_on_demand();
            let (_, legal, output) =
                search.continuation(initial, replay, Some(OutputMode::InitialValues)).unwrap();
            let values = output.unwrap().unwrap().initial.unwrap();
            assert!(legal.contains(&first) && legal.contains(&second));
            assert_eq!(values.len(), legal.len());
            assert!(legal.iter().all(|movement| values.iter().any(|(m, _)| m == movement)));
        }
    }

    #[test]
    fn a_region_containing_a_non_liberty_is_not_dame() {
        // .....
        // XXXO.
        // ..OX.
        // XXXO.
        // .....
        let root = Config {
            board: Board([0b111 << 5 | 1 << 13 | 0b111 << 15, 1 << 8 | 1 << 12 | 1 << 18]),
            turn: Side::Attack,
            goals: 1 << 12,
            ban: None,
        };
        let mut grid = Grid::new(5, 5, ((1 << 25) - 1) & !(0b11 | 0b11 << 20)).unwrap();
        grid.anchor_walls(root.board, root.goals);
        assert_eq!(defense_order::dame_regions(&grid, root.board) & (0b11 << 10), 0);
        assert_eq!(defense_order::target_dame_regions(&grid, root.board, root.goals, grid.current_walls(root.board)[0]), 0);
        let mut search = Search::new(grid, 100_000, true, true);
        let capture = search.generate_children(root, true)
            .find(|child| child.movement == Move::Play(11)).unwrap();
        assert_eq!(capture.terminal, Some(Side::Attack));
        search.configure_on_demand();
        assert_eq!(search.solve(root, OutputMode::Value).unwrap().value, Value::Dead);
    }

    #[test]
    fn extending_a_permanent_wall_removes_moves_beyond_the_new_partition() {
        let domain = ((1 << 25) - 1) & !(1 << 3);
        let root = Config {
            board: Board([(1 << 2) | (1 << 7) | (1 << 17) | (1 << 22), 1]),
            turn: Side::Attack,
            goals: 1,
            ban: None,
        };
        let mut grid = Grid::new(5, 5, domain).unwrap();
        grid.anchor_walls(root.board, root.goals);
        let search = Search::new(grid, 100, true, true);
        let remote = Move::Play(4);
        assert!(search.generate_children(root, true).any(|child| child.movement == remote));
        let closure = search.generate_children(root, true)
            .find(|child| child.movement == Move::Play(12)).unwrap();
        assert!(closure.irreversible);
        assert!(search.generate_children_in(closure.config, true, domain)
            .any(|child| child.movement == remote));
        let moves: Vec<_> = search.generate_children(closure.config, true)
            .map(|child| child.movement).collect();
        assert!(!moves.contains(&remote));
        assert!(moves.contains(&Move::Play(1)) && moves.contains(&Move::Pass));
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
    fn two_chains_can_share_an_empty_two_point_eye_and_a_second_eye() {
        // A and B mark separate defending chains. The pair marked 1 touches
        // the top edge only. Both chains also have the corner liberty 2.
        // A1B.
        // A1B.
        // 2BB.
        let grid = Grid::new(4, 3, 0xfff).unwrap();
        let board = Board([0, 17 | 1604]);
        let goal = 1;
        grid.validate(board, goal).unwrap();
        let target = grid.block(0, board.stones(Side::Defense));
        let liberties = grid.adjacent(target) & !board.occupied();
        assert!(!grid.has_two_sealed_pockets(board, target, liberties));
        assert!(grid.shared_eye_joins(board, target, liberties)
            .any(|joined| grid.joined_chain_has_board_life(joined)));

        let mut search = Search::new(grid.clone(), 100, true, true);
        for turn in [Side::Attack, Side::Defense] {
            let config = Config {
                board,
                goals: goal,
                turn,
                ban: None,
            };
            assert_eq!(search.board_end(config, false), Ok(Some(Side::Defense)));
        }
        let before = Board([0, board.stones(Side::Defense) & !(1 << 4)]);
        let root = Config {
            board: before,
            goals: goal,
            turn: Side::Defense,
            ban: None,
        };
        let child = search
            .generate_children(root, true)
            .find(|child| child.movement == Move::Play(4))
            .unwrap();
        assert_eq!(child.terminal, Some(Side::Defense));

        let occupied = grid.place(board, Side::Attack, 1).unwrap();
        let liberties = grid.adjacent(target) & !occupied.occupied();
        assert!(grid.shared_eye_joins(occupied, target, liberties).next().is_none());
    }

    #[test]
    fn the_other_chain_can_supply_the_second_eye() {
        // A1B2
        // A1BB
        // XBB.
        // ....
        let grid = Grid::new(4, 4, 0xffff).unwrap();
        let board = Board([1 << 8, 17 | 1732]);
        grid.validate(board, 1).unwrap();
        let mut search = Search::new(grid.clone(), 100, true, true);
        assert!(search.capturable(board, 0).unwrap());
        for turn in [Side::Attack, Side::Defense] {
            let config = Config {
                board,
                goals: 1,
                turn,
                ban: None,
            };
            assert_eq!(search.board_end(config, false), Ok(Some(Side::Defense)));
        }
        let played = grid.place(board, Side::Attack, 1).unwrap();
        let captured = grid.place(played, Side::Attack, 5).unwrap();
        assert_eq!(captured.stones(Side::Defense) & 1, 0);
        let connected = grid.place(played, Side::Defense, 5).unwrap();
        assert!(!search.capturable(connected, 0).unwrap());
    }

    #[test]
    fn flood_fill_matches_the_neighbor_table_across_word_boundaries() {
        for (width, height) in [(1, 7), (5, 6), (8, 8), (13, 5), (8, 16)] {
            let grid = Grid::new(width, height, 0).unwrap();
            for seed in 0..width * height {
                for side in [grid.on_board, grid.on_board & 0xffb7_efe7_577f_dd77] {
                    let mut reached = 1 << seed;
                    loop {
                        let next = points(reached).fold(reached, |mask, q| mask | grid.edges[q] & side);
                        if next == reached {
                            break;
                        }
                        reached = next;
                    }
                    assert_eq!(grid.connected(1 << seed, side), reached);
                }
            }
        }
    }

    #[test]
    fn a_win_missed_during_move_generation_is_found_before_ordering() {
        // O.OO
        // XO.O
        // .OO.
        // ....
        let grid = Grid::new(4, 4, 0xffff).unwrap();
        let attackers = 1 << 4;
        let defenders = [0, 2, 3, 5, 7, 9, 10].iter().map(|&point| 1 << point).sum();
        let root = Config {
            board: Board([attackers, defenders]),
            turn: Side::Defense,
            ban: None,
            goals: 1 << 10,
        };
        grid.validate(root.board, root.goals).unwrap();
        let mut search = Search::new(grid, 100, true, true);
        let mut graph = BoardBuilder::new(&mut search, root, false).unwrap();
        graph.enable_phase_proofs(true);
        search.pending_graph = Some(Box::new(graph));
        let position = Position { node: Some(0), ..Position::root(root) };
        let children = search.children(position).unwrap();
        let capture = children.iter().find(|child| child.movement == Move::Play(8)).unwrap();
        assert_ne!(capture.priority, 0);
        assert_eq!(search.immediate_board_win(Side::Defense, &children), Ok(Some(Move::Play(8))));
        let graph = search.pending_graph.as_ref().unwrap();
        let id = capture.node.unwrap() as usize;
        assert_eq!(graph.known_terminal(id), Some(Some(Side::Defense)));
        assert_eq!(graph.phase_proof(id, false).unwrap().distance, 0);
        let charged = search.rule_states;
        assert_eq!(search.immediate_board_win(Side::Defense, &children), Ok(Some(Move::Play(8))));
        assert_eq!(search.rule_states, charged);
    }

    #[test]
    fn a_shared_pair_cannot_connect_a_chain_touching_only_one_point() {
        let grid = Grid::new(4, 3, 0xfff).unwrap();
        let board = Board([1 << 4, 1 | (1 << 3) | (0b111 << 5)]);
        grid.validate(board, 1).unwrap();
        let mut search = Search::new(grid.clone(), 100, true, true);
        assert_eq!(search.evaluate_board_life(board, 1), Ok(None));
        let captured = grid.place(board, Side::Attack, 1).unwrap();
        assert_eq!(captured.stones(Side::Defense) & 1, 0);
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
        search.board_graph.nodes.push(BoardNode::new(prior, 0)).unwrap();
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
            .solve(root, OutputMode::FullTrace)
            .unwrap();
        let value = Search::new(grid.clone(), 2_000_000, true, true)
            .solve(root, OutputMode::Value)
            .unwrap()
            .value;
        assert_eq!(value, expected.value);
        let mut search = Search::new(grid, 2_000_000, true, true);
        let actual = search.solve(root, OutputMode::FullTrace).unwrap();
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
        let config = node.config(&search.board_graph.layouts);
        assert!(node.edges().len() < search.generate_children(config, true).count());
    }

    #[test]
    fn opponent_capture_promotes_the_current_play_at_the_same_point() {
        let grid = Grid::new(3, 3, 0x1ff).unwrap();
        let mut search = Search::new(grid, 100, true, true);
        let config = Config {
            board: Board([(1 << 1) | (1 << 3) | (1 << 5), 1 << 4]),
            turn: Side::Defense,
            ban: None,
            goals: 1 << 4,
        };
        let mut children = search.children(Position::root(config)).unwrap();
        assert_ne!(children[0].movement, Move::Play(7));
        assert_eq!(search.prefer_threat_points(config, &mut children), 1);
        assert_eq!(children[0].movement, Move::Play(7));

        let banned = Config { ban: Some(7), ..config };
        let mut p = Position::root(banned);
        p.resources.ko = false;
        let mut children = search.children(p).unwrap();
        assert_eq!(search.prefer_threat_points(banned, &mut children), 0);
        assert!(!children.iter().any(|child| child.movement == Move::Play(7)));
    }

    #[test]
    fn opponent_life_uses_the_current_board_with_the_other_side_to_move() {
        let region = (1 << 7) | (1 << 11) | (1 << 12) | (1 << 13) | (1 << 17);
        let grid = Grid::new(5, 5, region).unwrap();
        let search = Search::new(grid, 100, true, true);
        let config = Config {
            board: Board([0, 1 << 12]),
            turn: Side::Attack,
            ban: Some(13),
            goals: 1 << 12,
        };
        let candidates = 1 << 13;
        assert_eq!(search.opponent_terminal_points(config, candidates), candidates);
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
