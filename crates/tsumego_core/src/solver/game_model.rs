//! Reference search for the history-based game model in `lean/GameModel.lean`.

use std::cell::Cell;
use std::cmp::Ordering;
use std::collections::VecDeque;
use std::iter;

use thiserror::Error;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

    /// Applies a legal board move before accounting for the ko ban.
    fn place(&self, board: &Self::Board, side: Side, point: usize) -> Option<Self::Board>;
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
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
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

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TieBreak {
    pub passes: Vec<Side>,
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

impl Ord for TieBreak {
    fn cmp(&self, other: &Self) -> Ordering {
        compare_consumption(&self.passes, &other.passes, 1)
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
}

impl SearchLine {
    fn leaf(value: Value, end: TraceEnd) -> Self {
        Self {
            value,
            end,
            moves: VecDeque::new(),
        }
    }

    fn is_preferred_to(&self, other: &Self, turn: Side) -> bool {
        match self.value.cmp(&other.value) {
            Ordering::Less => turn == Side::Attack,
            Ordering::Greater => turn == Side::Defense,
            Ordering::Equal => self.moves.len() < other.moves.len(),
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

struct HistoryEntry<B> {
    position: Position<B>,
    resources: Resources,
    played: Move,
}

#[derive(Clone, Copy)]
enum Mode {
    Normal,
    PassAdjudication,
}

enum Advance<B> {
    Done(BoardResult),
    Next(Position<B>, Resources),
}

struct Search<'g, G> {
    game: &'g G,
    initial_resources: Resources,
    remaining_moves: Cell<Option<usize>>,
    trace: bool,
}

impl<G: Game> Search<'_, G> {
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
        (0..self.game.point_count())
            .map(|point| self.game.place(after, turn, point).as_ref() == Some(before))
            .collect()
    }

    fn advance(
        &self,
        position: &Position<G::Board>,
        resources: Resources,
        played: Move,
        board: G::Board,
    ) -> Result<Advance<G::Board>, SolveError> {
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

    fn leaf(
        &self,
        position: &Position<G::Board>,
        resources: Resources,
        history: &[HistoryEntry<G::Board>],
        mode: Mode,
    ) -> Result<Option<SearchLine>, SolveError> {
        if let Some(result) = self.game.terminal(&position.board) {
            return Ok(Some(SearchLine::leaf(result.into(), TraceEnd::Board)));
        }
        let Some(earlier) = history.iter().position(|entry| entry.position == *position) else {
            return Ok(None);
        };
        let cycle = &history[earlier..];
        if cycle.len() == 2 && cycle.iter().all(|entry| entry.played == Move::Pass) {
            let value = match mode {
                Mode::Normal => self.after_pass_revisit(&position.board)?,
                Mode::PassAdjudication => Value::Alive,
            };
            return Ok(Some(SearchLine::leaf(value, TraceEnd::PassAdjudication)));
        }
        let entry_resources = history[earlier].resources;
        let outcome = match resources.sub(entry_resources)?.cmp(&Resources::default()) {
            Ordering::Greater => Value::Alive,
            Ordering::Less => Value::Dead,
            Ordering::Equal => {
                let mut tie_break = TieBreak::default();
                for entry in history {
                    match entry.played {
                        Move::Pass => tie_break.passes.push(entry.position.turn),
                        Move::Play(point) if entry.position.ko_bans[point] => {
                            tie_break.ko_threats.push(entry.position.turn);
                        }
                        Move::Play(_) => {}
                    }
                }
                Value::Ko {
                    entry_resources: self.initial_resources.add(entry_resources)?,
                    tie_break,
                }
            }
        };
        Ok(Some(SearchLine::leaf(
            outcome,
            TraceEnd::Repetition {
                first_seen_at: earlier,
            },
        )))
    }

    fn after_pass_revisit(&self, board: &G::Board) -> Result<Value, SolveError> {
        let start = Position {
            board: board.clone(),
            turn: Side::Attack,
            ko_bans: self.ko_bans(board, board, Side::Attack),
        };
        let neutral = Value::Ko {
            entry_resources: Resources::default(),
            tie_break: TieBreak::default(),
        };
        let mut history = Vec::new();
        for (played, board) in self.plays(&start) {
            let value = self.child_value(
                &start,
                Resources::default(),
                played,
                board,
                &mut history,
                Mode::PassAdjudication,
            )?;
            if value.value < neutral {
                return Ok(Value::Dead);
            }
        }
        Ok(Value::Alive)
    }

    fn child_value(
        &self,
        position: &Position<G::Board>,
        resources: Resources,
        played: Move,
        board: G::Board,
        history: &mut Vec<HistoryEntry<G::Board>>,
        mode: Mode,
    ) -> Result<SearchLine, SolveError> {
        if let Some(remaining) = self.remaining_moves.get() {
            let remaining = remaining.checked_sub(1).ok_or(SolveError::BudgetExceeded)?;
            self.remaining_moves.set(Some(remaining));
        }
        let mut line = match self.advance(position, resources, played, board)? {
            Advance::Done(result) => SearchLine::leaf(result.into(), TraceEnd::Board),
            Advance::Next(next, updated) => {
                history.push(HistoryEntry {
                    position: position.clone(),
                    resources,
                    played,
                });
                let value = self.value(&next, updated, history, mode);
                history.pop();
                value?
            }
        };
        if self.trace && matches!(mode, Mode::Normal) {
            line.moves.push_front(played);
        }
        Ok(line)
    }

    fn value(
        &self,
        position: &Position<G::Board>,
        resources: Resources,
        history: &mut Vec<HistoryEntry<G::Board>>,
        mode: Mode,
    ) -> Result<SearchLine, SolveError> {
        if let Some(value) = self.leaf(position, resources, history, mode)? {
            return Ok(value);
        }
        let mut best = self.child_value(
            position,
            resources,
            Move::Pass,
            position.board.clone(),
            history,
            mode,
        )?;
        for (played, board) in self.plays(position) {
            let value = self.child_value(position, resources, played, board, history, mode)?;
            if value.is_preferred_to(&best, position.turn) {
                best = value;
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
    solve_from(game, root, initial_resources, path, None, false).map(|line| line.value)
}

/// Evaluates the root within a shared move budget, including pass adjudication.
pub fn solve_with_budget<G: Game>(
    game: &G,
    root: &Position<G::Board>,
    initial_resources: Resources,
    move_budget: usize,
) -> Result<Value, SolveError> {
    solve_from(game, root, initial_resources, &[], Some(move_budget), false).map(|line| line.value)
}

/// Returns a principal variation under the same budget and evaluation as `solve_with_budget`.
/// Among moves with equal values, prefer the shortest continuation.
pub fn solve_with_trace<G: Game>(
    game: &G,
    root: &Position<G::Board>,
    initial_resources: Resources,
    move_budget: usize,
) -> Result<SearchLine, SolveError> {
    solve_from(game, root, initial_resources, &[], Some(move_budget), true)
}

fn solve_from<G: Game>(
    game: &G,
    root: &Position<G::Board>,
    initial_resources: Resources,
    path: &[Move],
    move_budget: Option<usize>,
    trace: bool,
) -> Result<SearchLine, SolveError> {
    if root.ko_bans.len() != game.point_count() {
        return Err(SolveError::InvalidKoBans {
            expected: game.point_count(),
            actual: root.ko_bans.len(),
        });
    }
    let search = Search {
        game,
        initial_resources,
        remaining_moves: Cell::new(move_budget),
        trace,
    };
    let mut position = root.clone();
    let mut resources = Resources::default();
    let mut history: Vec<HistoryEntry<G::Board>> = Vec::new();
    for (index, &played) in path.iter().enumerate() {
        if game.terminal(&position.board).is_some()
            || history.iter().any(|entry| entry.position == position)
        {
            return Err(SolveError::MoveAfterLeaf(played));
        }
        let board = search
            .board_after(&position, played)
            .ok_or(SolveError::IllegalMove(played))?;
        match search.advance(&position, resources, played, board)? {
            Advance::Done(result) => {
                return match path.get(index + 1) {
                    Some(&extra) => Err(SolveError::MoveAfterLeaf(extra)),
                    None => Ok(SearchLine::leaf(result.into(), TraceEnd::Board)),
                };
            }
            Advance::Next(next, updated) => {
                history.push(HistoryEntry {
                    position,
                    resources,
                    played,
                });
                position = next;
                resources = updated;
            }
        }
    }
    search.value(&position, resources, &mut history, Mode::Normal)
}
