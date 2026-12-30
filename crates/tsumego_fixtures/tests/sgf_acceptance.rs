use tsumego_fixtures::{load_sgf_fixture_cases, sgf_fixture_root};
use tsumego_sgf::load_setup;

#[test]
fn all_output_modes_match_known_capture_repetition_and_ko_values() {
    use tsumego_core::solver::tsumego_spec::OutputMode;

    for (name, expected) in [
        ("cap-001", "Dead"),
        ("chosei-001", "Alive"),
        ("ko-001", "Ko(0,1/2,0,0,1/4)"),
    ] {
        let path = sgf_fixture_root().join(format!("../benchmarks/spec-v1/{name}.sgf"));
        let game = load_setup(&path).unwrap().game().unwrap();
        let exact = game
            .solve(100_000, OutputMode::Value)
            .unwrap()
            .solution
            .unwrap()
            .value;
        assert_eq!(exact.to_string(), expected, "{name}");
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
fn collecting_cnn_examples_preserves_the_value_search() {
    use tsumego_core::solver::tsumego_spec::{MoveRanker, OutputMode, DEFAULT_CNN_MIN_CANDIDATES};

    let path = sgf_fixture_root().join("../benchmarks/spec-v1/ko-004.sgf");
    let game = load_setup(&path).unwrap().game().unwrap();
    let solve = |limit| {
        let (report, examples) = game
            .solve_with_order(
                100_000,
                OutputMode::Value,
                Some(MoveRanker::bundled()),
                DEFAULT_CNN_MIN_CANDIDATES,
                limit,
            )
            .unwrap();
        let mut bytes = Vec::new();
        examples.write(&mut bytes).unwrap();
        (report, bytes)
    };
    let (plain, header) = solve(0);
    let (sampled, data) = solve(512);
    assert!(data.starts_with(&header) && data.len() > header.len());
    assert_eq!(
        sampled.solution.unwrap().value,
        plain.solution.unwrap().value
    );
    assert_eq!(sampled.rule_states, plain.rule_states);
    assert_eq!(sampled.attack_states, plain.attack_states);
    assert_eq!(sampled.board_states, plain.board_states);
    assert_eq!(sampled.generated_moves, plain.generated_moves);
    assert_eq!(sampled.board_layouts, plain.board_layouts);
}

#[test]
fn multiple_targets_need_an_area_but_can_be_imported_as_a_draft() {
    let mut setup =
        load_setup(&sgf_fixture_root().join("cases/target_multiple/problem.sgf")).unwrap();
    assert_eq!(setup.problem.targets.len(), 2);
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

#[test]
fn trial_replay_and_exact_search_share_the_pass_loop_ruling() {
    use tsumego_core::solver::tsumego_spec::{End, OutputMode, PassLoop, RevisitReason};
    use tsumego_core::Point;
    let root = sgf_fixture_root().join("../benchmarks/spec-v1");
    for (id, prefix, ruling, value) in [
        (
            "ko-005",
            vec![],
            PassLoop::Finite {
                attack: 1,
                defense: 2,
            },
            "Ko(-1/2,0,3/2,-1/4,0)",
        ),
        ("seki-001", vec![], PassLoop::Infinite, "Alive"),
        (
            "bent-001",
            vec![],
            PassLoop::Zero { escaped: false },
            "Dead",
        ),
        (
            "bent-001",
            vec![Some(Point::new(0, 1))],
            PassLoop::Zero { escaped: true },
            "Ko(1/2,0,0,1/4,0)",
        ),
    ] {
        let game = load_setup(&root.join(format!("{id}.sgf")))
            .unwrap()
            .game()
            .unwrap();
        let mut moves = prefix;
        let start = moves.len();
        moves.extend([None, None]);
        for mode in [
            None,
            Some(OutputMode::ValueLine),
            Some(OutputMode::InitialValues),
        ] {
            let state = game.continue_after(&moves, 100_000, mode).unwrap();
            assert!(state.legal_moves.is_empty());
            assert_eq!(state.revisits.len(), 1);
            assert_eq!(state.revisits[0].first_seen_at, start);
            assert_eq!(
                state.revisits[0].reason,
                RevisitReason::BalancedPassLoop(ruling)
            );
            let solution = state.report.unwrap().solution.unwrap();
            assert_eq!(solution.value.to_string(), value);
            if mode == Some(OutputMode::ValueLine) {
                let line = solution.line.unwrap();
                assert!(line.steps.is_empty());
                assert_eq!(
                    line.end,
                    End::PassLoop {
                        first_seen_at: start,
                        ruling
                    }
                );
            }
        }
        moves.push(None);
        assert!(game.continue_after(&moves, 100_000, None).is_err());
    }
}
