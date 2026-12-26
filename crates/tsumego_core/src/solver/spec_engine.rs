//! Tsumego-spec search with a live target-region rule for legal moves.
use super::tsumego_spec::{Resource, Revisit, RevisitReason};
use std::collections::HashMap;

use smallvec::SmallVec;

mod attack_order;
mod board_builder;
mod board_context;
mod board_graph;
mod board_order;
mod board_terminal;
mod closed_dame;
mod cnn_order;
mod defense_order;
mod dfpn;
mod entry_cache;
mod epoch;
mod eye_order;
mod finite_proof;
mod history;
mod initial_values;
mod move_generation;
mod move_hints;
mod move_targets;
mod practice;
mod reply_history;
mod similar_order;
mod spatial_order;
use board_builder::{BoardBuilder, RootGoal};
use board_context::BoardContext;
use board_graph::{BoardGraph, BoardProof};
use board_order::BoardExamples;
use cnn_order::MoveOrder;
pub use cnn_order::{MoveRanker, OrderExamples, DEFAULT_CNN_MIN_CANDIDATES};
use entry_cache::EntryCache;
use epoch::Epoch;
pub(super) use history::Ending;
use history::{Inspection, Position, Resources, Visit};
pub use history::{Rat, Value};
use move_hints::MoveHints;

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
    #[cfg(test)]
    pub(super) bypass: Bypass,
}

// Per game, so differential runs cannot affect concurrent tests.
#[cfg(test)]
#[derive(Clone, Copy, Default)]
pub(super) struct Bypass {
    pub(super) moves: bool,
    pub(super) regions: bool,
    pub(super) enclosure: bool,
    pub(super) bent_four: bool,
    pub(super) shared_eye: bool,
    pub(super) pocket: bool,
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
    fn at(
        &mut self,
        grid: &Grid,
        board: Board,
        opponent: Side,
        point: usize,
        permanent: Bits,
    ) -> Bits {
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
            #[cfg(test)]
            bypass: Bypass::default(),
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
        self.terminal_area =
            (self.region & open & !target_area != 0).then_some(target_area | permanent);
    }

    /// Canonicalize the back of an attacking wall at a fresh interval.
    /// Keep any component that can still affect a target or external air.
    fn project_sealed_area(&self, c: Config) -> Config {
        #[cfg(test)]
        if self.bypass.regions {
            return c;
        }
        let empty = self.on_board & !c.board.occupied();
        let outside = empty & !self.region;
        if outside == 0 || c.goals == 0 {
            return c;
        }
        let wall = self.external_stones(c.board, empty, Side::Attack);
        let open = self.on_board & !(wall | outside);
        // A capture of one of several targets can leave a ko ban in
        // the detached area. Its recapture point must stay empty.
        let ban = c.ban.map_or(0, |q| 1 << q);
        let seeds = c.goals | ban | !self.region | self.adjacent(outside);
        let local = self.connected(seeds & open, open);
        // Encode the entire sealed side as solid wall. Its shape behind
        // the boundary disappears, but the boundary still has a path to
        // outside air, even when its original connecting stones were hidden.
        let sealed = open & !local;
        let board = Board([
            c.board.stones(Side::Attack) | sealed,
            c.board.stones(Side::Defense) & !sealed,
        ]);
        Config { board, ..c }
    }

    fn terminal_key(&self, config: Config) -> (Board, Bits) {
        #[cfg(test)]
        if self.bypass.regions {
            return (config.board, config.goals);
        }
        let area = self.terminal_area.unwrap_or(Bits::MAX);
        (
            Board(config.board.0.map(|stones| stones & area)),
            config.goals,
        )
    }

    fn current_walls(&self, board: Board) -> [Bits; 2] {
        let empty = self.on_board & !board.occupied();
        [Side::Attack, Side::Defense].map(|side| self.external_stones(board, empty, side))
    }

    fn region_with_walls(&self, config: Config, walls: [Bits; 2]) -> Bits {
        let outside = self.on_board & !config.board.occupied() & !self.region;
        #[cfg(test)]
        if self.bypass.regions {
            return self.region;
        }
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
        self.connected(
            anchored | (self.adjacent(empty & !self.region) & stones),
            stones,
        )
    }

