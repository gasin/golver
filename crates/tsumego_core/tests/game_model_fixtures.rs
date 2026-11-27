use std::collections::HashMap;

use serde::Deserialize;
use tsumego_core::solver::game_model::{
    solve_with_budget, solve_with_report_for_rule, solve_with_rule, BoardResult, Game, Move,
    PassConsumption, PassRule, Position, Resources, Side, TieBreak, Value,
};

#[derive(Clone, Copy, Debug, Deserialize, Eq, Hash, PartialEq)]
#[serde(rename_all = "snake_case")]
enum FixtureSide {
    Attack,
    Defense,
}

impl From<FixtureSide> for Side {
    fn from(side: FixtureSide) -> Self {
        match side {
            FixtureSide::Attack => Self::Attack,
            FixtureSide::Defense => Self::Defense,
        }
    }
}

impl From<Side> for FixtureSide {
    fn from(side: Side) -> Self {
        match side {
            Side::Attack => Self::Attack,
            Side::Defense => Self::Defense,
        }
    }
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "camelCase")]
struct FixtureResources {
    passes: i64,
    ko_threats: i64,
}

impl From<FixtureResources> for Resources {
    fn from(resources: FixtureResources) -> Self {
        Self {
            passes: resources.passes,
            ko_threats: resources.ko_threats,
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Status {
    Alive,
    Dead,
    Ko,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(untagged)]
enum ExpectedPass {
    Once(FixtureSide),
    Infinite { repeat: [FixtureSide; 2] },
}

impl From<ExpectedPass> for PassConsumption {
    fn from(pass: ExpectedPass) -> Self {
        match pass {
            ExpectedPass::Once(side) => Self::Once(side.into()),
            ExpectedPass::Infinite {
                repeat: [first, second],
            } => {
                assert_ne!(first, second);
                Self::Infinite(first.into())
            }
        }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Expected {
    status: Status,
    entry_resources: FixtureResources,
    passes: Vec<ExpectedPass>,
    ko_threats: Vec<FixtureSide>,
}

impl From<&Expected> for Value {
    fn from(expected: &Expected) -> Self {
        let entry_resources = expected.entry_resources.into();
        let tie_break = TieBreak {
            passes: expected
                .passes
                .iter()
                .copied()
                .map(PassConsumption::from)
                .collect(),
            ko_threats: expected
                .ko_threats
                .iter()
                .copied()
                .map(Side::from)
                .collect(),
        };
        let value = match expected.status {
            Status::Ko => {
                return Self::Ko {
                    entry_resources,
                    tie_break,
                }
            }
            Status::Alive => Self::Alive,
            Status::Dead => Self::Dead,
        };
        assert_eq!(entry_resources, Resources::default());
        assert_eq!(tie_break, TieBreak::default());
        value
    }
}

// Infinite pass streams can compare equal even when their recorded spans
// differ. The fixtures specify the representation returned to callers.
fn assert_fixture_value(actual: &Value, expected: Value, context: &str) {
    assert_eq!(actual, &expected, "{context}");
    if let (
        Value::Ko { tie_break: got, .. },
        Value::Ko {
            tie_break: want, ..
        },
    ) = (actual, expected)
    {
        assert_eq!(got.passes, want.passes, "{context}");
        assert_eq!(got.ko_threats, want.ko_threats, "{context}");
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum FixtureBoardResult {
    Alive,
    Dead,
}

impl From<FixtureBoardResult> for BoardResult {
    fn from(result: FixtureBoardResult) -> Self {
        match result {
            FixtureBoardResult::Alive => Self::Alive,
            FixtureBoardResult::Dead => Self::Dead,
        }
    }
}

#[derive(Deserialize)]
struct Check {
    path: Vec<Option<usize>>,
    expected: Option<Expected>,
    #[serde(rename = "infiniteExpected")]
    infinite_expected: Option<Expected>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Root {
    name: String,
    board: usize,
    side: FixtureSide,
    ko_bans: Vec<usize>,
    initial_resources: FixtureResources,
    checks: Vec<Check>,
}

#[derive(Deserialize)]
struct Placement {
    board: usize,
    side: FixtureSide,
    point: usize,
    next: usize,
}

#[derive(Deserialize)]
struct Terminal {
    board: usize,
    result: FixtureBoardResult,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Fixture {
    name: String,
    board_count: usize,
    point_count: usize,
    placements: Vec<Placement>,
    terminals: Vec<Terminal>,
    roots: Vec<Root>,
}

struct FixtureGame {
    point_count: usize,
    placements: HashMap<(usize, FixtureSide, usize), usize>,
    terminals: HashMap<usize, BoardResult>,
}

impl Game for FixtureGame {
    type Board = usize;

    fn point_count(&self) -> usize {
        self.point_count
    }

    fn terminal(&self, board: &usize) -> Option<BoardResult> {
        self.terminals.get(board).copied()
    }

    fn place(&self, board: &usize, side: Side, point: usize) -> Option<usize> {
        self.placements.get(&(*board, side.into(), point)).copied()
    }
}

#[test]
fn trace_stops_after_proving_a_one_move_capture() {
    let game = FixtureGame {
        point_count: 1,
        placements: HashMap::from([((0, FixtureSide::Attack, 0), 1)]),
        terminals: HashMap::from([(1, BoardResult::Dead)]),
    };
    let root = Position::initial(0, Side::Attack, 1);
    let report =
        solve_with_report_for_rule(&game, &root, Resources::default(), 1, PassRule::Infinite);
    let line = report.result.unwrap();
    assert_eq!(line.value, Value::Dead);
    assert_eq!(line.moves, [Move::Play(0)]);
    assert_eq!(report.stats.total_moves(), 1);
}

#[test]
fn search_tries_a_continuing_board_move_before_the_initial_pass() {
    let game = FixtureGame {
        point_count: 1,
        placements: HashMap::from([
            ((0, FixtureSide::Attack, 0), 1),
            ((1, FixtureSide::Attack, 0), 2),
        ]),
        terminals: HashMap::from([(2, BoardResult::Dead)]),
    };
    let root = Position::initial(0, Side::Attack, 1);
    assert_eq!(
        solve_with_budget(&game, &root, Resources::default(), 3),
        Ok(Value::Dead)
    );
}

#[test]
fn matches_lean_game_model_fixtures() {
    let fixtures: Vec<Fixture> =
        serde_json::from_str(include_str!("../../../fixtures/game_model/cases.json")).unwrap();
    assert!(!fixtures.is_empty());
    for fixture in fixtures {
        let mut game = FixtureGame {
            point_count: fixture.point_count,
            placements: HashMap::new(),
            terminals: HashMap::new(),
        };
        for row in fixture.placements {
            assert!(row.board < fixture.board_count && row.next < fixture.board_count);
            assert!(row.point < fixture.point_count);
            let previous = game
                .placements
                .insert((row.board, row.side, row.point), row.next);
            assert!(
                previous.is_none(),
                "duplicate placement in {}",
                fixture.name
            );
        }
        for row in fixture.terminals {
            assert!(row.board < fixture.board_count);
            let previous = game.terminals.insert(row.board, row.result.into());
            assert!(previous.is_none(), "duplicate terminal in {}", fixture.name);
        }
        for root in fixture.roots {
            assert!(root.board < fixture.board_count);
            let mut position = Position::initial(root.board, root.side.into(), fixture.point_count);
            for point in root.ko_bans {
                position.ko_bans[point] = true;
            }
            let check_trace = |rule| {
                let line = solve_with_report_for_rule(
                    &game,
                    &position,
                    root.initial_resources.into(),
                    usize::MAX,
                    rule,
                )
                .result
                .unwrap_or_else(|error| panic!("{} / {}: {error}", fixture.name, root.name));
                let replay = solve_with_rule(
                    &game,
                    &position,
                    root.initial_resources.into(),
                    &Vec::from(line.moves.clone()),
                    None,
                    rule,
                )
                .unwrap();
                assert_eq!(line.value, replay, "{} / {}", fixture.name, root.name);
                if let Value::Ko { tie_break, .. } = &line.value {
                    let intervals = tie_break
                        .passes
                        .iter()
                        .filter(|pass| matches!(pass, PassConsumption::Infinite(_)))
                        .count();
                    assert_eq!(intervals, line.infinite_passes.len());
                    for &index in &line.infinite_passes {
                        assert_eq!(line.moves[index], Move::Pass);
                        assert_eq!(line.moves[index + 1], Move::Pass);
                    }
                }
                line
            };
            assert!(!root.checks.is_empty(), "{}", root.name);
            for check in &root.checks {
                assert!(
                    check.expected.is_some() || check.infinite_expected.is_some(),
                    "{} / {:?}: missing rule expectation",
                    root.name,
                    check.path
                );
            }
            for rule in [PassRule::FirstRevisit, PassRule::Infinite] {
                let checks: Vec<_> = root
                    .checks
                    .iter()
                    .filter_map(|check| {
                        let expected = match rule {
                            PassRule::FirstRevisit => check.expected.as_ref(),
                            PassRule::Infinite => check.infinite_expected.as_ref(),
                            PassRule::AttackDuty => {
                                unreachable!("this fixture covers the legacy rules")
                            }
                        }?;
                        Some((check.path.as_slice(), expected))
                    })
                    .collect();
                if checks.is_empty() {
                    continue;
                }
                let context = format!("{} / {} / {rule:?}", fixture.name, root.name);
                let has_path = |path: &[Option<usize>]| checks.iter().any(|(p, _)| *p == path);
                assert!(has_path(&[]), "{context}: missing root check");
                if game.terminal(&position.board).is_none() {
                    assert!(has_path(&[None]), "{context}: missing initial pass");
                    for point in 0..game.point_count() {
                        if game.place(&position.board, position.turn, point).is_some() {
                            assert!(
                                has_path(&[Some(point)]),
                                "{context}: missing initial play {point}"
                            );
                        }
                    }
                }
                let line = check_trace(rule);
                for (path, expected) in checks {
                    let moves: Vec<_> = path
                        .iter()
                        .map(|p| p.map_or(Move::Pass, Move::Play))
                        .collect();
                    let context = format!("{context} / {moves:?}");
                    let value = solve_with_rule(
                        &game,
                        &position,
                        root.initial_resources.into(),
                        &moves,
                        None,
                        rule,
                    )
                    .unwrap_or_else(|error| panic!("{context}: {error}"));
                    assert_fixture_value(&value, Value::from(expected), &context);
                    if moves.is_empty() {
                        assert_fixture_value(&line.value, Value::from(expected), &context);
                    }
                }
            }
        }
    }
}
