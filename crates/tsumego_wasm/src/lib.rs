use serde::Serialize;
use tsumego_core::solver::game_model::{
    self, Game, Move, Resources, SearchLine, SolveError, TraceEnd,
};
use tsumego_core::solver::local_game::{LocalGame, DEFAULT_MOVE_BUDGET};
use tsumego_core::{Board, Point, Problem};
use tsumego_sgf::{parse_sgf_with_move_points, problem_with_move_points_to_sgf};
use wasm_bindgen::prelude::*;

#[derive(Serialize)]
struct Intersection {
    color: &'static str,
    fixed: bool,
}

#[derive(Serialize)]
struct Preview {
    size: u8,
    board: Vec<Option<Intersection>>,
    target: String,
    turn: &'static str,
    move_points: Option<Vec<String>>,
    sgf: String,
    result: Option<&'static str>,
    trace: Option<Trace>,
}

fn board_cells(board: &Board) -> Vec<Option<Intersection>> {
    let size = board.size;
    (0..size)
        .flat_map(|y| (0..size).map(move |x| Point::new(x, y)))
        .map(|point| {
            board.cell(point).flatten().map(|stone| Intersection {
                color: stone.color.as_str(),
                fixed: stone.fixed,
            })
        })
        .collect()
}

#[derive(Serialize)]
struct TraceStep {
    color: &'static str,
    point: Option<String>,
    board: Vec<Option<Intersection>>,
}

#[derive(Serialize)]
struct Trace {
    steps: Vec<TraceStep>,
    reason: &'static str,
    first_seen_at: Option<usize>,
}

impl Trace {
    fn replay(
        game: &LocalGame<'_>,
        problem: &Problem,
        points: &[Point],
        line: SearchLine,
    ) -> Result<Self, String> {
        let root = game.initial_position();
        let mut board = root.board;
        let mut side = root.turn;
        let mut color = problem.to_play;
        let mut steps = Vec::with_capacity(line.moves.len());
        for played in line.moves {
            let point = match played {
                Move::Pass => None,
                Move::Play(index) => {
                    board = game
                        .place(&board, side, index)
                        .ok_or("選ばれた着手を再現できませんでした")?;
                    Some(points[index].to_sgf())
                }
            };
            steps.push(TraceStep {
                color: color.as_str(),
                point,
                board: board_cells(&board),
            });
            side = side.opponent();
            color = color.opponent();
        }
        let (reason, first_seen_at) = match line.end {
            TraceEnd::Board => ("board", None),
            TraceEnd::Repetition { first_seen_at } => ("repetition", Some(first_seen_at)),
            TraceEnd::PassAdjudication => ("passes", None),
        };
        Ok(Self {
            steps,
            reason,
            first_seen_at,
        })
    }
}

impl Preview {
    fn new(
        problem: &Problem,
        points: Option<&[Point]>,
        result: Option<&'static str>,
        trace: Option<Trace>,
    ) -> Self {
        Self {
            size: problem.board.size,
            board: board_cells(&problem.board),
            target: problem.target.to_sgf(),
            turn: problem.to_play.as_str(),
            move_points: points.map(|points| points.iter().map(|point| point.to_sgf()).collect()),
            sgf: problem_with_move_points_to_sgf(problem, points),
            result,
            trace,
        }
    }
}

#[wasm_bindgen]
pub fn preview_sgf(
    sgf: &str,
    move_points: Option<String>,
    calculate: bool,
) -> Result<String, JsValue> {
    compute_preview(sgf, move_points.as_deref(), calculate)
        .map_err(|error| JsValue::from_str(&error))
}

fn compute_preview(
    sgf: &str,
    move_points: Option<&str>,
    calculate: bool,
) -> Result<String, String> {
    let (problem, mut points) = parse_sgf_with_move_points(sgf, 361).map_err(|e| e.to_string())?;
    if let Some(overrides) = move_points {
        let supplied: Vec<[u8; 2]> = serde_json::from_str(overrides).map_err(|e| e.to_string())?;
        points = Some(
            supplied
                .into_iter()
                .map(|[x, y]| Point::new(x, y))
                .collect(),
        );
    }
    let (result, trace) = if calculate {
        let points = points.as_deref().ok_or("着手範囲を指定してください")?;
        let game = LocalGame::new(&problem, points).map_err(|e| e.to_string())?;
        match game_model::solve_with_trace(
            &game,
            &game.initial_position(),
            Resources::default(),
            DEFAULT_MOVE_BUDGET,
        ) {
            Ok(line) => (
                Some(line.value.status_name()),
                Some(Trace::replay(&game, &problem, points, line)?),
            ),
            Err(SolveError::BudgetExceeded) => (Some("Unknown"), None),
            Err(error) => return Err(error.to_string()),
        }
    } else {
        if points
            .iter()
            .flatten()
            .any(|&point| !problem.board.in_bounds(point))
        {
            return Err("着手点が盤の外にあります".into());
        }
        (None, None)
    };
    serde_json::to_string(&Preview::new(&problem, points.as_deref(), result, trace))
        .map_err(|e| e.to_string())
}
