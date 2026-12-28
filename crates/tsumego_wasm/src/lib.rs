use serde::{Deserialize, Serialize};
use tsumego_core::solver::tsumego_spec::{self, End, OutputMode, Resource, Value};
use tsumego_core::{Board, Color, Point, Problem, Stone};
use tsumego_sgf::{parse_setup, Setup as SgfSetup};
use wasm_bindgen::prelude::*;

#[cfg(target_arch = "wasm32")]
mod memory;

/// Static pages read the release pair from the Wasm they package.
#[wasm_bindgen]
pub fn golver_version() -> String {
    tsumego_core::GOLVER_VERSION.to_owned()
}

#[wasm_bindgen]
pub fn spec_version() -> String {
    tsumego_spec::SPEC_VERSION.to_owned()
}

fn work_budget(explicit: Option<u32>) -> u64 {
    if let Some(work) = explicit {
        return u64::from(work);
    }
    #[cfg(target_arch = "wasm32")]
    if tsumego_spec::wasm_memory_stop_enabled() {
        return tsumego_spec::MAX_WORK;
    }
    tsumego_spec::DEFAULT_MOVE_BUDGET
}

#[derive(Serialize)]
struct Intersection {
    color: &'static str,
    fixed: bool,
}

#[derive(Serialize)]
struct Preview {
    golver_version: &'static str,
    spec_version: &'static str,
    size: u8,
    board: Vec<Option<Intersection>>,
    target: String,
    targets: Vec<String>,
    turn: &'static str,
    move_points: Option<Vec<String>>,
    sgf: String,
    result: Option<&'static str>,
    ko: Option<[String; 5]>,
    initial: Option<Vec<(String, String)>>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    initial_progress: Vec<(String, ValueSummary)>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    revisits: Vec<Revisit>,
    trace: Option<Trace>,
    search_work: Option<SearchWork>,
    #[serde(skip_serializing_if = "Option::is_none")]
    legal_moves: Option<Vec<Option<String>>>,
}

#[derive(Serialize)]
struct ValueSummary {
    result: &'static str,
    ko: Option<[String; 5]>,
}

#[derive(Serialize)]
struct SearchWork {
    evaluations: u64,
    rule_states: u64,
    attack_states: u64,
    board_states: u64,
    generated_moves: u64,
    board_layouts: u64,
    limit: u64,
}

impl SearchWork {
    fn new(report: &tsumego_spec::Report, limit: u64) -> Self {
        Self {
            evaluations: report.rule_states + report.attack_states + report.board_states,
            rule_states: report.rule_states,
            attack_states: report.attack_states,
            board_states: report.board_states,
            generated_moves: report.generated_moves,
            board_layouts: report.board_layouts,
            limit,
        }
    }
}

#[derive(Clone, Copy, Deserialize)]
enum SetupColor {
    B,
    W,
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
    targets: Option<Vec<String>>,
    turn: SetupColor,
    move_points: Option<Vec<String>>,
}

fn setup_point(name: &str) -> Result<Point, String> {
    match name.as_bytes() {
        [x @ b'a'..=b's', y @ b'a'..=b's'] => Ok(Point::new(x - b'a', y - b'a')),
        _ => Err(format!("交点の指定が無効です ({name})")),
    }
}

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(typescript_type = "(progress: string) => void")]
    pub type InitialValueCallback;

    #[wasm_bindgen(method, catch, js_name = call)]
    fn notify(
        this: &InitialValueCallback,
        receiver: &JsValue,
        progress: &str,
    ) -> Result<(), JsValue>;
}

fn observe_initial_values(
    game: tsumego_spec::Game,
    callback: Option<InitialValueCallback>,
) -> tsumego_spec::Game {
    #[cfg(target_arch = "wasm32")]
    if let Some(callback) = callback {
        return game.on_initial_value(move |point, value| {
            if let Ok(progress) = serde_json::to_string(&summarize_initial_value(point, value)) {
                let _ = callback.notify(&JsValue::UNDEFINED, &progress);
            }
        });
    }
    #[cfg(not(target_arch = "wasm32"))]
    let _ = callback;
    game
}

