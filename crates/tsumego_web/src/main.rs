mod draft;

use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use axum::extract::{Path as AxumPath, State};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::routing::{get, post, put};
use axum::{Json, Router};
use draft::{draft_to_problem, format_case_toml, load_case_folder, ProblemDraft};
use serde::Deserialize;
use serde::Serialize;
use tower_http::services::{ServeDir, ServeFile};
use tsumego_core::solver::tsumego_spec;
use tsumego_core::{
    analyze_target_life_with_config, format_problem, validate_v1, LifeSearchConfig, LifeStatus,
    Point, Problem,
};
use tsumego_sgf::{
    load_setup, load_sgf_fixture_cases, parse_setup, Setup,
    problem_with_move_points_to_sgf,
};

#[derive(Clone)]
struct AppState {
    fixture_sgf_root: PathBuf,
    life_search: LifeSearchConfig,
}

#[derive(Debug, Clone)]
struct FixtureCase {
    slug: String,
    file: String,
    max_region_points: usize,
    expected_load: String,
    expected_validate: String,
    expected_life: String,
    note: String,
}

#[derive(Serialize)]
struct CaseSummary {
    id: usize,
    slug: String,
    file: String,
    max_region_points: usize,
    expected_load: String,
    expected_validate: String,
    expected_life: String,
    note: String,
}

#[derive(Serialize)]
struct CaseDetail {
    id: usize,
    slug: String,
    file: String,
    max_region_points: usize,
    expected_load: String,
    expected_validate: String,
    expected_life: String,
    actual_load: String,
    actual_validate: String,
    actual_life: String,
    board_text: Option<String>,
    note: String,
}

#[derive(Serialize)]
struct PreviewResponse {
    actual_load: String,
    actual_validate: String,
    actual_life: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    board_text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    generated_sgf: Option<String>,
}

#[derive(Deserialize)]
struct PreviewSgfBody {
    sgf: String,
    max_region_points: usize,
}

#[derive(Serialize)]
struct ExpectOptionsResponse {
    load_tags: &'static [&'static str],
    validate_tags: &'static [&'static str],
    life_tags: &'static [&'static str],
}

#[derive(Serialize)]
struct SaveOkResponse {
    ok: bool,
    slug: String,
}

fn fixture_sgf_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/sgf")
}

fn web_dist_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../web/dist")
}

