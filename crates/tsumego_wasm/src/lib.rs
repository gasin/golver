use serde::{Deserialize, Serialize};
use tsumego_core::solver::game_model::{
    Game, Move, PassConsumption, Resources, SearchLine, SearchStats, Side, SolveError, TieBreak,
    TraceEnd, Value,
};
use tsumego_core::solver::local_game::LocalGame;
use tsumego_core::{Board, Color, Point, Problem, Stone};
use tsumego_sgf::{parse_sgf_with_move_points, problem_with_move_points_to_sgf};
use wasm_bindgen::prelude::*;

const PREVIEW_MOVE_BUDGET: usize = 1_000_000;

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
    ko: Option<KoClassification>,
    trace: Option<Trace>,
    search_work: Option<SearchWork>,
}

#[derive(Deserialize, Serialize)]
struct KoClassification {
    pass_difference: i64,
    ko_threat_difference: i64,
    passes: Vec<PassStep>,
    ko_threats: Vec<SetupColor>,
}

#[derive(Deserialize, Serialize)]
#[serde(untagged)]
enum PassStep {
    Once(SetupColor),
    Infinite { repeat: [SetupColor; 2] },
}

impl KoClassification {
    fn from_value(value: &Value, defender: Color) -> Option<Self> {
        let Value::Ko {
            entry_resources,
            tie_break,
        } = value
        else {
            return None;
        };
        let color = |side| {
            SetupColor::from(match side {
                Side::Attack => defender.opponent(),
                Side::Defense => defender,
            })
        };
        Some(Self {
            pass_difference: entry_resources.passes,
            ko_threat_difference: entry_resources.ko_threats,
            passes: tie_break
                .passes
                .iter()
                .map(|pass| match *pass {
                    PassConsumption::Once(side) => PassStep::Once(color(side)),
                    PassConsumption::Infinite(side) => PassStep::Infinite {
                        repeat: [color(side), color(side.opponent())],
                    },
                })
                .collect(),
            ko_threats: tie_break.ko_threats.iter().copied().map(color).collect(),
        })
    }
}

#[derive(Deserialize)]
struct PreviewValue {
    target_color: SetupColor,
    result: PreviewOutcome,
    ko: Option<KoClassification>,
}

#[derive(Deserialize)]
enum PreviewOutcome {
    Dead,
    Ko,
    Alive,
}

impl PreviewValue {
    fn into_value(self) -> Result<Value, &'static str> {
        match self.result {
            PreviewOutcome::Dead => Ok(Value::Dead),
            PreviewOutcome::Alive => Ok(Value::Alive),
            PreviewOutcome::Ko => {
                let ko = self.ko.ok_or("Missing ko classification")?;
                let side = |color| {
                    if color == self.target_color {
                        Side::Defense
                    } else {
                        Side::Attack
                    }
                };
                let passes = ko
                    .passes
                    .into_iter()
                    .map(|pass| match pass {
                        PassStep::Once(color) => Ok(PassConsumption::Once(side(color))),
                        PassStep::Infinite {
                            repeat: [first, second],
                        } if first != second => Ok(PassConsumption::Infinite(side(first))),
                        PassStep::Infinite { .. } => Err("An infinite pass must alternate colors"),
                    })
                    .collect::<Result<_, _>>()?;
                Ok(Value::Ko {
                    entry_resources: Resources {
                        passes: ko.pass_difference,
                        ko_threats: ko.ko_threat_difference,
                    },
                    tie_break: TieBreak {
                        passes,
                        ko_threats: ko.ko_threats.into_iter().map(side).collect(),
                    },
                })
            }
        }
    }
}

#[derive(Serialize)]
struct SearchWork {
    evaluations: usize,
    normal: usize,
    pass_adjudication: usize,
    limit: usize,
}

