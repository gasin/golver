//! History-based search with the permanent-wait rule in `lean/WaitCompile.lean`.

mod attack_duty;
mod comparison_scout;
mod extreme_trace;
mod history;
mod history_proof;
mod move_order;
mod proof_cache;
mod proof_number;
mod proof_numbers;
mod repetition;
mod terminal_probe;

use std::cell::{Cell, RefCell};

use history::{Boundary, FirstSeen, History, HistoryUndo};
use history_proof::{Claim, HistoryProof, HistoryProofs};
use move_order::{order_moves, ContinuingOrder};
use proof_cache::{encode_bound_path, GrowthKey, ProofCache, ProofKey, ValueBounds};
pub use repetition::PassRule;
use repetition::{classify_revisit, PassSpan, PositionStatus};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::collections::VecDeque;
use std::iter;
use std::ops::{Deref, DerefMut};

use thiserror::Error;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Side {
    Attack,
    Defense,
}

impl Side {
    pub fn opponent(self) -> Self {
        match self {
            Self::Attack => Self::Defense,
            Self::Defense => Self::Attack,
        }
    }

    fn defender_sign(self) -> i64 {
        match self {
            Self::Attack => -1,
            Self::Defense => 1,
        }
    }

    fn is_best_possible(self, value: &Value) -> bool {
        matches!(
            (self, value),
            (Self::Attack, Value::Dead) | (Self::Defense, Value::Alive)
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Move {
    Pass,
    Play(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BoardResult {
    Alive,
    Dead,
}

/// Board rules for one finite problem. Points keep the same indices throughout the search.
pub trait Game {
    type Board: Clone + Eq;

    fn point_count(&self) -> usize;

    fn terminal(&self, board: &Self::Board) -> Option<BoardResult>;

    /// Observes the board actually entered by a transition, including a board terminal.
    fn record_board_visit(&self, _board: &Self::Board) {}

    /// Applies a legal board move before accounting for the ko ban.
    fn place(&self, board: &Self::Board, side: Side, point: usize) -> Option<Self::Board>;

    /// Finds moves that restore `before` from `after` without enumerating every placement.
    /// Returns `None` when the ordinary placement loop is still needed.
    fn cached_ko_bans(
        &self,
        _before: &Self::Board,
        _after: &Self::Board,
        _side: Side,
    ) -> Option<Vec<bool>> {
        None
    }

    /// Reuses a legal play already known to reach the best board terminal for `side`.
    fn cached_winning_play(
        &self,
        _board: &Self::Board,
        _side: Side,
    ) -> Option<(usize, Self::Board)> {
        None
    }

    /// An exact board ID if `after` and its continuing descendants cannot
    /// revisit any board on a path to `before`. IDs are unique within the game.
    fn history_boundary(&self, _before: &Self::Board, _after: &Self::Board) -> Option<usize> {
        None
    }

    /// Certifies a board terminal that can be forced before any repetition,
    /// conditional on the supplied earlier positions.
    fn cached_terminal_proof<'a>(
        &self,
        board: &Self::Board,
        turn: Side,
        earlier: &mut dyn Iterator<Item = (&'a Self::Board, Side)>,
    ) -> Option<BoardResult>
    where
        Self::Board: 'a,
    {
        self.cached_terminal_certificate(board, turn, earlier)
            .map(|(result, _)| result)
    }

    /// A result and an upper bound on the number of moves needed to force its
    /// board terminal. The same certificate must cover every opponent reply
    /// (including pass) and avoid all repetitions with the supplied history.
    fn cached_terminal_certificate<'a>(
        &self,
        _board: &Self::Board,
        _turn: Side,
        _earlier: &mut dyn Iterator<Item = (&'a Self::Board, Side)>,
    ) -> Option<(BoardResult, usize)>
    where
        Self::Board: 'a,
    {
        None
    }

    /// Gives an upper bound on the remaining moves in a cached certificate for move ordering.
    /// Unlike proof reuse, ordering does not need to check the current history.
    fn cached_terminal_proof_distance(
        &self,
        _board: &Self::Board,
        _turn: Side,
        _result: BoardResult,
    ) -> Option<usize> {
        None
    }

    /// Moves still missing from a complete opponent reply set's terminal certificate.
    /// Used only to order legal moves.
    fn remaining_replies(&self, _board: &Self::Board, _side: Side) -> usize {
        0
    }

    /// Counts the target chain's single-point eyes on the resulting board.
    fn move_order_eyes(&self, _board: &Self::Board) -> u8 {
        0
    }

    /// Monotone count used to favor irreversible plays when eyes and liberties tie.
    fn permanent_stone_measure(&self, _board: &Self::Board) -> usize {
        0
    }

    /// Orders continuing plays with the same eye priority. Lower scores are tried first.
    fn move_order_score(&self, _board: &Self::Board, _side: Side) -> i32 {
        0
    }

    /// Opts into board-keyed proofs for games whose transitions can ban at most one point.
    /// If the root has an ID, all reachable boards must have stable, unique IDs.
    /// For each ID, `(2 * id + 1) * (point_count + 1) + point_count` must fit in `u64`.
    /// When the game supplies terminal certificates, `cached_terminal_proof_distance`
    /// must expose the same stable ranks, decreasing along each certificate reply.
    /// The default leaves history-dependent comparison proofs in the path cache.
    fn proof_board_id(&self, _board: &Self::Board) -> Option<usize> {
        None
    }

    /// Tries to certify capture against all defenses on the following turn.
    fn prepare_capture_proof(&self, _board: &Self::Board) {}

    /// The current number of registered boards, for deciding how to spend the search budget.
    fn cached_board_count(&self) -> Option<usize> {
        None
    }

    /// Identifies positions for move ordering. A key never certifies a search result.
    fn move_order_key(&self, _board: &Self::Board) -> Option<u64> {
        None
    }

    /// The minimum number of continuing candidates, when a ranker is enabled.
    fn min_ranked_candidates(&self) -> Option<usize> {
        None
    }

    /// Optional scores indexed by play point. Higher scores are tried first.
    fn continuing_scores(
        &self,
        _position: &Position<Self::Board>,
        _points: &[usize],
    ) -> Option<Vec<f32>> {
        None
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Position<B> {
    pub board: B,
    pub turn: Side,
    /// Indexed by the fixed point domain of the game.
    pub ko_bans: Vec<bool>,
}

impl<B> Position<B> {
    pub fn initial(board: B, turn: Side, point_count: usize) -> Self {
        Self {
            board,
            turn,
            ko_bans: vec![false; point_count],
        }
    }
}

/// Each component is positive when it favors the defender. Passes take priority in comparisons.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Resources {
    pub passes: i64,
    pub ko_threats: i64,
}

impl Resources {
    fn add(self, other: Self) -> Result<Self, SolveError> {
        Ok(Self {
            passes: self
                .passes
                .checked_add(other.passes)
                .ok_or(SolveError::ResourceOverflow)?,
            ko_threats: self
                .ko_threats
                .checked_add(other.ko_threats)
                .ok_or(SolveError::ResourceOverflow)?,
        })
    }

    fn sub(self, other: Self) -> Result<Self, SolveError> {
        Ok(Self {
            passes: self
                .passes
                .checked_sub(other.passes)
                .ok_or(SolveError::ResourceOverflow)?,
            ko_threats: self
                .ko_threats
                .checked_sub(other.ko_threats)
                .ok_or(SolveError::ResourceOverflow)?,
        })
    }
}

/// One pass, or an alternating sequence starting with the given side and ending at ω.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PassConsumption {
    Once(Side),
    Infinite(Side),
}

#[derive(Clone, Debug, Default)]
pub struct TieBreak {
    pub passes: Vec<PassConsumption>,
    pub ko_threats: Vec<Side>,
}

fn compare_consumption(left: &[Side], right: &[Side], sign: i64) -> Ordering {
    // The sentinel scores the end of each list as neutral.
    left.iter()
        .map(|side| sign * side.defender_sign())
        .chain(iter::once(0))
        .cmp(
            right
                .iter()
                .map(|side| sign * side.defender_sign())
                .chain(iter::once(0)),
        )
}

fn compare_passes(left: &[PassConsumption], right: &[PassConsumption]) -> Ordering {
    struct Cursor<'a> {
        remaining: &'a [PassConsumption],
        flipped: bool,
    }
    impl Cursor<'_> {
        fn next(&self) -> (i64, bool) {
            match self.remaining.first() {
                None => (0, false),
                Some(PassConsumption::Once(side)) => (side.defender_sign(), false),
                Some(PassConsumption::Infinite(side)) => {
                    let side = if self.flipped { side.opponent() } else { *side };
                    (side.defender_sign(), true)
                }
            }
        }
        fn skip_span(&mut self) {
            self.remaining = &self.remaining[1..];
            self.flipped = false;
        }
        fn advance(&mut self, repeating: bool) {
            if repeating {
                self.flipped = !self.flipped;
            } else {
                self.skip_span();
            }
        }
    }

    let mut left = Cursor {
        remaining: left,
        flipped: false,
    };
    let mut right = Cursor {
        remaining: right,
        flipped: false,
    };
    loop {
        let (a, a_infinite) = left.next();
        let (b, b_infinite) = right.next();
        if a != b || a == 0 {
            return a.cmp(&b);
        }
        if a_infinite && b_infinite {
            // Their remaining alternating letters agree up to the same limit position.
            left.skip_span();
            right.skip_span();
        } else {
            left.advance(a_infinite);
            right.advance(b_infinite);
        }
    }
}

impl PartialEq for TieBreak {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}

impl Eq for TieBreak {}

impl Ord for TieBreak {
    fn cmp(&self, other: &Self) -> Ordering {
        compare_passes(&self.passes, &other.passes)
            .then_with(|| compare_consumption(&self.ko_threats, &other.ko_threats, -1))
    }
}

impl PartialOrd for TieBreak {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Value {
    Dead,
    Ko {
        entry_resources: Resources,
        tie_break: TieBreak,
    },
    Alive,
}

impl Value {
    // An upper bound for "below Alive" when the resource headroom check has passed.
    // Each move changes at most one resource component, so no Ko can reach both maxima.
    const KO_CEILING: Self = Self::Ko {
        entry_resources: Resources {
            passes: i64::MAX,
            ko_threats: i64::MAX,
        },
        tie_break: TieBreak {
            passes: Vec::new(),
            ko_threats: Vec::new(),
        },
    };

    const NEUTRAL_KO: Self = Self::Ko {
        entry_resources: Resources {
            passes: 0,
            ko_threats: 0,
        },
        tie_break: TieBreak {
            passes: Vec::new(),
            ko_threats: Vec::new(),
        },
    };

    pub fn status_name(&self) -> &'static str {
        match self {
            Self::Dead => "Dead",
            Self::Ko { .. } => "Ko",
            Self::Alive => "Alive",
        }
    }
}

impl From<BoardResult> for Value {
    fn from(result: BoardResult) -> Self {
        match result {
            BoardResult::Alive => Self::Alive,
            BoardResult::Dead => Self::Dead,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TraceEnd {
    Board,
    Repetition { first_seen_at: usize },
    PassAdjudication,
}

#[derive(Debug, PartialEq, Eq)]
pub struct SearchLine {
    pub value: Value,
    pub moves: VecDeque<Move>,
    pub end: TraceEnd,
    /// Zero-based indices of the two-pass pairs in `moves` that denote infinite intervals.
    pub infinite_passes: Vec<usize>,
}

impl SearchLine {
    fn leaf(value: Value, end: TraceEnd) -> Self {
        Self {
            value,
            end,
            moves: VecDeque::new(),
            infinite_passes: Vec::new(),
        }
    }

    fn is_preferred_to(&self, other: &Self, turn: Side) -> bool {
        match self.value.cmp(&other.value) {
            Ordering::Less => turn == Side::Attack,
            Ordering::Greater => turn == Side::Defense,
            Ordering::Equal => {
                let length = self.moves.len().cmp(&other.moves.len());
                let preferred_length = if turn.opponent().is_best_possible(&self.value) {
                    length.reverse()
                } else {
                    length
                };
                preferred_length
                    .then_with(|| self.moves.cmp(&other.moves))
                    .is_lt()
            }
        }
    }
}

/// A search line and the history conditions for its comparison result.
struct Evaluation {
    line: SearchLine,
    proof: Option<HistoryProof>,
}

impl Evaluation {
    fn new(line: SearchLine) -> Self {
        Self { line, proof: None }
    }

    fn leaf(value: Value, end: TraceEnd) -> Self {
        Self::new(SearchLine::leaf(value, end))
    }
}

impl Deref for Evaluation {
    type Target = SearchLine;

    fn deref(&self) -> &Self::Target {
        &self.line
    }
}

impl DerefMut for Evaluation {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.line
    }
}

#[derive(Debug, PartialEq, Eq, Error)]
pub enum SolveError {
    #[error("expected {expected} ko-ban entries, got {actual}")]
    InvalidKoBans { expected: usize, actual: usize },
    #[error("illegal move in supplied path: {0:?}")]
    IllegalMove(Move),
    #[error("supplied path continues after a leaf: {0:?}")]
    MoveAfterLeaf(Move),
    #[error("resource difference exceeds the supported integer range")]
    ResourceOverflow,
    #[error("search move budget exhausted")]
    BudgetExceeded,
}

/// Evaluated moves, including passes, counted against the search budget.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SearchStats {
    pub normal_moves: usize,
    pub pass_adjudication_moves: usize,
    pub pass_adjudications: usize,
    pub pass_cache_hits: usize,
    pub rebased_cache_hits: usize,
}

impl SearchStats {
    pub fn total_moves(self) -> usize {
        self.normal_moves + self.pass_adjudication_moves
    }
}

#[derive(Debug)]
pub struct SearchReport {
    pub result: Result<SearchLine, SolveError>,
    pub stats: SearchStats,
}

#[cfg(test)]
#[derive(Clone)]
struct HistoryEntry<B> {
    position: Position<B>,
    resources: Resources,
    played: Move,
    starts_infinite_pass: Option<PassSpan>,
}

/// The option besides ordinary plays available on a continuing turn.
#[derive(Clone, Copy, PartialEq, Eq)]
enum TurnAlternative {
    Pass,
    Settle,
    BoardOnly,
}

enum EvaluatedPosition {
    BoardResolved(Evaluation),
    HistoryDependent(Evaluation),
}

#[derive(Clone, Copy)]
enum Mode<'a> {
    Normal,
    /// Ordinary continuation values for a hypothetical attack, with no principal variation.
    Opening(&'a Strategy),
    PassAdjudication,
}

enum Advance<B> {
    Done(BoardResult),
    Next(Position<B>, Resources),
}

enum Replayed<B> {
    Position {
        position: Position<B>,
        resources: Resources,
        history: History<B>,
    },
    Terminal(BoardResult),
}

#[derive(Clone, Default)]
struct Bounds {
    lower: Option<Value>,
    upper: Option<Value>,
}

impl Bounds {
    fn exact(value: Value) -> Self {
        Self {
            lower: Some(value.clone()),
            upper: Some(value),
        }
    }

    fn cut_or_tighten(&mut self, turn: Side, value: &Value, trace: bool) -> bool {
        let (same, opposite) = match turn {
            Side::Attack => (&mut self.upper, &self.lower),
            Side::Defense => (&mut self.lower, &self.upper),
        };
        let improves = |bound: &Value| match turn {
            Side::Attack => value < bound,
            Side::Defense => value > bound,
        };
        // A value bound says nothing about the duration or move order of a tied line.
        if opposite
            .as_ref()
            .is_some_and(|bound| improves(bound) || (!trace && value == bound))
        {
            return true;
        }
        if same.as_ref().is_none_or(improves) {
            *same = Some(value.clone());
        }
        false
    }
}

enum Comparison {
    AtLeast(Value),
    GreaterThan(Value),
}

impl Comparison {
    fn holds(&self, value: &Value) -> bool {
        match self {
            Self::AtLeast(threshold) => value >= threshold,
            Self::GreaterThan(threshold) => value > threshold,
        }
    }
}

enum Strategy {
    Direct,
    Compare(Comparison),
    Refine,
}

impl Strategy {
    fn continuing_order(&self, mode: Mode<'_>) -> ContinuingOrder {
        match (mode, self) {
            (Mode::PassAdjudication, Self::Direct) => ContinuingOrder::InputOrder,
            (Mode::Normal, Self::Compare(_)) => ContinuingOrder::Comparison,
            _ => ContinuingOrder::Heuristic,
        }
    }
}

struct ValueOrigin {
    resources: Resources,
    consumption: TieBreak,
}

impl ValueOrigin {
    fn relative_value(&self, value: &Value) -> Option<Value> {
        let Value::Ko {
            entry_resources,
            tie_break,
        } = value
        else {
            return Some(value.clone());
        };
        Some(Value::Ko {
            entry_resources: entry_resources.sub(self.resources).ok()?,
            tie_break: TieBreak {
                passes: tie_break
                    .passes
                    .strip_prefix(self.consumption.passes.as_slice())?
                    .to_vec(),
                ko_threats: tie_break
                    .ko_threats
                    .strip_prefix(self.consumption.ko_threats.as_slice())?
                    .to_vec(),
            },
        })
    }

    fn root_value(&self, value: &Value) -> Option<Value> {
        let Value::Ko {
            entry_resources,
            tie_break,
        } = value
        else {
            return Some(value.clone());
        };
        let mut consumption = self.consumption.clone();
        consumption.passes.extend(&tie_break.passes);
        consumption.ko_threats.extend(&tie_break.ko_threats);
        Some(Value::Ko {
            entry_resources: entry_resources.add(self.resources).ok()?,
            tie_break: consumption,
        })
    }
}

struct Search<'g, G: Game> {
    guarded: Option<RefCell<HistoryProofs>>,
    cache_rebased_alive_exclusions: bool,
    proof_number_deadline: Option<usize>,
    proof_number_checkpoint: Option<(usize, Side)>,
    initial_proof_requested: Cell<Option<terminal_probe::InitialProof>>,
    game: &'g G,
    initial_resources: Resources,
    move_budget: Option<usize>,
    scout_limit: Cell<Option<usize>>,
    stats: Cell<SearchStats>,
    pass_results: RefCell<Vec<(G::Board, BoardResult)>>,
    trace: bool,
    pass_rule: PassRule,
    strategy: Strategy,
    proof_bounds: RefCell<ProofCache>,
    adjudication_bounds: RefCell<ProofCache>,
    can_rebase_bounds: bool,
    move_hints: RefCell<HashMap<(u64, Side), Move>>,
}

impl<G: Game> Search<'_, G> {
    fn uses_wide_search(&self) -> bool {
        self.game.min_ranked_candidates().is_some() && self.game.point_count() >= 16
    }

    fn strategy<'a>(&'a self, mode: Mode<'a>) -> &'a Strategy {
        match mode {
            Mode::Opening(strategy) => strategy,
            _ => &self.strategy,
        }
    }

    fn traces(&self, mode: Mode<'_>) -> bool {
        self.trace && matches!(mode, Mode::Normal)
    }

    fn resources_at_root(&self, mode: Mode<'_>) -> Resources {
        if self.pass_rule == PassRule::AttackDuty && matches!(mode, Mode::PassAdjudication) {
            Resources::default()
        } else {
            self.initial_resources
        }
    }

    fn board_after(&self, position: &Position<G::Board>, played: Move) -> Option<G::Board> {
        match played {
            Move::Pass => Some(position.board.clone()),
            Move::Play(point) if point < self.game.point_count() => {
                self.game.place(&position.board, position.turn, point)
            }
            Move::Play(_) => None,
        }
    }

    fn plays<'a>(
        &'a self,
        position: &'a Position<G::Board>,
    ) -> impl Iterator<Item = (Move, G::Board)> + 'a {
        (0..self.game.point_count()).filter_map(move |point| {
            let board = self.game.place(&position.board, position.turn, point)?;
            Some((Move::Play(point), board))
        })
    }

