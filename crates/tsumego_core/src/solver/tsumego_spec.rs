//! First-revisit adjudication and exact resource evaluation from tsumego-spec.
mod forced_line;

/// Default evaluation limit for a solve without an explicit budget.
pub const DEFAULT_MOVE_BUDGET: u64 = 10_000_000;

use super::spec_engine as engine;
use crate::{Board, Color, Point, Stone};
pub use forced_line::{ForcedLine, ForcedStep, PuzzleOpening, Refutation};

#[cfg(target_arch = "wasm32")]
pub use engine::{set_wasm_memory_stop, wasm_memory_stop_enabled};

pub use engine::{
    MoveRanker, OrderExamples, OutputMode, Rat, Value, DEFAULT_CNN_MIN_CANDIDATES, MAX_WORK,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Resource {
    Pass,
    Ko,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum End {
    Board,
    Revisit {
        first_seen_at: usize,
        difference: [i128; 2],
    },
}

pub struct Step {
    pub point: Option<Point>,
    pub paid_ko: bool,
    pub board: Board,
    pub targets: Vec<Point>,
}

pub struct Line {
    pub steps: Vec<Step>,
    /// Resource disabled after the specified number of moves.
    pub deactivations: Vec<(usize, Resource)>,
    pub end: End,
}

pub struct Solution {
    pub value: Value,
    /// Exact values of all legal initial moves, if requested and determined within budget.
    pub initial: Vec<(Option<Point>, Value)>,
    /// An empty list is complete when the initial position is already terminal.
    pub initial_complete: bool,
    /// Present when requested and the full line was determined within budget.
    pub line: Option<Line>,
}

pub struct Report {
    /// None means the selected search did not determine the value.
    pub solution: Option<Solution>,
    /// Exact first-move values recovered before the complete search reached a limit.
    pub initial_progress: Vec<(Option<Point>, Value)>,
    pub rule_states: u64,
    pub attack_states: u64,
    pub board_states: u64,
    /// Legal candidates emitted by the move generator, including passes.
    pub generated_moves: u64,
    /// Interned stone layouts and surviving targets, independent of turn and ko ban.
    pub board_layouts: u64,
}

impl Report {
    fn from_search(
        search: &engine::Search<'_>,
        solution: Option<Solution>,
        initial_progress: Vec<(Option<Point>, Value)>,
    ) -> Self {
        let metrics = search.metrics();
        Self {
            solution,
            initial_progress,
            rule_states: metrics.rule_states,
            attack_states: metrics.attack_states,
            board_states: metrics.board_states,
            generated_moves: metrics.generated_moves.get(),
            board_layouts: metrics.board_layouts,
        }
    }
}

/// An actual repetition in the played prefix. Ply zero is the initial setup.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Revisit {
    pub first_seen_at: usize,
    pub after: usize,
    pub reason: RevisitReason,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RevisitReason {
    Exhausted(Resource),
    /// Positive balances favor the defender.
    PassBalance(i128),
    KoBalance(i128),
    BalancedKo,
    NoPassOrThreat,
    BothExhausted,
}

pub struct Continuation {
    pub revisits: Vec<Revisit>,
    pub board: Board,
    pub targets: Vec<Point>,
    pub turn: Color,
    pub legal_moves: Vec<Option<Point>>,
    pub report: Option<Report>,
}

#[cfg(target_arch = "wasm32")]
pub(super) type InitialValueObserver = dyn Fn(Option<Point>, Value);

pub struct Game {
    grid: engine::Grid,
    root: engine::Config,
    size: u8,
    origin: Point,
    width: u8,
    defender: Color,
    eye_order: bool,
    similar_order: Option<bool>,
    threat_order: bool,
    #[cfg(target_arch = "wasm32")]
    initial_value_observer: Option<Box<InitialValueObserver>>,
}

#[derive(Clone, Copy)]
enum SearchMode {
    BreadthFirst,
    SharedProof,
    OnDemand,
    CollectBoardOrder,
    CollectMoveTargets,
    CollectMoveValues,
}

impl Game {
    pub fn new(
        board: &Board,
        to_play: Color,
        targets: &[Point],
        points: &[Point],
    ) -> Result<Self, &'static str> {
        let &first = targets.first().ok_or("spec requires at least one target")?;
        let defender = board
            .cell(first)
            .flatten()
            .ok_or("target is on an empty or invalid point")?
            .color;
        if points.iter().any(|&point| !board.in_bounds(point)) {
            return Err("move point is outside the board");
        }
        if targets.iter().any(|&target| {
            board
                .cell(target)
                .flatten()
                .is_none_or(|stone| stone.color != defender)
        }) {
            return Err("targets must be stones of the same color");
        }
        let stones: Vec<_> = (0..board.size)
            .flat_map(|y| (0..board.size).map(move |x| Point::new(x, y)))
            .filter_map(|point| {
                board
                    .cell(point)
                    .flatten()
                    .map(|stone| (point, stone.color))
            })
            .collect();
        // Trim only empty space outside the move domain. Preserve every stone,
        // every legal move point, and the neighbors of both on the original board.
        let last = board.size - 1;
        let bounds = stones
            .iter()
            .map(|&(p, _)| p)
            .chain(points.iter().copied())
            .fold(
                (first.x, first.y, first.x, first.y),
                |(x0, y0, x1, y1), p| (x0.min(p.x), y0.min(p.y), x1.max(p.x), y1.max(p.y)),
            );
        let origin = Point::new(bounds.0.saturating_sub(1), bounds.1.saturating_sub(1));
        let width = (bounds.2 + 1).min(last) - origin.x + 1;
        let height = (bounds.3 + 1).min(last) - origin.y + 1;
        if usize::from(width) * usize::from(height) > 128 {
            return Err(
                "spec solver supports up to 128 intersections after trimming empty margins",
            );
        }
        let bit = |p: Point| -> u128 {
            1 << (usize::from(p.y - origin.y) * usize::from(width) + usize::from(p.x - origin.x))
        };
        let region = points.iter().fold(0, |region, &p| region | bit(p));
        let mut goals = 0;
        for &target in targets {
            let mask = bit(target);
            if goals & mask != 0 {
                return Err("target is repeated");
            }
            goals |= mask;
        }
        let mut packed = [0; 2];
        for (point, color) in stones {
            packed[usize::from(color == defender)] |= bit(point);
        }
        let board_bits = engine::Board(packed);
        let mut grid = engine::Grid::new(width.into(), height.into(), region)?;
        grid.validate(board_bits, goals)?;
        grid.anchor_walls(board_bits, goals);
        let turn = if to_play == defender {
            engine::Side::Defense
        } else {
            engine::Side::Attack
        };
        let root = engine::Config {
            board: board_bits,
            turn,
            ban: None,
            goals,
        };
        Ok(Self {
            grid,
            root,
            size: board.size,
            origin,
            width,
            defender,
            eye_order: false,
            similar_order: None,
            threat_order: false,
            #[cfg(target_arch = "wasm32")]
            initial_value_observer: None,
        })
    }

    /// Color of the stones whose survival is being evaluated.
    pub fn defender(&self) -> Color {
        self.defender
    }

    /// Add an eye-potential adjustment to ordinary candidate ordering.
    pub fn with_eye_order(mut self) -> Self {
        self.eye_order = true;
        self
    }

    /// Use nearby evaluated positions as ordering hints for ordinary moves.
    pub fn with_similar_order(mut self) -> Self {
        self.similar_order = Some(true);
        self
    }

    /// Disable similar-board ordering, including the default in initial-value searches.
    pub fn without_similar_order(mut self) -> Self {
        self.similar_order = Some(false);
        self
    }

    /// Read legal plays at points where an extra opposing move would end the game.
    pub fn with_threat_order(mut self) -> Self {
        self.threat_order = true;
        self
    }

    /// Observe exact first-move values as they are determined in the browser.
    #[cfg(target_arch = "wasm32")]
    pub fn on_initial_value(mut self, notify: impl Fn(Option<Point>, Value) + 'static) -> Self {
        self.initial_value_observer = Some(Box::new(notify));
        self
    }

    fn new_search(&self, work: u64) -> engine::Search<'_> {
        let search = engine::Search::new(self.grid.clone(), work, true);
        #[cfg(target_arch = "wasm32")]
        {
            let mut search = search;
            search.initial_value_observer = self
                .initial_value_observer
                .as_deref()
                .map(|notify| (self.origin, self.width, notify));
            search
        }
        #[cfg(not(target_arch = "wasm32"))]
        search
    }

    fn engine_moves(&self, prefix: &[Option<Point>]) -> Result<Vec<engine::Move>, &'static str> {
        prefix
            .iter()
            .map(|point| match point {
                None => Ok(engine::Move::Pass),
                Some(p)
                    if p.x >= self.origin.x
                        && p.x - self.origin.x < self.width
                        && p.y >= self.origin.y
                        && p.y < self.size =>
                {
                    let q = usize::from(p.y - self.origin.y) * usize::from(self.width)
                        + usize::from(p.x - self.origin.x);
                    self.grid
                        .contains_move_point(q)
                        .then_some(engine::Move::Play(q))
                        .ok_or("illegal continuation move")
                }
                Some(_) => Err("illegal continuation move"),
            })
            .collect()
    }

    /// Practice only. Find the fastest forced win among the supplied optimal
    /// replies. The outer None indicates the work budget was insufficient.
    pub fn shortest_win_after(
        &self,
        prefix: &[Option<Point>],
        replies: &[Option<Point>],
        work: u64,
    ) -> Result<Option<(Option<Point>, usize)>, &'static str> {
        if work == 0 || work > MAX_WORK || replies.is_empty() {
            return Err("unsupported practice settings");
        }
        let mut search = self.new_search(work);
        let result = search.shortest_win(
            self.root,
            &self.engine_moves(prefix)?,
            &self.engine_moves(replies)?,
        )?;
        Ok(result.map(|(movement, distance)| (self.movement(movement), distance)))
    }

    /// Preview or solve after replaying moves under the original problem's rules.
    pub fn continue_after(
        &self,
        prefix: &[Option<Point>],
        work: u64,
        output: Option<OutputMode>,
    ) -> Result<Continuation, &'static str> {
        if work == 0 || work > MAX_WORK {
            return Err("unsupported continuation settings");
        }
        let moves = self.engine_moves(prefix)?;
        let run = || {
            let mut search = self.new_search(work);
            search.configure_on_demand();
            search.configure_order(Some(MoveRanker::bundled()), DEFAULT_CNN_MIN_CANDIDATES, 0);
            search.configure_shared_proof(
                Some(MoveRanker::bundled_proof_cost()),
                DEFAULT_CNN_MIN_CANDIDATES,
            );
            if self
                .similar_order
                .unwrap_or(output == Some(OutputMode::InitialValues))
            {
                search.enable_similar_order();
            }
            let mut revisits = Vec::new();
            let (position, legal, result) =
                search.continuation_with_revisits(self.root, &moves, output, &mut revisits)?;
            Ok(Continuation {
                revisits,
                board: self.restore(position.board),
                targets: engine::points(position.goals)
                    .map(|q| self.point(q))
                    .collect(),
                turn: match position.turn {
                    engine::Side::Defense => self.defender,
                    engine::Side::Attack => self.defender.opponent(),
                },
                legal_moves: legal.into_iter().map(|m| self.movement(m)).collect(),
                report: result
                    .map(|output| self.report(&search, output))
                    .transpose()?,
            })
        };
        #[cfg(target_arch = "wasm32")]
        return run();
        #[cfg(not(target_arch = "wasm32"))]
        std::thread::scope(|scope| {
            std::thread::Builder::new()
                .stack_size(32 * 1024 * 1024)
                .spawn_scoped(scope, run)
                .map_err(|_| "could not start spec solver")?
                .join()
                .map_err(|_| "spec solver panicked")?
        })
    }

    pub fn solve(&self, work: u64, output: OutputMode) -> Result<Report, &'static str> {
        self.solve_with_order(
            work,
            output,
            Some(MoveRanker::bundled()),
            DEFAULT_CNN_MIN_CANDIDATES,
            0,
        )
        .map(|(report, _)| report)
    }

    /// CNN scores are used only for move ordering. Collects cutoff comparisons when requested.
    pub fn solve_with_order(
        &self,
        work: u64,
        output: OutputMode,
        model: Option<&MoveRanker>,
        minimum: usize,
        sample_limit: usize,
    ) -> Result<(Report, OrderExamples), &'static str> {
        let mode = match output {
            OutputMode::Value if sample_limit != 0 => SearchMode::BreadthFirst,
            _ => SearchMode::OnDemand,
        };
        self.solve_configured(work, output, model, minimum, sample_limit, mode)
    }

    /// Use the full graph before comparing history-dependent values.
    pub fn solve_breadth_first(
        &self,
        work: u64,
        model: Option<&MoveRanker>,
        minimum: usize,
    ) -> Result<Report, &'static str> {
        self.solve_configured(
            work,
            OutputMode::Value,
            model,
            minimum,
            0,
            SearchMode::BreadthFirst,
        )
        .map(|(report, _)| report)
    }

    /// Interleave finite proofs and exact value search on the same board graph.
    pub fn solve_with_shared_proof(
        &self,
        work: u64,
        proof_model: Option<&MoveRanker>,
        minimum: usize,
    ) -> Result<Report, &'static str> {
        self.solve_configured(
            work,
            OutputMode::Value,
            proof_model,
            minimum,
            0,
            SearchMode::SharedProof,
        )
        .map(|(report, _)| report)
    }

    /// Collect whole-board comparisons from completed branches and independent probes.
    pub fn collect_board_order(
        &self,
        work: u64,
        model: Option<&MoveRanker>,
        minimum: usize,
    ) -> Result<(Report, OrderExamples), &'static str> {
        self.solve_configured(
            work,
            OutputMode::Value,
            model,
            minimum,
            0,
            SearchMode::CollectBoardOrder,
        )
    }

    pub fn collect_move_targets(
        &self,
        work: u64,
        model: Option<&MoveRanker>,
        minimum: usize,
    ) -> Result<(Report, OrderExamples), &'static str> {
        self.solve_configured(
            work,
            OutputMode::Value,
            model,
            minimum,
            0,
            SearchMode::CollectMoveTargets,
        )
    }

    pub fn collect_move_values(
        &self,
        work: u64,
        model: Option<&MoveRanker>,
        minimum: usize,
    ) -> Result<(Report, OrderExamples), &'static str> {
        self.solve_configured(
            work,
            OutputMode::Value,
            model,
            minimum,
            0,
            SearchMode::CollectMoveValues,
        )
    }

    fn solve_configured(
        &self,
        work: u64,
        output_mode: OutputMode,
        model: Option<&MoveRanker>,
        minimum: usize,
        sample_limit: usize,
        mode: SearchMode,
    ) -> Result<(Report, OrderExamples), &'static str> {
        if work == 0 || work > MAX_WORK {
            return Err("invalid work limit");
        }
        #[cfg(target_arch = "wasm32")]
        return self.solve_inner(work, output_mode, model, minimum, sample_limit, mode);
        #[cfg(not(target_arch = "wasm32"))]
        std::thread::scope(|scope| {
            std::thread::Builder::new()
                .stack_size(32 * 1024 * 1024)
                .spawn_scoped(scope, || {
                    self.solve_inner(work, output_mode, model, minimum, sample_limit, mode)
                })
                .map_err(|_| "could not start spec solver")?
                .join()
                .map_err(|_| "spec solver panicked")?
        })
    }

    /// Experimental value-only search for a strategy reaching a board terminal.
    pub fn prove_board_terminal(
        &self,
        work: u64,
        model: Option<&MoveRanker>,
        minimum: usize,
    ) -> Result<Report, &'static str> {
        if work == 0 || work > MAX_WORK {
            return Err("invalid work limit");
        }
        let mut search = self.new_search(work);
        search.configure_order(model, minimum, 0);
        let solution = match search.prove_board_terminal(self.root) {
            Ok(Some(value)) => Some(Solution {
                value,
                initial: Vec::new(),
                initial_complete: false,
                line: None,
            }),
            Ok(None) | Err("work limit reached") => None,
            Err(error) => return Err(error),
        };
        Ok(Report::from_search(&search, solution, Vec::new()))
    }

    /// Collect candidate comparisons using a fresh proof search per move.
    pub fn collect_proof_costs(&self, work: u64) -> Result<OrderExamples, &'static str> {
        if work == 0 || work > MAX_WORK {
            return Err("invalid work limit");
        }
        let mut search = self.new_search(work);
        search.configure_order(None, DEFAULT_CNN_MIN_CANDIDATES, 512);
        search.collect_proof_costs(self.root, work);
        Ok(search.take_order_examples())
    }

    fn point(&self, index: usize) -> Point {
        let width = usize::from(self.width);
        Point::new(
            self.origin.x + (index % width) as u8,
            self.origin.y + (index / width) as u8,
        )
    }

    fn movement(&self, m: engine::Move) -> Option<Point> {
        match m {
            engine::Move::Pass => None,
            engine::Move::Play(q) => Some(self.point(q)),
        }
    }

    fn restore(&self, packed: engine::Board) -> Board {
        let mut board = Board::new(self.size);
        for (stones, color) in packed
            .0
            .into_iter()
            .zip([self.defender.opponent(), self.defender])
        {
            for q in engine::points(stones) {
                board.set(
                    self.point(q),
                    Some(Stone {
                        color,
                        fixed: false,
                    }),
                );
            }
        }
        board
    }

    fn solve_inner(
        &self,
        work: u64,
        output_mode: OutputMode,
        model: Option<&MoveRanker>,
        minimum: usize,
        sample_limit: usize,
        mode: SearchMode,
    ) -> Result<(Report, OrderExamples), &'static str> {
        let mut search =
            self.configured_search(work, output_mode, model, minimum, sample_limit, mode)?;
        let output = search.solve(self.root, output_mode);
        Ok((self.report(&search, output)?, search.take_order_examples()))
    }

    fn configured_search<'a>(
        &'a self,
        work: u64,
        output_mode: OutputMode,
        model: Option<&'a MoveRanker>,
        minimum: usize,
        sample_limit: usize,
        mode: SearchMode,
    ) -> Result<engine::Search<'a>, &'static str> {
        let mut search = self.new_search(work);
        let order_model = match mode {
            SearchMode::BreadthFirst => model,
            SearchMode::SharedProof => {
                search.configure_shared_proof(model, minimum);
                model.map(|_| MoveRanker::bundled())
            }
            SearchMode::OnDemand
            | SearchMode::CollectBoardOrder
            | SearchMode::CollectMoveTargets
            | SearchMode::CollectMoveValues => {
                search.configure_on_demand();
                if model.is_some() {
                    search.configure_shared_proof(Some(MoveRanker::bundled_proof_cost()), minimum);
                }
                model
            }
        };
        if self.eye_order {
            search.enable_eye_order(
                [usize::from(self.origin.x), usize::from(self.origin.y)],
                usize::from(self.size),
            );
        }
        let default_similar_order = matches!(mode, SearchMode::OnDemand)
            && output_mode == OutputMode::InitialValues
            && order_model.is_some();
        if self.similar_order.unwrap_or(default_similar_order) {
            search.enable_similar_order();
        }
        search.threat_order = self.threat_order;
        search.configure_order(order_model, minimum, sample_limit);
        if matches!(mode, SearchMode::CollectBoardOrder) {
            search.enable_board_examples();
        }
        if matches!(
            mode,
            SearchMode::CollectMoveTargets | SearchMode::CollectMoveValues
        ) {
            search.enable_move_targets(self.root, matches!(mode, SearchMode::CollectMoveValues))?;
        }
        Ok(search)
    }

    fn report(
        &self,
        search: &engine::Search<'_>,
        output: Result<engine::Output, &'static str>,
    ) -> Result<Report, &'static str> {
        let solution = match output {
            Ok(output) => Some(Solution {
                value: output.value,
                initial_complete: output.initial.is_some(),
                initial: output
                    .initial
                    .unwrap_or_default()
                    .into_iter()
                    .map(|(m, v)| (self.movement(m), v))
                    .collect(),
                line: output.line.map(|line| Line {
                    steps: line
                        .steps
                        .into_iter()
                        .map(|step| Step {
                            point: self.movement(step.movement),
                            paid_ko: step.paid_ko,
                            board: self.restore(step.board),
                            targets: engine::points(step.goals).map(|q| self.point(q)).collect(),
                        })
                        .collect(),
                    deactivations: line
                        .deactivations
                        .into_iter()
                        .map(|(ply, pass)| (ply, if pass { Resource::Pass } else { Resource::Ko }))
                        .collect(),
                    end: match line.end {
                        engine::Ending::Board(_) => End::Board,
                        engine::Ending::Cycle(_, first_seen_at, difference) => End::Revisit {
                            first_seen_at,
                            difference,
                        },
                    },
                }),
            }),
            Err("work limit reached") => None,
            Err(error) => return Err(error),
        };
        let initial_progress = if solution
            .as_ref()
            .is_none_or(|solution| !solution.initial_complete)
        {
            search
                .initial_progress
                .iter()
                .map(|&(m, v)| (self.movement(m), v))
                .collect()
        } else {
            Vec::new()
        };
        Ok(Report::from_search(search, solution, initial_progress))
    }
}

