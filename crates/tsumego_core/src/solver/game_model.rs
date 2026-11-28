//! History-based search with the permanent-wait rule in `lean/WaitCompile.lean`.

mod attack_duty;
mod extreme_trace;
mod move_order;
mod proof_cache;
mod repetition;

use std::cell::{Cell, RefCell};

use move_order::{order_moves, ContinuingOrder};
use proof_cache::{encode_bound_path, GrowthKey, ProofCache, ProofKey, ValueBounds};
pub use repetition::PassRule;
use repetition::{classify_revisit, PassSpan, PositionStatus};
use std::cmp::Ordering;
use std::collections::HashMap;
use std::collections::VecDeque;
use std::iter;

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

    /// Finds moves that restore `before` from `after` in an already evaluated move row.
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

impl TieBreak {
    fn from_history<B>(history: &[HistoryEntry<B>]) -> Self {
        let mut tie_break = Self::default();
        let mut entries = history.iter();
        while let Some(entry) = entries.next() {
            match entry.played {
                Move::Pass => match entry.starts_infinite_pass {
                    Some(span) => {
                        tie_break
                            .passes
                            .push(PassConsumption::Infinite(entry.position.turn));
                        entries.nth(span.len() - 2);
                    }
                    None => tie_break
                        .passes
                        .push(PassConsumption::Once(entry.position.turn)),
                },
                Move::Play(point) if entry.position.ko_bans[point] => {
                    tie_break.ko_threats.push(entry.position.turn);
                }
                Move::Play(_) => {}
            }
        }
        tie_break
    }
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

#[cfg_attr(test, derive(Clone))]
struct HistoryEntry<B> {
    position: Position<B>,
    resources: Resources,
    played: Move,
    starts_infinite_pass: Option<PassSpan>,
    boundary: Option<HistoryBoundary>,
}

#[derive(Clone, Copy)]
struct HistoryBoundary {
    ply: usize,
    board_id: usize,
}

/// The option besides ordinary plays available on a continuing turn.
#[derive(Clone, Copy, PartialEq, Eq)]
enum TurnAlternative {
    Pass,
    Settle,
    BoardOnly,
}

enum EvaluatedPosition {
    BoardResolved(SearchLine),
    HistoryDependent(SearchLine),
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
    game: &'g G,
    initial_resources: Resources,
    move_budget: Option<usize>,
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
        history: &mut Vec<HistoryEntry<G::Board>>,
        position: Position<G::Board>,
        resources: Resources,
        played: Move,
        next: &Position<G::Board>,
    ) {
        let mut boundary = history.last().and_then(|entry| entry.boundary);
        if matches!(played, Move::Play(_)) {
            if let Some(board_id) = self.game.history_boundary(&position.board, &next.board) {
                boundary = Some(HistoryBoundary {
                    ply: history.len() + 1,
                    board_id,
                });
            }
        }
        history.push(HistoryEntry {
            position,
            resources,
            played,
            starts_infinite_pass: None,
            boundary,
        });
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
        history: &[HistoryEntry<G::Board>],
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
        history: &[HistoryEntry<G::Board>],
        earlier: usize,
        mode: Mode<'_>,
    ) -> Result<SearchLine, SolveError> {
        let entry_resources = history[earlier].resources;
        let outcome = match resources.sub(entry_resources)?.cmp(&Resources::default()) {
            Ordering::Greater => Value::Alive,
            Ordering::Less => Value::Dead,
            Ordering::Equal => Value::Ko {
                entry_resources: self.resources_at_root(mode).add(entry_resources)?,
                tie_break: TieBreak::from_history(history),
            },
        };
        Ok(SearchLine::leaf(
            outcome,
            TraceEnd::Repetition {
                first_seen_at: earlier,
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
        history: &mut Vec<HistoryEntry<G::Board>>,
        mode: Mode<'_>,
    ) -> Result<SearchLine, SolveError> {
        let value = if self.pass_rule == PassRule::AttackDuty {
            self.attack_duty(position, resources, history, mode)?
        } else {
            self.after_pass_revisit(&position.board)?
        };
        Ok(SearchLine::leaf(value, TraceEnd::PassAdjudication))
    }

    fn adjudicate_pass_board(&self, board: &G::Board) -> Result<BoardResult, SolveError> {
        let start = Position {
            board: board.clone(),
            turn: Side::Attack,
            ko_bans: self.ko_bans(board, board, Side::Attack),
        };
        let mut history = Vec::new();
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
        if self
            .move_budget
            .is_some_and(|limit| stats.total_moves() >= limit)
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
        history: &mut Vec<HistoryEntry<G::Board>>,
        mode: Mode,
        bounds: Bounds,
    ) -> Result<SearchLine, SolveError> {
        self.count_child(mode)?;
        let mut line = match self.advance(position, resources, played, board)? {
            Advance::Done(result) => SearchLine::leaf(result.into(), TraceEnd::Board),
            Advance::Next(next, updated) => {
                self.record_move(history, position.clone(), resources, played, &next);
                let value = self.value(&next, updated, history, mode, bounds);
                history.pop();
                value?
            }
        };
        if self.traces(mode) {
            line.moves.push_front(played);
        }
        Ok(line)
    }

    fn proof_key(
        &self,
        position: &Position<G::Board>,
        history: &[HistoryEntry<G::Board>],
        boundary: Option<HistoryBoundary>,
    ) -> ProofKey {
        let start = boundary.map_or(0, |boundary| boundary.ply);
        let moves = encode_bound_path(history[start..].iter().map(|entry| entry.played));
        match boundary {
            None => ProofKey::FromRoot(moves),
            Some(boundary) => {
                let origin = history.get(start).map_or(position, |entry| &entry.position);
                ProofKey::AfterGrowth {
                    start: GrowthKey::new(boundary.board_id, origin.turn, &origin.ko_bans),
                    moves,
                }
            }
        }
    }

    fn value(
        &self,
        position: &Position<G::Board>,
        resources: Resources,
        history: &mut Vec<HistoryEntry<G::Board>>,
        mode: Mode,
        bounds: Bounds,
    ) -> Result<SearchLine, SolveError> {
        let boundary = self
            .can_rebase_bounds
            .then(|| history.last().and_then(|entry| entry.boundary))
            .flatten();
        let start = boundary.map_or(0, |boundary| boundary.ply);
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
                boundary.is_some() && start == history.len(),
            ),
        };
        let key = eligible.then(|| self.proof_key(position, history, boundary));
        let value_origin = |history: &[HistoryEntry<G::Board>]| -> Option<ValueOrigin> {
            let resources = history
                .get(start)
                .map_or(resources, |entry| entry.resources);
            Some(ValueOrigin {
                resources: self.resources_at_root(mode).add(resources).ok()?,
                consumption: TieBreak::from_history(&history[..start]),
            })
        };
        if let Some(key) = &key {
            if let Some(value) = cache.borrow().get(key).and_then(|cached| {
                if boundary.is_some() {
                    let restore = |value: &Value| match value {
                        Value::Ko { .. } => value_origin(history)?.root_value(value),
                        _ => Some(value.clone()),
                    };
                    let restored = ValueBounds {
                        lower: cached.lower.and_then(restore),
                        upper: cached.upper.and_then(restore),
                    };
                    restored.cutoff(strategy, &bounds).cloned()
                } else {
                    cached.cutoff(strategy, &bounds).cloned()
                }
            }) {
                // In refinement a cached cutoff is strictly outside the exact
                // root value, so this bound cannot be part of the final line.
                if boundary.is_some() {
                    let mut stats = self.stats.get();
                    stats.rebased_cache_hits += 1;
                    self.stats.set(stats);
                }
                return Ok(SearchLine::leaf(value, TraceEnd::Board));
            }
        }
        let line = match self.evaluate_position(position, resources, history, mode, bounds)? {
            // The board cache already holds the result or its certificate.
            EvaluatedPosition::BoardResolved(line) => return Ok(line),
            EvaluatedPosition::HistoryDependent(line) => line,
        };
        if let (Some(key), Strategy::Compare(comparison)) = (key, strategy) {
            let value = if boundary.is_some() && matches!(line.value, Value::Ko { .. }) {
                value_origin(history).and_then(|origin| origin.relative_value(&line.value))
            } else {
                Some(line.value.clone())
            };
            if let Some(value) = value {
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
        history: &mut Vec<HistoryEntry<G::Board>>,
        mode: Mode,
        bounds: Bounds,
    ) -> Result<EvaluatedPosition, SolveError> {
        match self.inspect_position(position, history, mode) {
            PositionStatus::Board(result) => Ok(EvaluatedPosition::BoardResolved(
                SearchLine::leaf(result.into(), TraceEnd::Board),
            )),
            PositionStatus::Repeat(earlier) => self
                .repetition_value(resources, history, earlier, mode)
                .map(EvaluatedPosition::HistoryDependent),
            PositionStatus::Adjudicate => {
                let value = match mode {
                    Mode::Normal | Mode::Opening(_) => self.after_pass_revisit(&position.board)?,
                    Mode::PassAdjudication => Value::Alive,
                };
                Ok(EvaluatedPosition::HistoryDependent(SearchLine::leaf(
                    value,
                    TraceEnd::PassAdjudication,
                )))
            }
            PositionStatus::InfinitePass(earlier, span) => {
                history[earlier].starts_infinite_pass = Some(span);
                let result = self.choose_move(
                    position,
                    resources,
                    history,
                    mode,
                    bounds,
                    TurnAlternative::Pass,
                );
                history[earlier].starts_infinite_pass = None;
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
                    let start = history
                        .last()
                        .and_then(|entry| entry.boundary)
                        .map_or(0, |boundary| boundary.ply);
                    let mut earlier = history[start..]
                        .iter()
                        .map(|entry| (&entry.position.board, entry.position.turn));
                    if let Some(result) = self.game.cached_terminal_proof(
                        &position.board,
                        position.turn,
                        &mut earlier,
                    ) {
                        let value = Value::from(result);
                        if !self.traces(mode)
                            || matches!(mode, Mode::PassAdjudication)
                            || bounds.lower.as_ref().is_some_and(|bound| &value < bound)
                            || bounds.upper.as_ref().is_some_and(|bound| &value > bound)
                        {
                            return Ok(EvaluatedPosition::BoardResolved(SearchLine::leaf(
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
        history: &mut Vec<HistoryEntry<G::Board>>,
        mode: Mode,
        bounds: Bounds,
        alternative: TurnAlternative,
    ) -> Result<SearchLine, SolveError> {
        Ok(self
            .best_choice(position, resources, history, mode, bounds, alternative)?
            .expect("pass or settlement is available"))
    }

    fn best_choice(
        &self,
        position: &Position<G::Board>,
        resources: Resources,
        history: &mut Vec<HistoryEntry<G::Board>>,
        mode: Mode<'_>,
        bounds: Bounds,
        alternative: TurnAlternative,
    ) -> Result<Option<SearchLine>, SolveError> {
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
            order_moves(
                self.game,
                position,
                moves.by_ref(),
                strategy.continuing_order(mode),
                preferred,
            )
        });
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
                                        && history.iter().any(|entry| {
                                            entry.position.turn == turn.opponent()
                                                && entry.position.board == *board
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
        Ok(best)
    }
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
    let result = search.evaluate(root, path);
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
        let max_plies =
            (isize::MAX as usize / std::mem::size_of::<HistoryEntry<G::Board>>()) as i64;
        let safe_range = (i64::MIN + max_plies)..=(i64::MAX - max_plies);
        Self {
            game,
            initial_resources,
            move_budget,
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
    ) -> Result<SearchLine, SolveError> {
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
                &mut Vec::new(),
                Mode::Normal,
                Bounds::default(),
            );
        }
        self.evaluate_by_comparison(root)
    }

    fn evaluate_by_comparison(
        &mut self,
        root: &Position<G::Board>,
    ) -> Result<SearchLine, SolveError> {
        let trace = self.trace;
        self.trace = false;
        let line = self.exact_value(root)?;
        if !trace {
            return Ok(line);
        }

        match line.value {
            Value::Alive => return self.forced_extreme_line(root, BoardResult::Alive),
            Value::Dead => return self.forced_extreme_line(root, BoardResult::Dead),
            Value::Ko { .. } => {}
        }

        // A comparison certifies a bound. Once both agree, use the exact value
        // to prune the ordinary search for the shortest optimal continuation.
        self.trace = true;
        self.strategy = Strategy::Refine;
        self.continuation(root, &[], Bounds::exact(line.value))
    }

    fn exact_value(&mut self, root: &Position<G::Board>) -> Result<SearchLine, SolveError> {
        let mut lower = Value::Dead;
        let mut upper = Value::Alive;
        let mut comparison = Comparison::AtLeast(Value::Alive);
        loop {
            self.strategy = Strategy::Compare(comparison);
            let line = self.continuation(root, &[], Bounds::default())?;
            let Strategy::Compare(current) = &self.strategy else {
                unreachable!()
            };
            // If the comparison holds, a defending node selects a proven move
            // and an attacking node has checked all replies. Taking the minimum
            // of those replies preserves their lower bound. The dual gives the
            // upper bound when the comparison fails.
            if current.holds(&line.value) {
                lower = line.value.clone().max(lower);
                comparison = Comparison::GreaterThan(lower.clone());
            } else {
                upper = line.value.clone().min(upper);
                comparison = Comparison::AtLeast(upper.clone());
            }
            if lower == upper {
                return Ok(line);
            }
        }
    }

    fn continuation(
        &self,
        root: &Position<G::Board>,
        path: &[Move],
        bounds: Bounds,
    ) -> Result<SearchLine, SolveError> {
        if root.ko_bans.len() != self.game.point_count() {
            return Err(SolveError::InvalidKoBans {
                expected: self.game.point_count(),
                actual: root.ko_bans.len(),
            });
        }
        let mut position = root.clone();
        let mut resources = Resources::default();
        let mut history: Vec<HistoryEntry<G::Board>> = Vec::new();
        for (index, &played) in path.iter().enumerate() {
            match self.inspect_position(&position, &history, Mode::Normal) {
                PositionStatus::BoardPlayOrSettle if played == Move::Pass => {
                    return Err(SolveError::IllegalMove(played));
                }
                PositionStatus::InfinitePass(earlier, span) => {
                    history[earlier].starts_infinite_pass = Some(span);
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
                        None => Ok(SearchLine::leaf(result.into(), TraceEnd::Board)),
                    };
                }
                Advance::Next(next, updated) => {
                    self.record_move(&mut history, position, resources, played, &next);
                    position = next;
                    resources = updated;
                }
            }
        }
        self.value(&position, resources, &mut history, Mode::Normal, bounds)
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
        let mut history: Vec<_> = [
            (initial, Resources::default()),
            (other_phase.clone(), unbalanced),
            (own_phase, Resources::default()),
        ]
        .into_iter()
        .map(|(position, resources)| HistoryEntry {
            position,
            resources,
            played: Move::Pass,
            starts_infinite_pass: None,
            boundary: None,
        })
        .collect();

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
        assert!(history
            .iter()
            .all(|entry| entry.starts_infinite_pass.is_none()));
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
        let line = search.evaluate_by_comparison(&root).unwrap();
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
