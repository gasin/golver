//! `fixtures/sgf/cases/*/case.toml` の `expect.validate` / `expect.life` と SGF スモーク。
//!
//! `XQ` 付きのケースは履歴ベースのソルバ、既存ケースは `analyze_target_life` で評価する。
//! `expect.life` が `"-"` のケースは死活を照合しない。

use std::path::{Path, PathBuf};
use std::time::Instant;

use tsumego_core::solver::game_model::{
    solve_after, solve_with_report, solve_with_report_for_rule, solve_with_rule, BoardResult, Game,
    Move, PassConsumption, PassRule, Resources, Side, SolveError, TieBreak, TraceEnd, Value,
};
use tsumego_core::solver::local_game::{LocalGame, DEFAULT_MOVE_BUDGET};
use tsumego_core::solver::move_ranker::MoveRanker;
use tsumego_core::{analyze_target_life, validate_v1, Color};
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
fn cnn_order_preserves_public_benchmark_values_and_traces() {
    // Exercise the model reader and the ranker with synthetic weights.
    let mut bytes = b"golver-private-gotools\nmove-order-cnn-v1\n".to_vec();
    for i in 0..657 {
        bytes.extend((((i % 37) - 18) as f32 / 256.0).to_le_bytes());
    }
    let ranker = MoveRanker::from_bytes(&bytes).unwrap();
    for name in ["6x6_life", "6x6_black_af_white_ae"] {
        let (problem, points) =
            load_problem_with_move_points(&fixture_path(&format!("../benchmarks/{name}.sgf")), 361)
                .unwrap();
        let mut points = points.unwrap();
        points.sort_by_key(|point| point.to_sgf());
        let report = |game: LocalGame<'_>| {
            game.solve_with_report(Resources::default(), 1_000_000)
                .result
                .unwrap_or_else(|error| panic!("{name}: {error}"))
        };
        let ordinary = report(LocalGame::new(&problem, &points).unwrap());
        let ranked = report(LocalGame::new(&problem, &points).unwrap().with_move_ranker(&ranker));
        assert_eq!(ranked.value, ordinary.value, "{name}");
        assert_eq!(ranked.moves, ordinary.moves, "{name}");
        assert_eq!(ranked.end, ordinary.end, "{name}");
        assert_eq!(ranked.infinite_passes, ordinary.infinite_passes, "{name}");
    }
}

