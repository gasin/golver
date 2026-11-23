//! `fixtures/sgf/cases/*/case.toml` の `expect.validate` / `expect.life` と SGF スモーク。
//!
//! `XQ` 付きのケースは履歴ベースのソルバ、既存ケースは `analyze_target_life` で評価する。
//! `expect.life` が `"-"` のケースは死活を照合しない。

use std::path::{Path, PathBuf};
use std::time::Instant;

use tsumego_core::solver::game_model::{
    solve_with_report, BoardResult, Game, Move, Resources, Side, SolveError, Value,
};
use tsumego_core::solver::local_game::{LocalGame, DEFAULT_MOVE_BUDGET};
use tsumego_core::{analyze_target_life, validate_v1};
use tsumego_sgf::{
    load_problem_with_move_points, load_sgf_fixture_cases, parse_sgf_to_problem,
    parse_sgf_with_move_points, problem_with_move_points_to_sgf,
};

fn sgf_fixture_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/sgf")
}

fn fixture_path(rel: &str) -> PathBuf {
    sgf_fixture_root().join(rel)
}

#[test]
fn parse_minimal_sgf_to_problem() {
    const MINIMAL_SGF: &str = r#"(;SZ[5]PL[B]AB[cc]AW[bc][cb]TR[cc]MA[bc])"#;
    let p = parse_sgf_to_problem(MINIMAL_SGF, 400).unwrap();
    assert_eq!(p.board.size, 5);
    assert!(p
        .board
        .cell(tsumego_core::types::Point::new(2, 2))
        .unwrap()
        .is_some());
    assert_eq!(p.target.x, 2);
    assert_eq!(p.target.y, 2);
}

#[test]
fn validate_region_after_parse() {
    let sgf = r#"(;SZ[5]PL[W]AB[bb]AW[ab][ba]TR[bb]MA[ab])"#;
    let p = parse_sgf_to_problem(sgf, 400).unwrap();
    assert_eq!(p.board.size, 5);
    let r = validate_v1(p).unwrap();
    assert!(!r.region.points.is_empty());
}

#[test]
fn reports_budget_and_reuses_pass_adjudication_in_four_line_ko() {
    let sgf = "(;SZ[4]PL[W]AB[aa][bb][ac][bc][bd]AW[da][cb][db][cc][cd]TR[bb]MA[da][cb][db][cc][cd]XQ[aa][ab][ac][ad][ba][bb][bc][bd][ca])";
    let (problem, points) = parse_sgf_with_move_points(sgf, 361).unwrap();
    let points = points.unwrap();
    let game = LocalGame::new(&problem, &points).unwrap();
    let root = game.initial_position();
    let solve = |budget| solve_with_report(&game, &root, Resources::default(), budget);

    let partial = solve(DEFAULT_MOVE_BUDGET);
    assert_eq!(partial.result, Err(SolveError::BudgetExceeded));
    assert_eq!(partial.stats.total_moves(), DEFAULT_MOVE_BUDGET);
    assert!(partial.stats.normal_moves > 0 && partial.stats.pass_adjudication_moves > 0);

    let complete = solve(20_000);
    assert!(complete.stats.pass_cache_hits > 0);
    let line = complete.result.unwrap();
    assert!(
        matches!(line.value, Value::Ko { entry_resources, .. } if entry_resources == Resources::default())
    );
    let ba = points
        .iter()
        .position(|point| point.to_sgf() == "ba")
        .unwrap();
    let ca = points
        .iter()
        .position(|point| point.to_sgf() == "ca")
        .unwrap();
    assert_eq!(
        line.moves,
        [
            Move::Play(ba),
            Move::Play(ca),
            Move::Play(ba),
            Move::Play(ca)
        ]
    );
}

