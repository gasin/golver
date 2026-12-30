//! Tsumego-spec search with a live target-region rule for legal moves.

use smallvec::SmallVec;

mod attack_order;
mod board_builder;
mod board_context;
mod board_graph;
mod board_order;
mod board_proofs;
mod board_terminal;
mod closed_dame;
mod cnn_order;
mod defense_order;
mod dfpn;
mod entry_cache;
mod epoch;
mod eye_order;
mod grid;
mod history;
mod initial_values;
mod move_generation;
mod move_hints;
mod move_targets;
mod normalization;
mod replay;
mod reply_history;
mod rho;
mod similar_order;
mod spatial_order;
mod training;
use board_builder::{BoardBuilder, RootGoal};
use board_context::BoardContext;
use board_order::BoardExamples;
use board_proofs::BoardProof;
use cnn_order::MoveOrder;
pub use cnn_order::{MoveRanker, OrderExamples, DEFAULT_CNN_MIN_CANDIDATES};
use entry_cache::EntryCache;
use epoch::Epoch;
pub(super) use history::Ending;
use history::{Inspection, Position};
pub use history::{Rat, Value};
use move_hints::MoveHints;

pub(super) type Bits = u128;
pub(super) type Result<T> = std::result::Result<T, Stop>;

/// Only the fresh-root value search may consume a propagated root proof.
/// Limits can yield partial results. All other failures must reach the caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Stop {
    Limit,
    #[cfg(feature = "rho-dfpn")]
    Deferred,
    RootProven(Side),
    Error(&'static str),
}

impl Stop {
    pub(super) fn message(self) -> &'static str {
        match self {
            #[cfg(feature = "rho-dfpn")]
            Self::Deferred => "unexpected deferred probe",
            Self::Limit => "work limit reached",
            Self::RootProven(_) => "unexpected on-demand root proof",
            Self::Error(message) => message,
        }
    }
}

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

pub(super) fn optional_work<T>(result: Result<T>) -> Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(Stop::Limit) => Ok(None),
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
    diagonals: Vec<Bits>,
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
    #[cfg(feature = "wall-dame")]
    pub(super) wall_dame: bool,
    #[cfg(feature = "wall-dame-areas")]
    pub(super) wall_dame_areas: bool,
    pub(super) regions: bool,
    pub(super) enclosure: bool,
    pub(super) pocket_links: bool,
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
    // Index in the parent's unfiltered edge list, stable across ranking and suspension.
    edge_offset: Option<u8>,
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

    fn can_be_captured_in_reply(&self, grid: &Grid, ko_enabled: bool) -> bool {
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
            && (ko_enabled || self.config.ban != Some(liberties.trailing_zeros() as u8))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum CandidateOrder {
    ImmediateWin,
    ImmediateRevisit,
    CachedHint,
    TargetCapture,
    SiblingReply,
    Capture,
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

/// Detail to compute in addition to the minimax value.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OutputMode {
    Value,
    /// One line in which both sides preserve the minimax value.
    ValueLine,
    /// The minimax value after each legal first move.
    InitialValues,
}

/// Independent probes can bypass graph storage and terminal proof reuse.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ProofMode {
    Disabled,
    OnDemand,
}

pub(super) struct Search<'a> {
    rho: rho::Aux<'a>,
    board: BoardContext,
    reply_history: reply_history::ReplyHistory,
    hints: MoveHints,
    entries: EntryCache,
    proof_mode: ProofMode,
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
    graph: Option<Box<BoardBuilder>>,
    solving_demand_root: bool,
    move_order: Option<MoveOrder<'a>>,
    board_examples: Option<BoardExamples>,
    move_targets: Option<move_targets::MoveTargets>,
}

// Bound placements per line so moments and rational comparisons fit in i128.
pub const MAX_WORK: u64 = 1_000_000_000;