impl From<SearchStats> for SearchWork {
    fn from(stats: SearchStats) -> Self {
        Self {
            evaluations: stats.total_moves(),
            normal: stats.normal_moves,
            pass_adjudication: stats.pass_adjudication_moves,
            limit: PREVIEW_MOVE_BUDGET,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
enum SetupColor {
    B,
    W,
}

impl From<Color> for SetupColor {
    fn from(color: Color) -> Self {
        match color {
            Color::Black => Self::B,
            Color::White => Self::W,
        }
    }
}

impl From<SetupColor> for Color {
    fn from(color: SetupColor) -> Self {
        match color {
            SetupColor::B => Color::Black,
            SetupColor::W => Color::White,
        }
    }
}

#[derive(Deserialize)]
struct SetupStone {
    color: SetupColor,
    fixed: bool,
}

#[derive(Deserialize)]
struct Setup {
    size: u8,
    board: Vec<Option<SetupStone>>,
    target: Option<String>,
    turn: SetupColor,
    move_points: Option<Vec<String>>,
}

fn setup_point(name: &str) -> Result<Point, String> {
    match name.as_bytes() {
        [x @ b'a'..=b's', y @ b'a'..=b's'] => Ok(Point::new(x - b'a', y - b'a')),
        _ => Err(format!("交点の指定が無効です ({name})")),
    }
}

fn compute_setup(input: &str, calculate: bool) -> Result<String, String> {
    let setup: Setup = serde_json::from_str(input).map_err(|e| e.to_string())?;
    let width = usize::from(setup.size);
    if !(1..=19).contains(&width) || setup.board.len() != width * width {
        return Err("盤サイズが無効です".into());
    }
    let target = setup_point(
        setup
            .target
            .as_deref()
            .ok_or("対象の石を指定してください")?,
    )?;
    let mut board = Board::new(setup.size);
    for (index, stone) in setup.board.into_iter().enumerate() {
        if let Some(stone) = stone {
            let point = Point::new((index % width) as u8, (index / width) as u8);
            board.set(
                point,
                Some(Stone {
                    color: stone.color.into(),
                    fixed: stone.fixed,
                }),
            );
        }
    }
    let points = setup
        .move_points
        .map(|points| {
            points
                .iter()
                .map(|name| setup_point(name))
                .collect::<Result<Vec<_>, _>>()
        })
        .transpose()?;
    let problem = Problem {
        board,
        to_play: setup.turn.into(),
        target,
        max_region_points: 361,
    };
    if !calculate {
        LocalGame::new(&problem, points.as_deref().unwrap_or_default())
            .map_err(|e| e.to_string())?;
    }
    evaluate_preview(&problem, points.as_deref(), calculate)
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
    infinite_passes: Vec<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    first_ko_or_pass: Option<usize>,
}

fn creates_ko(
    game: &LocalGame<'_>,
    points: &[Point],
    before: &Board,
    after: &Board,
    next_side: Side,
) -> bool {
    let mut captured = points.iter().enumerate().filter(|&(_, &point)| {
        before.cell(point).flatten().is_some() && after.cell(point) == Some(None)
    });
    let Some((index, _)) = captured.next() else {
        return false;
    };
    captured.next().is_none() && game.place(after, next_side, index).as_ref() == Some(before)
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
        let find_scene = matches!(line.value, Value::Ko { .. });
        let mut first_ko_or_pass = None;
        for played in line.moves {
            let point = match played {
                Move::Pass => {
                    if find_scene {
                        first_ko_or_pass.get_or_insert(steps.len());
                    }
                    None
                }
                Move::Play(index) => {
                    let after = game
                        .place(&board, side, index)
                        .ok_or("選ばれた着手を再現できませんでした")?;
                    if find_scene
                        && first_ko_or_pass.is_none()
                        && creates_ko(game, points, &board, &after, side.opponent())
                    {
                        first_ko_or_pass = Some(steps.len());
                    }
                    board = after;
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
            infinite_passes: line.infinite_passes,
            first_ko_or_pass,
        })
    }
}

impl Preview {
    fn new(
        problem: &Problem,
        points: Option<&[Point]>,
        result: Option<&'static str>,
        ko: Option<KoClassification>,
        trace: Option<Trace>,
        search_work: Option<SearchWork>,
    ) -> Self {
        Self {
            size: problem.board.size,
            board: board_cells(&problem.board),
            target: problem.target.to_sgf(),
            turn: problem.to_play.as_str(),
            move_points: points.map(|points| points.iter().map(|point| point.to_sgf()).collect()),
            sgf: problem_with_move_points_to_sgf(problem, points),
            result,
            ko,
            trace,
            search_work,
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

#[wasm_bindgen]
pub fn preview_setup(input: &str, calculate: bool) -> Result<String, JsValue> {
    compute_setup(input, calculate).map_err(|error| JsValue::from_str(&error))
}

#[wasm_bindgen]
pub fn rank_preview_values(input: &str) -> Result<String, JsValue> {
    let input: Vec<PreviewValue> =
        serde_json::from_str(input).map_err(|error| JsValue::from_str(&error.to_string()))?;
    let mut values = input
        .into_iter()
        .map(PreviewValue::into_value)
        .enumerate()
        .map(|(index, value)| value.map(|value| (index, value)))
        .collect::<Result<Vec<_>, _>>()
        .map_err(JsValue::from_str)?;
    values.sort_by(|left, right| left.1.cmp(&right.1));

    let mut ranks = vec![0; values.len()];
    let mut rank = 0;
    for (previous, current) in values.iter().zip(values.iter().skip(1)) {
        if previous.1 != current.1 {
            rank += 1;
        }
        ranks[current.0] = rank;
    }
    serde_json::to_string(&ranks).map_err(|error| JsValue::from_str(&error.to_string()))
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
    evaluate_preview(&problem, points.as_deref(), calculate)
}

fn evaluate_preview(
    problem: &Problem,
    points: Option<&[Point]>,
    calculate: bool,
) -> Result<String, String> {
    let (result, ko, trace, search_work) = if calculate {
        let points = points.ok_or("着手範囲を指定してください")?;
        let game = LocalGame::new(problem, points).map_err(|e| e.to_string())?;
        let root = game.initial_position();
        let report = game.solve_with_report(Resources::default(), PREVIEW_MOVE_BUDGET);
        let defender = match root.turn {
            Side::Attack => problem.to_play.opponent(),
            Side::Defense => problem.to_play,
        };
        let work = Some(report.stats.into());
        match report.result {
            Ok(line) => (
                Some(line.value.status_name()),
                KoClassification::from_value(&line.value, defender),
                Some(Trace::replay(&game, problem, points, line)?),
                work,
            ),
            Err(SolveError::BudgetExceeded) => (Some("Unknown"), None, None, work),
            Err(error) => return Err(error.to_string()),
        }
    } else {
        if points.is_some_and(|points| points.iter().any(|&point| !problem.board.in_bounds(point)))
        {
            return Err("着手点が盤の外にあります".into());
        }
        (None, None, None, None)
    };
    serde_json::to_string(&Preview::new(
        problem,
        points,
        result,
        ko,
        trace,
        search_work,
    ))
    .map_err(|e| e.to_string())
}
