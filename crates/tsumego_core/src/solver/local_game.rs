//! Connects the history-based game model to a Go board with a single target chain.

use std::cell::RefCell;
use std::collections::HashSet;
use std::hash::{BuildHasher, DefaultHasher, Hash, Hasher, RandomState};

use hashbrown::{hash_table::Entry, HashTable};
use thiserror::Error;

use super::game_model::{
    self, BoardResult, Game, Position, Resources, SearchReport, SearchStats, Side, SolveError,
    Value,
};
use super::move_ranker::{Features, MoveRanker, Workspace, DEFAULT_CNN_MIN_CANDIDATES};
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
    ranker: Option<&'a MoveRanker>,
    cnn_min_candidates: usize,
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
        Ok(Self {
            problem,
            move_points,
            defender,
            permanent_roots,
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
        let count = visited
            .into_inner()
            .into_iter()
            .filter(|seen| *seen)
            .count();
        (report, count)
    }

    pub fn initial_position(&self) -> Position<Board> {
        let turn = if self.problem.to_play == self.defender {
            Side::Defense
        } else {
            Side::Attack
        };
        Position::initial(self.problem.board.clone(), turn, self.point_count())
    }

    fn target_facts(&self, board: &Board) -> (Option<BoardResult>, i32, usize, u8) {
        if super::rules::is_target_captured(board, self.problem.target, self.defender) {
            return (Some(BoardResult::Dead), 0, 0, 0);
        }
        let chain = collect_chain(board, self.problem.target, self.defender);
        if self.permanent_roots.iter().any(|root| chain.contains(root)) {
            return (Some(BoardResult::Alive), 0, 0, 0);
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
        (
            alive.then_some(BoardResult::Alive),
            liberties.len() as i32,
            chain.len(),
            eyes,
        )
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
        self.target_facts(board).0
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

struct CachedBoard {
    // Rows are allocated on the first in-domain attempt for each side.
    play_rows: [usize; 2],
    board: Board,
    hash: u64,
    terminal: Option<BoardResult>,
    liberties: i32,
    eyes: u8,
    winning_plays: [usize; 2],
    permanent_stones: usize,
}

fn side_index(side: Side) -> usize {
    usize::from(side == Side::Defense)
}

struct BoardCache {
    ids: HashTable<usize>,
    stone_hashes: Vec<[u64; 2]>,
    boards: Vec<CachedBoard>,
    plays: Vec<usize>,
    terminal_proofs: TerminalProofs,
}

impl BoardCache {
    fn new(size: u8) -> Self {
        let keys = RandomState::new();
        let stone_hashes = (0..usize::from(size).pow(2))
            .map(|index| {
                [keys.hash_one((index, Color::Black)), keys.hash_one((index, Color::White))]
            })
            .collect();
        Self {
            ids: HashTable::new(),
            stone_hashes,
            boards: Vec::new(),
            plays: Vec::new(),
            terminal_proofs: TerminalProofs::default(),
        }
    }

    fn play_slot(&mut self, board: usize, turn: Side, point: usize, point_count: usize) -> usize {
        let start = &mut self.boards[board].play_rows[side_index(turn)];
        if *start == UNTRIED {
            *start = self.plays.len();
            self.plays.resize(*start + point_count, UNTRIED);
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
        children.extend(
            self.plays[start..start + point_count]
                .iter()
                .filter_map(|&next| {
                    debug_assert_ne!(next, UNTRIED);
                    (next != ILLEGAL)
                        .then(|| (Node::new(next, next_turn), self.boards[next].terminal))
                }),
        );
        self.terminal_proofs.observe(node, &children);
    }

    fn place_and_insert(
        &mut self,
        game: &LocalGame<'_>,
        board: usize,
        side: Side,
        point: usize,
    ) -> Option<usize> {
        let source = &self.boards[board];
        let mut hash = source.hash;
        let stone_hash = |point, color| {
            self.stone_hashes[source.board.index(point).unwrap()][usize::from(color == Color::White)]
        };
        let next = game.place_with(&source.board, side, point, |board, color, point| {
            let legal = apply_play_on_valid_board(board, color, point, |captured| {
                hash ^= stone_hash(captured, color.opponent());
            });
            if legal {
                hash ^= stone_hash(point, color);
            }
            legal
        })?;
        Some(self.insert(game, next, hash))
    }

    fn insert(&mut self, game: &LocalGame<'_>, board: Board, hash: u64) -> usize {
        let entry = match self.ids.entry(
            hash,
            |&id| self.boards[id].hash == hash && self.boards[id].board == board,
            |&id| self.boards[id].hash,
        ) {
            Entry::Occupied(entry) => return *entry.get(),
            Entry::Vacant(entry) => entry,
        };
        let (terminal, liberties, target_size, eyes) = game.target_facts(&board);
        let permanent_stones = if terminal.is_none() {
            game.permanent_stone_count(&board, target_size)
        } else {
            0
        };
        let id = self.boards.len();
        entry.insert(id);
        self.boards.push(CachedBoard {
            play_rows: [UNTRIED; 2],
            board,
            hash,
            terminal,
            liberties,
            eyes,
            winning_plays: [UNTRIED; 2],
            permanent_stones,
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
            }
        });
        let mut cache = BoardCache::new(board.size);
        // The XOR hash represents changes in colored occupancy from this root.
        // Board equality still checks every cell, including fixed stones.
        let board = cache.insert(game, board, 0);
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
        match cache.plays[slot] {
            ILLEGAL => return None,
            UNTRIED => {}
            next => return Some(next),
        }
        // LocalGame::new validates the initial board. Legal plays and passes
        // preserve the liberty invariant on which the adjacent capture check relies.
        let result = cache.place_and_insert(self.game, *board, side, point);
        if let Some(next) = result {
            let terminal = cache.boards[next].terminal;
            if matches!(
                (side, terminal),
                (Side::Attack, Some(BoardResult::Dead)) | (Side::Defense, Some(BoardResult::Alive))
            ) {
                let best = &mut cache.boards[*board].winning_plays[side_index(side)];
                *best = (*best).min(point);
            }
        }
        cache.plays[slot] = result.unwrap_or(ILLEGAL);
        cache.observe_play(*board, side, point_count);
        result
    }

    fn cached_ko_bans(&self, before: &usize, after: &usize, side: Side) -> Option<Vec<bool>> {
        let cache = self.cache.borrow();
        let start = cache.boards[*after].play_rows[side_index(side)];
        if start == UNTRIED {
            return None;
        }
        let row = &cache.plays[start..start + self.point_count()];
        // Let the ordinary loop record any outstanding attempts for terminal proofs.
        if row.contains(&UNTRIED) {
            return None;
        }
        Some(row.iter().map(|next| next == before).collect())
    }

    fn cached_winning_play(&self, board: &usize, side: Side) -> Option<(usize, usize)> {
        let cache = self.cache.borrow();
        let board = &cache.boards[*board];
        let side = side_index(side);
        let point = board.winning_plays[side];
        (point != UNTRIED).then(|| (point, cache.plays[board.play_rows[side] + point]))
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
        self.cache.borrow().boards[*board].permanent_stones
    }

    fn move_order_eyes(&self, board: &usize) -> u8 {
        self.cache.borrow().boards[*board].eyes
    }

    fn move_order_score(&self, board: &usize, side: Side) -> i32 {
        let liberties = self.cache.borrow().boards[*board].liberties;
        match side {
            Side::Attack => liberties,
            Side::Defense => -liberties,
        }
    }

    fn move_order_key(&self, board: &usize) -> Option<u64> {
        Some(*board as u64)
    }

    fn min_ranked_candidates(&self) -> Option<usize> {
        self.ranker_state.as_ref().map(|_| self.game.cnn_min_candidates)
    }

    fn continuing_scores(&self, position: &Position<usize>, points: &[usize]) -> Option<Vec<f32>> {
        let ranker = self.game.ranker?;
        let state = self.ranker_state.as_ref()?;
        let cache = self.cache.borrow();
        let features = Features {
            board: &cache.boards[position.board].board,
            defender: self.game.defender,
            target: self.game.problem.target,
            turn: position.turn,
            point_indices: &state.point_indices,
            ko_bans: &position.ko_bans,
        };
        Some(state.workspace.borrow_mut().scores(
            ranker,
            &features,
            self.game.move_points,
            points,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Stone;

    #[test]
    fn board_cache_distinguishes_collisions_and_reuses_a_recaptured_board() {
        let captured = Point::new(1, 1);
        let capture = Point::new(1, 2);
        let mut board = Board::new(4);
        let black = [Point::new(0, 1), Point::new(1, 0), Point::new(2, 1)];
        let white = [captured, Point::new(0, 2), Point::new(2, 2), Point::new(1, 3)];
        for (color, points) in [(Color::Black, &black[..]), (Color::White, &white[..])] {
            for &point in points {
                board.set(point, Some(Stone { color, fixed: false }));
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
            assert_eq!(cached.place(&after_capture, Side::Defense, 1), Some(root.board));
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
        assert_eq!(cached.cached_winning_play(&root.board, Side::Defense), None);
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
                assert_eq!(cached.cached_ko_bans(&root.board, &root.board, turn), None);

                for point in (0..domain.len()).rev().chain(0..domain.len()) {
                    let actual = cached.place(&root.board, turn, point);
                    let expected = local.place(&problem.board, turn, point);
                    let cache = cached.cache.borrow();
                    assert_eq!(
                        actual.map(|id| &cache.boards[id].board),
                        expected.as_ref()
                    );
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
