//! Connects the history-based game model to a Go board with a single target chain.

mod packed_boards;

use std::cell::RefCell;
use std::collections::HashSet;
use std::hash::{BuildHasher, DefaultHasher, Hash, Hasher, RandomState};

use hashbrown::{hash_table::Entry, HashTable};
use smallvec::SmallVec;
use thiserror::Error;

use self::packed_boards::PackedBoards;
use super::game_model::{
    self, BoardResult, Game, Position, Resources, SearchReport, SearchStats, Side, SolveError,
    Value,
};
use super::move_ranker::{
    Features, MoveRanker, ScoreCache, ScoreKey, Workspace, DEFAULT_CNN_MIN_CANDIDATES,
};
use super::rules::{
    apply_play_on_valid_board, apply_play_without_ko, collect_chain, collect_liberties, BoardMarks,
};
use super::terminal_proofs::{Node, TerminalProofs};
use crate::{Board, Color, Point, Problem, ValidationError};

pub const DEFAULT_MOVE_BUDGET: usize = 1_000;

#[derive(Debug, Error)]
pub enum LocalInputError {
    #[error(transparent)]
    Validation(#[from] ValidationError),
    #[error("duplicate move point: {0:?}")]
    DuplicateMovePoint(Point),
    #[error("initial chain at {0:?} has no liberties")]
    InitialChainWithoutLiberties(Point),
}

impl LocalInputError {
    pub fn stable_tag(&self) -> &'static str {
        match self {
            Self::Validation(error) => error.stable_tag(),
            Self::DuplicateMovePoint(_) => "DuplicateMovePoint",
            Self::InitialChainWithoutLiberties(_) => "InitialChainWithoutLiberties",
        }
    }
}

pub struct LocalGame<'a> {
    problem: &'a Problem,
    move_points: &'a [Point],
    defender: Color,
    /// A representative of each initial chain with a fixed stone or an off-domain liberty.
    permanent_roots: Vec<Point>,
    has_defender_anchor: bool,
    ranker: Option<&'a MoveRanker>,
    cnn_min_candidates: usize,
}

/// Distinct physical boards observed during one benchmark solve.
pub struct BoardCounts {
    pub visited: usize,
    pub cached: usize,
    pub cached_nonterminal: usize,
}

impl<'a> LocalGame<'a> {
    pub fn new(problem: &'a Problem, move_points: &'a [Point]) -> Result<Self, LocalInputError> {
        let board = &problem.board;
        let defender = board
            .cell(problem.target)
            .ok_or_else(|| {
                ValidationError::InvalidCoordinate(format!("target {:?}", problem.target))
            })?
            .ok_or(ValidationError::TargetOnEmpty)?
            .color;
        if move_points.len() > problem.max_region_points {
            return Err(ValidationError::RegionTooLarge.into());
        }
        let mut domain = HashSet::new();
        for &point in move_points {
            if !board.in_bounds(point) {
                return Err(
                    ValidationError::InvalidCoordinate(format!("move point {point:?}")).into(),
                );
            }
            if !domain.insert(point) {
                return Err(LocalInputError::DuplicateMovePoint(point));
            }
        }
        let mut seen = HashSet::new();
        let mut permanent_roots = Vec::new();
        for y in 0..board.size {
            for x in 0..board.size {
                let point = Point::new(x, y);
                let Some(Some(stone)) = board.cell(point) else {
                    continue;
                };
                if seen.contains(&point) {
                    continue;
                }
                let chain = collect_chain(board, point, stone.color);
                let liberties = collect_liberties(board, &chain);
                let fixed = has_fixed_stone(board, &chain);
                if !fixed && liberties.is_empty() {
                    return Err(LocalInputError::InitialChainWithoutLiberties(point));
                }
                // An empty intersection outside the move domain stays empty for the whole game.
                if fixed || liberties.iter().any(|p| !domain.contains(p)) {
                    permanent_roots.push(point);
                }
                seen.extend(chain);
            }
        }
        let has_defender_anchor = permanent_roots.iter().any(|&point| {
            board
                .cell(point)
                .flatten()
                .is_some_and(|stone| stone.color == defender)
        });
        Ok(Self {
            problem,
            move_points,
            defender,
            permanent_roots,
            has_defender_anchor,
            ranker: None,
            cnn_min_candidates: DEFAULT_CNN_MIN_CANDIDATES,
        })
    }

    /// Enables model-based ordering in the continuing tier of comparison search.
    pub fn with_move_ranker(mut self, ranker: &'a MoveRanker) -> Self {
        self.ranker = Some(ranker);
        self
    }

    /// Sets the minimum continuing candidates for CNN ordering, with a floor of two.
    pub fn with_cnn_min_candidates(mut self, min_candidates: usize) -> Self {
        self.cnn_min_candidates = min_candidates;
        self
    }

    pub fn solve(
        &self,
        initial_resources: Resources,
        move_budget: usize,
    ) -> Result<Value, SolveError> {
        self.solve_with_stats(initial_resources, move_budget).0
    }

    pub fn solve_with_stats(
        &self,
        initial_resources: Resources,
        move_budget: usize,
    ) -> (Result<Value, SolveError>, SearchStats) {
        let (game, root) = CachedLocalGame::new(self, |_| {});
        game_model::solve_with_stats(&game, &root, initial_resources, move_budget)
    }

    pub fn solve_with_report(
        &self,
        initial_resources: Resources,
        move_budget: usize,
    ) -> SearchReport {
        let (game, root) = CachedLocalGame::new(self, |_| {});
        game_model::solve_with_report(&game, &root, initial_resources, move_budget)
    }

    /// Runs a benchmark solve and counts distinct physical boards reached from its root.
    /// The root and evaluated move destinations (including terminals) count once across
    /// normal search, pass adjudication and, if requested, trace recovery. Generating or
    /// inspecting a candidate for move ordering does not count as reaching that board.
    pub fn solve_counting_boards(
        &self,
        initial_resources: Resources,
        move_budget: usize,
        with_trace: bool,
    ) -> (SearchReport, usize) {
        let (report, counts) =
            self.solve_counting_board_states(initial_resources, move_budget, with_trace);
        (report, counts.visited)
    }

    /// Also counts every physical board registered in the board cache, including
    /// candidates that were generated but never visited by the search.
    pub fn solve_counting_board_states(
        &self,
        initial_resources: Resources,
        move_budget: usize,
        with_trace: bool,
    ) -> (SearchReport, BoardCounts) {
        let visited = RefCell::new(Vec::new());
        let (game, root) = CachedLocalGame::new(self, |id| {
            let mut visited = visited.borrow_mut();
            if id >= visited.len() {
                visited.resize(id + 1, false);
            }
            visited[id] = true;
        });
        game.record_board_visit(&root.board);
        let report = game_model::solve_from(
            &game,
            &root,
            initial_resources,
            &[],
            Some(move_budget),
            with_trace,
            game_model::PassRule::default(),
        );
        let cache = game.cache.borrow();
        let cached = cache.boards.len();
        let cached_nonterminal = cache
            .boards
            .iter()
            .filter(|board| board.terminal.is_none())
            .count();
        drop(cache);
        let count = visited
            .into_inner()
            .into_iter()
            .filter(|seen| *seen)
            .count();
        (
            report,
            BoardCounts {
                visited: count,
                cached,
                cached_nonterminal,
            },
        )
    }

    pub fn initial_position(&self) -> Position<Board> {
        let turn = if self.problem.to_play == self.defender {
            Side::Defense
        } else {
            Side::Attack
        };
        Position::initial(self.problem.board.clone(), turn, self.point_count())
    }

