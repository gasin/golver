use std::path::Path;

use tsumego_core::solver::game_model::{
    solve_with_rule, Game, Move, PassRule, Resources, Side, Value,
};
use tsumego_core::solver::local_game::LocalGame;
use tsumego_integration::ko_scenarios::{load_case_problem, load_scenarios};
use tsumego_sgf::{load_sgf_fixture_cases, parse_sgf_with_move_points};

#[test]
fn compare_ko_rule_expectations() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/sgf");
    let cases = load_sgf_fixture_cases(&root).expect("load fixture cases");
    let mut checked = 0;
    for case in cases {
        let scenarios = load_scenarios(&root, &case.slug).unwrap_or_else(|error| panic!("{error}"));
        if scenarios.is_empty() {
            continue;
        }
        let (base, points) =
            load_case_problem(&root, &case).unwrap_or_else(|error| panic!("{error}"));
        let points = points.unwrap_or_else(|| panic!("{}: XQ is required", case.slug));
        for (name, scenario) in scenarios {
            let id = format!("{}/{name}", case.slug);
            let problem = scenario
                .problem(&base)
                .unwrap_or_else(|error| panic!("{id}: {error}"));
            let game =
                LocalGame::new(&problem, &points).unwrap_or_else(|error| panic!("{id}: {error}"));
            let defender = problem.board.cell(problem.target).flatten().unwrap().color;
            let finite = scenario
                .first_pass_revisit
                .value(defender, PassRule::FirstRevisit, &id);
            let infinite = scenario
                .infinite_pass
                .value(defender, PassRule::Infinite, &id);
            let source = if scenario.reference_only {
                "reference"
            } else {
                "Rust"
            };
            let change = if scenario.first_pass_revisit == scenario.infinite_pass {
                "same"
            } else {
                "changed"
            };
            println!(
                "{id} [{change}, {source}] {:?} → {:?}",
                scenario.first_pass_revisit, scenario.infinite_pass
            );
            if scenario.reference_only {
                continue;
            }
            for (rule, expected) in [
                (PassRule::FirstRevisit, finite),
                (PassRule::Infinite, infinite),
            ] {
                let moves = scenario
                    .moves(rule, &points)
                    .unwrap_or_else(|error| panic!("{id}: {error}"));
                let budget = scenario.move_budget.unwrap_or(250_000);
                let actual = solve_with_rule(
                    &game,
                    &game.initial_position(),
                    Resources::default(),
                    &moves,
                    Some(budget),
                    rule,
                );
                assert_eq!(actual, Ok(expected), "{id} / {rule:?}");
            }
            checked += 1;
        }
    }
    assert!(checked > 0, "no first_pass_revisit expectations checked");
}

#[test]
fn neutral_cycle_replays_twice_beyond_the_first_revisit() {
    let sgf = include_str!("../../../fixtures/sgf/traces/neutral_pass_cycle.sgf");
    let (problem, points) = parse_sgf_with_move_points(sgf, 9).unwrap();
    let points = points.unwrap();
    let game = LocalGame::new(&problem, &points).unwrap();
    let root = game.initial_position();
    assert_eq!(game.terminal(&root.board), None);

    // The problem loader reads setup. This trace has one linear SGF sequence
    // containing only B[] and W[] move properties after that setup.
    let moves: Vec<_> = sgf
        .trim()
        .strip_suffix(')')
        .unwrap()
        .split(';')
        .skip(2)
        .map(|node| {
            let (color, value) = node.split_once('[').unwrap();
            let side = match color {
                "W" => Side::Defense,
                "B" => Side::Attack,
                _ => panic!("unexpected color {color}"),
            };
            let coord = value.strip_suffix(']').unwrap();
            let mv = if coord.is_empty() {
                Move::Pass
            } else {
                Move::Play(
                    points
                        .iter()
                        .position(|p| p.to_sgf() == coord)
                        .expect("point in XQ"),
                )
            };
            (side, mv)
        })
        .collect();
    assert_eq!(moves.len(), 16);
    let mut position = root.clone();
    for _ in 0..2 {
        let mut seen = vec![root.clone()];
        let mut returns = Vec::new();
        let mut passes = Vec::new();
        for (i, &(side, mv)) in moves.iter().enumerate() {
            assert_eq!(side, position.turn);
            let after = match mv {
                Move::Pass => {
                    passes.push((i + 1, side));
                    position.board.clone()
                }
                Move::Play(point) => {
                    assert!(
                        !position.ko_bans[point],
                        "unexpected ko charge at ply {}",
                        i + 1
                    );
                    game.place(&position.board, side, point)
                        .expect("legal placement")
                }
            };
            position.turn = side.opponent();
            position.ko_bans = (0..points.len())
                .map(|p| game.place(&after, position.turn, p).as_ref() == Some(&position.board))
                .collect();
            position.board = after;
            assert_eq!(game.terminal(&position.board), None);
            if let Some(previous) = seen.iter().position(|p| *p == position) {
                returns.push((i + 1, previous));
            }
            seen.push(position.clone());
        }
        assert_eq!(position, root);
        assert_eq!(
            passes,
            [
                (1, Side::Defense),
                (7, Side::Defense),
                (10, Side::Attack),
                (12, Side::Attack)
            ]
        );
        assert_eq!(returns, [(13, 7), (14, 8), (16, 0)]);
    }
    // Between plies 7 and 13 attack passes twice. The current repeat rule
    // adjudicates this prefix before the full neutral circuit at ply 16.
    let prefix: Vec<_> = moves[..13].iter().map(|&(_, mv)| mv).collect();
    assert_eq!(
        solve_with_rule(
            &game,
            &root,
            Resources::default(),
            &prefix,
            Some(64),
            PassRule::Infinite
        ),
        Ok(Value::Dead)
    );
}