    fn forced_connections(&self, c: Config, walls: [Bits; 2]) -> Bits {
        let empty = self.on_board & !c.board.occupied();
        let defense =
            walls[Side::Defense as usize] | self.connected(c.goals, c.board.stones(Side::Defense));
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
        self.neighbors128(block) & self.on_board
    }

    // Like neighbors64, leave masking the last row to the caller.
    #[inline]
    fn neighbors128(&self, block: Bits) -> Bits {
        // Grid::new caps the width at 26. Tell the compiler the shift
        // cannot move a full 64-bit word, even on a two-word board.
        let stride = self.width & 63;
        ((block & self.has_west) >> 1)
            | ((block & self.has_east) << 1)
            | (block >> stride)
            | (block << stride)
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
        // The neighbor table gives the first expansion for a single seed.
        let seed = 1 << p;
        let neighbors = self.edges[p] & side;
        if neighbors == 0 {
            return seed;
        }
        self.connected(seed | neighbors, side)
    }

    #[inline]
    fn connected(&self, block: Bits, side: Bits) -> Bits {
        self.fill_until(block, side, 0)
    }

    // A nonzero goal permits an early return once all requested points
    // are reached. With no goal the caller needs the entire component.
    #[inline(always)]
    fn fill_until(&self, mut block: Bits, side: Bits, goal: Bits) -> Bits {
        let allowed = side & self.on_board;
        if (block | allowed | goal) <= u64::MAX as Bits {
            let mut reached = block as u64;
            loop {
                let next = reached | (self.neighbors64(reached) & allowed as u64);
                if next == reached || (goal != 0 && goal as u64 & !next == 0) {
                    return Bits::from(next);
                }
                reached = next;
            }
        }
        loop {
            let next = block | (self.neighbors128(block) & allowed);
            if next == block || (goal != 0 && goal & !next == 0) {
                return next;
            }
            block = next;
        }
    }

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
        self.sealed_life::<false>(board, target, liberties)
    }

    fn sealed_life<const LOCAL_REPLIES: bool>(
        &self,
        board: Board,
        target: Bits,
        liberties: Bits,
    ) -> bool {
        // Each pocket is bounded entirely by the target and the board edge.
        // While the target survives, filling the last liberty in either pocket
        // leaves the attackers inside it with no liberties.
        let attackers = board.stones(Side::Attack);
        let wall = self.walls[Side::Attack as usize];
        // A permanent attacker has outside air, so its component cannot be
        // sealed. Keep wall-adjacent liberties in the fill, but skip them as
        // seeds. A fill from elsewhere still sees the wall on its boundary.
        let inside = liberties | (attackers & !wall.stones);
        let mut remaining = liberties & !wall.adjacent;
        let mut found = false;
        while let Some(point) = points(remaining).next() {
            let pocket = self.block(point, inside);
            remaining &= !pocket;
            if self.adjacent(pocket) & !(pocket | target) == 0 {
                if found || (LOCAL_REPLIES && self.live_pocket(target, pocket, pocket & attackers))
                {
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
        &self,
        board: Board,
        target: Bits,
        liberties: Bits,
    ) -> impl Iterator<Item = Placement> + '_ {
        let empty = self.on_board & !board.occupied();
        let defenders = board.stones(Side::Defense);
        let pairs = liberties & self.adjacent(liberties) & self.region;
        #[cfg(test)]
        let pairs = if self.bypass.shared_eye { 0 } else { pairs };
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
                && matches!(self.movement, Move::Play(point) if !epoch.was_occupied(point)))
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
/// Detail to compute in addition to the minimax value.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OutputMode {
    Value,
    /// One line in which both sides preserve the minimax value.
    ValueLine,
    /// The minimax value after each legal first move.
    InitialValues,
}

pub(super) struct Search<'a> {
    board: BoardContext,
    reply_history: reply_history::ReplyHistory,
    hints: MoveHints,
    entries: EntryCache,
    use_board_proofs: bool,
    on_demand: bool,
    eye_order: Option<eye_order::EyeOrder>,
    similar_order: Option<similar_order::SimilarOrder>,
    pub(super) threat_order: bool,
    pub(super) initial_progress: Vec<(Move, Value)>,
    #[cfg(target_arch = "wasm32")]
    pub(super) initial_value_observer: Option<(
        crate::Point,
        u8,
        &'a super::tsumego_spec::InitialValueObserver,
    )>,
    board_graph: BoardGraph,
    pending_graph: Option<Box<BoardBuilder>>,
    solving_demand_root: bool,
    guidance: finite_proof::Guidance<'a>,
    move_order: Option<MoveOrder<'a>>,
    board_examples: Option<BoardExamples>,
    move_targets: Option<move_targets::MoveTargets>,
}