    fn ko_bans(&self, before: &G::Board, after: &G::Board, turn: Side) -> Vec<bool> {
        if let Some(bans) = self.game.cached_ko_bans(before, after, turn) {
            return bans;
        }
        (0..self.game.point_count())
            .map(|point| self.game.place(after, turn, point).as_ref() == Some(before))
            .collect()
    }

    fn record_move(
        &self,
        history: &mut History<G::Board>,
        position: &Position<G::Board>,
        resources: Resources,
        played: Move,
        next: &Position<G::Board>,
        updated: Resources,
    ) -> HistoryUndo<G::Board> {
        let boundary = match played {
            Move::Pass => None,
            Move::Play(_) => self
                .game
                .history_boundary(&position.board, &next.board)
                .map(|board_id| Boundary {
                    ply: history.len() + 1,
                    key: GrowthKey::new(board_id, next.turn, &next.ko_bans),
                    resources: updated,
                }),
        };
        history.push(position, resources, played, boundary)
    }

    fn advance(
        &self,
        position: &Position<G::Board>,
        resources: Resources,
        played: Move,
        board: G::Board,
    ) -> Result<Advance<G::Board>, SolveError> {
        self.game.record_board_visit(&board);
        if let Some(result) = self.game.terminal(&board) {
            return Ok(Advance::Done(result));
        }
        let delta = match played {
            Move::Pass => Resources {
                passes: position.turn.defender_sign(),
                ko_threats: 0,
            },
            Move::Play(point) if position.ko_bans[point] => Resources {
                passes: 0,
                ko_threats: -position.turn.defender_sign(),
            },
            Move::Play(_) => Resources::default(),
        };
        let turn = position.turn.opponent();
        let ko_bans = self.ko_bans(&position.board, &board, turn);
        Ok(Advance::Next(
            Position {
                board,
                turn,
                ko_bans,
            },
            resources.add(delta)?,
        ))
    }