impl<'a> Search<'a> {
    pub(super) fn new(grid: Grid, remaining: u64, proof_mode: ProofMode) -> Self {
        Self {
            rho: rho::Aux::default(),
            board: BoardContext::new(grid, remaining),
            reply_history: reply_history::ReplyHistory::default(),
            hints: MoveHints::default(),
            entries: EntryCache::default(),
            proof_mode,
            eye_order: None,
            similar_order: None,
            threat_order: false,
            initial_progress: Vec::new(),
            #[cfg(target_arch = "wasm32")]
            initial_value_observer: None,
            graph: None,
            solving_demand_root: false,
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

    pub(super) fn metrics(&self) -> &board_context::Metrics {
        &self.board.metrics
    }

    fn graph(&self) -> &BoardBuilder {
        self.graph
            .as_deref()
            .expect("a position with a node ID belongs to the active graph")
    }

    fn inspect(&mut self, p: Position, epoch: &Epoch) -> Result<Inspection> {
        self.inspect_query(p, epoch, None, false)
    }
    fn inspect_query(
        &mut self,
        p: Position,
        epoch: &Epoch,
        question: Option<&dfpn::Question>,
        probe: bool,
    ) -> Result<Inspection> {
        self.board.charge_rule()?;
        let winner = match p.node {
            Some(id) => self
                .graph
                .as_deref_mut()
                .expect("registered position")
                .inspect_position(&mut self.board, id as usize, self.solving_demand_root)?,
            None => self.board.terminal(p.config, true)?,
        };
        if let Some(winner) = winner {
            return Ok(Inspection::Finish(Ending::Board(board_result(winner))));
        }
        Ok(match epoch.earlier(p) {
            Some(&before) => self.inspect_cycle(p, before, question, probe)?,
            None => Inspection::Choose,
        })
    }

    fn inspect_cycle(
        &mut self,
        p: Position,
        before: history::Visit,
        question: Option<&dfpn::Question>,
        probe: bool,
    ) -> Result<Inspection> {
        #[cfg(not(feature = "rho-lazy"))]
        let _ = question;
        #[cfg(not(feature = "rho-dfpn"))]
        let _ = probe;
        if let Some(end) = p.revisit(before) {
            return Ok(Inspection::Finish(end));
        }

        let base = p.history.value(before);
        // Lend the expanding graph to the auxiliary game. Restore it
        // before propagating errors, including budget exhaustion.
        #[cfg(feature = "rho-dfpn")]
        {
            // A trial prefix can end before solve_open_position builds
            // its graph. Give that ruling the same on-demand search.
            if self.graph.is_none() && self.proof_mode == ProofMode::OnDemand {
                self.graph = Some(Box::new(BoardBuilder::on_demand(
                    &mut self.board,
                    &p,
                    RootGoal::BestValue,
                )?));
            }
            self.rho.graph = self.graph.take();
            self.rho.order = self.move_order.take();
            if probe {
                if let Some(g) = self.rho.graph.as_mut() {
                    g.rho.probe(self.board.remaining);
                }
            }
        }
        let result = match question {
            #[cfg(feature = "rho-lazy")]
            // A comparison may stop at a bound. Only exact replay or
            // reconstruction can emit a user-visible ruling.
            Some(q) => self
                .rho
                .bound(&mut self.board, p.config, base, q)
                .map(|v| Ending::Cycle(v, before.ply, [0, 0])),
            _ => self
                .rho
                .adjudicate(&mut self.board, p.config, base)
                .map(|(v, ruling)| Ending::PassLoop(v, before.ply, ruling)),
        };
        #[cfg(feature = "rho-dfpn")]
        {
            if probe {
                if let Some(g) = self.rho.graph.as_mut() {
                    g.rho.end_probe();
                }
            }
            self.graph = self.rho.graph.take();
            self.move_order = self.rho.order.take();
        }
        result.map(Inspection::Finish)
    }

    // Exact comparisons can return a one-move witness without storing its
    // edges. Reconstruction expands it normally when the line reaches it.
    fn expand_demand(&mut self, p: Position, shortcut: bool) -> Result<Option<Move>> {
        let (Some(id), Some(graph)) = (p.node, self.graph.as_deref_mut()) else {
            return Ok(None);
        };
        let id = id as usize;
        if graph.nodes[id].expanded() {
            return Ok(None);
        }
        let win = graph.expand_or_win(&mut self.board, id, shortcut)?;
        graph.check_root_proof(self.solving_demand_root)?;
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

    fn accepted_proof(&self, p: Position, epoch: &Epoch) -> Option<BoardProof> {
        let id = p.node?;
        epoch.proofs(self.graph(), p.allows_paid_ko()).current(id)
    }

    fn immediate_board_win(&mut self, p: Position, children: &mut [Child]) -> Result<Option<Move>> {
        let mover = p.config.turn;
        if let Some(child) = children.iter().find(|child| child.priority == 0) {
            return Ok(Some(child.movement));
        }
        let Some(graph) = self.graph.as_deref_mut() else {
            return Ok(None);
        };
        // Inspect a child without entering its history.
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
            graph.check_root_proof(self.solving_demand_root)?;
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
        let mut proofs = epoch.proofs(self.graph.as_deref()?, p.allows_paid_ko());
        for child in children {
            let Some(node) = child.node else { continue };
            let reset = child.resets_history(epoch);
            let cached = if reset && p.allows_paid_ko() {
                self.entries.winner(node)
            } else {
                None
            };
            let winner = cached.or_else(|| proofs.child(node, reset).map(|proof| proof.winner));
            match winner {
                Some(side) if side == mover => return Some(child.movement),
                Some(_) => losses[move_slot(child.movement)] = true,
                None => {}
            }
        }
        None
    }

    fn child_position(&mut self, parent: Position, child: &Child) -> Result<Position> {
        let mut next = parent.child(child);
        if let (None, Some(parent_id), Some(graph)) =
            (next.node, parent.node, self.graph.as_deref_mut())
        {
            // Resolve before looking up a value, checking a revisit or entering a new epoch.
            next.node =
                Some(graph.materialize(parent_id, child, &mut self.board.metrics.board_layouts)?);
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
        Self::static_order(&self.board.grid, config, child, hint, reply)
    }
    fn static_order(
        grid: &Grid,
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
            if attack_order::fills_own_eye(grid, config.board, q) {
                return CandidateOrder::FillOwnEye;
            }
        }
        if hint == Some(movement) {
            return CandidateOrder::CachedHint;
        }
        if child.priority == 2 {
            return CandidateOrder::TargetCapture;
        }
        // A fresh ko ban prevents a free recapture. Let the normal
        // ranking weigh this move instead of demoting it for self-atari.
        if config.turn == Side::Defense && child.config.ban.is_some() {
            return CandidateOrder::Ordinary;
        }
        if reply == Some(movement) {
            return CandidateOrder::SiblingReply;
        }
        let opponent = config.turn.other();
        if child.config.ban.is_none()
            && config.board.stones(opponent) & !child.config.board.stones(opponent) != 0
        {
            return CandidateOrder::Capture;
        }
        let Move::Play(point) = movement else {
            return CandidateOrder::Pass;
        };
        if config.turn == Side::Defense {
            let neighbors = grid.edges[point];
            if neighbors & config.board.stones(Side::Defense) == 0
                && (neighbors & !child.config.board.occupied()).is_power_of_two()
            {
                return CandidateOrder::IsolatedAtari;
            }
        }
        CandidateOrder::Ordinary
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
                    .is_some_and(|&before| p.child(child).revisit(before).is_some())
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
                    || !child.can_be_captured_in_reply(&self.board.grid, p.allows_paid_ko())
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
                && child.can_be_captured_in_reply(&self.board.grid, p.allows_paid_ko())
            {
                priority = CandidateOrder::CapturableDefense;
            }
            priorities[slot] = priority;
        }
        priorities
    }

    pub(super) fn solve(&mut self, root: Config, mode: OutputMode) -> Result<Output> {
        let p = Position::root(root);
        let epoch = Epoch::default();
        if let Inspection::Finish(end) = self.inspect(p, &epoch)? {
            return Ok(Output::terminal(end, mode));
        }

        self.solve_open_position(p, epoch, mode)
    }

    // Always anchor node zero at the position being solved. Earlier positions
    // need graph IDs for revisit and proof checks, but are not displayed roots.
    fn prepare_demand(
        &mut self,
        p: &mut Position,
        epoch: &mut Epoch,
        goal: RootGoal,
    ) -> Result<()> {
        if self.proof_mode != ProofMode::Disabled {
            let mut graph = BoardBuilder::on_demand(&mut self.board, p, goal)?;
            epoch.register_prefix(|c| {
                graph.register_position(c, &mut self.board.metrics.board_layouts)
            })?;
            p.node = Some(0);
            self.graph = Some(Box::new(graph));
        }
        Ok(())
    }

    // Both a fresh root and the end of a replay have already passed inspection.
    fn solve_open_position(
        &mut self,
        mut p: Position,
        mut epoch: Epoch,
        mode: OutputMode,
    ) -> Result<Output> {
        let goal = match mode {
            OutputMode::InitialValues => RootGoal::AllMoves,
            OutputMode::Value | OutputMode::ValueLine => RootGoal::BestValue,
        };
        self.prepare_demand(&mut p, &mut epoch, goal)?;
        match goal {
            RootGoal::AllMoves => self.initial_in_history(p, epoch),
            RootGoal::BestValue => self.solve_best(p, epoch, mode),
        }
    }

    fn solve_best(&mut self, p: Position, mut epoch: Epoch, mode: OutputMode) -> Result<Output> {
        // Only a fresh root can accept a proof without checking the prefix.
        // Keep its empty epoch intact for reconstruction on an early return.
        let value = if self.proof_mode == ProofMode::OnDemand && p.history.ply == 0 {
            self.solving_demand_root = true;
            let value = self.dfpn_value(p, &mut Epoch::default());
            self.solving_demand_root = false;
            match value {
                Err(Stop::RootProven(winner)) => board_result(winner),
                other => other?,
            }
        } else {
            self.dfpn_value(p, &mut epoch)?
        };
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
    pub(super) end: Ending,
}

pub(super) struct Step {
    pub(super) movement: Move,
    pub(super) paid_ko: bool,
    pub(super) board: Board,
    pub(super) goals: Bits,
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod captures_against_oracle;