    fn target_facts(
        &self,
        board: &Board,
        prove_moves: bool,
    ) -> (Option<BoardResult>, i32, usize, u8, [u16; 2]) {
        if super::rules::is_target_captured(board, self.problem.target, self.defender) {
            return (Some(BoardResult::Dead), 0, 0, 0, [u16::MAX; 2]);
        }
        let chain = collect_chain(board, self.problem.target, self.defender);
        if self.permanent_roots.iter().any(|root| chain.contains(root)) {
            return (Some(BoardResult::Alive), 0, 0, 0, [u16::MAX; 2]);
        }
        let liberties = collect_liberties(board, &chain);
        // Each eye is an empty point bordered by this chain and possibly the edge.
        let eyes = liberties
            .iter()
            .filter(|&&eye| eye_surrounded_by_chain(board, eye, &chain))
            .take(2)
            .count() as u8;
        let alive = eyes == 2
            || super::static_life::analyze_by_benson(
                board,
                self.problem.target,
                self.defender,
                &liberties,
            )
            .0;
        let capture = if prove_moves && !alive && liberties.len() == 1 {
            let liberty = liberties.iter().next().unwrap();
            self.move_points
                .iter()
                .position(|point| point == liberty)
                .map_or(u16::MAX, |index| u16::try_from(index).unwrap())
        } else {
            u16::MAX
        };
        let defense_win = if !alive && prove_moves {
            let join = self.joins_anchor(board, &chain, &liberties);
            if join != u16::MAX {
                join
            } else {
                self.creates_two_eyes(board, &chain, &liberties, eyes)
            }
        } else {
            u16::MAX
        };
        (
            alive.then_some(BoardResult::Alive),
            liberties.len() as i32,
            chain.len(),
            eyes,
            [capture, defense_win],
        )
    }

    // A shared liberty touches the target and a different defending chain.
    // When it is the target's last liberty, check that the joined chain can
    // breathe. A fixed chain can survive without liberties but cannot be
    // extended by a suicidal play.
    fn joins_anchor(
        &self,
        board: &Board,
        target: &HashSet<Point>,
        liberties: &HashSet<Point>,
    ) -> u16 {
        if !self.has_defender_anchor {
            return u16::MAX;
        }
        for (index, liberty) in self.move_points.iter().enumerate() {
            if !liberties.contains(liberty) {
                continue;
            }
            for neighbor in liberty.neighbors() {
                if target.contains(&neighbor)
                    || !board
                        .cell(neighbor)
                        .flatten()
                        .is_some_and(|stone| stone.color == self.defender)
                {
                    continue;
                }
                let chain = collect_chain(board, neighbor, self.defender);
                if self
                    .permanent_roots
                    .iter()
                    .any(|point| chain.contains(point))
                    && (liberties.len() > 1 || self.place(board, Side::Defense, index).is_some())
                {
                    return index as u16;
                }
            }
        }
        u16::MAX
    }

    // Each liberty bordering the target and one other liberty becomes an eye
    // when that other liberty is filled. At least two eyes remain after play.
    fn creates_two_eyes(
        &self,
        board: &Board,
        chain: &HashSet<Point>,
        liberties: &HashSet<Point>,
        eyes: u8,
    ) -> u16 {
        // Two surviving eyes and the move itself need three distinct liberties.
        if liberties.len() < 3 {
            return u16::MAX;
        }
        let mut candidates: SmallVec<[(Point, u8); 8]> = SmallVec::new();
        for &liberty in liberties {
            let mut gaps = liberty
                .neighbors()
                .into_iter()
                .filter(|p| board.in_bounds(*p) && !chain.contains(p));
            let Some(point) = gaps.next() else { continue };
            if gaps.next().is_some() || !liberties.contains(&point) {
                continue;
            }
            if let Some((_, count)) = candidates
                .iter_mut()
                .find(|(candidate, _)| *candidate == point)
            {
                *count += 1;
            } else {
                candidates.push((point, 1));
            }
        }
        candidates
            .into_iter()
            .filter(|&(_, count)| eyes + count >= 2)
            .filter_map(|(candidate, _)| {
                self.move_points
                    .iter()
                    .position(|&point| point == candidate)
            })
            .min()
            .map_or(u16::MAX, |index| index as u16)
    }

    // The caller has already checked that the point is empty.
    fn is_forbidden_defense_play(&self, board: &Board, point: Point) -> bool {
        let neighbors = point.neighbors();
        let mut defender_neighbor = None;
        let mut attacker_count = 0;
        for neighbor in neighbors {
            match board.cell(neighbor) {
                Some(Some(stone)) if stone.color == self.defender => {
                    defender_neighbor = Some(neighbor);
                }
                Some(Some(_)) => attacker_count += 1,
                Some(None) => return false,
                None => {}
            }
        }
        let Some(defender_neighbor) = defender_neighbor else {
            return false;
        };
        if attacker_count == 0 {
            let chain = collect_chain(board, self.problem.target, self.defender);
            return eye_surrounded_by_chain(board, point, &chain);
        }
        if attacker_count != 3 || self.permanent_roots.is_empty() {
            return false;
        }
        // A dame has exactly one defending neighbor and three attacking
        // neighbors. Check which of their chains the four stones belong to.
        let mut seen = BoardMarks::new(board);
        let target_chain = seen.take_chain(defender_neighbor, self.defender).unwrap();
        if !target_chain.contains(&self.problem.target) {
            return false;
        }
        neighbors
            .into_iter()
            .filter(|&neighbor| neighbor != defender_neighbor)
            .all(|neighbor| {
                let Some(chain) = seen.take_chain(neighbor, self.defender.opponent()) else {
                    // This attacking chain has already been checked.
                    return true;
                };
                self.permanent_roots.iter().any(|root| chain.contains(root))
            })
    }

    fn place_with(
        &self,
        board: &Board,
        side: Side,
        point: usize,
        apply_play: impl FnOnce(&mut Board, Color, Point) -> bool,
    ) -> Option<Board> {
        let point = *self.move_points.get(point)?;
        if board.cell(point) != Some(None)
            || (side == Side::Defense && self.is_forbidden_defense_play(board, point))
        {
            return None;
        }
        let color = match side {
            Side::Attack => self.defender.opponent(),
            Side::Defense => self.defender,
        };
        let mut after = board.clone();
        apply_play(&mut after, color, point).then_some(after)
    }

    fn permanent_stone_count(&self, board: &Board, target_size: usize) -> usize {
        // The target and the anchored chains are disjoint on continuing boards
        // and each can only grow.
        let mut anchored = BoardMarks::new(board);
        let mut count = target_size;
        for &point in &self.permanent_roots {
            let color = board
                .cell(point)
                .flatten()
                .expect("an anchored chain remains on the board")
                .color;
            if let Some(chain) = anchored.take_chain(point, color) {
                count += chain.len();
            }
        }
        count
    }
}

fn eye_surrounded_by_chain(board: &Board, point: Point, chain: &HashSet<Point>) -> bool {
    point
        .neighbors()
        .into_iter()
        .all(|neighbor| !board.in_bounds(neighbor) || chain.contains(&neighbor))
}

fn has_fixed_stone(board: &Board, chain: &HashSet<Point>) -> bool {
    chain
        .iter()
        .any(|&point| board.cell(point).flatten().is_some_and(|stone| stone.fixed))
}

impl Game for LocalGame<'_> {
    type Board = Board;

    fn point_count(&self) -> usize {
        self.move_points.len()
    }

    fn terminal(&self, board: &Board) -> Option<BoardResult> {
        self.target_facts(board, false).0
    }

    fn place(&self, board: &Board, side: Side, point: usize) -> Option<Board> {
        self.place_with(board, side, point, |board, color, point| {
            apply_play_without_ko(board, color, point).is_some()
        })
    }

    fn move_order_score(&self, board: &Board, side: Side) -> i32 {
        let chain = collect_chain(board, self.problem.target, self.defender);
        let liberties = collect_liberties(board, &chain).len() as i32;
        match side {
            Side::Attack => liberties,
            Side::Defense => -liberties,
        }
    }

    fn move_order_key(&self, board: &Board) -> Option<u64> {
        let mut hasher = DefaultHasher::new();
        board.hash(&mut hasher);
        Some(hasher.finish())
    }
}