#[test]
fn explicit_one_move_problems_reach_a_board_terminal() {
    for (slug, side, expected) in [
        ("one_move_capture", Side::Attack, BoardResult::Dead),
        ("one_move_two_eyes", Side::Defense, BoardResult::Alive),
    ] {
        let path = fixture_path(&format!("cases/{slug}/problem.sgf"));
        let (problem, points) = load_problem_with_move_points(&path, 400).unwrap();
        let points = points.unwrap();
        let saved = problem_with_move_points_to_sgf(&problem, Some(&points));
        let (restored, restored_points) = parse_sgf_with_move_points(&saved, 400).unwrap();
        assert_eq!(restored.board, problem.board);
        assert_eq!(restored.target, problem.target);
        assert_eq!(restored.to_play, problem.to_play);
        assert_eq!(restored_points.as_deref(), Some(points.as_slice()));
        let game = LocalGame::new(&problem, &points).unwrap();
        assert_eq!(game.point_count(), 1);
        assert_eq!(game.terminal(&problem.board), None);
        let after = game.place(&problem.board, side, 0).unwrap();
        assert_eq!(game.terminal(&after), Some(expected));
        assert_eq!(
            game.solve(Resources::default(), 0),
            Err(SolveError::BudgetExceeded)
        );
    }
}

#[test]
fn two_adjacent_empty_regions_do_not_certify_life() {
    let sgf = "(;SZ[5]PL[W]AB[ca][cb][cc][cd][ce]TR[cc]XQ[ba][bb][bc][bd][be][da][db][dc][dd][de])";
    let (problem, points) = parse_sgf_with_move_points(sgf, 400).unwrap();
    let points = points.unwrap();
    let game = LocalGame::new(&problem, &points).unwrap();
    assert_eq!(game.terminal(&problem.board), None);
}

#[test]
fn cases_manifest_validate_and_life() {
    let root = sgf_fixture_root();
    let cases = load_sgf_fixture_cases(&root).expect("load fixture cases");
    let n = cases.len();
    for (i, c) in cases.into_iter().enumerate() {
        let t0 = Instant::now();
        let p = load_problem_with_move_points(&fixture_path(&c.file), c.max_region_points);
        match p {
            Ok((problem, move_points)) => {
                assert_eq!(
                    c.expected_load, "ok",
                    "case {} expected load={} but got ok",
                    c.slug, c.expected_load
                );
                if c.expected_validate == "-" {
                    eprintln!(
                        "[sgf_acceptance {}/{}] {} ok ({:.1?}) [validate/life skipped]",
                        i + 1,
                        n,
                        c.slug,
                        t0.elapsed()
                    );
                    continue;
                }
                if let Some(points) = move_points {
                    match LocalGame::new(&problem, &points) {
                        Ok(game) => {
                            assert_eq!(c.expected_validate, "ok", "case {}", c.slug);
                            if c.expected_life != "-" {
                                let value = game
                                    .solve(Resources::default(), DEFAULT_MOVE_BUDGET)
                                    .unwrap();
                                assert_eq!(c.expected_life, value.status_name(), "case {}", c.slug);
                            }
                        }
                        Err(error) => {
                            assert_eq!(c.expected_validate, error.stable_tag(), "case {}", c.slug)
                        }
                    }
                    continue;
                }
                let validate_result = validate_v1(problem.clone());
                match validate_result {
                    Ok(v) => {
                        assert_eq!(
                            c.expected_validate,
                            "ok",
                            "case {} expected validate={} but got ok (region points={})",
                            c.slug,
                            c.expected_validate,
                            v.region.points.len()
                        );
                        if c.expected_life != "-" {
                            let life_result = analyze_target_life(&problem);
                            match life_result {
                                Ok(analysis) => {
                                    let got = format!("{:?}", analysis.status);
                                    assert_eq!(
                                        c.expected_life, got,
                                        "case {} life mismatch (analyze_target_life)",
                                        c.slug
                                    );
                                }
                                Err(e) => panic!(
                                    "case {} analyze_target_life: {}",
                                    c.slug,
                                    e.stable_tag()
                                ),
                            }
                        }
                    }
                    Err(e) => {
                        let got = e.stable_tag();
                        assert_eq!(
                            c.expected_validate, got,
                            "case {} validate mismatch",
                            c.slug
                        );
                    }
                }
            }
            Err(e) => {
                let got = e.stable_tag();
                assert_eq!(c.expected_load, got, "case {} load mismatch", c.slug);
            }
        }
        eprintln!(
            "[sgf_acceptance {}/{}] {} ok ({:.1?})",
            i + 1,
            n,
            c.slug,
            t0.elapsed()
        );
    }
}