    fn inspect_position(
        &self,
        position: &Position<G::Board>,
        history: &History<G::Board>,
        mode: Mode,
    ) -> PositionStatus {
        if let Some(result) = self.game.terminal(&position.board) {
            return PositionStatus::Board(result);
        }
        let rule = match mode {
            Mode::Normal | Mode::Opening(_) => self.pass_rule,
            Mode::PassAdjudication => PassRule::FirstRevisit,
        };
        classify_revisit(position, history, rule)
    }

    fn repetition_value(
        &self,
        resources: Resources,
        history: &History<G::Board>,
        earlier: FirstSeen,
        mode: Mode<'_>,
    ) -> Result<SearchLine, SolveError> {
        let entry_resources = earlier.resources;
        let outcome = match resources.sub(entry_resources)?.cmp(&Resources::default()) {
            Ordering::Greater => Value::Alive,
            Ordering::Less => Value::Dead,
            Ordering::Equal => Value::Ko {
                entry_resources: self.resources_at_root(mode).add(entry_resources)?,
                tie_break: history.consumption(history.len()),
            },
        };
        Ok(SearchLine::leaf(
            outcome,
            TraceEnd::Repetition {
                first_seen_at: earlier.ply,
            },
        ))
    }

    fn after_pass_revisit(&self, board: &G::Board) -> Result<Value, SolveError> {
        let mut stats = self.stats.get();
        // Each adjudication starts from this board and a fresh history. The game and
        // the reading's initial resource difference are fixed for this search.
        if let Some((_, result)) = self
            .pass_results
            .borrow()
            .iter()
            .find(|(seen, _)| seen == board)
        {
            stats.pass_cache_hits += 1;
            self.stats.set(stats);
            return Ok((*result).into());
        }
        stats.pass_adjudications += 1;
        self.stats.set(stats);
        let result = self.adjudicate_pass_board(board)?;
        self.pass_results.borrow_mut().push((board.clone(), result));
        Ok(result.into())
    }

