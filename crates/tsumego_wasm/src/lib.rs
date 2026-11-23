use serde::Serialize;
use tsumego_core::solver::game_model::{Resources, SolveError};
use tsumego_core::solver::local_game::{LocalGame, DEFAULT_MOVE_BUDGET};
use tsumego_core::{Point, Problem};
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
}

impl Preview {
    fn new(problem: &Problem, points: Option<&[Point]>, result: Option<&'static str>) -> Self {
        let size = problem.board.size;
        let board = (0..size)
            .flat_map(|y| (0..size).map(move |x| Point::new(x, y)))
            .map(|point| {
                problem
                    .board
                    .cell(point)
                    .flatten()
                    .map(|stone| Intersection {
                        color: stone.color.as_str(),
                        fixed: stone.fixed,
                    })
            })
            .collect();
        Self {
            size,
            board,
            target: problem.target.to_sgf(),
            turn: problem.to_play.as_str(),
            move_points: points.map(|points| points.iter().map(|point| point.to_sgf()).collect()),
            sgf: problem_with_move_points_to_sgf(problem, points),
            result,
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
    let result = if calculate {
        let points = points.as_deref().ok_or("着手範囲を指定してください")?;
        let game = LocalGame::new(&problem, points).map_err(|e| e.to_string())?;
        Some(
            match game.solve(Resources::default(), DEFAULT_MOVE_BUDGET) {
                Ok(value) => value.status_name(),
                Err(SolveError::BudgetExceeded) => "Unknown",
                Err(error) => return Err(error.to_string()),
            },
        )
    } else {
        if points
            .iter()
            .flatten()
            .any(|&point| !problem.board.in_bounds(point))
        {
            return Err("着手点が盤の外にあります".into());
        }
        None
    };
    serde_json::to_string(&Preview::new(&problem, points.as_deref(), result))
        .map_err(|e| e.to_string())
}