pub const MAX_WORK: u64 = 1_000_000_000;

impl<'a> Search<'a> {
    pub(super) fn new(grid: Grid, remaining: u64, use_board_proofs: bool) -> Self {
        Self {
            board: BoardContext::new(grid, remaining),
            reply_history: reply_history::ReplyHistory::default(),
            hints: MoveHints::default(),
            entries: EntryCache::default(),
            use_board_proofs,
            on_demand: false,
            eye_order: None,
            similar_order: None,
            threat_order: false,
            initial_progress: Vec::new(),
            #[cfg(target_arch = "wasm32")]
            initial_value_observer: None,
            board_graph: BoardGraph::default(),
            pending_graph: None,
            solving_demand_root: false,
            guidance: finite_proof::Guidance::default(),
            move_order: None,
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
            self.move_order = Some(MoveOrder::new(&self.board.grid, model, minimum, samples));
        }
    }

    pub(super) fn configure_shared_proof(&mut self, model: Option<&'a MoveRanker>, minimum: usize) {
        self.guidance.order = Some(MoveOrder::new(&self.board.grid, model, minimum, 0));
    }

    pub(super) fn enable_similar_order(&mut self) {
        self.similar_order = Some(similar_order::SimilarOrder::new(self.board.grid.region));
    }

    pub(super) fn enable_eye_order(&mut self, origin: [usize; 2], size: usize) {
        self.eye_order = Some(eye_order::EyeOrder::new(
            &self.board.grid,
            origin,
            [size; 2],
        ));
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
        let mut reference = Self::new(self.board.grid.clone(), 2_048, false);
        if !matches!(
            optional_work(reference.inspect(root, &Epoch::default()))?,
            Some(Inspection::Choose)
        ) {
            return Ok(());
        }
        let children = self.children(root)?;
        let mut past = Epoch::default();
        past.push(root, None);
        self.collect_move_targets(root, &past, &children)
    }

    pub(super) fn take_order_examples(&mut self) -> OrderExamples {
        let mut examples = self
            .move_order
            .take()
            .map_or_else(OrderExamples::default, MoveOrder::into_examples);
        examples.board = self.board_examples.take();
        examples.targets = self.move_targets.take();
        examples
    }

    pub(super) fn prove_board_terminal(&mut self, root: Config) -> Result<Option<Value>> {
        finite_proof::prove(&mut self.board, root, self.move_order.as_mut())
            .map(|winner| winner.map(board_result))
    }

    pub(super) fn collect_proof_costs(&mut self, root: Config, budget: u64) {
        let measured: Vec<_> = self
            .board
            .generate_children(root, true)
            .filter_map(|child| {
                let Move::Play(point) = child.movement else {
                    return None;
                };
                // Each candidate gets a fresh, unranked reference search with the
                // same cap. Only a completed board proof supplies a label.
                let mut reference = Search::new(self.board.grid.clone(), budget, true);
                let winner = match reference
                    .inspect(Position::root(child.config), &Epoch::default())
                    .ok()?
                {
                    Inspection::Finish(Ending::Board(Value::Alive)) => Side::Defense,
                    Inspection::Finish(Ending::Board(Value::Dead)) => Side::Attack,
                    Inspection::Choose => reference.prepare_board_proofs(child.config).ok()??,
                    _ => return None,
                };
                let work = reference.metrics().evaluations();
                Some((point, (winner != root.turn, work)))
            })
            .collect();
        if let Some(ranker) = &mut self.move_order {
            ranker.record_proof_costs(Position::root(root), &measured, self.board.grid.region);
        }
    }

    pub(super) fn metrics(&self) -> &board_context::Metrics {
        &self.board.metrics
    }