    fn settle_after_passes(
        &self,
        position: &Position<G::Board>,
        resources: Resources,
        history: &mut History<G::Board>,
        mode: Mode<'_>,
    ) -> Result<Evaluation, SolveError> {
        if self.pass_rule == PassRule::AttackDuty {
            self.attack_duty(position, resources, history, mode)
        } else {
            Ok(Evaluation::leaf(
                self.after_pass_revisit(&position.board)?,
                TraceEnd::PassAdjudication,
            ))
        }
    }

    fn adjudicate_pass_board(&self, board: &G::Board) -> Result<BoardResult, SolveError> {
        let start = Position {
            board: board.clone(),
            turn: Side::Attack,
            ko_bans: self.ko_bans(board, board, Side::Attack),
        };
        let mut history = History::default();
        let mode = Mode::PassAdjudication;
        for (played, board) in order_moves(
            self.game,
            &start,
            self.plays(&start),
            self.strategy.continuing_order(mode),
            None,
        ) {
            let value = self.child_value(
                &start,
                Resources::default(),
                played,
                board,
                &mut history,
                mode,
                Bounds::default(),
            )?;
            if value.value < Value::NEUTRAL_KO {
                return Ok(BoardResult::Dead);
            }
        }
        Ok(BoardResult::Alive)
    }

    fn count_child(&self, mode: Mode) -> Result<(), SolveError> {
        let mut stats = self.stats.get();
        let used = stats.total_moves();
        if let Some((_, root_turn)) = self
            .proof_number_checkpoint
            .filter(|(checkpoint, _)| *checkpoint == used)
        {
            let proof = self
                .game
                .cached_board_count()
                .and_then(|boards| terminal_probe::InitialProof::choose(root_turn, used, boards));
            if proof.is_some() {
                self.initial_proof_requested.set(proof);
                return Err(SolveError::BudgetExceeded);
            }
        }
        if self.move_budget.is_some_and(|limit| used >= limit)
            || self.scout_limit.get().is_some_and(|limit| used >= limit)
        {
            return Err(SolveError::BudgetExceeded);
        }
        match mode {
            Mode::Normal | Mode::Opening(_) => stats.normal_moves += 1,
            Mode::PassAdjudication => stats.pass_adjudication_moves += 1,
        }
        self.stats.set(stats);
        Ok(())
    }

    fn child_value(
        &self,
        position: &Position<G::Board>,
        resources: Resources,
        played: Move,
        board: G::Board,
        history: &mut History<G::Board>,
        mode: Mode,
        bounds: Bounds,
    ) -> Result<Evaluation, SolveError> {
        self.count_child(mode)?;
        let mut line = match self.advance(position, resources, played, board)? {
            Advance::Done(result) => self.known_line(result.into(), TraceEnd::Board, mode),
            Advance::Next(next, updated) => {
                let undo = self.record_move(history, position, resources, played, &next, updated);
                let value = self.value(&next, updated, history, mode, bounds);
                let reset = history.boundary().is_some_and(|b| b.ply == history.len());
                history.undo(undo);
                let mut value = value?;
                if let Some(mut proof) = value.proof.take() {
                    if reset {
                        let mut independent = HistoryProof::new(proof.claim);
                        independent.maximum = proof.maximum;
                        value.proof = Some(independent);
                    } else if updated
                        .sub(resources)
                        .ok()
                        .and_then(|shift| proof.rebase(shift))
                        .is_some()
                    {
                        if matches!(played, Move::Play(_)) {
                            // Closing the pass run inserts its first visits into the child's map.
                            // Reverse iteration preserves the earliest occurrence when setting absence.
                            proof.insert_closed(
                                self.history_core(position).unwrap(),
                                Resources::default(),
                            );
                            for visit in history.passes().iter().rev() {
                                let id = self.game.proof_board_id(&visit.board).unwrap();
                                let core = history_proof::core_id(
                                    self.game.point_count(),
                                    id,
                                    visit.turn,
                                    visit.ko_points.first().copied(),
                                );
                                proof.insert_closed(core, visit.first.resources.sub(resources)?);
                            }
                        }
                        value.proof = Some(proof);
                    }
                }
                value
            }
        };
        if let Some(proof) = &mut line.proof {
            proof.maximum += 1;
        }
        if self.traces(mode) {
            line.moves.push_front(played);
        }
        Ok(line)
    }

    fn history_core(&self, position: &Position<G::Board>) -> Option<history_proof::Core> {
        let id = self.game.proof_board_id(&position.board)?;
        let banned = position.ko_bans.iter().position(|&banned| banned);
        if banned.is_some_and(|point| position.ko_bans[point + 1..].contains(&true)) {
            return None;
        }
        Some(history_proof::core_id(
            self.game.point_count(),
            id,
            position.turn,
            banned,
        ))
    }

    fn tracks_guards(&self, mode: Mode) -> bool {
        self.guarded.is_some()
            && self.can_rebase_bounds
            && !matches!(mode, Mode::PassAdjudication)
            && matches!(self.strategy(mode), Strategy::Compare(_))
    }

    fn known_line(&self, value: Value, end: TraceEnd, mode: Mode) -> Evaluation {
        let mut line = Evaluation::leaf(value, end);
        if self.tracks_guards(mode) {
            line.proof =
                Claim::for_comparison(&line.value, self.strategy(mode)).map(HistoryProof::new);
        }
        line
    }

    fn proof_key(&self, history: &History<G::Board>) -> ProofKey {
        match history.boundary().filter(|_| self.can_rebase_bounds) {
            Some(boundary) => ProofKey::AfterGrowth {
                start: boundary.key.clone(),
                moves: encode_bound_path(history.moves_from(boundary.ply)),
            },
            None => ProofKey::FromRoot(encode_bound_path(history.moves_from(0))),
        }
    }

    fn bound_origin(&self, history: &History<G::Board>, mode: Mode<'_>) -> Option<ValueOrigin> {
        let boundary = history.boundary().filter(|_| self.can_rebase_bounds)?;
        Some(ValueOrigin {
            resources: self.resources_at_root(mode).add(boundary.resources).ok()?,
            consumption: history.consumption(boundary.ply),
        })
    }

    fn with_restored_bounds(
        &self,
        cached: ValueBounds<&Value>,
        history: &History<G::Board>,
        mode: Mode<'_>,
        cutoff: impl FnOnce(ValueBounds<&Value>) -> Option<Value>,
    ) -> Option<Value> {
        if !self.can_rebase_bounds || history.boundary().is_none() {
            return cutoff(cached);
        }
        let mut origin = None;
        let mut restore = |value: &Value| match value {
            Value::Ko { .. } if value != &Value::KO_CEILING => origin
                .get_or_insert_with(|| self.bound_origin(history, mode))
                .as_ref()?
                .root_value(value),
            _ => Some(value.clone()),
        };
        let lower = cached.lower.and_then(&mut restore);
        let upper = cached.upper.and_then(restore);
        cutoff(ValueBounds {
            lower: lower.as_ref(),
            upper: upper.as_ref(),
        })
    }

