use tsumego_fixtures::{load_sgf_fixture_cases, sgf_fixture_root};
use tsumego_sgf::load_setup;

#[test]
fn finite_board_proofs_agree_with_the_spec_solver_and_leave_ko_open() {
    use tsumego_core::solver::tsumego_spec::{
        MoveRanker, OutputMode, Value, DEFAULT_CNN_MIN_CANDIDATES,
    };

    for name in ["cap-001", "chosei-001", "ko-001"] {
        let path = sgf_fixture_root().join(format!("../benchmarks/spec-v1/{name}.sgf"));
        let game = load_setup(&path).unwrap().game().unwrap();
        let exact = game
            .solve_breadth_first(
                100_000,
                Some(MoveRanker::bundled()),
                DEFAULT_CNN_MIN_CANDIDATES,
            )
            .unwrap()
            .solution
            .unwrap()
            .value;
        assert_eq!(
            game.solve(100_000, OutputMode::Value)
                .unwrap()
                .solution
                .unwrap()
                .value,
            exact,
            "{name}"
        );
        let result = game
            .prove_board_terminal(
                100_000,
                Some(MoveRanker::bundled_proof_cost()),
                DEFAULT_CNN_MIN_CANDIDATES,
            )
            .unwrap();
        if matches!(exact, Value::Ko(_)) {
            assert!(result.solution.is_none(), "{name}");
        } else {
            assert_eq!(result.solution.unwrap().value, exact, "{name}");
        }
        let shared = game
            .solve_with_shared_proof(
                100_000,
                Some(MoveRanker::bundled_proof_cost()),
                DEFAULT_CNN_MIN_CANDIDATES,
            )
            .unwrap();
        assert_eq!(shared.solution.unwrap().value, exact, "{name}");
        let solved = game
            .solve(100_000, OutputMode::ValueLine)
            .unwrap()
            .solution
            .unwrap();
        assert_eq!(solved.value, exact, "{name}");
        assert!(!solved.initial_complete);
        let line = solved.line.unwrap();
        let root = game
            .solve(100_000, OutputMode::InitialValues)
            .unwrap()
            .solution
            .unwrap();
        assert!(root.initial_complete && root.line.is_none(), "{name}");
        assert_eq!(root.value, exact, "{name}");
        // Reconstructing the line may need fresh comparisons after a
        // propagated root proof. Verify every move with its actual history.
        let mut prefix = Vec::new();
        let mut position = root;
        for step in line.steps {
            assert!(
                position.initial.contains(&(step.point, exact)),
                "{name} {prefix:?}"
            );
            prefix.push(step.point);
            position = game
                .continue_after(&prefix, 100_000, Some(OutputMode::InitialValues))
                .unwrap()
                .report
                .unwrap()
                .solution
                .unwrap();
            assert!(position.initial_complete, "{name} {prefix:?}");
            assert_eq!(position.value, exact, "{name} {prefix:?}");
        }
        assert!(position.initial.is_empty(), "{name} {prefix:?}");
    }
}

#[test]
fn multiple_targets_need_an_area_but_can_be_imported_as_a_draft() {
    let mut setup =
        load_setup(&sgf_fixture_root().join("cases/target_multiple/problem.sgf")).unwrap();
    assert_eq!(setup.targets.len(), 2);
    assert!(setup.game().err().unwrap().contains("Missing XQ"));
    setup.move_points = Some(vec![tsumego_core::Point::new(1, 2)]);
    assert!(setup.game().is_ok());
}

#[test]
fn cases_manifest_validate_and_life() {
    use tsumego_core::solver::tsumego_spec::{OutputMode, DEFAULT_MOVE_BUDGET};
    let root = sgf_fixture_root();
    for case in load_sgf_fixture_cases(&root).unwrap() {
        let name = &case.slug;
        let setup = match load_setup(&root.join(&case.file)) {
            Ok(setup) => setup,
            Err(error) => {
                assert_eq!(case.expected_load, error.stable_tag(), "{name}");
                continue;
            }
        };
        assert_eq!(case.expected_load, "ok", "{name}");
        if case.expected_validate == "-" {
            continue;
        }
        let game = match setup.game() {
            Ok(game) => game,
            Err(error) => {
                assert_eq!(case.expected_validate, error, "{name}");
                continue;
            }
        };
        assert_eq!(case.expected_validate, "ok", "{name}");
        if case.expected_life != "-" {
            let report = game.solve(DEFAULT_MOVE_BUDGET, OutputMode::Value).unwrap();
            let status = report.solution.map_or("Unknown", |s| s.value.status_name());
            assert_eq!(case.expected_life, status, "{name}");
        }
    }
}