    fn inspect(&mut self, p: Position, epoch: &Epoch) -> Result<Inspection> {
        self.board.charge_rule()?;
        let winner = match p.node {
            Some(id) => match &mut self.pending_graph {
                // Expansion already recorded this board as nonterminal. Only
                // terminal discoveries can change the pending root proof.
                Some(graph) if graph.expanded_nonterminal(id as usize) => None,
                Some(graph) => {
                    let winner = graph.terminal(&mut self.board, id as usize)?;
                    if let Some(winner) = winner {
                        graph.prove_terminal(id as usize, winner)?;
                        if self.solving_demand_root && graph.root_winner().is_some() {
                            return Err(DEMAND_ROOT_PROVEN);
                        }
                    }
                    winner
                }
                None => self.board_graph.nodes[id as usize].terminal(),
            },
            None => self.board.terminal(p.config, true)?,
        };
        if let Some(winner) = winner {
            return Ok(Inspection::Finish(Ending::Board(board_result(winner))));
        }
        Ok(match epoch.earlier(p) {
            Some(&before) => p.revisit(before),
            None => Inspection::Choose,
        })
    }

    // Exact comparisons can return a one-move witness without storing its
    // edges. Reconstruction expands it normally when the line reaches it.
    fn expand_demand(&mut self, p: Position, shortcut: bool) -> Result<Option<Move>> {
        let (Some(id), Some(graph)) = (p.node, self.pending_graph.as_mut()) else {
            return Ok(None);
        };
        let id = id as usize;
        if graph.nodes[id].expanded() {
            return Ok(None);
        }
        let win = graph.expand_or_win(&mut self.board, id, shortcut)?;
        if self.solving_demand_root {
            self.guidance.advance(&mut self.board, graph)?;
            if self.guidance.winner(graph).is_some() {
                return Err(DEMAND_ROOT_PROVEN);
            }
        }
        Ok(win)
    }

    fn prefer_threat_points(&self, config: Config, children: &mut [Child]) -> usize {
        if children.len() < 2 {
            return 0;
        }
        let threats = self.board.opponent_terminal_points(
            config,
            children.iter().fold(0, |bits, child| match child.movement {
                Move::Play(point) => bits | (1 << point),
                Move::Pass => bits,
            }),
        );
        if threats != 0 {
            children.sort_by_key(|child| match child.movement {
                Move::Play(point) => threats & (1 << point) == 0,
                Move::Pass => true,
            });
        }
        threats.count_ones() as usize
    }