    fn local_bound(
        &self,
        bound: &Value,
        history: &History<G::Board>,
        mode: Mode<'_>,
        retain_coarse: bool,
    ) -> Option<Value> {
        if !self.can_rebase_bounds || history.boundary().is_none() {
            return Some(bound.clone());
        }
        match bound {
            value if value == &Value::KO_CEILING => retain_coarse.then(|| value.clone()),
            Value::Ko { .. } => self.bound_origin(history, mode)?.relative_value(bound),
            _ => Some(bound.clone()),
        }
    }

    fn value(
        &self,
        position: &Position<G::Board>,
        resources: Resources,
        history: &mut History<G::Board>,
        mode: Mode,
        bounds: Bounds,
    ) -> Result<Evaluation, SolveError> {
        let boundary = history
            .boundary()
            .filter(|_| self.can_rebase_bounds)
            .map(|boundary| boundary.ply);
        // A pass adjudication always compares with neutral Ko, including while
        // the outer search is finding a trace or using a different threshold.
        // Only cache its first position after irreversible growth. The suffix
        // is empty there and no earlier board can recur.
        let neutral_test = Strategy::Compare(Comparison::AtLeast(Value::NEUTRAL_KO));
        let (cache, strategy, eligible) = match mode {
            Mode::Normal | Mode::Opening(_) => (
                &self.proof_bounds,
                self.strategy(mode),
                !matches!(self.strategy(mode), Strategy::Direct),
            ),
            Mode::PassAdjudication => (
                &self.adjudication_bounds,
                &neutral_test,
                boundary == Some(history.len()),
            ),
        };
        let guard_core = self
            .tracks_guards(mode)
            .then(|| self.history_core(position))
            .flatten();
        if history.passes().is_empty() {
            if let Some(core) = &guard_core {
                if let Some((result, proof)) = self
                    .guarded
                    .as_ref()
                    .unwrap()
                    .borrow()
                    .lookup(*core, self, history, resources)
                {
                    let mut line = Evaluation::leaf(result.into(), TraceEnd::Board);
                    line.proof = Some(proof);
                    return Ok(line);
                }
            }
        }
        let key = eligible.then(|| self.proof_key(history));
        if let Some(key) = &key {
            if let Some(value) = cache.borrow().get(key).and_then(|cached| {
                self.with_restored_bounds(cached, history, mode, |current| {
                    current.cutoff(strategy, &bounds).cloned()
                })
            }) {
                // In refinement a cached cutoff is strictly outside the exact
                // root value, so this bound cannot be part of the final line.
                if boundary.is_some() {
                    let mut stats = self.stats.get();
                    stats.rebased_cache_hits += 1;
                    self.stats.set(stats);
                }
                return Ok(Evaluation::leaf(value, TraceEnd::Board));
            }
        }
        if history.passes().is_empty()
            && matches!(
                strategy,
                Strategy::Compare(Comparison::AtLeast(Value::Alive))
            )
        {
            if let Some(core) = guard_core {
                let guarded = self.guarded.as_ref().unwrap().borrow();
                if let Some(proof) = guarded.lookup_not_alive(core, self, history, resources) {
                    let mut line = Evaluation::leaf(Value::KO_CEILING, TraceEnd::Board);
                    line.proof = Some(proof);
                    return Ok(line);
                }
            }
        }
        let mut line = match self.evaluate_position(position, resources, history, mode, bounds)? {
            // The board cache already holds the result or its certificate.
            EvaluatedPosition::BoardResolved(line) => return Ok(line),
            EvaluatedPosition::HistoryDependent(line) => line,
        };
        if let (Some(core), Some(proof)) = (guard_core, &mut line.proof) {
            let requires_old_visit = history.first_visits().iter().any(|v| v.matches(position));
            proof.inspect(core, requires_old_visit);
            if history.passes().is_empty() && !requires_old_visit {
                self.guarded
                    .as_ref()
                    .unwrap()
                    .borrow_mut()
                    .add(core, proof.clone());
            }
        }
        if let (Some(key), Strategy::Compare(comparison)) = (key, strategy) {
            if let Some(value) = self.local_bound(
                &line.value,
                history,
                mode,
                self.cache_rebased_alive_exclusions,
            ) {
                cache
                    .borrow_mut()
                    .record(key, comparison.holds(&line.value), value);
            }
        }
        Ok(line)
    }

    fn evaluate_position(
        &self,
        position: &Position<G::Board>,
        resources: Resources,
        history: &mut History<G::Board>,
        mode: Mode,
        bounds: Bounds,
    ) -> Result<EvaluatedPosition, SolveError> {
        match self.inspect_position(position, history, mode) {
            PositionStatus::Board(result) => Ok(EvaluatedPosition::BoardResolved(
                Evaluation::leaf(result.into(), TraceEnd::Board),
            )),
            PositionStatus::Repeat(earlier) => {
                let line = self.repetition_value(resources, history, earlier, mode)?;
                Ok(EvaluatedPosition::HistoryDependent(
                    self.known_line(line.value, line.end, mode),
                ))
            }
            PositionStatus::Adjudicate => {
                let value = match mode {
                    Mode::Normal | Mode::Opening(_) => self.after_pass_revisit(&position.board)?,
                    Mode::PassAdjudication => Value::Alive,
                };
                Ok(EvaluatedPosition::HistoryDependent(Evaluation::leaf(
                    value,
                    TraceEnd::PassAdjudication,
                )))
            }
            PositionStatus::InfinitePass(earlier, span) => {
                history.set_wait(earlier, Some(span));
                let result = self.choose_move(
                    position,
                    resources,
                    history,
                    mode,
                    bounds,
                    TurnAlternative::Pass,
                );
                history.set_wait(earlier, None);
                let mut line = result?;
                if self.traces(mode) {
                    line.infinite_passes.insert(0, span.trace_index(earlier));
                }
                Ok(EvaluatedPosition::HistoryDependent(line))
            }
            PositionStatus::BoardPlayOrSettle => self
                .choose_move(
                    position,
                    resources,
                    history,
                    mode,
                    bounds,
                    TurnAlternative::Settle,
                )
                .map(EvaluatedPosition::HistoryDependent),
            PositionStatus::Continue => {
                // A bound outside the trace window cannot tie the selected
                // line. Otherwise the ordinary search still picks the trace.
                if self.can_rebase_bounds && !matches!(self.strategy(mode), Strategy::Direct) {
                    let mut earlier = history.earlier();
                    let certificate = if self.tracks_guards(mode) {
                        self.game
                            .cached_terminal_certificate(
                                &position.board,
                                position.turn,
                                &mut earlier,
                            )
                            .map(|(result, distance)| (result, Some(distance)))
                    } else {
                        self.game
                            .cached_terminal_proof(&position.board, position.turn, &mut earlier)
                            .map(|result| (result, None))
                    };
                    if let Some((result, distance)) = certificate {
                        let value = Value::from(result);
                        if !self.traces(mode)
                            || matches!(mode, Mode::PassAdjudication)
                            || bounds.lower.as_ref().is_some_and(|bound| &value < bound)
                            || bounds.upper.as_ref().is_some_and(|bound| &value > bound)
                        {
                            if let Some(distance) = distance {
                                let mut line = Evaluation::leaf(value, TraceEnd::Board);
                                line.proof =
                                    Claim::for_comparison(&line.value, self.strategy(mode)).map(
                                        |claim| HistoryProof::terminal(claim, result, distance),
                                    );
                                return Ok(EvaluatedPosition::BoardResolved(line));
                            }
                            return Ok(EvaluatedPosition::BoardResolved(Evaluation::leaf(
                                value,
                                TraceEnd::Board,
                            )));
                        }
                    }
                }
                self.choose_move(
                    position,
                    resources,
                    history,
                    mode,
                    bounds,
                    TurnAlternative::Pass,
                )
                .map(EvaluatedPosition::HistoryDependent)
            }
        }
    }

