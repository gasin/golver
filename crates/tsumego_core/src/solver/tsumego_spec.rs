//! First-revisit adjudication and exact resource evaluation from tsumego-spec.
use super::spec_engine as engine;
use crate::{Board, Color, Point, Stone};

pub use engine::{MoveRanker, OrderExamples, Rat, Value, DEFAULT_CNN_MIN_CANDIDATES, MAX_WORK};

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
    /// Exact values of all legal initial moves, if determined within the trace budget.
    pub initial: Vec<(Option<Point>, Value)>,
    /// Present when requested and the full line was determined within budget.
    pub line: Option<Line>,
}

pub struct Report {
    /// None indicates budget exhaustion before determining the value.
    pub solution: Option<Solution>,
    pub rule_states: u64,
    pub attack_states: u64,
    pub board_states: u64,
}

pub struct Game {
    grid: engine::Grid,
    root: engine::Config,
    size: u8,
    origin: Point,
    width: u8,
    defender: Color,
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
        let grid = engine::Grid::new(width.into(), height.into(), region)?;
        grid.validate(board_bits, goals)?;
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
        })
    }

    pub fn solve(&self, work: u64, trace: bool) -> Result<Report, &'static str> {
        self.solve_with_order(work, trace, None, DEFAULT_CNN_MIN_CANDIDATES, 0)
            .map(|(report, _)| report)
    }

    /// CNN scores are used only for move ordering. Collects cutoff comparisons when requested.
    pub fn solve_with_order(
        &self,
        work: u64,
        trace: bool,
        model: Option<&MoveRanker>,
        minimum: usize,
        sample_limit: usize,
    ) -> Result<(Report, OrderExamples), &'static str> {
        if work == 0 || work > MAX_WORK {
            return Err("invalid work limit");
        }
        #[cfg(target_arch = "wasm32")]
        return self.solve_inner(work, trace, model, minimum, sample_limit);
        #[cfg(not(target_arch = "wasm32"))]
        std::thread::scope(|scope| {
            std::thread::Builder::new()
                .stack_size(32 * 1024 * 1024)
                .spawn_scoped(scope, || self.solve_inner(work, trace, model, minimum, sample_limit))
                .map_err(|_| "could not start spec solver")?
                .join()
                .map_err(|_| "spec solver panicked")?
        })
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
        trace: bool,
        model: Option<&MoveRanker>,
        minimum: usize,
        sample_limit: usize,
    ) -> Result<(Report, OrderExamples), &'static str> {
        let mut search = engine::Search::new(self.grid.clone(), work, true, true);
        search.configure_order(model, minimum, sample_limit);
        let solution = match search.solve(self.root, trace) {
            Ok(output) => Some(Solution {
                value: output.value,
                initial: output
                    .initial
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
        Ok((
            Report {
                solution,
                rule_states: search.rule_states,
                attack_states: search.attack_states,
                board_states: search.board_states,
            },
            search.take_order_examples(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trace_budget_can_expire_after_the_value_is_known() {
        let mut board = Board::new(3);
        let target = Point::new(0, 0);
        board.set(target, Some(Stone { color: Color::White, fixed: false }));
        board.set(Point::new(1, 0), Some(Stone { color: Color::Black, fixed: false }));
        let game = Game::new(&board, Color::Black, &[target], &[Point::new(0, 1)]).unwrap();
        let value_only = game.solve(1_000, false).unwrap();
        let work = value_only.rule_states + value_only.attack_states + value_only.board_states;

        let report = game.solve(work, true).unwrap();
        let solution = report.solution.expect("the value fits in the same budget");
        assert_eq!(solution.value, Value::Dead);
        assert!(solution.line.is_none());

        let report = game.solve(1_000, true).unwrap();
        assert_eq!(report.solution.unwrap().line.unwrap().steps.len(), 1);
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
        let solved = game.solve(100, true).unwrap().solution.unwrap();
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
            game.solve(50, true).unwrap().solution.unwrap().value,
            Value::Alive
        );
        board.set(Point::new(1, 0), stone);
        assert!(Game::new(&board, Color::Black, &[first, Point::new(1, 0)], &[]).is_err());
    }
}