fn compute_setup(
    input: &str,
    output: Option<OutputMode>,
    work: u64,
    callback: Option<InitialValueCallback>,
) -> Result<String, String> {
    let setup = read_setup(input)?;
    evaluate_preview(&setup, output, work, callback)
}

fn read_setup(input: &str) -> Result<SgfSetup, String> {
    let setup: Setup = serde_json::from_str(input).map_err(|e| e.to_string())?;
    let width = usize::from(setup.size);
    if !(1..=19).contains(&width) || setup.board.len() != width * width {
        return Err("盤サイズが無効です".into());
    }
    let names = setup
        .targets
        .unwrap_or_else(|| setup.target.into_iter().collect());
    let targets = names
        .iter()
        .map(|name| setup_point(name))
        .collect::<Result<Vec<_>, _>>()?;
    let &target = targets.first().ok_or("対象の石を指定してください")?;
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
    };
    Ok(SgfSetup {
        problem,
        targets,
        move_points: points,
    })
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
    paid_ko: bool,
    board: Vec<Option<Intersection>>,
    targets: Vec<String>,
}

#[derive(Serialize)]
struct Revisit {
    first_seen_at: usize,
    after: usize,
    reason: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    balance: Option<i128>,
    #[serde(skip_serializing_if = "Option::is_none")]
    ruling: Option<Ruling>,
}

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Ruling {
    Infinite,
    Zero { escaped: bool },
    Finite { attack: u32, defense: u32 },
}

impl From<tsumego_spec::PassLoop> for Ruling {
    fn from(proof: tsumego_spec::PassLoop) -> Self {
        use tsumego_spec::PassLoop;
        match proof {
            PassLoop::Infinite => Self::Infinite,
            PassLoop::Zero { escaped } => Self::Zero { escaped },
            PassLoop::Finite { attack, defense } => Self::Finite { attack, defense },
        }
    }
}

impl From<tsumego_spec::Revisit> for Revisit {
    fn from(event: tsumego_spec::Revisit) -> Self {
        use tsumego_spec::RevisitReason::*;
        let mut ruling = None;
        let (reason, balance) = match event.reason {
            BalancedPassLoop(proof) => {
                ruling = Some(proof.into());
                ("balanced_pass_loop", None)
            }
            Exhausted(Resource::Pass) => ("pass_exhausted", None),
            Exhausted(Resource::Ko) => ("ko_exhausted", None),
            PassBalance(n) => ("pass_balance", Some(n)),
            KoBalance(n) => ("ko_balance", Some(n)),
            BalancedKo => ("balanced_ko", None),
            NoPassOrThreat => ("no_pass_or_threat", None),
            BothExhausted => ("both_exhausted", None),
        };
        Self {
            first_seen_at: event.first_seen_at,
            after: event.after,
            reason,
            balance,
            ruling,
        }
    }
}

#[derive(Serialize)]
struct Deactivation {
    after: usize,
    resource: &'static str,
}

#[derive(Serialize)]
struct Trace {
    steps: Vec<TraceStep>,
    reason: &'static str,
    first_seen_at: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    ruling: Option<Ruling>,
    deactivations: Vec<Deactivation>,
}

impl Trace {
    fn from_line(line: tsumego_spec::Line, mut color: Color) -> Self {
        let steps = line
            .steps
            .into_iter()
            .map(|step| {
                let played = color;
                color = color.opponent();
                TraceStep {
                    color: played.as_str(),
                    point: step.point.map(Point::to_sgf),
                    paid_ko: step.paid_ko,
                    board: board_cells(&step.board),
                    targets: step.targets.into_iter().map(Point::to_sgf).collect(),
                }
            })
            .collect();
        let (reason, first_seen_at, ruling) = match line.end {
            End::PassLoop {
                first_seen_at,
                ruling,
            } => (
                "balanced_pass_loop",
                Some(first_seen_at),
                Some(ruling.into()),
            ),
            End::Board => ("board", None, None),
            End::Revisit { first_seen_at, .. } => ("repetition", Some(first_seen_at), None),
        };
        let deactivations = line
            .deactivations
            .into_iter()
            .map(|(after, resource)| Deactivation {
                after,
                resource: match resource {
                    Resource::Pass => "pass",
                    Resource::Ko => "ko",
                },
            })
            .collect();
        Self {
            steps,
            reason,
            first_seen_at,
            ruling,
            deactivations,
        }
    }
}