    fn choose_move(
        &self,
        position: &Position<G::Board>,
        resources: Resources,
        history: &mut History<G::Board>,
        mode: Mode,
        bounds: Bounds,
        alternative: TurnAlternative,
    ) -> Result<Evaluation, SolveError> {
        Ok(self
            .best_choice(position, resources, history, mode, bounds, alternative)?
            .expect("pass or settlement is available"))
    }

    fn best_choice(
        &self,
        position: &Position<G::Board>,
        resources: Resources,
        history: &mut History<G::Board>,
        mode: Mode<'_>,
        bounds: Bounds,
        alternative: TurnAlternative,
    ) -> Result<Option<Evaluation>, SolveError> {
        let adjudicating = matches!(mode, Mode::PassAdjudication);
        let optimized_normal = !adjudicating && self.pass_rule != PassRule::FirstRevisit;
        let strategy = self.strategy(mode);
        let trace = self.traces(mode);
        // The caller has already checked for a terminal or a repetition. The
        // winning play proves the value, but other moves can tie its trace.
        if (optimized_normal && !trace) || adjudicating {
            if let Some((point, board)) = self
                .game
                .cached_winning_play(&position.board, position.turn)
            {
                return self
                    .child_value(
                        position,
                        resources,
                        Move::Play(point),
                        board,
                        history,
                        mode,
                        bounds,
                    )
                    .map(Some);
            }
        }

        let mut best = if alternative == TurnAlternative::Settle {
            let line = self.settle_after_passes(position, resources, history, mode)?;
            if position.turn.is_best_possible(&line.value)
                || matches!(strategy, Strategy::Compare(test)
                    if test.holds(&line.value) == (position.turn == Side::Defense))
            {
                return Ok(Some(line));
            }
            Some(line)
        } else {
            None
        };
        let pass =
            (alternative == TurnAlternative::Pass).then(|| (Move::Pass, position.board.clone()));
        let mut moves = self.plays(position).chain(pass);
        let hint_key =
            if (optimized_normal || adjudicating) && !matches!(strategy, Strategy::Direct) {
                self.game
                    .move_order_key(&position.board)
                    .map(|key| (key, position.turn))
            } else {
                None
            };
        let preferred = hint_key.and_then(|key| self.move_hints.borrow().get(&key).copied());
        let mut ordered = (optimized_normal || adjudicating).then(|| {
            let mut order = strategy.continuing_order(mode);
            // The warm-up measures ordinary branching. Once it finishes,
            // DFS can forecast short capture proofs while ordering candidates.
            if self.proof_number_checkpoint.is_none() {
                order = order.with_capture_proofs();
            }
            order_moves(self.game, position, moves.by_ref(), order, preferred)
        });
        if matches!(mode, Mode::Normal) && alternative == TurnAlternative::Pass && !trace {
            if let (Some(moves), Strategy::Compare(comparison)) = (&mut ordered, strategy) {
                if let Some(work) = self.scout_work(comparison, history.len()) {
                    return self.scout_choices(
                        position,
                        resources,
                        history,
                        comparison,
                        work,
                        moves.by_ref().collect(),
                    );
                }
            }
        }
        let mut universal = self.tracks_guards(mode);
        let mut all = None;
        if let Some(line) = &best {
            universal &= accumulate_guard(&mut all, line, position.turn);
        }
        let mut bounds = bounds;
        while let Some((played, board)) = match ordered.as_mut() {
            Some(ordered) => ordered.next(),
            None => moves.next(),
        } {
            let value = self.child_value(
                position,
                resources,
                played,
                board,
                history,
                mode,
                bounds.clone(),
            )?;
            if universal {
                universal = accumulate_guard(&mut all, &value, position.turn);
            }
            if best
                .as_ref()
                .is_none_or(|old| value.is_preferred_to(old, position.turn))
            {
                best = Some(value);
            }
            let line = best.as_ref().unwrap();
            let decided = match (mode, position.turn, strategy) {
                (Mode::PassAdjudication, Side::Attack, _) => line.value < Value::NEUTRAL_KO,
                (Mode::PassAdjudication, Side::Defense, _) => line.value >= Value::NEUTRAL_KO,
                (_, _, _) if !optimized_normal => false,
                (_, turn, Strategy::Compare(comparison)) => {
                    comparison.holds(&line.value) == (turn == Side::Defense)
                }
                (_, turn, _) => {
                    let extreme = turn.is_best_possible(&line.value);
                    // All favorable board terminals come first in move order. A
                    // remaining move can tie a one-move win only by revisiting a
                    // position and take precedence only with a smaller move.
                    let shortest =
                        extreme
                            && line.moves.len() == 1
                            && !ordered.as_ref().unwrap().as_slice().iter().any(
                                |(played, board)| {
                                    *played < line.moves[0]
                                        && history.earlier().any(|(seen, side)| {
                                            side == turn.opponent() && seen == board
                                        })
                                },
                            );
                    (extreme && (!trace || shortest))
                        || bounds.cut_or_tighten(turn, &line.value, trace)
                }
            };
            if decided {
                if let Some(key) = hint_key.filter(|_| {
                    optimized_normal
                        && matches!(strategy, Strategy::Compare(_))
                        && played != Move::Pass
                }) {
                    self.move_hints.borrow_mut().insert(key, played);
                }
                break;
            }
        }
        if let Some(line) = &mut best {
            if matches!(strategy, Strategy::Compare(test) if test.holds(&line.value) != (position.turn == Side::Defense))
            {
                line.proof = if universal { all } else { None };
            }
        }
        Ok(best)
    }
}

fn accumulate_guard(all: &mut Option<HistoryProof>, line: &Evaluation, turn: Side) -> bool {
    let Some(proof) = &line.proof else {
        return false;
    };
    if proof.claim.favorable_to(turn) {
        return false;
    }
    if let Some(all) = all {
        all.combine(proof.clone());
    } else {
        *all = Some(proof.clone());
    }
    true
}

/// Evaluates the root with an empty path.
pub fn solve<G: Game>(
    game: &G,
    root: &Position<G::Board>,
    initial_resources: Resources,
) -> Result<Value, SolveError> {
    solve_after(game, root, initial_resources, &[])
}

/// Evaluates a continuation, preserving the history and resource use of the supplied moves.
pub fn solve_after<G: Game>(
    game: &G,
    root: &Position<G::Board>,
    initial_resources: Resources,
    path: &[Move],
) -> Result<Value, SolveError> {
    solve_from(
        game,
        root,
        initial_resources,
        path,
        None,
        false,
        PassRule::default(),
    )
    .result
    .map(|line| line.value)
}

/// Evaluates the root within a shared move budget, including pass adjudication.
pub fn solve_with_budget<G: Game>(
    game: &G,
    root: &Position<G::Board>,
    initial_resources: Resources,
    move_budget: usize,
) -> Result<Value, SolveError> {
    solve_with_stats(game, root, initial_resources, move_budget).0
}

/// Evaluates the value without producing a trace and reports work even on budget exhaustion.
pub fn solve_with_stats<G: Game>(
    game: &G,
    root: &Position<G::Board>,
    initial_resources: Resources,
    move_budget: usize,
) -> (Result<Value, SolveError>, SearchStats) {
    let report = solve_from(
        game,
        root,
        initial_resources,
        &[],
        Some(move_budget),
        false,
        PassRule::default(),
    );
    (report.result.map(|line| line.value), report.stats)
}