fn valid_slug(slug: &str) -> bool {
    !slug.is_empty()
        && slug
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

fn fixture_write_allowed() -> bool {
    std::env::var("TSUMEGO_ALLOW_FIXTURE_WRITE").ok().as_deref() == Some("1")
}

fn life_search_config_from_env() -> LifeSearchConfig {
    let mut cfg = LifeSearchConfig::default();
    if std::env::var("TSUMEGO_LIFE_FULL_BOARD_MOVES")
        .ok()
        .as_deref()
        == Some("1")
    {
        cfg.restrict_moves_to_derived_region = false;
    }
    cfg
}

fn preview_from_sgf_str(
    sgf: &str,
    max_region_points: usize,
    life_cfg: LifeSearchConfig,
) -> PreviewResponse {
    match parse_setup(sgf, max_region_points) {
        Ok(Setup { problem, move_points, targets }) => {
            let (actual_validate, actual_life) =
                evaluate_problem(&problem, &targets, move_points.as_deref(), life_cfg);
            PreviewResponse {
                actual_load: "ok".into(),
                actual_validate,
                actual_life,
                board_text: Some(format_problem(&problem)),
                generated_sgf: None,
            }
        }
        Err(e) => PreviewResponse {
            actual_load: e.stable_tag().to_string(),
            actual_validate: "-".into(),
            actual_life: "-".into(),
            board_text: None,
            generated_sgf: None,
        },
    }
}

fn evaluate_problem(
    problem: &Problem,
    targets: &[tsumego_core::Point],
    move_points: Option<&[Point]>,
    life_cfg: LifeSearchConfig,
) -> (String, String) {
    if let Some(points) = move_points {
        let game = match tsumego_spec::Game::new(&problem.board, problem.to_play, targets, points) {
            Ok(game) => game,
            Err(error) => return (error.into(), "-".into()),
        };
        let status = match game.solve(10_000_000, tsumego_spec::OutputMode::Value) {
            Ok(report) => report.solution.map_or("Unknown", |s| s.value.status_name()).into(),
            Err(error) => error.into(),
        };
        return ("ok".into(), status);
    }

    let validation = match validate_v1(problem.clone()) {
        Ok(_) => "ok",
        Err(e) => e.stable_tag(),
    };
    let status = match analyze_target_life_with_config(problem, life_cfg) {
        Ok(a) => life_status_name(a.status),
        Err(e) => e.stable_tag(),
    };
    (validation.into(), status.into())
}

#[tokio::main]
async fn main() {
    let life_search = life_search_config_from_env();
    let state = AppState {
        fixture_sgf_root: fixture_sgf_root(),
        life_search,
    };

    let api = Router::new()
        .route("/cases", get(cases))
        .route("/cases/draft/{slug}", get(case_draft_by_slug))
        .route("/cases/{id}", get(case_detail))
        .route("/preview", post(preview_sgf))
        .route("/preview-draft", post(preview_draft))
        .route("/import-sgf", post(import_sgf))
        .route("/expect-options", get(expect_options))
        .route("/fixtures/cases/{slug}", put(save_fixture_case))
        .with_state(state);

    let mut app = Router::new().nest("/api", api);

    let dist = web_dist_path();
    let index_html = dist.join("index.html");
    if index_html.is_file() {
        let index = ServeFile::new(index_html);
        app = app
            .route_service("/editor", index.clone())
            .fallback_service(ServeDir::new(&dist).not_found_service(index));
        println!("tsumego_web: serving static UI from {}", dist.display());
    } else {
        eprintln!(
            "tsumego_web: {} missing — API only. Build UI: cd web && npm install && npm run build\n\
             Or dev: terminal1 `cargo run -p tsumego_web`, terminal2 `cd web && npm run dev` → open http://127.0.0.1:5173",
            dist.display()
        );
    }

    let addr = SocketAddr::from(([127, 0, 0, 1], 3000));
    println!("tsumego_web API at http://{}/api/", addr);
    if !fixture_write_allowed() {
        println!("hint: TSUMEGO_ALLOW_FIXTURE_WRITE=1 to enable PUT /api/fixtures/cases/{{slug}}");
    }
    println!("hint: TSUMEGO_LIFE_FULL_BOARD_MOVES=1 → enumerate whole board");
    let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}

async fn cases(State(state): State<AppState>) -> impl IntoResponse {
    match read_cases(&state.fixture_sgf_root) {
        Ok(list) => {
            let out: Vec<CaseSummary> = list
                .into_iter()
                .enumerate()
                .map(|(id, c)| CaseSummary {
                    id,
                    slug: c.slug,
                    file: c.file,
                    max_region_points: c.max_region_points,
                    expected_load: c.expected_load,
                    expected_validate: c.expected_validate,
                    expected_life: c.expected_life,
                    note: c.note,
                })
                .collect();
            Json(out).into_response()
        }
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    }
}

async fn case_detail(
    State(state): State<AppState>,
    AxumPath(id): AxumPath<usize>,
) -> impl IntoResponse {
    let list = match read_cases(&state.fixture_sgf_root) {
        Ok(v) => v,
        Err(e) => return (StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    };
    let Some(c) = list.get(id).cloned() else {
        return (StatusCode::NOT_FOUND, format!("case id {} not found", id)).into_response();
    };

    let sgf_path = state.fixture_sgf_root.join(&c.file);

    let (actual_load, actual_validate, actual_life, board_text) =
        match load_setup(&sgf_path, c.max_region_points) {
            Ok(Setup { problem, move_points, targets }) => {
                let (validate, actual_life) =
                    evaluate_problem(&problem, &targets, move_points.as_deref(), state.life_search);
                (
                    "ok".to_string(),
                    validate,
                    actual_life,
                    Some(format_problem(&problem)),
                )
            }
            Err(e) => (
                e.stable_tag().to_string(),
                "-".to_string(),
                "-".to_string(),
                None,
            ),
        };

    Json(CaseDetail {
        id,
        slug: c.slug,
        file: c.file,
        max_region_points: c.max_region_points,
        expected_load: c.expected_load,
        expected_validate: c.expected_validate,
        expected_life: c.expected_life,
        actual_load,
        actual_validate,
        actual_life,
        board_text,
        note: c.note,
    })
    .into_response()
}

async fn case_draft_by_slug(
    State(state): State<AppState>,
    AxumPath(slug): AxumPath<String>,
) -> impl IntoResponse {
    if !valid_slug(&slug) {
        return (StatusCode::BAD_REQUEST, "invalid slug").into_response();
    }
    let dir = state.fixture_sgf_root.join("cases").join(&slug);
    match load_case_folder(&dir) {
        Ok(d) => Json(d).into_response(),
        Err(e) => (StatusCode::NOT_FOUND, e).into_response(),
    }
}

async fn preview_sgf(
    State(state): State<AppState>,
    Json(body): Json<PreviewSgfBody>,
) -> impl IntoResponse {
    Json(preview_from_sgf_str(
        &body.sgf,
        body.max_region_points,
        state.life_search,
    ))
    .into_response()
}

async fn preview_draft(
    State(state): State<AppState>,
    Json(draft): Json<ProblemDraft>,
) -> impl IntoResponse {
    match draft_to_problem(&draft) {
        Ok(problem) => {
            let points = draft.move_points();
            if let Some(points) = &points {
                if let Err(error) = tsumego_spec::Game::new(&problem.board, problem.to_play, &[problem.target], points) {
                    return (StatusCode::BAD_REQUEST, error.to_string()).into_response();
                }
            }
            let sgf = problem_with_move_points_to_sgf(&problem, points.as_deref());
            let mut r = preview_from_sgf_str(&sgf, draft.max_region_points, state.life_search);
            r.generated_sgf = Some(sgf);
            Json(r).into_response()
        }
        Err(e) => (StatusCode::BAD_REQUEST, e).into_response(),
    }
}

async fn import_sgf(Json(body): Json<PreviewSgfBody>) -> impl IntoResponse {
    match draft::import_sgf(&body.sgf, body.max_region_points) {
        Ok(draft) => Json(draft).into_response(),
        Err(error) => (StatusCode::BAD_REQUEST, error).into_response(),
    }
}

async fn expect_options() -> impl IntoResponse {
    Json(ExpectOptionsResponse {
        load_tags: &[
            "ok",
            "SgfParse",
            "Io",
            "TargetMissing",
            "TargetOnEmpty",
            "TargetMultiple",
            "PlayerMissing",
            "FixedMarkWithoutStone",
            "InvalidCoordinate",
        ],
        validate_tags: &[
            "ok",
            "TargetMissing",
            "TargetOnEmpty",
            "RegionTooLarge",
            "FixedMarkWithoutStone",
            "PlayerMissing",
            "TargetMultiple",
            "InvalidCoordinate",
            "DuplicateMovePoint",
            "InitialChainWithoutLiberties",
        ],
        life_tags: &["-", "Alive", "Ko", "Dead", "Unsettled"],
    })
    .into_response()
}

async fn save_fixture_case(
    State(state): State<AppState>,
    AxumPath(slug): AxumPath<String>,
    Json(draft): Json<ProblemDraft>,
) -> impl IntoResponse {
    if !fixture_write_allowed() {
        return (
            StatusCode::FORBIDDEN,
            "set TSUMEGO_ALLOW_FIXTURE_WRITE=1 to enable fixture writes",
        )
            .into_response();
    }
    if !valid_slug(&slug) {
        return (StatusCode::BAD_REQUEST, "invalid slug").into_response();
    }
    let problem = match draft_to_problem(&draft) {
        Ok(p) => p,
        Err(e) => return (StatusCode::BAD_REQUEST, e).into_response(),
    };
    let points = draft.move_points();
    if let Some(points) = &points {
        if let Err(error) = tsumego_spec::Game::new(&problem.board, problem.to_play, &[problem.target], points) {
            return (StatusCode::BAD_REQUEST, error.to_string()).into_response();
        }
    }
    let sgf = problem_with_move_points_to_sgf(&problem, points.as_deref());
    let case_dir = state.fixture_sgf_root.join("cases").join(&slug);
    if let Err(e) = std::fs::create_dir_all(&case_dir) {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("create_dir_all: {}", e),
        )
            .into_response();
    }
    if let Err(e) = std::fs::write(case_dir.join("problem.sgf"), &sgf) {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("write problem.sgf: {}", e),
        )
            .into_response();
    }
    let toml = format_case_toml(&draft);
    if let Err(e) = std::fs::write(case_dir.join("case.toml"), toml) {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            format!("write case.toml: {}", e),
        )
            .into_response();
    }
    Json(SaveOkResponse { ok: true, slug }).into_response()
}

fn read_cases(fixture_sgf_root: &Path) -> Result<Vec<FixtureCase>, String> {
    let raw = load_sgf_fixture_cases(fixture_sgf_root)?;
    Ok(raw
        .into_iter()
        .map(|c| FixtureCase {
            slug: c.slug,
            file: c.file,
            max_region_points: c.max_region_points,
            expected_load: c.expected_load,
            expected_validate: c.expected_validate,
            expected_life: c.expected_life,
            note: c.note,
        })
        .collect())
}

fn life_status_name(s: LifeStatus) -> &'static str {
    match s {
        LifeStatus::Alive => "Alive",
        LifeStatus::Ko => "Ko",
        LifeStatus::Dead => "Dead",
        LifeStatus::Unsettled => "Unsettled",
    }
}