#[wasm_bindgen]
pub fn preview_sgf(
    sgf: &str,
    move_points: Option<String>,
    calculate: bool,
) -> Result<String, JsValue> {
    compute_preview(
        sgf,
        move_points.as_deref(),
        calculate.then_some(OutputMode::Value),
        work_budget(None),
    )
    .map_err(|error| JsValue::from_str(&error))
}

#[wasm_bindgen]
pub fn preview_setup(input: &str, calculate: bool, work: Option<u32>) -> Result<String, JsValue> {
    compute_setup(
        input,
        calculate.then_some(OutputMode::Value),
        work_budget(work),
        None,
    )
    .map_err(|error| JsValue::from_str(&error))
}

/// Calculate the value and one optimal line, without optimizing its length.
#[wasm_bindgen]
pub fn preview_value_line(input: &str, work: Option<u32>) -> Result<String, JsValue> {
    compute_setup(input, Some(OutputMode::ValueLine), work_budget(work), None)
        .map_err(|error| JsValue::from_str(&error))
}

/// Calculate each legal first move's exact value without building a line.
#[wasm_bindgen]
pub fn preview_initial_values(
    input: &str,
    work: Option<u32>,
    callback: Option<InitialValueCallback>,
) -> Result<String, JsValue> {
    compute_setup(
        input,
        Some(OutputMode::InitialValues),
        work_budget(work),
        callback,
    )
    .map_err(|error| JsValue::from_str(&error))
}

fn read_moves(moves: &str) -> Result<Vec<Option<Point>>, String> {
    let prefix: Vec<Option<String>> = serde_json::from_str(moves).map_err(|e| e.to_string())?;
    prefix
        .iter()
        .map(|p| p.as_deref().map(setup_point).transpose())
        .collect()
}

#[wasm_bindgen]
pub fn preview_continuation(
    input: &str,
    moves: &str,
    output: Option<String>,
    callback: Option<InitialValueCallback>,
) -> Result<String, JsValue> {
    let setup = read_setup(input)?;
    let output = match output.as_deref() {
        None => None,
        Some("value-line") => Some(OutputMode::ValueLine),
        Some("value") => Some(OutputMode::Value),
        Some("initial-values") => Some(OutputMode::InitialValues),
        _ => return Err("実行モードが無効です".into()),
    };
    let prefix = read_moves(moves)?;
    let game = preview_game(&setup)?;
    let game = observe_initial_values(game, callback);
    let work = work_budget(None);
    let state = game
        .continue_after(&prefix, work, output)
        .map_err(|e| match e {
            "illegal continuation move" => "その交点には着手できません。",
            "move after the end of the game" => "すでに終端に達しています。",
            _ => e,
        })?;
    let mut preview = initial_preview(&setup);
    preview.revisits = state.revisits.into_iter().map(Revisit::from).collect();
    preview.board = board_cells(&state.board);
    preview.turn = state.turn.as_str();
    preview.targets = state.targets.into_iter().map(Point::to_sgf).collect();
    preview.legal_moves = Some(
        state
            .legal_moves
            .into_iter()
            .map(|p| p.map(Point::to_sgf))
            .collect(),
    );
    if let Some(report) = state.report {
        if output.is_some() {
            preview.search_work = Some(SearchWork::new(&report, work));
        }
        preview.apply_report(
            report,
            output.unwrap_or(OutputMode::Value),
            state.turn,
            game.defender(),
        );
    }
    serde_json::to_string(&preview).map_err(|e| e.to_string().into())
}

fn compute_preview(
    sgf: &str,
    move_points: Option<&str>,
    output: Option<OutputMode>,
    work: u64,
) -> Result<String, String> {
    let mut setup = parse_setup(sgf).map_err(|e| e.to_string())?;
    if let Some(overrides) = move_points {
        let supplied: Vec<[u8; 2]> = serde_json::from_str(overrides).map_err(|e| e.to_string())?;
        setup.move_points = Some(
            supplied
                .into_iter()
                .map(|[x, y]| Point::new(x, y))
                .collect(),
        );
    }
    evaluate_preview(&setup, output, work, None)
}