/// Returns a principal variation under the same budget and evaluation as `solve_with_budget`.
/// Among moves with equal values, the winner minimizes and the loser maximizes
/// the number of moves to an Alive or Dead result. Equal Ko values prefer the
/// shortest line. Equal lengths use lexicographic move order.
pub fn solve_with_trace<G: Game>(
    game: &G,
    root: &Position<G::Board>,
    initial_resources: Resources,
    move_budget: usize,
) -> Result<SearchLine, SolveError> {
    solve_with_report(game, root, initial_resources, move_budget).result
}

/// Returns the selected line and the observed work, even when the budget is exhausted.
pub fn solve_with_report<G: Game>(
    game: &G,
    root: &Position<G::Board>,
    initial_resources: Resources,
    move_budget: usize,
) -> SearchReport {
    solve_with_report_for_rule(
        game,
        root,
        initial_resources,
        move_budget,
        PassRule::default(),
    )
}

pub fn solve_with_report_for_rule<G: Game>(
    game: &G,
    root: &Position<G::Board>,
    initial_resources: Resources,
    move_budget: usize,
    pass_rule: PassRule,
) -> SearchReport {
    solve_from(
        game,
        root,
        initial_resources,
        &[],
        Some(move_budget),
        true,
        pass_rule,
    )
}

/// Evaluates a root or a recorded prefix using an explicit consecutive-pass rule.
pub fn solve_with_rule<G: Game>(
    game: &G,
    root: &Position<G::Board>,
    initial_resources: Resources,
    path: &[Move],
    move_budget: Option<usize>,
    pass_rule: PassRule,
) -> Result<Value, SolveError> {
    solve_from(
        game,
        root,
        initial_resources,
        path,
        move_budget,
        false,
        pass_rule,
    )
    .result
    .map(|line| line.value)
}

pub(super) fn solve_from<G: Game>(
    game: &G,
    root: &Position<G::Board>,
    initial_resources: Resources,
    path: &[Move],
    move_budget: Option<usize>,
    trace: bool,
    pass_rule: PassRule,
) -> SearchReport {
    let mut search = Search::new(game, initial_resources, move_budget, trace, pass_rule);
    let multiple_root_bans = root
        .ko_bans
        .iter()
        .filter(|&&banned| banned)
        .nth(1)
        .is_some();
    if pass_rule == PassRule::AttackDuty
        && search.can_rebase_bounds
        && game.proof_board_id(&root.board).is_some()
        && !multiple_root_bans
    {
        search.guarded = Some(RefCell::new(HistoryProofs::new(
            trace,
            search.uses_wide_search(),
        )));
    }
    let result = search
        .evaluate(root, path)
        .map(|evaluation| evaluation.line);
    SearchReport {
        result,
        stats: search.stats.get(),
    }
}

impl<'g, G: Game> Search<'g, G> {
    fn new(
        game: &'g G,
        initial_resources: Resources,
        move_budget: Option<usize>,
        trace: bool,
        pass_rule: PassRule,
    ) -> Self {
        // Each ply changes either component by at most one. Preserve the
        // ordinary overflow checks if an initial balance is near an i64 limit.
        let max_plies = History::<G::Board>::maximum_plies() as i64;
        let safe_range = (i64::MIN + max_plies)..=(i64::MAX - max_plies);
        Self {
            game,
            initial_resources,
            move_budget,
            scout_limit: Cell::new(None),
            guarded: None,
            cache_rebased_alive_exclusions: false,
            proof_number_deadline: None,
            proof_number_checkpoint: None,
            initial_proof_requested: Cell::new(None),
            stats: Cell::new(SearchStats::default()),
            pass_results: RefCell::new(Vec::new()),
            trace,
            pass_rule,
            strategy: Strategy::Direct,
            proof_bounds: RefCell::default(),
            adjudication_bounds: RefCell::default(),
            can_rebase_bounds: safe_range.contains(&initial_resources.passes)
                && safe_range.contains(&initial_resources.ko_threats),
            move_hints: RefCell::new(HashMap::new()),
        }
    }

    fn evaluate(
        &mut self,
        root: &Position<G::Board>,
        path: &[Move],
    ) -> Result<Evaluation, SolveError> {
        if self.pass_rule == PassRule::FirstRevisit || !path.is_empty() {
            return self.continuation(root, path, Bounds::default());
        }
        if root.ko_bans.len() != self.game.point_count()
            || self.game.terminal(&root.board).is_some()
        {
            return self.continuation(root, path, Bounds::default());
        }
        // At an empty history only a board terminal can end the game in one move.
        // Point order breaks ties between these winning lines.
        if let Some((played, next)) = self.plays(root).find(|(_, board)| {
            self.game
                .terminal(board)
                .is_some_and(|result| root.turn.is_best_possible(&Value::from(result)))
        }) {
            return self.child_value(
                root,
                Resources::default(),
                played,
                next,
                &mut History::default(),
                Mode::Normal,
                Bounds::default(),
            );
        }
        self.evaluate_by_comparison(root)
    }

    fn evaluate_by_comparison(
        &mut self,
        root: &Position<G::Board>,
    ) -> Result<Evaluation, SolveError> {
        let trace = self.trace;
        self.trace = false;
        let line = self.exact_value(root)?;
        if !trace {
            return Ok(line);
        }

        match line.value {
            Value::Alive => {
                return self
                    .forced_extreme_line(root, BoardResult::Alive)
                    .map(Evaluation::new)
            }
            Value::Dead => {
                return self
                    .forced_extreme_line(root, BoardResult::Dead)
                    .map(Evaluation::new)
            }
            Value::Ko { .. } => {}
        }

        // A comparison certifies a bound. Once both agree, use the exact value
        // to prune the ordinary search for the shortest optimal continuation.
        self.trace = true;
        self.strategy = Strategy::Refine;
        self.continuation(root, &[], Bounds::exact(line.line.value))
    }

    fn exact_value(&mut self, root: &Position<G::Board>) -> Result<Evaluation, SolveError> {
        let mut lower = Value::Dead;
        let mut upper = Value::Alive;
        self.strategy = Strategy::Compare(Comparison::AtLeast(Value::Alive));
        let mut line = self.initial_comparison(root)?;
        loop {
            let Strategy::Compare(comparison) = &self.strategy else {
                unreachable!()
            };
            // If the comparison holds, a defending node selects a proven move
            // and an attacking node has checked all replies. Taking the minimum
            // of those replies preserves their lower bound. The dual gives the
            // upper bound when the comparison fails.
            let next = if comparison.holds(&line.value) {
                lower = line.value.clone().max(lower);
                Comparison::GreaterThan(lower.clone())
            } else {
                upper = line.value.clone().min(upper);
                let threshold = if upper == Value::KO_CEILING {
                    // The first comparison established only the category.
                    Value::NEUTRAL_KO
                } else {
                    upper.clone()
                };
                Comparison::AtLeast(threshold)
            };
            if lower == upper {
                return Ok(line);
            }
            self.strategy = Strategy::Compare(next);
            line = match self.try_proof_number_comparison(root)? {
                Some(line) => line,
                None => self.continuation(root, &[], Bounds::default())?,
            };
        }
    }

    fn try_proof_number_comparison(
        &mut self,
        root: &Position<G::Board>,
    ) -> Result<Option<Evaluation>, SolveError> {
        let Some(deadline) = self
            .proof_number_deadline
            .filter(|&limit| self.stats.get().total_moves() < limit)
        else {
            return Ok(None);
        };
        let original_budget = self.move_budget.replace(deadline);
        let result = self.proof_number_comparison(root, &[]);
        self.move_budget = original_budget;
        match result {
            Ok(line) => Ok(Some(line)),
            Err(SolveError::BudgetExceeded) => {
                self.proof_number_deadline = None;
                Ok(None)
            }
            Err(error) => Err(error),
        }
    }