// A board ID indexes Vec<CachedBoard>, so neither sentinel can be a valid ID.
const UNTRIED: usize = usize::MAX;
const ILLEGAL: usize = usize::MAX - 1;

// Keep the common 64-bit search row at four bytes per point. Widen only
// when an actual destination would collide with one of the two sentinels.
enum CachedPlays {
    Compact(Vec<u32>),
    Wide(Vec<usize>),
}

impl Default for CachedPlays {
    fn default() -> Self {
        Self::Compact(Vec::new())
    }
}

impl CachedPlays {
    fn len(&self) -> usize {
        match self {
            Self::Compact(rows) => rows.len(),
            Self::Wide(rows) => rows.len(),
        }
    }

    fn resize(&mut self, len: usize) {
        match self {
            Self::Compact(rows) => rows.resize(len, u32::MAX),
            Self::Wide(rows) => rows.resize(len, UNTRIED),
        }
    }

    fn expand_id(id: u32) -> usize {
        if id == u32::MAX {
            UNTRIED
        } else if id == u32::MAX - 1 {
            ILLEGAL
        } else {
            id as usize
        }
    }

    fn get(&self, index: usize) -> usize {
        match self {
            Self::Compact(rows) => Self::expand_id(rows[index]),
            Self::Wide(rows) => rows[index],
        }
    }

    fn set(&mut self, slot: usize, id: usize) {
        if let Self::Compact(rows) = self {
            if id == ILLEGAL || id < (u32::MAX - 1) as usize {
                rows[slot] = if id == ILLEGAL {
                    u32::MAX - 1
                } else {
                    id as u32
                };
                return;
            }
            *self = Self::Wide(rows.iter().copied().map(Self::expand_id).collect());
        }
        if let Self::Wide(rows) = self {
            rows[slot] = id;
        }
    }

    fn row(&self, start: usize, width: usize) -> impl Iterator<Item = usize> + '_ {
        (start..start + width).map(|index| self.get(index))
    }
}

struct CachedBoard {
    // Rows are allocated on the first in-domain attempt for each side.
    play_rows: [usize; 2],
    hash: u64,
    terminal: Option<BoardResult>,
    // A u8 board has at most 255² intersections.
    liberties: u16,
    eyes: u8,
    atari_checked: bool,
    winning_plays: [u16; 2],
    proved_plays: [u16; 2],
    permanent_stones: u16,
}

fn side_index(side: Side) -> usize {
    usize::from(side == Side::Defense)
}

struct BoardCache {
    ids: HashTable<usize>,
    stone_hashes: Vec<[u64; 2]>,
    boards: Vec<CachedBoard>,
    positions: PackedBoards,
    plays: CachedPlays,
    terminal_proofs: TerminalProofs,
}

impl BoardCache {
    fn new(board: &Board, points: &[Point]) -> Self {
        let keys = RandomState::new();
        let stone_hashes = (0..usize::from(board.size).pow(2))
            .map(|index| {
                [
                    keys.hash_one((index, Color::Black)),
                    keys.hash_one((index, Color::White)),
                ]
            })
            .collect();
        Self {
            ids: HashTable::new(),
            stone_hashes,
            boards: Vec::new(),
            positions: PackedBoards::new(board, points),
            plays: CachedPlays::default(),
            terminal_proofs: TerminalProofs::default(),
        }
    }

    fn play_slot(&mut self, board: usize, turn: Side, point: usize, point_count: usize) -> usize {
        let start = &mut self.boards[board].play_rows[side_index(turn)];
        if *start == UNTRIED {
            *start = self.plays.len();
            self.plays.resize(*start + point_count);
        }
        *start + point
    }

    fn observe_play(&mut self, board: usize, turn: Side, point_count: usize) {
        let node = Node::new(board, turn);
        if self.boards[board].terminal.is_some()
            || !self.terminal_proofs.record_attempt(node, point_count)
        {
            return;
        }
        let next_turn = turn.opponent();
        let mut children = vec![(Node::new(board, next_turn), None)];
        let start = self.boards[board].play_rows[side_index(turn)];
        children.extend(self.plays.row(start, point_count).filter_map(|next| {
            debug_assert_ne!(next, UNTRIED);
            (next != ILLEGAL).then(|| (Node::new(next, next_turn), self.boards[next].terminal))
        }));
        self.terminal_proofs.observe(node, &children);
    }

    fn place_and_insert(
        &mut self,
        game: &LocalGame<'_>,
        board: usize,
        side: Side,
        point: usize,
    ) -> Option<usize> {
        let mut hash = self.boards[board].hash;
        self.positions.restore(board);
        let source = self.positions.current();
        let mut cells = self.positions.copy_cells(board);
        let mut record = |point, color, new_color| {
            let index = source.index(point).unwrap();
            hash ^= self.stone_hashes[index][usize::from(color == Color::White)];
            self.positions.set_color(&mut cells, index, new_color);
        };
        let next = game.place_with(source, side, point, |board, color, point| {
            let legal = apply_play_on_valid_board(board, color, point, |captured| {
                record(captured, color.opponent(), None);
            });
            if legal {
                record(point, color, Some(color));
            }
            legal
        })?;
        Some(self.insert(game, &next, hash, &cells))
    }

    fn insert(&mut self, game: &LocalGame<'_>, board: &Board, hash: u64, cells: &[u64]) -> usize {
        let entry = match self.ids.entry(
            hash,
            |&id| self.boards[id].hash == hash && self.positions.cells(id) == cells,
            |&id| self.boards[id].hash,
        ) {
            Entry::Occupied(entry) => return *entry.get(),
            Entry::Vacant(entry) => entry,
        };
        let (terminal, liberties, target_size, eyes, proved_plays) = game.target_facts(board, true);
        let permanent_stones = if terminal.is_none() {
            game.permanent_stone_count(board, target_size)
        } else {
            0
        };
        let id = self.boards.len();
        entry.insert(id);
        self.positions.push(cells);
        for (side, result) in [
            (Side::Attack, BoardResult::Dead),
            (Side::Defense, BoardResult::Alive),
        ] {
            if proved_plays[side_index(side)] != u16::MAX {
                self.terminal_proofs
                    .observe_winning_play(Node::new(id, side), result);
            }
        }
        self.boards.push(CachedBoard {
            play_rows: [UNTRIED; 2],
            hash,
            terminal,
            liberties: u16::try_from(liberties).unwrap(),
            eyes,
            atari_checked: false,
            winning_plays: [u16::MAX; 2],
            proved_plays,
            permanent_stones: u16::try_from(permanent_stones).unwrap(),
        });
        id
    }
}

/// Memoizes board facts and terminal certificates. Search checks history separately.
struct CachedLocalGame<'g, 'a, F> {
    visit: F,
    game: &'g LocalGame<'a>,
    cache: RefCell<BoardCache>,
    ranker_state: Option<RankerState>,
}

struct RankerState {
    point_indices: Vec<usize>,
    workspace: RefCell<Workspace>,
    scores: RefCell<ScoreCache>,
}

impl<'g, 'a, F: Fn(usize)> CachedLocalGame<'g, 'a, F> {
    fn new(game: &'g LocalGame<'a>, visit: F) -> (Self, Position<usize>) {
        let Position {
            board,
            turn,
            ko_bans,
        } = game.initial_position();
        let ranker_state = game.ranker.map(|_| {
            let mut point_indices = vec![usize::MAX; usize::from(board.size).pow(2)];
            for (index, &point) in game.move_points.iter().enumerate() {
                point_indices[board.index(point).unwrap()] = index;
            }
            RankerState {
                point_indices,
                workspace: RefCell::new(Workspace::new(board.size)),
                scores: RefCell::default(),
            }
        });
        let mut cache = BoardCache::new(&board, game.move_points);
        let cells = cache.positions.initial_cells();
        // The XOR hash represents changes in colored occupancy from this root.
        let board = cache.insert(game, &board, 0, &cells);
        (
            Self {
                game,
                visit,
                cache: RefCell::new(cache),
                ranker_state,
            },
            Position {
                board,
                turn,
                ko_bans,
            },
        )
    }

