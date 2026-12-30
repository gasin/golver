use tsumego_fixtures::{load_sgf_fixture_cases, sgf_fixture_root};
use tsumego_sgf::load_setup;

#[test]
fn public_benchmark_lines_preserve_the_value_at_every_ply() {
    use std::collections::BTreeMap;
    use tsumego_core::solver::tsumego_spec::{OutputMode, DEFAULT_MOVE_BUDGET};

    #[derive(serde::Deserialize)]
    struct Suite {
        cases: BTreeMap<String, String>,
    }
    let suite: Suite =
        serde_json::from_str(include_str!("../../../fixtures/benchmarks/spec-v2.json")).unwrap();
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    assert!(!suite.cases.is_empty());
    for (name, path) in suite.cases {
        let game = load_setup(&root.join(path)).unwrap().game().unwrap();
        // Keep the original three fixed outcomes and their smaller budget.
        let expected = match name.as_str() {
            "cap-001" => Some("Dead"),
            "chosei-001" => Some("Alive"),
            "ko-001" => Some("Ko(0,1/2,0,0,1/4)"),
            _ => None,
        };
        let work = if expected.is_some() {
            100_000
        } else {
            DEFAULT_MOVE_BUDGET
        };
        let solve = |mode| {
            game.solve(work, mode)
                .unwrap()
                .solution
                .unwrap_or_else(|| panic!("{name}: missing value"))
        };
        let exact = solve(OutputMode::Value).value;
        if let Some(expected) = expected {
            assert_eq!(exact.to_string(), expected, "{name}");
        }
        let solved = solve(OutputMode::ValueLine);
        assert_eq!(solved.value, exact, "{name}");
        assert!(!solved.initial_complete);
        let line = solved
            .line
            .unwrap_or_else(|| panic!("{name}: missing line"));
        let mut position = solve(OutputMode::InitialValues);
        assert!(
            position.initial_complete && position.line.is_none(),
            "{name}"
        );
        assert_eq!(position.value, exact, "{name}");

        // Ties are valid. Replay the full prefix to retain bans, resources and revisits.
        let mut prefix = Vec::new();
        for step in line.steps {
            assert!(
                position.initial.contains(&(step.point, exact)),
                "{name} {prefix:?}: {:?} does not preserve {exact}",
                step.point
            );
            prefix.push(step.point);
            let next = game
                .continue_after(&prefix, work, Some(OutputMode::InitialValues))
                .unwrap_or_else(|e| panic!("{name} {prefix:?}: {e}"));
            position = next
                .report
                .unwrap()
                .solution
                .unwrap_or_else(|| panic!("{name} {prefix:?}: missing value"));
            assert!(position.initial_complete, "{name} {prefix:?}");
            assert_eq!(
                position.initial.len(),
                next.legal_moves.len(),
                "{name} {prefix:?}"
            );
            assert_eq!(position.value, exact, "{name} {prefix:?}");
        }
        assert!(
            position.initial.is_empty(),
            "{name}: line ends before a terminal"
        );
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
fn cases_manifest_load_validate_and_life() {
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