    fn continuation(
        &self,
        root: &Position<G::Board>,
        path: &[Move],
        bounds: Bounds,
    ) -> Result<Evaluation, SolveError> {
        match self.replay(root, path)? {
            Replayed::Position {
                position,
                resources,
                mut history,
            } => self.value(&position, resources, &mut history, Mode::Normal, bounds),
            Replayed::Terminal(result) => Ok(Evaluation::leaf(result.into(), TraceEnd::Board)),
        }
    }

    fn replay(
        &self,
        root: &Position<G::Board>,
        path: &[Move],
    ) -> Result<Replayed<G::Board>, SolveError> {
        if root.ko_bans.len() != self.game.point_count() {
            return Err(SolveError::InvalidKoBans {
                expected: self.game.point_count(),
                actual: root.ko_bans.len(),
            });
        }
        let mut position = root.clone();
        let mut resources = Resources::default();
        let mut history = History::default();
        for (index, &played) in path.iter().enumerate() {
            match self.inspect_position(&position, &history, Mode::Normal) {
                PositionStatus::BoardPlayOrSettle if played == Move::Pass => {
                    return Err(SolveError::IllegalMove(played));
                }
                PositionStatus::InfinitePass(earlier, span) => {
                    history.set_wait(earlier, Some(span));
                }
                PositionStatus::BoardPlayOrSettle => {}
                PositionStatus::Board(_)
                | PositionStatus::Repeat(_)
                | PositionStatus::Adjudicate => {
                    return Err(SolveError::MoveAfterLeaf(played));
                }
                PositionStatus::Continue => {}
            }
            let board = self
                .board_after(&position, played)
                .ok_or(SolveError::IllegalMove(played))?;
            match self.advance(&position, resources, played, board)? {
                Advance::Done(result) => {
                    return match path.get(index + 1) {
                        Some(&extra) => Err(SolveError::MoveAfterLeaf(extra)),
                        None => Ok(Replayed::Terminal(result)),
                    };
                }
                Advance::Next(next, updated) => {
                    self.record_move(&mut history, &position, resources, played, &next, updated);
                    position = next;
                    resources = updated;
                }
            }
        }
        Ok(Replayed::Position {
            position,
            resources,
            history,
        })
    }
}

#[cfg(test)]
mod exhaustive_tests;

#[cfg(test)]
mod tests {
    use super::*;

    struct TraceGame;

    impl Game for TraceGame {
        type Board = usize;

        fn point_count(&self) -> usize {
            2
        }

        fn terminal(&self, _: &usize) -> Option<BoardResult> {
            None
        }

        fn place(&self, board: &usize, side: Side, point: usize) -> Option<usize> {
            const PLACEMENTS: [[[Option<usize>; 2]; 2]; 5] = [
                [[Some(2), None], [None, Some(3)]],
                [[None, Some(4)], [None, Some(4)]],
                [[None, Some(1)], [Some(1), Some(4)]],
                [[None, None], [Some(1), Some(2)]],
                [[Some(1), Some(3)], [None, None]],
            ];
            PLACEMENTS[*board][usize::from(side == Side::Defense)][point]
        }

        fn move_order_score(&self, board: &usize, side: Side) -> i32 {
            -(*board as i32) * side.defender_sign() as i32
        }

        fn move_order_key(&self, _: &usize) -> Option<u64> {
            Some(0)
        }
    }

    struct KoClearingPassGame;

    impl Game for KoClearingPassGame {
        type Board = usize;

        fn point_count(&self) -> usize {
            1
        }

        fn terminal(&self, board: &Self::Board) -> Option<BoardResult> {
            (*board == 1).then_some(BoardResult::Alive)
        }

        fn place(&self, board: &Self::Board, side: Side, point: usize) -> Option<Self::Board> {
            (*board == 0 && side == Side::Attack && point == 0).then_some(1)
        }
    }

    fn ko_clearing_pass_root() -> Position<usize> {
        let mut root = Position::initial(0, Side::Attack, 1);
        root.ko_bans[0] = true;
        root
    }

    #[test]
    fn ko_clearing_pass_is_finite_and_the_trace_can_use_a_fourth_pass() {
        let game = KoClearingPassGame;
        let root = ko_clearing_pass_root();
        let initial = Resources::default();
        assert_eq!(
            solve_after(&game, &root, initial, &[Move::Pass; 4]),
            Ok(Value::Alive)
        );
        assert_eq!(
            solve_after(&game, &root, initial, &[Move::Pass; 5]),
            Err(SolveError::IllegalMove(Move::Pass))
        );

        let line = solve_with_report(&game, &root, initial, 100)
            .result
            .unwrap();
        assert_eq!(line.value, Value::Alive);
        assert_eq!(line.infinite_passes, [1]);
        assert_eq!(line.end, TraceEnd::Board);
        assert_eq!(
            Vec::from(line.moves),
            [
                Move::Pass,
                Move::Pass,
                Move::Pass,
                Move::Pass,
                Move::Play(0)
            ]
        );
    }

    #[test]
    fn failed_settlement_does_not_leave_an_interval_marker_or_cache_entry() {
        let game = KoClearingPassGame;
        let search = Search::new(
            &game,
            Resources::default(),
            Some(1),
            true,
            PassRule::Infinite,
        );
        let initial = ko_clearing_pass_root();
        let own_phase = Position::initial(0, Side::Attack, game.point_count());
        let other_phase = Position::initial(0, Side::Defense, game.point_count());
        let unbalanced = Resources {
            passes: -1,
            ko_threats: 0,
        };
        let mut history = History::default();
        for (position, resources) in [
            (initial, Resources::default()),
            (other_phase.clone(), unbalanced),
            (own_phase, Resources::default()),
        ] {
            history.push(&position, resources, Move::Pass, None);
        }

        assert!(matches!(
            search.inspect_position(&other_phase, &history, Mode::Normal),
            PositionStatus::InfinitePass(1, PassSpan::Two)
        ));
        assert!(matches!(
            search.evaluate_position(
                &other_phase,
                unbalanced,
                &mut history,
                Mode::Normal,
                Bounds::default(),
            ),
            Err(SolveError::BudgetExceeded)
        ));
        assert!((0..history.len()).all(|ply| history.wait_at(ply).is_none()));
        assert_eq!(search.stats.get().normal_moves, 1);
        assert_eq!(search.stats.get().pass_adjudications, 1);
        assert!(search.pass_results.borrow().is_empty());
    }

    #[test]
    fn comparison_trace_preserves_the_optimal_value_at_each_step() {
        let game = TraceGame;
        let root = Position {
            board: 0,
            turn: Side::Attack,
            ko_bans: vec![false, true],
        };
        let resources = Resources {
            passes: -1,
            ko_threats: 1,
        };
        let mut search = Search::new(&game, resources, Some(50_000), true, PassRule::Infinite);
        let line = search.evaluate_by_comparison(&root).unwrap().line;
        assert_eq!(line.value, Value::Alive);
        assert_eq!(line.infinite_passes, [2, 6]);
        assert_eq!(line.end, TraceEnd::PassAdjudication);
        let moves = Vec::from(line.moves);
        for length in 1..=moves.len() {
            assert_eq!(
                solve_after(&game, &root, resources, &moves[..length]),
                Ok(line.value.clone())
            );
        }
        use Move::{Pass, Play};
        assert_eq!(
            moves,
            [
                Play(0),
                Play(1),
                Pass,
                Pass,
                Play(0),
                Pass,
                Pass,
                Pass,
                Pass
            ]
        );
    }
}