    /// Certifies capture after any one defense reply from a target with one liberty.
    fn certify_atari_trap(&self, board: usize) {
        let node = Node::new(board, Side::Defense);
        let capture = {
            let mut cache = self.cache.borrow_mut();
            if cache.terminal_proofs.is_certified(node) {
                return;
            }
            let entry = &mut cache.boards[board];
            let capture = entry.proved_plays[side_index(Side::Attack)];
            if entry.atari_checked || capture == u16::MAX || entry.terminal.is_some() {
                return;
            }
            entry.atari_checked = true;
            usize::from(capture)
        };
        // An extension often escapes. Try it before enumerating adjacent chains.
        if !self.dead_after_one_reply(board, capture) {
            return;
        }
        let defenses = {
            let mut cache = self.cache.borrow_mut();
            cache.positions.restore(board);
            let current = cache.positions.current();
            let target = collect_chain(current, self.game.problem.target, self.game.defender);
            let attacker = self.game.defender.opponent();
            let mut marked = BoardMarks::new(current);
            let mut defenses = SmallVec::<[usize; 8]>::new();
            for p in target {
                for neighbor in p.neighbors() {
                    if !current
                        .cell(neighbor)
                        .flatten()
                        .is_some_and(|stone| stone.color == attacker && !stone.fixed)
                    {
                        continue;
                    }
                    let Some(chain) = marked.take_chain(neighbor, attacker) else {
                        continue;
                    };
                    if chain
                        .iter()
                        .any(|&point| current.cell(point).flatten().unwrap().fixed)
                    {
                        continue;
                    }
                    let Some(liberty) = sole_chain_liberty(current, &chain) else {
                        continue;
                    };
                    if let Some(i) = self.game.move_points.iter().position(|&p| p == liberty) {
                        if i != capture && !defenses.contains(&i) {
                            defenses.push(i);
                        }
                    }
                }
            }
            // Read adjacent captures in the fixed point order.
            defenses.sort_unstable();
            defenses
        };
        // To give the target a new liberty, the defender must extend at its
        // sole liberty or capture an adjacent chain. Other replies, including
        // pass, leave the one-move capture.
        if defenses
            .into_iter()
            .all(|i| self.dead_after_one_reply(board, i))
        {
            self.cache
                .borrow_mut()
                .terminal_proofs
                .observe_forced_capture_next(node);
        }
    }

    fn dead_after_one_reply(&self, board: usize, point: usize) -> bool {
        self.place(&board, Side::Defense, point)
            .is_none_or(|reply| {
                let cache = self.cache.borrow();
                cache.boards[reply].terminal == Some(BoardResult::Dead)
                    || cache
                        .terminal_proofs
                        .distance_for(Node::new(reply, Side::Attack), BoardResult::Dead)
                        == Some(1)
            })
    }

    fn ko_bans_from_difference(&self, before: &usize, after: &usize, side: Side) -> Vec<bool> {
        // A legal reply has to refill every intersection vacated by the
        // previous move. With one placement, only a single captured
        // intersection can be restored. Test that reply by exact equality.
        let mut bans = vec![false; self.point_count()];
        if before == after {
            return bans;
        }
        let removed = self
            .cache
            .borrow()
            .positions
            .single_removed_point(*before, *after);
        if let Some(point) =
            removed.and_then(|point| self.game.move_points.iter().position(|&p| p == point))
        {
            bans[point] = self.place(after, side, point).as_ref() == Some(before);
        }
        bans
    }
}

fn sole_chain_liberty(board: &Board, chain: &[Point]) -> Option<Point> {
    let mut sole = None;
    for &point in chain {
        for neighbor in point.neighbors() {
            if board.cell(neighbor) == Some(None) {
                if sole.is_some_and(|known| known != neighbor) {
                    return None;
                }
                sole = Some(neighbor);
            }
        }
    }
    sole
}

impl<F: Fn(usize)> Game for CachedLocalGame<'_, '_, F> {
    type Board = usize;

    fn record_board_visit(&self, board: &usize) {
        (self.visit)(*board);
    }

    fn point_count(&self) -> usize {
        self.game.point_count()
    }

    fn terminal(&self, board: &usize) -> Option<BoardResult> {
        self.cache.borrow().boards[*board].terminal
    }

    fn place(&self, board: &usize, side: Side, point: usize) -> Option<usize> {
        let point_count = self.point_count();
        if point >= point_count {
            return None;
        }
        let mut cache = self.cache.borrow_mut();
        let slot = cache.play_slot(*board, side, point, point_count);
        match cache.plays.get(slot) {
            ILLEGAL => return None,
            UNTRIED => {}
            next => return Some(next),
        }
        // LocalGame::new validates the initial board. Legal plays and passes
        // preserve the liberty invariant on which the adjacent capture check relies.
        let result = cache.place_and_insert(self.game, *board, side, point);
        if let Some(next) = result {
            let terminal = cache.boards[next].terminal;
            if let Some(result) = terminal.filter(|&result| {
                matches!(
                    (side, result),
                    (Side::Attack, BoardResult::Dead) | (Side::Defense, BoardResult::Alive)
                )
            }) {
                let best = &mut cache.boards[*board].winning_plays[side_index(side)];
                *best = (*best).min(u16::try_from(point).unwrap());
                cache
                    .terminal_proofs
                    .observe_winning_play(Node::new(*board, side), result);
            }
        }
        cache.plays.set(slot, result.unwrap_or(ILLEGAL));
        cache.observe_play(*board, side, point_count);
        result
    }

    fn cached_ko_bans(&self, before: &usize, after: &usize, side: Side) -> Option<Vec<bool>> {
        let certified = {
            let cache = self.cache.borrow();
            let node = Node::new(*after, side);
            cache.terminal_proofs.is_certified(node)
        };
        if certified {
            return Some(self.ko_bans_from_difference(before, after, side));
        }
        let cache = self.cache.borrow();
        let count = self.point_count();
        let start = cache.boards[*after].play_rows[side_index(side)];
        if start != UNTRIED && !cache.plays.row(start, count).any(|next| next == UNTRIED) {
            return Some(
                cache
                    .plays
                    .row(start, count)
                    .map(|next| next == *before)
                    .collect(),
            );
        }
        drop(cache);
        let mut bans = vec![false; count];
        for (point, banned) in bans.iter_mut().enumerate() {
            if let Some(next) = self.place(after, side, point) {
                *banned = next == *before;
                let certified = self
                    .cache
                    .borrow_mut()
                    .terminal_proofs
                    .observe_proved_move(Node::new(*after, side), Node::new(next, side.opponent()));
                if certified {
                    return Some(self.ko_bans_from_difference(before, after, side));
                }
            }
        }
        Some(bans)
    }

    fn cached_winning_play(&self, id: &usize, turn: Side) -> Option<(usize, usize)> {
        let cache = self.cache.borrow();
        let board = &cache.boards[*id];
        let side = side_index(turn);
        let point = board.winning_plays[side];
        if point != u16::MAX {
            let point = usize::from(point);
            return Some((point, cache.plays.get(board.play_rows[side] + point)));
        }
        let predicted = board.proved_plays[side];
        if predicted == u16::MAX {
            return None;
        }
        let point = usize::from(predicted);
        drop(cache);
        let next = self.place(id, turn, point)?;
        let result = if turn == Side::Attack {
            BoardResult::Dead
        } else {
            BoardResult::Alive
        };
        (self.terminal(&next) == Some(result)).then_some((point, next))
    }

