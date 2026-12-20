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
use tsumego_core::format_problem;
use tsumego_core::solver::tsumego_spec;
use tsumego_sgf::{load_setup, load_sgf_fixture_cases, parse_setup, problem_with_move_points_to_sgf, Setup};

#[derive(Clone)]
struct AppState {
    fixture_sgf_root: PathBuf,
}

#[derive(Debug, Clone)]
struct FixtureCase {
    slug: String,
    file: String,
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

fn preview_from_sgf_str(sgf: &str) -> PreviewResponse {
    match parse_setup(sgf) {
        Ok(setup) => {
            let (actual_validate, actual_life) = evaluate_problem(&setup);
            PreviewResponse {
                actual_load: "ok".into(),
                actual_validate,
                actual_life,
                board_text: Some(format_problem(&setup.problem)),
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

fn evaluate_problem(setup: &Setup) -> (String, String) {
    let game = match setup.game() {
        Ok(game) => game,
        Err(error) => return (error.into(), "-".into()),
    };
    let status = match game.solve(10_000_000, tsumego_spec::OutputMode::Value) {
        Ok(report) => report
            .solution
            .map_or("Unknown", |s| s.value.status_name())
            .into(),
        Err(error) => error.into(),
    };
    ("ok".into(), status)
}

fn checked_sgf(draft: &ProblemDraft) -> Result<String, String> {
    let problem = draft_to_problem(draft)?;
    let targets = vec![problem.target];
    let setup = Setup {
        problem,
        targets,
        move_points: draft.move_points(),
    };
    setup.game()?;
    Ok(problem_with_move_points_to_sgf(
        &setup.problem,
        setup.move_points.as_deref(),
    ))
}

#[tokio::main]
async fn main() {
    let state = AppState {
        fixture_sgf_root: fixture_sgf_root(),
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

async fn case_detail(State(state): State<AppState>, AxumPath(id): AxumPath<usize>) -> impl IntoResponse {
    let list = match read_cases(&state.fixture_sgf_root) {
        Ok(v) => v,
        Err(e) => return (StatusCode::INTERNAL_SERVER_ERROR, e).into_response(),
    };
    let Some(c) = list.get(id).cloned() else {
        return (StatusCode::NOT_FOUND, format!("case id {} not found", id)).into_response();
    };

    let sgf_path = state.fixture_sgf_root.join(&c.file);

    let (actual_load, actual_validate, actual_life, board_text) = match load_setup(&sgf_path) {
        Ok(setup) => {
            let (validate, actual_life) = evaluate_problem(&setup);
            (
                "ok".to_string(),
                validate,
                actual_life,
                Some(format_problem(&setup.problem)),
            )
        }
        Err(e) => (e.stable_tag().to_string(), "-".to_string(), "-".to_string(), None),
    };

    Json(CaseDetail {
        id,
        slug: c.slug,
        file: c.file,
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

async fn preview_sgf(Json(body): Json<PreviewSgfBody>) -> impl IntoResponse {
    Json(preview_from_sgf_str(&body.sgf)).into_response()
}

async fn preview_draft(Json(draft): Json<ProblemDraft>) -> impl IntoResponse {
    match checked_sgf(&draft) {
        Ok(sgf) => {
            let mut r = preview_from_sgf_str(&sgf);
            r.generated_sgf = Some(sgf);
            Json(r).into_response()
        }
        Err(e) => (StatusCode::BAD_REQUEST, e).into_response(),
    }
}

async fn import_sgf(Json(body): Json<PreviewSgfBody>) -> impl IntoResponse {
    match draft::import_sgf(&body.sgf) {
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
            "initial block has no liberties",
            "Missing XQ: specify the playing area",
        ],
        life_tags: &["-", "Alive", "Ko", "Dead", "Unknown"],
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
    let sgf = match checked_sgf(&draft) {
        Ok(sgf) => sgf,
        Err(e) => return (StatusCode::BAD_REQUEST, e).into_response(),
    };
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
            expected_load: c.expected_load,
            expected_validate: c.expected_validate,
            expected_life: c.expected_life,
            note: c.note,
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imported_board_needs_an_area_before_analysis_or_save() {
        let sgf = include_str!("../../../fixtures/sgf/cases/missing_xq/problem.sgf");
        let preview = preview_from_sgf_str(sgf);
        assert_eq!(preview.actual_load, "ok");
        assert!(preview.actual_validate.contains("Missing XQ"));
        assert_eq!(preview.actual_life, "-");

        let mut draft = draft::import_sgf(sgf).unwrap();
        assert!(checked_sgf(&draft).unwrap_err().contains("Missing XQ"));
        draft.move_points = Some(vec![(0, 1)]);
        let preview = preview_from_sgf_str(&checked_sgf(&draft).unwrap());
        assert_eq!(preview.actual_validate, "ok");
        assert_eq!(preview.actual_life, "Dead");
    }
}