#[test]
fn finite_board_proofs_agree_with_the_spec_solver_and_leave_ko_open() {
    use tsumego_core::solver::tsumego_spec::{Game, MoveRanker, Value, DEFAULT_CNN_MIN_CANDIDATES};

    for name in ["cap-001", "chosei-001", "ko-001"] {
        let path = fixture_path(&format!("../benchmarks/spec-v1/{name}.sgf"));
        let (problem, points) = load_problem_with_move_points(&path, 361).unwrap();
        let game = Game::new(&problem.board, problem.to_play, &[problem.target], &points.unwrap()).unwrap();
        let exact = game.solve_breadth_first(
            100_000, false, Some(MoveRanker::bundled()), DEFAULT_CNN_MIN_CANDIDATES,
        ).unwrap().solution.unwrap().value;
        assert_eq!(game.solve(100_000, false).unwrap().solution.unwrap().value, exact, "{name}");
        let result = game.prove_board_terminal(
            100_000, Some(MoveRanker::bundled_proof_cost()), DEFAULT_CNN_MIN_CANDIDATES,
        ).unwrap();
        if matches!(exact, Value::Ko(_)) {
            assert!(result.solution.is_none(), "{name}");
        } else {
            assert_eq!(result.solution.unwrap().value, exact, "{name}");
        }
        let shared = game.solve_with_shared_proof(
            100_000, Some(MoveRanker::bundled_proof_cost()), DEFAULT_CNN_MIN_CANDIDATES,
        ).unwrap();
        assert_eq!(shared.solution.unwrap().value, exact, "{name}");
        let report = game.solve_on_demand(
            100_000, true, Some(MoveRanker::bundled()), DEFAULT_CNN_MIN_CANDIDATES,
        ).unwrap();
        let solved = report.solution.unwrap();
        let reference = game.solve(100_000, true).unwrap().solution.unwrap();
        assert_eq!(solved.value, exact, "{name}");
        assert_eq!(solved.initial, reference.initial, "{name}");
        let trace = solved.line.unwrap();
        let expected_trace = reference.line.unwrap();
        assert_eq!(trace.end, expected_trace.end, "{name}");
        assert_eq!(trace.deactivations, expected_trace.deactivations, "{name}");
        let moves = |trace: tsumego_core::solver::tsumego_spec::Line| {
            trace.steps.into_iter().map(|step| (step.point, step.paid_ko)).collect::<Vec<_>>()
        };
        assert_eq!(moves(trace), moves(expected_trace), "{name}");
    }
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
    let sgf = include_str!("../../../fixtures/benchmarks/4x4_ko.sgf");
    let (problem, points) = parse_sgf_with_move_points(sgf, 361).unwrap();
    let points = points.unwrap();
    let game = LocalGame::new(&problem, &points).unwrap();
    let root = game.initial_position();
    let solve = |budget| {
        solve_with_report_for_rule(
            &game,
            &root,
            Resources::default(),
            budget,
            PassRule::FirstRevisit,
        )
    };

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
fn chosei_revisits_the_root_without_spending_resources() {
    let sgf = include_str!("../../../fixtures/benchmarks/chosei.sgf");
    let (problem, points) = parse_sgf_with_move_points(sgf, 361).unwrap();
    let points = points.unwrap();
    let game = LocalGame::new(&problem, &points).unwrap();
    let root = game.initial_position();
    let cycle = ["ea", "da", "fa", "ca"]
        .map(|point| Move::Play(points.iter().position(|p| p.to_sgf() == point).unwrap()));
    let expected = Value::Ko {
        entry_resources: Resources::default(),
        tie_break: TieBreak::default(),
    };
    assert_eq!(
        solve_after(&game, &root, Resources::default(), &cycle),
        Ok(expected)
    );
    let mut extra = cycle.to_vec();
    extra.push(Move::Pass);
    assert_eq!(
        solve_after(&game, &root, Resources::default(), &extra),
        Err(SolveError::MoveAfterLeaf(Move::Pass)),
    );
}

#[test]
fn six_line_benchmarks_return_the_canonical_traces_within_the_preview_budget() {
    let ko = Value::Ko {
        entry_resources: Resources {
            passes: 1,
            ko_threats: 1,
        },
        tie_break: TieBreak {
            passes: vec![PassConsumption::Once(Side::Defense)],
            ko_threats: vec![Side::Attack, Side::Attack, Side::Defense],
        },
    };
    for (name, value, moves, end, intervals) in [
        (
            "6x6_life",
            Value::Alive,
            // Black prolongs the loss; White chooses the shortest forced win.
            "ab bc cb ba ac ad bb ca ae pass pass pass af pass pass pass aa cc ab bb pass pass aa ac",
            TraceEnd::Board,
            &[9, 13, 20][..],
        ),
        (
            "6x6_black_ad",
            Value::Alive,
            "ab ac bb bc ba cb ca cc ae cc bc pass ad",
            TraceEnd::Board,
            &[][..],
        ),
        (
            "6x6_black_af_white_ae",
            ko,
            "bb bc cb ca ac ad aa ab ac pass ba ab ac ab",
            TraceEnd::Repetition { first_seen_at: 12 },
            &[][..],
        ),
    ] {
        let path = fixture_path(&format!("../benchmarks/{name}.sgf"));
        let (problem, points) = load_problem_with_move_points(&path, 361).unwrap();
        let mut points = points.unwrap();
        points.sort_by_key(|p| p.to_sgf());
        let game = LocalGame::new(&problem, &points).unwrap();
        let line = game
            .solve_with_report(Resources::default(), 1_000_000)
            .result
            .unwrap();
        assert_eq!(line.value, value, "{name}");
        assert_eq!(line.end, end, "{name}");
        assert_eq!(line.infinite_passes, intervals, "{name}");
        let coordinates: Vec<_> = line
            .moves
            .iter()
            .map(|m| match m {
                Move::Pass => "pass".to_owned(),
                Move::Play(i) => points[*i].to_sgf(),
            })
            .collect();
        assert_eq!(coordinates.join(" "), moves, "{name}");
    }
}

#[test]
fn one_approach_ko_solves_with_a_trace_under_two_thousand_moves() {
    let path = fixture_path("cases/one_approach_ko_reference/problem.sgf");
    let (mut problem, points) = load_problem_with_move_points(&path, 361).unwrap();
    assert_eq!(problem.target.to_sgf(), "bb");
    let mut points = points.unwrap();
    points.sort_by_key(|point| point.to_sgf());
    let white_first = Value::Ko {
        entry_resources: Resources {
            passes: 1,
            ko_threats: 0,
        },
        tie_break: TieBreak {
            passes: vec![PassConsumption::Once(Side::Defense)],
            ko_threats: vec![Side::Attack, Side::Defense],
        },
    };
    for (turn, expected) in [(Color::White, white_first), (Color::Black, Value::Alive)] {
        problem.to_play = turn;
        let game = LocalGame::new(&problem, &points).unwrap();
        let root = game.initial_position();
        let report = solve_with_report(&game, &root, Resources::default(), 2_000);
        let line = report.result.unwrap();
        assert_eq!(line.value, expected, "{turn:?}");
        let moves = Vec::from(line.moves);
        assert_eq!(
            solve_after(&game, &root, Resources::default(), &moves),
            Ok(expected)
        );
    }
}

#[test]
fn false_two_stage_ko_solves_with_a_trace_within_three_hundred_thousand_moves() {
    let path = fixture_path("cases/false_two_stage_ko_reference/problem.sgf");
    let (problem, points) = load_problem_with_move_points(&path, 361).unwrap();
    let mut points = points.unwrap();
    points.sort_by_key(|point| point.to_sgf());
    let game = LocalGame::new(&problem, &points).unwrap();
    let root = game.initial_position();
    let report = solve_with_report(&game, &root, Resources::default(), 300_000);
    let line = report.result.unwrap();
    assert_eq!(
        line.value,
        Value::Ko {
            entry_resources: Resources {
                passes: 1,
                ko_threats: 0,
            },
            tie_break: TieBreak {
                passes: vec![PassConsumption::Once(Side::Defense)],
                ko_threats: vec![Side::Attack, Side::Defense],
            },
        },
    );
    assert_eq!(
        solve_after(&game, &root, Resources::default(), &Vec::from(line.moves)),
        Ok(line.value),
    );
}

#[test]
fn pass_wait_ko_solves_with_a_trace_within_seven_hundred_thousand_moves() {
    let path = fixture_path("cases/pass_wait_ko/problem.sgf");
    let (problem, points) = load_problem_with_move_points(&path, 361).unwrap();
    let mut points = points.unwrap();
    points.sort_by_key(|point| point.to_sgf());
    let game = LocalGame::new(&problem, &points).unwrap();
    let report = game.solve_with_report(Resources::default(), 700_000);
    let line = report.result.unwrap();
    assert_eq!(
        line.value,
        Value::Ko {
            entry_resources: Resources {
                passes: 1,
                ko_threats: 0
            },
            tie_break: TieBreak {
                passes: vec![
                    PassConsumption::Once(Side::Defense),
                    PassConsumption::Infinite(Side::Defense),
                ],
                ko_threats: vec![Side::Defense, Side::Attack],
            },
        }
    );
    let root = game.initial_position();
    let moves = Vec::from(line.moves);
    assert_eq!(line.infinite_passes, [7]);
    assert_eq!(moves[7..9], [Move::Pass; 2]);
    assert_eq!(line.end, TraceEnd::Repetition { first_seen_at: 13 });
    let mut four_passes = moves[..7].to_vec();
    four_passes.extend([Move::Pass; 4]);
    assert_eq!(
        solve_after(&game, &root, Resources::default(), &four_passes),
        Err(SolveError::IllegalMove(Move::Pass))
    );
    assert_eq!(
        solve_after(&game, &root, Resources::default(), &moves),
        Ok(line.value)
    );
}

#[test]
fn a_real_ko_capture_allows_one_clearing_pass_and_three_clean_passes() {
    let path = fixture_path("cases/pass_clears_ko_ban/problem.sgf");
    let (problem, points) = load_problem_with_move_points(&path, 361).unwrap();
    let mut points = points.unwrap();
    points.sort_by_key(|point| point.to_sgf());
    let index = |name| {
        points
            .iter()
            .position(|point| point.to_sgf() == name)
            .unwrap()
    };
    let (bc, ac, aa) = (index("bc"), index("ac"), index("aa"));
    let game = LocalGame::new(&problem, &points).unwrap();
    let root = game.initial_position();
    assert_eq!(root.turn, Side::Defense);
    let captured = game.place(&root.board, Side::Defense, bc).unwrap();
    assert_eq!(game.terminal(&captured), None);
    assert_eq!(
        game.place(&captured, Side::Attack, ac),
        Some(root.board.clone())
    );

    let line = game
        .solve_with_report(Resources::default(), 10_000)
        .result
        .unwrap();
    assert_eq!(line.value, Value::Dead);
    assert_eq!(
        line.moves,
        [
            Move::Play(bc),
            Move::Pass,
            Move::Pass,
            Move::Pass,
            Move::Play(aa),
            Move::Play(ac)
        ]
    );
    // B's first pass clears the ban. The repeating W–B pair starts one ply later.
    assert_eq!(line.infinite_passes, [2]);
    assert_eq!(line.end, TraceEnd::Board);

    let after = |path: &[Move]| solve_after(&game, &root, Resources::default(), path);
    let mut path = vec![Move::Play(bc)];
    path.extend([Move::Pass; 4]);
    assert_eq!(after(&path), Ok(Value::Dead));
    path.push(Move::Play(ac));
    assert_eq!(after(&path), Ok(Value::Dead));
    *path.last_mut().unwrap() = Move::Pass;
    assert_eq!(after(&path), Err(SolveError::IllegalMove(Move::Pass)));
}

#[test]
fn fourth_pass_after_ordinary_ko_capture_can_change_the_continuation_value() {
    let path = fixture_path("cases/ordinary_ko_model/problem.sgf");
    let (problem, points) = load_problem_with_move_points(&path, 361).unwrap();
    let points = points.unwrap();
    let ca = points
        .iter()
        .position(|point| point.to_sgf() == "ca")
        .unwrap();
    let game = LocalGame::new(&problem, &points).unwrap();
    let root = game.initial_position();
    let mut path = vec![Move::Play(ca), Move::Pass, Move::Pass, Move::Pass];
    assert_eq!(
        solve_after(&game, &root, Resources::default(), &path),
        Ok(Value::Dead)
    );
    path.push(Move::Pass);
    assert_eq!(
        solve_after(&game, &root, Resources::default(), &path),
        Ok(Value::Alive)
    );
}

#[test]
fn seki_can_settle_after_three_passes_even_with_a_legal_board_move() {
    let path = fixture_path("cases/seki_pass_settlement/problem.sgf");
    let (problem, points) = load_problem_with_move_points(&path, 361).unwrap();
    let mut points = points.unwrap();
    // Replay uses XQ order for ties. Try initial empty points before recaptures.
    points.sort_by_key(|point| problem.board.cell(*point).flatten().is_some());
    let game = LocalGame::new(&problem, &points).unwrap();
    let root = game.initial_position();
    assert_eq!(root.turn, Side::Attack);
    assert_eq!(game.terminal(&root.board), None);
    let bc = points.iter().position(|p| p.to_sgf() == "bc").unwrap();
    let dd = points.iter().position(|p| p.to_sgf() == "dd").unwrap();
    let continuations: Vec<_> = (0..points.len())
        .filter(|&i| game.place(&root.board, Side::Defense, i).is_some())
        .collect();
    assert_eq!(continuations, [bc]);

    let mut path = vec![Move::Pass; 3];
    let after = |moves: &[Move]| solve_after(&game, &root, Resources::default(), moves);
    assert_eq!(after(&path), Ok(Value::Alive));
    path.push(Move::Pass);
    assert_eq!(after(&path), Err(SolveError::IllegalMove(Move::Pass)));
    path[3] = Move::Play(bc);
    assert_eq!(after(&path), Ok(Value::Dead));
    path.push(Move::Play(dd));
    assert_eq!(after(&path), Ok(Value::Dead));
}

#[test]
fn a_defender_without_a_legal_board_move_settles_after_three_passes() {
    let sgf = "(;SZ[3]PL[B]AW[aa][ba][ca][ab][cb][ac][bc][cc]TR[aa]XQ[bb])";
    let (problem, points) = parse_sgf_with_move_points(sgf, 361).unwrap();
    let points = points.unwrap();
    let game = LocalGame::new(&problem, &points).unwrap();
    let root = game.initial_position();
    assert_eq!(game.terminal(&root.board), None);
    assert_eq!(game.point_count(), 1);
    assert!(game.place(&root.board, Side::Defense, 0).is_none());
    assert_eq!(
        solve_after(&game, &root, Resources::default(), &[Move::Pass; 3]),
        Ok(Value::Dead)
    );
}

#[test]
fn mannen_ko_variants_solve_with_a_trace_within_one_hundred_thousand_moves() {
    let path = fixture_path("cases/mannen_ko_reference/problem.sgf");
    let (mut problem, points) = load_problem_with_move_points(&path, 361).unwrap();
    assert_eq!(problem.target.to_sgf(), "ec");
    let mut points = points.unwrap();
    points.sort_by_key(|point| point.to_sgf());
    use PassConsumption::{Infinite, Once};
    use Side::{Attack, Defense};
    let ko = |pass_difference, passes| Value::Ko {
        entry_resources: Resources {
            passes: pass_difference,
            ko_threats: 0,
        },
        tie_break: TieBreak {
            passes,
            ko_threats: vec![Attack, Defense],
        },
    };
    let black_ec = problem.target;
    let white_cb = tsumego_core::Point::new(2, 1);
    let attack_wait = ko(0, vec![Infinite(Attack)]);
    let defense_wait = ko(1, vec![Infinite(Defense), Once(Defense)]);
    assert!(attack_wait < defense_wait);
    let variants = [
        (black_ec, Color::White, attack_wait),
        (black_ec, Color::Black, defense_wait),
        (white_cb, Color::White, Value::Alive),
        (white_cb, Color::Black, ko(1, vec![Once(Defense)])),
    ];
    for (target, turn, expected) in variants {
        problem.target = target;
        problem.to_play = turn;
        let game = LocalGame::new(&problem, &points).unwrap();
        let root = game.initial_position();
        let report = solve_with_report(&game, &root, Resources::default(), 100_000);
        let line = report
            .result
            .unwrap_or_else(|error| panic!("{target:?} {turn:?}: {error}"));
        assert_eq!(line.value, expected, "{target:?} {turn:?}");
        if target == black_ec {
            let waited = [Move::Pass; 3];
            // The canonical attack phase is after the pair with White first
            // and after the extra, paid pass with Black first.
            assert_eq!(
                solve_after(&game, &root, Resources::default(), &waited),
                Ok(expected.clone()),
                "permanent wait with {turn:?} first",
            );
            if turn == Color::White {
                assert_eq!(
                    solve_with_rule(
                        &game,
                        &root,
                        Resources::default(),
                        &waited,
                        None,
                        PassRule::Infinite
                    ),
                    Ok(Value::Alive),
                );
            }
        }
        assert_eq!(
            solve_after(&game, &root, Resources::default(), &Vec::from(line.moves)),
            Ok(expected),
        );
    }
}

#[test]
fn explicit_one_move_problems_reach_a_board_terminal() {
    for (slug, side, move_point, expected) in [
        ("one_move_capture", Side::Attack, "ab", BoardResult::Dead),
        ("one_move_two_eyes", Side::Defense, "cb", BoardResult::Alive),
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
        assert_eq!(game.terminal(&problem.board), None);
        let index = points
            .iter()
            .position(|p| p.to_sgf() == move_point)
            .unwrap();
        let after = game.place(&problem.board, side, index).unwrap();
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