    fn cached_terminal_certificate<'a>(
        &self,
        board: &usize,
        turn: Side,
        earlier: &mut dyn Iterator<Item = (&'a usize, Side)>,
    ) -> Option<(BoardResult, usize)>
    where
        Self::Board: 'a,
    {
        let earlier = earlier.map(|(board, turn)| Node::new(*board, turn));
        self.cache
            .borrow()
            .terminal_proofs
            .certificate_avoiding(Node::new(*board, turn), earlier)
    }

    fn cached_terminal_proof_distance(
        &self,
        board: &usize,
        turn: Side,
        result: BoardResult,
    ) -> Option<usize> {
        self.cache
            .borrow()
            .terminal_proofs
            .distance_for(Node::new(*board, turn), result)
    }

    fn history_boundary(&self, before: &usize, after: &usize) -> Option<usize> {
        let cache = self.cache.borrow();
        (cache.boards[*after].permanent_stones > cache.boards[*before].permanent_stones)
            .then_some(*after)
    }

    fn remaining_replies(&self, board: &usize, side: Side) -> usize {
        self.cache
            .borrow()
            .terminal_proofs
            .remaining_replies(Node::new(*board, side), self.point_count())
    }

    fn permanent_stone_measure(&self, board: &usize) -> usize {
        usize::from(self.cache.borrow().boards[*board].permanent_stones)
    }

    fn move_order_eyes(&self, board: &usize) -> u8 {
        self.cache.borrow().boards[*board].eyes
    }

    fn move_order_score(&self, board: &usize, side: Side) -> i32 {
        let liberties = i32::from(self.cache.borrow().boards[*board].liberties);
        match side {
            Side::Attack => liberties,
            Side::Defense => -liberties,
        }
    }

    fn proof_board_id(&self, board: &usize) -> Option<usize> {
        Some(*board)
    }

    fn cached_board_count(&self) -> Option<usize> {
        Some(self.cache.borrow().boards.len())
    }

    fn prepare_capture_proof(&self, board: &usize) {
        self.certify_atari_trap(*board);
    }

    fn move_order_key(&self, board: &usize) -> Option<u64> {
        Some(*board as u64)
    }

    fn min_ranked_candidates(&self) -> Option<usize> {
        self.ranker_state
            .as_ref()
            .map(|_| self.game.cnn_min_candidates)
    }

    fn continuing_scores(&self, position: &Position<usize>, points: &[usize]) -> Option<Vec<f32>> {
        let ranker = self.game.ranker?;
        let state = self.ranker_state.as_ref()?;
        let evaluate = |candidates: &[usize]| {
            let mut cache = self.cache.borrow_mut();
            cache.positions.restore(position.board);
            let features = Features {
                board: cache.positions.current(),
                defender: self.game.defender,
                target: self.game.problem.target,
                turn: position.turn,
                point_indices: &state.point_indices,
                ko_bans: &position.ko_bans,
            };
            state.workspace.borrow_mut().scores(
                ranker,
                &features,
                self.game.move_points,
                candidates,
            )
        };
        let mut bans = position
            .ko_bans
            .iter()
            .enumerate()
            .filter_map(|(index, &banned)| banned.then_some(index));
        let key = ScoreKey {
            board: position.board,
            turn: position.turn,
            ko_ban: bans.next(),
        };
        // A local game normally has at most one simple ko ban. Keep the exact
        // score path for any caller that supplies a more general mask.
        if bans.next().is_some() {
            return Some(evaluate(points));
        }
        Some(
            state
                .scores
                .borrow_mut()
                .scores(key, self.point_count(), points, evaluate),
        )
    }
}

#[cfg(test)]
mod atari_tests {
    use super::*;
    use crate::Stone;

    fn atari_problem(rescue: bool) -> (Problem, [Point; 3]) {
        let mut board = Board::new(5);
        let target = Point::new(2, 2);
        let black = Stone {
            color: Color::Black,
            fixed: false,
        };
        let white = Stone {
            color: Color::White,
            fixed: false,
        };
        board.set(target, Some(white));
        for (x, y) in [(2, 1), (1, 2), (3, 2), (3, 3), (2, 4)] {
            board.set(Point::new(x, y), Some(black));
        }
        if rescue {
            for (x, y) in [(1, 1), (1, 3)] {
                board.set(Point::new(x, y), Some(white));
            }
            for (x, y) in [(0, 3), (1, 4)] {
                board.set(Point::new(x, y), Some(black));
            }
        } else {
            board.set(Point::new(1, 3), Some(black));
        }
        let points = [Point::new(2, 3), Point::new(0, 2), Point::new(4, 4)];
        (
            Problem {
                board,
                to_play: Color::White,
                target,
                max_region_points: 3,
            },
            points,
        )
    }

    #[test]
    fn forced_capture_in_two_avoids_earlier_rank_one_board() {
        let (problem, points) = atari_problem(false);
        let ordinary = LocalGame::new(&problem, &points).unwrap();
        let (game, root) = CachedLocalGame::new(&ordinary, |_| {});
        game.certify_atari_trap(root.board);
        assert_eq!(
            game.cached_terminal_proof_distance(&root.board, Side::Defense, BoardResult::Dead),
            Some(2)
        );
        assert_eq!(
            game.cached_terminal_certificate(&root.board, Side::Defense, &mut std::iter::empty()),
            Some((BoardResult::Dead, 2))
        );
        assert_eq!(
            game.cached_terminal_certificate(
                &root.board,
                Side::Defense,
                &mut std::iter::once((&root.board, Side::Attack))
            ),
            None
        );
        let cache = game.cache.borrow();
        let row = cache.boards[root.board].play_rows[side_index(Side::Defense)];
        assert_eq!(cache.plays.get(row + 2), UNTRIED);
    }