#[cfg(test)]
mod pruning_checks;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn practice_prefers_a_shorter_forced_win_and_respects_the_reply_set() {
        let mut board = Board::new(9);
        let mut area = Vec::new();
        for x in 0..=4 {
            for y in 0..=4 {
                let point = Point::new(x, y);
                let color = if x == 4 || y == 4 {
                    Color::White
                } else {
                    area.push(point);
                    if !matches!((x, y), (1, 1) | (2, 2) | (1, 3)) {
                        continue;
                    }
                    Color::Black
                };
                board.set(
                    point,
                    Some(Stone {
                        color,
                        fixed: false,
                    }),
                );
            }
        }
        let game = Game::new(&board, Color::Black, &[Point::new(1, 1)], &area).unwrap();
        let prefix = [Some(Point::new(1, 2))];
        let slow = Some(Point::new(0, 0));
        let fast = Some(Point::new(2, 0));
        let solve =
            |replies: &[Option<Point>]| game.shortest_win_after(&prefix, replies, 100_000).unwrap();
        assert_eq!(solve(&[slow]), Some((slow, 9)));
        assert_eq!(solve(&[slow, fast]), Some((fast, 5)));
        assert_eq!(game.shortest_win_after(&prefix, &[fast], 10).unwrap(), None);
    }

    #[test]
    fn forced_line_preserves_ko_history_and_charges_all_positions() {
        let game = small_ko();
        let line = game.forced_line(1000).unwrap().unwrap();
        assert!(matches!(line.value, Value::Ko(_)));
        assert_eq!(line.score, 2);
        assert_eq!(
            line.steps
                .iter()
                .map(|s| s.play.unwrap().to_sgf())
                .collect::<Vec<_>>(),
            ["ba", "ca", "ba", "ca"]
        );
        assert!(line.stop_moves.is_empty());
        assert!(game.forced_line(line.work - 1).unwrap().is_none());
        assert!(game.forced_line(line.work).unwrap().is_some());
    }

    #[test]
    fn wrong_move_keeps_its_history_and_swaps_the_counted_side() {
        let game = small_ko();
        let result = game.score_puzzle(1000, true).unwrap().unwrap();
        assert_eq!(result.score, 2);
        assert_eq!(result.refutations.len(), 1);
        let r = &result.refutations[0];
        assert_eq!(r.mistake.to_sgf(), "ca");
        assert_eq!(r.value, Value::Alive);
        assert_eq!(r.replies.len(), 4);
        assert_eq!(r.score, 1);
        assert_eq!(r.steps[0].play.unwrap().to_sgf(), "ba");
        assert!(game.score_puzzle(result.work - 1, true).unwrap().is_none());
        assert!(game.forced_line(result.work - 1).unwrap().is_some());
    }

    pub(super) fn small_ko() -> Game {
        let point = |s: &str| Point::new(s.as_bytes()[0] - b'a', s.as_bytes()[1] - b'a');
        let mut board = Board::new(4);
        for (color, names) in [
            (Color::Black, "aa bb ac bc bd"),
            (Color::White, "da cb db cc cd"),
        ] {
            for name in names.split_whitespace() {
                board.set(
                    point(name),
                    Some(Stone {
                        color,
                        fixed: false,
                    }),
                );
            }
        }
        let region = "aa ab ac ad ba bb bc bd ca"
            .split_whitespace()
            .map(point)
            .collect::<Vec<_>>();
        Game::new(&board, Color::White, &[point("bb")], &region).unwrap()
    }

    #[test]
    fn interrupted_initial_search_only_reports_exact_moves() {
        let game = small_ko();
        let solve = |budget| game.solve(budget, OutputMode::InitialValues).unwrap();
        let full = solve(100_000);
        let work = full.rule_states + full.attack_states + full.board_states;
        let expected = full.solution.unwrap();
        assert!(expected.initial_complete);

        let mut saw_partial = false;
        for budget in (1..work).step_by((work / 16).max(1) as usize) {
            let report = solve(budget);
            if let Some(solution) = report.solution {
                assert_eq!(solution.value, expected.value);
                assert!(!solution.initial_complete);
            }
            let progress = report.initial_progress;
            saw_partial |= !progress.is_empty();
            for (i, &(point, value)) in progress.iter().enumerate() {
                assert!(expected.initial.contains(&(point, value)));
                assert!(!progress[..i].iter().any(|&(other, _)| other == point));
            }
        }
        assert!(saw_partial);
    }

    #[test]
    fn only_played_revisits_are_reported_even_when_solving_all_replies() {
        let game = small_ko();
        let play = |moves: &[Option<Point>], mode| {
            game.continue_after(moves, 100_000, mode).unwrap().revisits
        };
        let full = Some(OutputMode::InitialValues);
        let ba = Some(Point::new(1, 0));
        let ca = Some(Point::new(2, 0));
        assert!(play(&[], full).is_empty());
        assert!(play(&[ba, ca, ba], full).is_empty());
        let pass = Revisit {
            first_seen_at: 0,
            after: 2,
            reason: RevisitReason::Exhausted(Resource::Pass),
        };
        let threats = Revisit {
            first_seen_at: 2,
            after: 4,
            reason: RevisitReason::Exhausted(Resource::Ko),
        };
        let life = Revisit {
            first_seen_at: 4,
            after: 6,
            reason: RevisitReason::BothExhausted,
        };
        let ko = Revisit {
            first_seen_at: 2,
            after: 4,
            reason: RevisitReason::BalancedKo,
        };
        for mode in [None, full] {
            assert_eq!(play(&[None; 2], mode), [pass]);
            assert_eq!(play(&[None; 4], mode), [pass, threats]);
            assert_eq!(play(&[None; 6], mode), [pass, threats, life]);
            assert_eq!(play(&[ba, ca, ba, ca], mode), [ko]);
            assert_eq!(
                play(&[None, None, ba, ca, ba, ca], mode),
                [
                    pass,
                    Revisit {
                        first_seen_at: 4,
                        after: 6,
                        ..ko
                    }
                ]
            );
        }
    }

    #[test]
    fn replayed_ko_keeps_bans_resources_and_revisits_for_all_replies() {
        let game = small_ko();
        let ba = Some(Point::new(1, 0));
        let ca = Some(Point::new(2, 0));
        let analyse = |prefix: &[Option<Point>]| {
            let branch = game
                .continue_after(prefix, 100_000, Some(OutputMode::InitialValues))
                .unwrap();
            let report = branch.report.unwrap();
            let result = report.solution.unwrap();
            assert!(result.initial_complete);
            assert_eq!(
                result.initial.iter().map(|&(m, _)| m).collect::<Vec<_>>(),
                branch.legal_moves
            );
            if !branch.legal_moves.is_empty() {
                assert!(report.board_states > 0);
            }
            for &(movement, value) in &result.initial {
                let mut next = prefix.to_vec();
                next.push(movement);
                let reply = game
                    .continue_after(&next, 100_000, Some(OutputMode::Value))
                    .unwrap();
                assert_eq!(reply.report.unwrap().solution.unwrap().value, value);
            }
            result
        };

        analyse(&[]);
        analyse(&[ba]);
        let active = analyse(&[ba, ca]);
        assert_eq!(active.value.to_string(), "Ko(0,1/2,0,1/4)");
        assert_eq!(
            active.initial,
            vec![(ba, active.value), (None, Value::Alive)]
        );
        let paid = analyse(&[ba, ca, ba]);
        assert_eq!(paid.value, active.value);
        assert!(paid.initial.contains(&(ca, active.value)));
        let end = analyse(&[ba, ca, ba, ca]);
        assert_eq!(end.value, active.value);
        assert!(end.initial.is_empty());

        // The same stones, turn and ban have different futures in each phase.
        let frozen = analyse(&[None, None, ba, ca]);
        assert_eq!(frozen.value.to_string(), "Ko(-1/2,1/2,-1/4,1/4)");
        let no_ko = analyse(&[None, None, None, None, ba, ca]);
        assert_eq!(no_ko.initial, vec![(None, Value::Alive)]);
    }

    #[test]
    fn a_ko_continuation_preserves_the_value_of_its_full_move_history() {
        let game = small_ko();
        let root = game
            .solve_with_order(
                100_000,
                OutputMode::InitialValues,
                Some(MoveRanker::bundled()),
                DEFAULT_CNN_MIN_CANDIDATES,
                0,
            )
            .unwrap()
            .0
            .solution
            .unwrap();
        assert!(root.initial_complete);
        assert!(matches!(root.value, Value::Ko(_)));
        for (movement, expected) in root.initial {
            let branch = game
                .continue_after(&[movement], 100_000, Some(OutputMode::ValueLine))
                .unwrap();
            assert_eq!(branch.turn, Color::Black);
            let solution = branch.report.unwrap().solution.unwrap();
            assert_eq!(solution.value, expected);
            assert!(solution.line.is_some());
        }
    }

    #[test]
    fn detail_budget_can_expire_after_the_value_is_known() {
        let mut board = Board::new(3);
        let target = Point::new(0, 0);
        board.set(
            target,
            Some(Stone {
                color: Color::White,
                fixed: false,
            }),
        );
        board.set(
            Point::new(1, 0),
            Some(Stone {
                color: Color::Black,
                fixed: false,
            }),
        );
        let game = Game::new(&board, Color::Black, &[target], &[Point::new(0, 1)]).unwrap();
        let value_only = game.solve(1_000, OutputMode::Value).unwrap();
        let work = value_only.rule_states + value_only.attack_states + value_only.board_states;

        let solve = |budget, output| game.solve(budget, output).unwrap().solution.unwrap();
        let solution = solve(work, OutputMode::InitialValues);
        assert_eq!(solution.value, Value::Dead);
        assert!(!solution.initial_complete);
        let solution = solve(1_000, OutputMode::InitialValues);
        assert!(solution.initial_complete);
        assert!(solution
            .initial
            .contains(&(Some(Point::new(0, 1)), Value::Dead)));
        assert!(solution.initial.iter().any(|(point, _)| point.is_none()));
        assert!(solution.line.is_none());

        let solution = solve(work, OutputMode::ValueLine);
        assert_eq!(solution.value, Value::Dead);
        assert!(solution.line.is_none());
        let solution = solve(1_000, OutputMode::ValueLine);
        assert!(solution.initial.is_empty());
        let line = solution.line.unwrap();
        assert_eq!(line.steps[0].point, Some(Point::new(0, 1)));
        assert_eq!(line.end, End::Board);
    }

    #[test]
    fn trims_a_corner_without_changing_its_capture_or_coordinates() {
        let mut board = Board::new(19);
        let target = Point::new(18, 18);
        let capture = Point::new(17, 18);
        board.set(
            target,
            Some(Stone {
                color: Color::White,
                fixed: true,
            }),
        );
        board.set(
            Point::new(18, 17),
            Some(Stone {
                color: Color::Black,
                fixed: false,
            }),
        );
        let game = Game::new(&board, Color::Black, &[target], &[capture]).unwrap();
        let solved = game
            .solve(100, OutputMode::ValueLine)
            .unwrap()
            .solution
            .unwrap();
        assert_eq!(solved.value, Value::Dead);
        let line = solved.line.unwrap();
        assert_eq!(line.steps[0].point, Some(capture));
        assert_eq!(line.steps[0].board.size, 19);
        assert_eq!(line.steps[0].board.cell(target), Some(None));
        assert!(line.steps[0].targets.is_empty());
    }

    #[test]
    fn accepts_multiple_chains_and_one_unconditional_target_is_enough() {
        let mut board = Board::new(4);
        let stone = Some(Stone {
            color: Color::White,
            fixed: false,
        });
        let first = Point::new(0, 0);
        let second = Point::new(2, 3);
        board.set(first, stone);
        board.set(second, stone);
        let game = Game::new(&board, Color::Black, &[first, second], &[]).unwrap();
        assert_eq!(
            game.solve(50, OutputMode::Value)
                .unwrap()
                .solution
                .unwrap()
                .value,
            Value::Alive
        );
        board.set(Point::new(1, 0), stone);
        assert!(Game::new(&board, Color::Black, &[first, Point::new(1, 0)], &[]).is_err());
    }
}