    fn prepare_board_proofs(&mut self, root: Config) -> Result<Option<Side>> {
        let mut graph = BoardBuilder::new(&mut self.board, root, true)?;
        let mut guide = self.guidance.order.take();
        let mut probe = guide.as_ref().map(|_| finite_proof::Probe::new(root.turn));
        let (mut proof_work, mut breadth_work) = (0, 0);
        while let Some(next) = graph.fifo_next() {
            let before = self.board.remaining;
            // Wider roots leave proportionally more work to breadth-first
            // coverage. Both schedules use the same actual remaining budget.
            let root_choices = u64::from(graph.nodes[0].legal_count(true).max(1));
            if let Some(probe) = probe
                .as_mut()
                .filter(|_| proof_work <= breadth_work / root_choices)
            {
                if let Some(winner) = probe.advance(&mut self.board, &mut graph, guide.as_mut())? {
                    return Ok(Some(winner));
                }
                // A cached answer uses no evaluation budget but still yields
                // time to breadth-first expansion under the shared schedule.
                proof_work += (before - self.board.remaining).max(1);
            } else {
                graph.expand(&mut self.board, next)?;
                breadth_work += before - self.board.remaining;
            }
            if let Some(winner) = graph.root_winner() {
                return Ok(Some(winner));
            }
        }
        drop(probe);
        drop(guide);
        self.board.life_cache = HashMap::new();
        self.board_graph = graph.finish();
        self.hints.resize(self.board_graph.nodes.len());
        Ok(None)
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
            return epoch
                .accepts_pending(graph, p.resources.ko, proof)
                .then_some(proof);
        }
        self.proof(p).filter(|&proof| epoch.accepts(proof))
    }

    fn immediate_board_win(&mut self, p: Position, children: &mut [Child]) -> Result<Option<Move>> {
        let mover = p.config.turn;
        if let Some(child) = children.iter().find(|child| child.priority == 0) {
            return Ok(Some(child.movement));
        }
        let Some(graph) = self.pending_graph.as_mut() else {
            return Ok(None);
        };
        // The completed graph already has every terminal. The unfinished
        // graph can inspect an edge's board without entering its history.
        for child in children {
            let result = match (child.node, p.node, mover) {
                (Some(id), _, _) => graph.inspect_child_terminal(&mut self.board, id as usize)?,
                (None, Some(parent), Side::Defense) => {
                    graph.inspect_deferred_defense(&mut self.board, parent, child)?
                }
                // Generation already ruled out an immediate win for deferred attacks.
                _ => continue,
            };
            let Some(winner) = result else {
                continue;
            };
            if self.solving_demand_root && graph.root_winner().is_some() {
                return Err(DEMAND_ROOT_PROVEN);
            }
            if winner == mover {
                return Ok(Some(child.movement));
            }
        }
        Ok(None)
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
        let graph = self.pending_graph.as_deref();
        let mut least_ancestor_ranks = [None; 2];
        for child in children {
            let Some(node) = child.node else { continue };
            let resets_history = child.resets_history(epoch);
            if resets_history {
                if let Some(winner) = self.entries.winner(node, phase) {
                    if winner == mover {
                        return Some(child.movement);
                    }
                    losses[move_slot(child.movement)] = true;
                    continue;
                }
            }
            let proof = match graph {
                Some(graph) => graph.phase_proof(node as usize, p.resources.ko),
                None => self.board_graph.proof(node as usize, p.resources.ko),
            };
            let Some(proof) = proof else { continue };
            if !resets_history && proof.distance != 0 {
                // Adjudicate a revisit before using a nonterminal proof.
                if epoch.contains_node(node) {
                    continue;
                }
                let index = proof.outcome_index();
                let rank = least_ancestor_ranks[index]
                    .get_or_insert_with(|| epoch.minimum_rank(graph, p.resources.ko, proof.winner));
                if !proof.avoids(*rank) {
                    continue;
                }
            }
            if proof.winner == mover {
                return Some(child.movement);
            }
            // A reset starts with no ancestors, so the phase proof
            // already suffices. A non-reset passed the rank check above.
            losses[move_slot(child.movement)] = true;
        }
        None
    }

    fn child_position(&mut self, parent: Position, child: &Child) -> Result<Position> {
        let mut next = parent.child(child);
        if let (None, Some(parent_id), Some(graph)) =
            (next.node, parent.node, self.pending_graph.as_mut())
        {
            // Resolve before looking up a value, checking a revisit or entering a new epoch.
            next.node = Some(graph.materialize(
                parent_id,
                child.movement,
                next.config,
                &mut self.board.metrics.board_layouts,
            )?);
        }
        Ok(next)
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
        if child.large_atari {
            return CandidateOrder::LargeAtari;
        }
        // Filling a single attacking chain's own eye can turn a winning
        // capturing race into seki. Keep the play, but read other plays first.
        if let (Side::Attack, Move::Play(q)) = (config.turn, movement) {
            if attack_order::fills_own_eye(&self.board.grid, config.board, q) {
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
        // A fresh ko ban prevents a free recapture. Let the normal
        // ranking weigh this move instead of demoting it for self-atari.
        if config.turn == Side::Defense && child.config.ban.is_some() {
            return CandidateOrder::Ordinary;
        }
        if reply == Some(movement) {
            return CandidateOrder::SiblingReply;
        }
        let Move::Play(point) = movement else {
            return CandidateOrder::Pass;
        };
        if config.turn == Side::Defense {
            let neighbors = self.board.grid.edges[point];
            if neighbors & config.board.stones(Side::Defense) == 0
                && (neighbors & !child.config.board.occupied()).is_power_of_two()
            {
                return CandidateOrder::IsolatedAtari;
            }
        }
        CandidateOrder::Ordinary
    }

    fn reference_history(&self, epoch: &Epoch) -> HashMap<Config, Visit> {
        epoch.snapshot(|id| match &self.pending_graph {
            Some(graph) => graph.config(id as usize),
            None => self.board_graph.nodes[id as usize].config(&self.board_graph.layouts),
        })
    }

    fn collect_move_targets(
        &mut self,
        p: Position,
        past: &Epoch,
        children: &[Child],
    ) -> Result<()> {
        const REFERENCE_WORK: u64 = 2_048;
        const PROOF_WORK: u64 = 8_192;
        let candidates: SmallVec<[_; 16]> = children
            .iter()
            .filter(|child| matches!(child.movement, Move::Play(_)))
            .collect();
        if candidates.len() < 2
            || !self
                .move_targets
                .as_mut()
                .is_some_and(|targets| targets.take_sample(p.history.ply))
        {
            return Ok(());
        }
        let values_only = self.move_targets.as_ref().unwrap().values_only();
        let mut seen = self.reference_history(past);
        let parent = Position { node: None, ..p };
        let board = board_order::BoardInput::new(&self.board.grid, parent, self.board.grid.region);
        let mut parent_value = None;
        if !values_only {
            // A direct reference search of the parent starts before its own visit.
            let parent_visit = seen.remove(&p.config);
            let mut reference = Self::new(self.board.grid.clone(), REFERENCE_WORK, false);
            parent_value =
                optional_work(reference.dfpn_value(parent, &mut Epoch::from_seen(seen.clone())))?;
            if let Some(visit) = parent_visit {
                seen.insert(p.config, visit);
            }
        }
        let count = if p.history.ply == 0 {
            candidates.len()
        } else {
            candidates.len().min(6)
        };
        let mut measured = SmallVec::<[(usize, Value, Option<u64>, u64); 16]>::new();
        let win = board_result(p.config.turn);
        for i in 0..count {
            let child = candidates[i * (candidates.len() - 1) / (count - 1)];
            let Move::Play(point) = child.movement else {
                unreachable!()
            };
            let child = Child {
                node: None,
                ..*child
            };
            let previous = if child.resets_history(past) {
                HashMap::new()
            } else {
                seen.clone()
            };
            let mut exact = Self::new(self.board.grid.clone(), REFERENCE_WORK, false);
            let next = parent.child(&child);
            let Some(value) =
                optional_work(exact.dfpn_value(next, &mut Epoch::from_seen(previous.clone())))?
            else {
                continue;
            };
            if values_only {
                let after =
                    board_order::BoardInput::new(&self.board.grid, next, self.board.grid.region);
                self.move_targets.as_mut().unwrap().record_value(
                    board,
                    after,
                    p.history.ply,
                    point,
                    value,
                );
                continue;
            }
            let size = if value == win {
                if parent_value.is_some_and(|parent| parent != win) {
                    return Err("winning move contradicts the reference parent value");
                }
                parent_value = Some(win);
                let mut proof = Self::new(self.board.grid.clone(), PROOF_WORK, false);
                match optional_work(move_targets::minimum_winning_proof(
                    &mut proof,
                    next,
                    &mut Epoch::from_seen(previous),
                    p.config.turn,
                ))? {
                    Some(Some(size)) => Some(size),
                    Some(None) => return Err("winning reference result has no proof"),
                    None => None,
                }
            } else {
                None
            };
            measured.push((point, value, size, REFERENCE_WORK - exact.board.remaining));
        }
        for (point, value, size, work) in measured {
            self.move_targets.as_mut().unwrap().record(
                board,
                p.history.ply,
                point,
                parent_value,
                value,
                size,
                work,
            );
        }
        Ok(())
    }

    fn probe_order(&mut self, p: Position, epoch: &Epoch, children: &[Child], q: &dfpn::Question) {
        const PROBE_WORK: u64 = 2_048;
        const MAX_CANDIDATES: usize = 6;
        if children.len() < 2
            || !self
                .board_examples
                .as_mut()
                .is_some_and(|examples| examples.take_probe(p))
        {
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
            let child = Child {
                node: None,
                ..*child
            };
            let mut reference = Self::new(self.board.grid.clone(), PROBE_WORK, false);
            let mut past = Epoch::from_seen(seen.clone());
            if let Ok(value) = reference.compare_child(parent, &child, &mut past, q, &mut None) {
                let work = PROBE_WORK - reference.board.remaining;
                observations.extend(board_order::Observation::new(
                    child.movement,
                    value,
                    q,
                    work,
                ));
            }
        }
        self.board_examples.as_mut().unwrap().record(
            board_order::BoardInput::new(&self.board.grid, p, self.board.grid.region),
            p,
            &observations,
            Some(q),
        );
    }

    // Preserve the reply scores from the first expansion of a suspended frame.
    fn rank_ordinary(
        &mut self,
        p: Position,
        candidates: &mut [Child],
        previous: Option<Move>,
        saved_scores: Option<&[i16; 128]>,
    ) {
        if let Some(order) = &mut self.move_order {
            if !order.rank(p, candidates, self.board.grid.region)
                || order.uses_tactical_correction()
            {
                match p.config.turn {
                    Side::Attack => attack_order::prefer_supported_attacks(
                        &self.board.grid,
                        p.config,
                        candidates,
                    ),
                    Side::Defense => {
                        defense_order::prefer_defensive_progress(&self.board.grid, candidates)
                    }
                }
            }
        }
        if let Some(scores) = saved_scores {
            reply_history::ReplyHistory::order_scores(scores, candidates);
        } else {
            self.reply_history
                .order(p.config.turn, previous, candidates);
        }
        if let Some(order) = &self.eye_order {
            order.prefer(&self.board.grid, p.config, candidates);
        }
    }

    fn candidate_priorities(
        &self,
        p: Position,
        epoch: &Epoch,
        children: &[Child],
        hint: Option<Move>,
        suggested_reply: Option<Move>,
    ) -> [CandidateOrder; 129] {
        // The only entry in a new epoch is this mover's position.
        let can_revisit = epoch.has_ancestors();
        let mut priorities = [CandidateOrder::Ordinary; 129];
        for child in children {
            let slot = move_slot(child.movement);
            if can_revisit
                && child.priority != 0
                && !child.irreversible
                && epoch
                    .visit(child.config, child.node)
                    .is_some_and(|&before| {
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
                    || !child.can_be_captured_in_reply(&self.board.grid, p.resources)
            });
            let mut priority = self.candidate_order(p.config, child, hint, reply);
            // A capturable defending chain can turn a useful reply on a
            // sibling board into a wasted move here.
            if p.config.turn == Side::Defense
                && child.config.ban.is_none()
                && matches!(
                    priority,
                    CandidateOrder::SiblingReply
                        | CandidateOrder::Capture
                        | CandidateOrder::Ordinary
                )
                && child.can_be_captured_in_reply(&self.board.grid, p.resources)
            {
                priority = CandidateOrder::CapturableDefense;
            }
            priorities[slot] = priority;
        }
        priorities
    }

    fn line_in_history(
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
                    epoch.push(p, self.proof(p));
                    let mut children = self.children(p)?;
                    let hint = self.hints.get(p);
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

    pub(super) fn solve(&mut self, root: Config, mode: OutputMode) -> Result<Output> {
        self.solve_position(Position::root(root), mode)
    }

    pub(super) fn continuation(
        &mut self,
        root: Config,
        moves: &[Move],
        mode: Option<OutputMode>,
    ) -> Result<(Config, Vec<Move>, Option<Result<Output>>)> {
        self.continuation_with_revisits(root, moves, mode, &mut Vec::new())
    }

    pub(super) fn continuation_with_revisits(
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
        let result = mode.map(|mode| match mode {
            OutputMode::InitialValues => self.initial_in_history(p, epoch),
            OutputMode::Value | OutputMode::ValueLine => self.solve_continuation(p, epoch, mode),
        });
        Ok((p.config, legal, result))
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
                        return Err("move after the end of the game");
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
                    let children = self.board.generate_legal_children_in(
                        p.config,
                        p.resources.ko,
                        self.board.grid.region,
                    );
                    if let Some(movement) = remaining.next() {
                        let child = children
                            .into_iter()
                            .find(|child| child.movement == *movement)
                            .ok_or("illegal continuation move")?;
                        let child = self.board.generated_child(p.config, child, None);
                        if child.resets_history(&epoch) {
                            epoch = Epoch::default();
                        } else {
                            epoch.push(p, None);
                        }
                        p = p.child(&child);
                    } else {
                        return Ok((p, epoch, None));
                    }
                }
            }
        }
    }

    // Always anchor node zero at the position being solved. Earlier positions
    // need graph IDs for revisit and proof checks, but are not displayed roots.
    fn prepare_demand(
        &mut self,
        p: &mut Position,
        epoch: &mut Epoch,
        goal: RootGoal,
    ) -> Result<()> {
        if self.use_board_proofs {
            let mut graph = BoardBuilder::on_demand(&mut self.board, p, goal)?;
            epoch.register_prefix(|c| {
                graph.register_position(c, &mut self.board.metrics.board_layouts)
            })?;
            p.node = Some(0);
            self.pending_graph = Some(Box::new(graph));
        }
        Ok(())
    }

    fn solve_continuation(
        &mut self,
        mut p: Position,
        mut epoch: Epoch,
        mode: OutputMode,
    ) -> Result<Output> {
        self.prepare_demand(&mut p, &mut epoch, RootGoal::BestValue)?;
        // Only a fresh root can accept a proof without checking the prefix.
        // Keep its empty epoch intact for reconstruction on an early return.
        let value = if self.on_demand && self.use_board_proofs && p.history.ply == 0 {
            self.solving_demand_root = true;
            self.guidance.start(p.config.turn);
            let value = self.dfpn_value(p, &mut Epoch::default());
            self.solving_demand_root = false;
            let value = match value {
                Err(DEMAND_ROOT_PROVEN) => {
                    let graph = self.pending_graph.as_ref().expect("on-demand graph");
                    Ok(board_result(
                        self.guidance.winner(graph).expect("on-demand root proof"),
                    ))
                }
                other => other,
            };
            self.guidance.stop();
            value?
        } else {
            self.dfpn_value(p, &mut epoch)?
        };
        self.report_value_in_history(p, value, mode, epoch)
    }

    fn solve_position(&mut self, mut p: Position, mode: OutputMode) -> Result<Output> {
        // MAX_WORK bounds the number of placements on a line and keeps the
        // moments and exact rational comparisons within i128.
        let root = p.config;
        if let Inspection::Finish(end) = self.inspect(p, &Epoch::default())? {
            return Ok(Output::terminal(end, mode));
        }
        if mode == OutputMode::InitialValues {
            return self.initial_in_history(p, Epoch::default());
        }
        if !self.use_board_proofs {
            return self.complete(p, mode);
        }

        if self.on_demand {
            return self.solve_continuation(p, Epoch::default(), mode);
        }

        if let Some(winner) = self.prepare_board_proofs(root)? {
            return Ok(Output::value_only(board_result(winner)));
        }
        p.node = Some(0);
        self.complete(p, mode)
    }

    fn complete(&mut self, p: Position, mode: OutputMode) -> Result<Output> {
        let value = self.dfpn_value(p, &mut Epoch::default())?;
        self.report_value(p, value, mode)
    }

    fn report_value(&mut self, p: Position, value: Value, mode: OutputMode) -> Result<Output> {
        self.report_value_in_history(p, value, mode, Epoch::default())
    }

    fn report_value_in_history(
        &mut self,
        p: Position,
        value: Value,
        mode: OutputMode,
        epoch: Epoch,
    ) -> Result<Output> {
        let mut output = Output::value_only(value);
        if mode == OutputMode::ValueLine {
            output.line = optional_work(self.line_in_history(p, value, epoch))?;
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
            initial: (mode == OutputMode::InitialValues).then(Vec::new),
            line: (mode == OutputMode::ValueLine).then(|| Line {
                steps: Vec::new(),
                deactivations: Vec::new(),
                end,
            }),
        }
    }

    fn value_only(value: Value) -> Self {
        Self {
            value,
            initial: None,
            line: None,
        }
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
    /// Keep the line on the original stones even when the graph merges
    /// layouts behind a wall. A pass also preserves the displayed board.
    fn replay(grid: &Grid, display: Board, parent: Config, movement: Move) -> Result<Self> {
        let board = match movement {
            Move::Pass => display,
            Move::Play(q) => grid
                .place(display, parent.turn, q)
                .ok_or("illegal move in solution line")?,
        };
        Ok(Self {
            movement,
            paid_ko: matches!(movement, Move::Play(q) if parent.ban == Some(q as u8)),
            board,
            goals: parent.goals & board.stones(Side::Defense),
        })
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod captures_against_oracle;