    #[test]
    fn force_capture_in_two_tries_distant_rescue_capture() {
        let (problem, points) = atari_problem(true);
        let ordinary = LocalGame::new(&problem, &points).unwrap();
        let (game, root) = CachedLocalGame::new(&ordinary, |_| {});
        assert!(game.place(&root.board, Side::Defense, 0).is_none());
        game.certify_atari_trap(root.board);
        assert_eq!(
            game.cached_terminal_proof_distance(&root.board, Side::Defense, BoardResult::Dead),
            None
        );
        let rescue = game.place(&root.board, Side::Defense, 1).unwrap();
        assert_eq!(game.move_order_score(&rescue, Side::Attack), 2);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Stone;

    #[test]
    fn joining_a_fixed_chain_from_atari_requires_a_legal_play() {
        let target = Point::new(2, 2);
        let join = Point::new(2, 3);
        let mut board = Board::new(5);
        let black = Stone {
            color: Color::Black,
            fixed: false,
        };
        board.set(
            target,
            Some(Stone {
                color: Color::White,
                fixed: false,
            }),
        );
        board.set(
            Point::new(2, 4),
            Some(Stone {
                color: Color::White,
                fixed: true,
            }),
        );
        for (x, y) in [(2, 1), (1, 2), (3, 2), (1, 3), (3, 3), (1, 4), (3, 4)] {
            board.set(Point::new(x, y), Some(black));
        }
        for legal_join in [false, true] {
            if legal_join {
                board.set(Point::new(1, 4), None);
            }
            let problem = Problem {
                board: board.clone(),
                to_play: Color::White,
                target,
                max_region_points: 1,
            };
            let points = [join];
            let ordinary = LocalGame::new(&problem, &points).unwrap();
            let (game, root) = CachedLocalGame::new(&ordinary, |_| {});
            // Check the predicted certificate before a played move could certify it.
            assert_eq!(
                game.cached_terminal_certificate(
                    &root.board,
                    Side::Defense,
                    &mut std::iter::empty()
                ),
                legal_join.then_some((BoardResult::Alive, 1))
            );
            assert_eq!(
                game.place(&root.board, Side::Defense, 0).is_some(),
                legal_join
            );
            let expected = if legal_join {
                Value::Alive
            } else {
                Value::Dead
            };
            assert_eq!(ordinary.solve(Resources::default(), 4).unwrap(), expected);
        }
    }

    #[test]
    fn an_atari_in_the_move_domain_is_certified_without_generating_siblings() {
        let target = Point::new(1, 1);
        let capture = Point::new(1, 2);
        let mut board = Board::new(3);
        board.set(
            target,
            Some(Stone {
                color: Color::White,
                fixed: false,
            }),
        );
        for point in [Point::new(1, 0), Point::new(0, 1), Point::new(2, 1)] {
            board.set(
                point,
                Some(Stone {
                    color: Color::Black,
                    fixed: false,
                }),
            );
        }
        let problem = Problem {
            board,
            target,
            to_play: Color::Black,
            max_region_points: 2,
        };
        let points = [Point::new(0, 0), capture];
        let local = LocalGame::new(&problem, &points).unwrap();
        let (cached, root) = CachedLocalGame::new(&local, |_| {});
        assert_eq!(
            cached.cached_terminal_proof_distance(&root.board, Side::Attack, BoardResult::Dead),
            Some(1)
        );
        assert_eq!(
            cached.cached_ko_bans(&root.board, &root.board, Side::Attack),
            Some(vec![false; 2])
        );
        assert_eq!(cached.cache.borrow().boards.len(), 1);
        assert_eq!(cached.cache.borrow().plays.len(), 0);
        let (point, next) = cached
            .cached_winning_play(&root.board, Side::Attack)
            .unwrap();
        assert_eq!(point, 1);
        assert_eq!(cached.terminal(&next), Some(BoardResult::Dead));
        assert_eq!(cached.cache.borrow().boards.len(), 2);
    }

    #[test]
    fn a_move_creating_two_eyes_is_certified_before_generating_candidates() {
        let mut board = Board::new(5);
        for x in 0..5 {
            for (y, color, fixed) in [
                (0, Color::Black, true),
                (1, Color::White, false),
                (3, Color::White, false),
                (4, Color::Black, true),
            ] {
                board.set(Point::new(x, y), Some(Stone { color, fixed }));
            }
        }
        for x in [0, 4] {
            board.set(
                Point::new(x, 2),
                Some(Stone {
                    color: Color::White,
                    fixed: false,
                }),
            );
        }
        let problem = Problem {
            board,
            target: Point::new(2, 1),
            to_play: Color::White,
            max_region_points: 3,
        };
        let points = [Point::new(1, 2), Point::new(3, 2), Point::new(2, 2)];
        let game = LocalGame::new(&problem, &points).unwrap();
        let (cached, root) = CachedLocalGame::new(&game, |_| {});
        assert_eq!(cached.terminal(&root.board), None);
        assert_eq!(
            cached.cached_terminal_proof_distance(&root.board, Side::Defense, BoardResult::Alive),
            Some(1)
        );
        assert_eq!(
            cached.cached_ko_bans(&root.board, &root.board, Side::Defense),
            Some(vec![false; 3])
        );
        assert_eq!(cached.cache.borrow().boards.len(), 1);
        let (point, next) = cached
            .cached_winning_play(&root.board, Side::Defense)
            .unwrap();
        assert_eq!(point, 2);
        assert_eq!(cached.terminal(&next), Some(BoardResult::Alive));
        assert_eq!(cached.cache.borrow().boards.len(), 2);
    }

    #[test]
    fn a_move_connecting_to_an_anchor_is_certified_before_generating_candidates() {
        let mut board = Board::new(5);
        let target = Point::new(1, 2);
        board.set(
            target,
            Some(Stone {
                color: Color::White,
                fixed: false,
            }),
        );
        board.set(
            Point::new(3, 2),
            Some(Stone {
                color: Color::White,
                fixed: true,
            }),
        );
        let problem = Problem {
            board,
            target,
            to_play: Color::White,
            max_region_points: 4,
        };
        let points = target.neighbors();
        let game = LocalGame::new(&problem, &points).unwrap();
        let (cached, root) = CachedLocalGame::new(&game, |_| {});
        assert_eq!(cached.terminal(&root.board), None);
        assert_eq!(
            cached.cached_terminal_proof_distance(&root.board, Side::Defense, BoardResult::Alive),
            Some(1)
        );
        assert_eq!(cached.cache.borrow().boards.len(), 1);
        let (point, next) = cached
            .cached_winning_play(&root.board, Side::Defense)
            .unwrap();
        assert_eq!(points[point], Point::new(2, 2));
        assert_eq!(cached.terminal(&next), Some(BoardResult::Alive));
    }

    #[test]
    fn compact_play_rows_keep_sentinels_when_widening_on_native() {
        let mut rows = CachedPlays::default();
        rows.resize(3);
        rows.set(1, ILLEGAL);
        rows.set(2, 7);
        assert_eq!(rows.row(0, 3).collect::<Vec<_>>(), [UNTRIED, ILLEGAL, 7]);
        if usize::BITS > u32::BITS {
            let large = u32::MAX as usize - 1;
            rows.set(2, large);
            assert_eq!(
                rows.row(0, 3).collect::<Vec<_>>(),
                [UNTRIED, ILLEGAL, large]
            );
        }
    }

    #[test]
    fn packed_cache_restores_captured_stones_outside_the_domain_and_fixed_stones() {
        let target = Point::new(1, 1);
        let capture = Point::new(1, 2);
        let fixed = Point::new(8, 8);
        let mut board = Board::new(9);
        for neighbor in [Point::new(0, 1), Point::new(2, 1), Point::new(1, 0)] {
            board.set(
                neighbor,
                Some(Stone {
                    color: Color::Black,
                    fixed: false,
                }),
            );
        }
        board.set(
            target,
            Some(Stone {
                color: Color::White,
                fixed: false,
            }),
        );
        board.set(
            fixed,
            Some(Stone {
                color: Color::White,
                fixed: true,
            }),
        );
        let problem = Problem {
            board,
            target,
            to_play: Color::Black,
            max_region_points: 81,
        };
        let points: Vec<_> = (2..9)
            .flat_map(|y| (0..9).map(move |x| Point::new(x, y)))
            .collect();
        let game = LocalGame::new(&problem, &points).unwrap();
        let (cached, root) = CachedLocalGame::new(&game, |_| {});
        let capture_index = points.iter().position(|p| *p == capture).unwrap();
        let far_index = points.len() - 2;
        let positions = [
            (root.board, problem.board.clone()),
            (
                cached
                    .place(&root.board, Side::Attack, capture_index)
                    .unwrap(),
                game.place(&problem.board, Side::Attack, capture_index)
                    .unwrap(),
            ),
            (
                cached.place(&root.board, Side::Defense, far_index).unwrap(),
                game.place(&problem.board, Side::Defense, far_index)
                    .unwrap(),
            ),
        ];
        assert_eq!(positions[1].1.cell(target), Some(None));
        let mut cache = cached.cache.borrow_mut();
        for (id, board) in positions.iter().chain(positions.iter().rev()) {
            cache.positions.restore(*id);
            assert_eq!(cache.positions.current(), board);
        }
    }

    #[test]
    fn board_cache_distinguishes_collisions_and_reuses_a_recaptured_board() {
        let captured = Point::new(1, 1);
        let capture = Point::new(1, 2);
        let mut board = Board::new(4);
        let black = [Point::new(0, 1), Point::new(1, 0), Point::new(2, 1)];
        let white = [
            captured,
            Point::new(0, 2),
            Point::new(2, 2),
            Point::new(1, 3),
        ];
        for (color, points) in [(Color::Black, &black[..]), (Color::White, &white[..])] {
            for &point in points {
                board.set(
                    point,
                    Some(Stone {
                        color,
                        fixed: false,
                    }),
                );
            }
        }
        let problem = Problem {
            board,
            target: captured,
            to_play: Color::Black,
            max_region_points: 2,
        };
        let points = [capture, captured];
        let game = LocalGame::new(&problem, &points).unwrap();

        for collide in [false, true] {
            let (cached, root) = CachedLocalGame::new(&game, |_| {});
            if collide {
                cached.cache.borrow_mut().stone_hashes.fill([0; 2]);
            }
            let after_capture = cached.place(&root.board, Side::Attack, 0).unwrap();
            assert_ne!(after_capture, root.board);
            assert_eq!(
                cached.place(&after_capture, Side::Defense, 1),
                Some(root.board)
            );
            assert_eq!(cached.cache.borrow().boards.len(), 2);
        }
    }

    #[test]
    fn board_visits_count_the_root_and_evaluated_children_only() {
        let mut board = Board::new(3);
        let target = Point::new(0, 0);
        for (point, color) in [(target, Color::White), (Point::new(1, 0), Color::Black)] {
            board.set(
                point,
                Some(Stone {
                    color,
                    fixed: false,
                }),
            );
        }
        let problem = Problem {
            board,
            target,
            to_play: Color::Black,
            max_region_points: 3,
        };
        // The root scans two legal, nonwinning candidates before the capture at ab.
        let points = [Point::new(1, 1), Point::new(2, 0), Point::new(0, 1)];
        let game = LocalGame::new(&problem, &points).unwrap();
        for &with_trace in &[false, true] {
            let (limited, boards) = game.solve_counting_boards(Resources::default(), 0, with_trace);
            assert_eq!(limited.result, Err(SolveError::BudgetExceeded));
            assert_eq!((limited.stats.total_moves(), boards), (0, 1));
            let (solved, boards) = game.solve_counting_boards(Resources::default(), 1, with_trace);
            assert_eq!(solved.result.unwrap().value, Value::Dead);
            assert_eq!((solved.stats.total_moves(), boards), (1, 2));

            // Removing ab from XQ leaves a terminal root with an off-domain liberty.
            let terminal = LocalGame::new(&problem, &points[..2]).unwrap();
            let (solved, boards) =
                terminal.solve_counting_boards(Resources::default(), 0, with_trace);
            assert_eq!(solved.result.unwrap().value, Value::Alive);
            assert_eq!((solved.stats.total_moves(), boards), (0, 1));
        }

        // Two forced passes revisit the root. Only the pass adjudicator takes the capture.
        let seen = RefCell::new(HashSet::new());
        let (cached, root) = CachedLocalGame::new(&game, |id| {
            seen.borrow_mut().insert(id);
        });
        cached.record_board_visit(&root.board);
        let report = game_model::solve_from(
            &cached,
            &root,
            Resources::default(),
            &[game_model::Move::Pass; 2],
            Some(1),
            false,
            game_model::PassRule::FirstRevisit,
        );
        assert_eq!(report.result.unwrap().value, Value::Dead);
        assert_eq!(report.stats.normal_moves, 0);
        assert_eq!(report.stats.pass_adjudication_moves, 1);
        let capture = cached.place(&root.board, Side::Attack, 2).unwrap();
        assert_eq!(seen.into_inner(), HashSet::from([root.board, capture]));
    }

    #[test]
    fn an_initial_external_chain_gives_board_life_at_the_root_or_on_connection() {
        let mut board = Board::new(3);
        let target = Point::new(0, 0);
        for point in [target, Point::new(2, 0), Point::new(2, 1)] {
            board.set(
                point,
                Some(Stone {
                    color: Color::White,
                    fixed: false,
                }),
            );
        }
        let problem = Problem {
            board,
            target,
            to_play: Color::White,
            max_region_points: 2,
        };
        let points = [Point::new(1, 0), Point::new(0, 1)];
        let local = LocalGame::new(&problem, &points).unwrap();
        assert_eq!(local.terminal(&problem.board), None);
        let connected = local.place(&problem.board, Side::Defense, 0).unwrap();
        assert_eq!(local.terminal(&connected), Some(BoardResult::Alive));
        let line = local
            .solve_with_report(Resources::default(), 100)
            .result
            .unwrap();
        assert_eq!(line.value, Value::Alive);
        assert_eq!(line.end, game_model::TraceEnd::Board);
        assert_eq!(line.moves, [game_model::Move::Play(0)]);

        // ab is now an unplayable liberty of the target itself.
        let local = LocalGame::new(&problem, &points[..1]).unwrap();
        let report = local.solve_with_report(Resources::default(), 0);
        let line = report.result.unwrap();
        assert_eq!(line.value, Value::Alive);
        assert_eq!(line.end, game_model::TraceEnd::Board);
        assert!(line.moves.is_empty());
        assert_eq!(report.stats.total_moves(), 0);
    }

    #[test]
    fn benson_can_certify_both_chains_with_two_shared_vital_regions() {
        let mut board = Board::new(3);
        for (x, y) in [(0, 0), (0, 2), (1, 1), (1, 2), (2, 0), (2, 1)] {
            board.set(
                Point::new(x, y),
                Some(Stone {
                    color: Color::Black,
                    fixed: false,
                }),
            );
        }
        let mut problem = Problem {
            board,
            target: Point::new(0, 0),
            to_play: Color::White,
            max_region_points: 3,
        };
        let points = [Point::new(0, 1), Point::new(1, 0), Point::new(2, 2)];
        for target in [Point::new(0, 0), Point::new(1, 1)] {
            problem.target = target;
            let game = LocalGame::new(&problem, &points).unwrap();
            assert_eq!(game.terminal(&problem.board), Some(BoardResult::Alive));
            let report = game.solve_with_report(Resources::default(), 10);
            assert_eq!(report.result.unwrap().value, Value::Alive);
            assert_eq!(report.stats.total_moves(), 0);
        }
    }

    #[test]
    fn only_the_defending_target_chain_is_protected_from_eye_fills() {
        let stone = Stone {
            color: Color::White,
            fixed: false,
        };
        let target = Point::new(1, 1);
        let mut board = Board::new(5);
        for (x, y) in [(0, 1), (1, 0), (1, 1), (3, 3), (4, 3), (3, 4)] {
            board.set(Point::new(x, y), Some(stone));
        }
        let points = [
            Point::new(0, 0),
            Point::new(4, 4),
            Point::new(0, 2),
            Point::new(2, 0),
            Point::new(1, 2),
            Point::new(2, 1),
        ];
        let problem = Problem {
            board,
            target,
            to_play: Color::White,
            max_region_points: points.len(),
        };
        let game = LocalGame::new(&problem, &points).unwrap();
        let (cached, root) = CachedLocalGame::new(&game, |_| {});
        assert_eq!(cached.terminal(&root.board), None);
        assert!(cached.place(&root.board, Side::Defense, 0).is_none());
        assert!(cached.place(&root.board, Side::Defense, 1).is_some());

        let mut board = Board::new(2);
        for (x, y) in [(0, 1), (1, 0), (1, 1)] {
            board.set(Point::new(x, y), Some(stone));
        }
        let problem = Problem { board, ..problem };
        let game = LocalGame::new(&problem, &points[..1]).unwrap();
        let after = game.place(&problem.board, Side::Attack, 0).unwrap();
        assert_eq!(game.terminal(&after), Some(BoardResult::Dead));
    }

    #[test]
    fn dame_restricts_only_defense_and_requires_three_external_attack_stones() {
        let dame = Point::new(2, 2);
        let target = Point::new(0, 2);
        let outside_liberty = Point::new(4, 2);
        let mut points = vec![dame];
        for y in 0..5 {
            for x in 0..5 {
                let point = Point::new(x, y);
                if point != dame && point != outside_liberty {
                    points.push(point);
                }
            }
        }
        let mut problem = Problem {
            board: Board::new(5),
            target,
            to_play: Color::Black,
            max_region_points: points.len(),
        };
        for (x, y, color, fixed) in [
            (0, 2, Color::Black, false),
            (1, 2, Color::Black, false),
            // The eastern chain has a liberty outside the move domain.
            (3, 2, Color::White, false),
            (2, 3, Color::White, true),
        ] {
            problem
                .board
                .set(Point::new(x, y), Some(Stone { color, fixed }));
        }
        for (north_color, north_fixed, defense_legal) in [
            (Color::White, true, false),
            (Color::White, false, true),
            (Color::Black, true, true),
        ] {
            problem.board.set(
                Point::new(2, 0),
                Some(Stone {
                    color: north_color,
                    fixed: north_fixed,
                }),
            );
            problem.board.set(
                Point::new(2, 1),
                Some(Stone {
                    color: north_color,
                    fixed: false,
                }),
            );
            let game = LocalGame::new(&problem, &points).unwrap();
            let (cached, root) = CachedLocalGame::new(&game, |_| {});
            assert_eq!(cached.terminal(&root.board), None);
            let defense = cached.place(&root.board, Side::Defense, 0);
            assert_eq!(defense.is_some(), defense_legal);
            assert!(cached.place(&root.board, Side::Attack, 0).is_some());
            if north_color == Color::Black {
                assert_eq!(cached.terminal(&defense.unwrap()), Some(BoardResult::Alive));
            }
            if !defense_legal {
                let play = game_model::Move::Play(0);
                assert_eq!(
                    game_model::solve_after(&cached, &root, Resources::default(), &[play],),
                    Err(SolveError::IllegalMove(play))
                );
            }
        }
    }

    #[test]
    fn board_edge_does_not_count_toward_dame() {
        let point = Point::new(1, 0);
        let target = Point::new(0, 0);
        let mut board = Board::new(4);
        board.set(
            target,
            Some(Stone {
                color: Color::Black,
                fixed: false,
            }),
        );
        for attacker in [Point::new(2, 0), Point::new(1, 1)] {
            board.set(
                attacker,
                Some(Stone {
                    color: Color::White,
                    fixed: true,
                }),
            );
        }
        let points = [point, Point::new(0, 1)];
        let problem = Problem {
            board,
            target,
            to_play: Color::Black,
            max_region_points: points.len(),
        };
        let game = LocalGame::new(&problem, &points).unwrap();
        assert!(game.place(&problem.board, Side::Defense, 0).is_some());
    }

    #[test]
    fn a_cached_winning_move_reads_its_child_from_the_correct_row() {
        let mut board = Board::new(5);
        let target = Point::new(2, 2);
        for (point, fixed) in [
            (target, false),
            (Point::new(0, 2), true),
            (Point::new(4, 2), true),
        ] {
            board.set(
                point,
                Some(Stone {
                    color: Color::White,
                    fixed,
                }),
            );
        }
        let problem = Problem {
            board,
            target,
            to_play: Color::White,
            max_region_points: 4,
        };
        let points = [
            Point::new(1, 2),
            Point::new(3, 2),
            Point::new(2, 1),
            Point::new(2, 3),
        ];
        let game = LocalGame::new(&problem, &points).unwrap();
        let (cached, root) = CachedLocalGame::new(&game, |_| {});
        assert_eq!(cached.terminal(&root.board), None);
        assert_eq!(cached.cache.borrow().plays.len(), 0);
        for point in [1, 0] {
            let child = cached.place(&root.board, Side::Defense, point).unwrap();
            assert_eq!(
                cached.cached_winning_play(&root.board, Side::Defense),
                Some((point, child))
            );
            assert_eq!(cached.cached_winning_play(&root.board, Side::Attack), None);
        }
    }

    #[test]
    fn play_cache_handles_untried_illegal_and_empty_domains() {
        let target = Point::new(1, 1);
        let mut board = Board::new(3);
        board.set(
            target,
            Some(Stone {
                color: Color::White,
                fixed: false,
            }),
        );
        let problem = Problem {
            board,
            target,
            to_play: Color::Black,
            max_region_points: 3,
        };
        let points = [Point::new(1, 0), target, Point::new(2, 1)];

        for domain in [&points[..], &points[..0]] {
            let local = LocalGame::new(&problem, domain).unwrap();
            let (cached, root) = CachedLocalGame::new(&local, |_| {});
            for turn in [Side::Attack, Side::Defense] {
                let before = cached.cache.borrow().plays.len();
                assert_eq!(cached.place(&root.board, turn, usize::MAX), None);
                assert_eq!(cached.place(&root.board, turn, domain.len()), None);
                assert_eq!(cached.cache.borrow().plays.len(), before);

                for point in (0..domain.len()).rev().chain(0..domain.len()) {
                    let actual = cached.place(&root.board, turn, point);
                    let expected = local.place(&problem.board, turn, point);
                    assert_eq!(actual.is_some(), expected.is_some());
                    if let Some(id) = actual {
                        let mut cache = cached.cache.borrow_mut();
                        cache.positions.restore(id);
                        assert_eq!(Some(cache.positions.current()), expected.as_ref());
                    }
                }
                assert_eq!(cached.cache.borrow().plays.len(), before + domain.len());
                if !domain.is_empty() {
                    let child = cached.place(&root.board, turn, 0).unwrap();
                    assert_eq!(
                        cached.cached_ko_bans(&child, &root.board, turn),
                        Some(vec![true, false, false])
                    );
                }
            }
        }
    }

    #[test]
    fn an_empty_liberty_outside_the_move_domain_anchors_an_initial_chain() {
        let mut board = Board::new(5);
        let target = Point::new(4, 4);
        let black = Point::new(1, 1);
        for (point, color) in [(target, Color::White), (black, Color::Black)] {
            board.set(
                point,
                Some(Stone {
                    color,
                    fixed: false,
                }),
            );
        }
        let problem = Problem {
            board,
            target,
            to_play: Color::Black,
            max_region_points: 6,
        };
        let extend = Point::new(2, 1);
        for (mut points, anchored) in [
            (vec![extend], true),
            (
                vec![extend, Point::new(1, 0), Point::new(0, 1), Point::new(1, 2)],
                false,
            ),
        ] {
            points.extend([Point::new(3, 4), Point::new(4, 3)]);
            let game = LocalGame::new(&problem, &points).unwrap();
            let (cached, root) = CachedLocalGame::new(&game, |_| {});
            let next = cached.place(&root.board, Side::Attack, 0).unwrap();
            assert_eq!(cached.terminal(&next), None);
            assert_eq!(
                cached.history_boundary(&root.board, &next).is_some(),
                anchored
            );
        }
    }

    #[test]
    fn only_growth_of_a_target_or_fixed_chain_starts_a_new_history() {
        let target = Point::new(1, 1);
        let mut board = Board::new(5);
        board.set(
            target,
            Some(Stone {
                color: Color::White,
                fixed: false,
            }),
        );
        board.set(
            Point::new(4, 4),
            Some(Stone {
                color: Color::Black,
                fixed: true,
            }),
        );
        let problem = Problem {
            board,
            target,
            to_play: Color::White,
            max_region_points: 6,
        };
        let points = [
            Point::new(1, 2),
            Point::new(3, 4),
            Point::new(0, 0),
            Point::new(1, 0),
            Point::new(0, 1),
            Point::new(2, 1),
        ];
        let game = LocalGame::new(&problem, &points).unwrap();
        let (cached, root) = CachedLocalGame::new(&game, |_| {});
        for (side, point, expected) in [
            (Side::Defense, 0, true),
            (Side::Attack, 1, true),
            (Side::Defense, 1, false),
            (Side::Attack, 2, false),
        ] {
            let next = cached.place(&root.board, side, point).unwrap();
            assert_eq!(cached.terminal(&next), None);
            assert_eq!(
                cached.history_boundary(&root.board, &next).is_some(),
                expected
            );
        }
    }
}