fn preview_game(setup: &SgfSetup) -> Result<tsumego_spec::Game, &'static str> {
    if setup.move_points.is_none() {
        return Err("着手範囲を指定してください");
    }
    setup.game()
}

fn evaluate_preview(
    setup: &SgfSetup,
    output: Option<OutputMode>,
    work: u64,
    callback: Option<InitialValueCallback>,
) -> Result<String, String> {
    if setup.move_points.as_ref().is_some_and(|points| {
        points
            .iter()
            .any(|&point| !setup.problem.board.in_bounds(point))
    }) {
        return Err("着手点が盤の外にあります".into());
    }
    let mut preview = initial_preview(setup);
    if let Some(output) = output {
        let game = preview_game(setup)?;
        let game = observe_initial_values(game, callback);
        let report = game.solve(work, output)?;
        preview.search_work = Some(SearchWork::new(&report, work));
        preview.apply_report(report, output, setup.problem.to_play, game.defender());
    }
    serde_json::to_string(&preview).map_err(|e| e.to_string())
}

fn initial_preview(setup: &SgfSetup) -> Preview {
    let problem = &setup.problem;
    Preview {
        golver_version: tsumego_core::GOLVER_VERSION,
        spec_version: tsumego_spec::SPEC_VERSION,
        size: problem.board.size,
        board: board_cells(&problem.board),
        target: problem.target.to_sgf(),
        targets: setup.targets.iter().copied().map(Point::to_sgf).collect(),
        turn: problem.to_play.as_str(),
        move_points: setup
            .move_points
            .as_ref()
            .map(|points| points.iter().copied().map(Point::to_sgf).collect()),
        sgf: setup.to_sgf(),
        result: None,
        ko: None,
        initial: None,
        initial_progress: Vec::new(),
        revisits: Vec::new(),
        trace: None,
        search_work: None,
        legal_moves: None,
    }
}

fn summarize_initial_value(point: Option<Point>, value: Value) -> (String, ValueSummary) {
    let ko = match value {
        Value::Ko(values) => Some(values.map(|v| v.to_string())),
        _ => None,
    };
    (
        point.map_or_else(|| "pass".to_owned(), Point::to_sgf),
        ValueSummary {
            result: value.status_name(),
            ko,
        },
    )
}

impl Preview {
    fn apply_report(
        &mut self,
        report: tsumego_spec::Report,
        output: OutputMode,
        turn: Color,
        defender: Color,
    ) {
        if let Some(mut solution) = report.solution {
            self.result = Some(solution.value.status_name());
            if let Value::Ko(values) = solution.value {
                self.ko = Some(values.map(|v| v.to_string()));
            }
            let show_initial = output == OutputMode::InitialValues && solution.initial_complete;
            self.initial = show_initial.then(|| {
                solution.initial.sort_by(
                    |(_, a), (_, b)| {
                        if turn == defender {
                            b.cmp(a)
                        } else {
                            a.cmp(b)
                        }
                    },
                );
                solution
                    .initial
                    .into_iter()
                    .map(|(point, value)| {
                        (
                            point.map_or_else(|| "pass".to_owned(), Point::to_sgf),
                            value.to_string(),
                        )
                    })
                    .collect()
            });
            self.trace = solution.line.map(|line| Trace::from_line(line, turn));
        } else {
            self.result = Some("Unknown");
        }
        self.initial_progress = report
            .initial_progress
            .into_iter()
            .map(|(point, value)| summarize_initial_value(point, value))
            .collect();
    }
}

#[cfg(test)]
mod area_tests {
    use super::*;

    #[test]
    fn preview_can_display_a_draft_but_analysis_needs_an_explicit_area() {
        let sgf = include_str!("../../../fixtures/sgf/cases/missing_xq/problem.sgf");
        assert!(compute_preview(sgf, None, None, 1000).is_ok());
        let value = Some(OutputMode::Value);
        assert_eq!(
            compute_preview(sgf, None, value, 1000).unwrap_err(),
            "着手範囲を指定してください"
        );
        assert!(compute_preview(sgf, Some("[[0,1]]"), value, 1000)
            .unwrap()
            .contains("Dead"));
    }
}
