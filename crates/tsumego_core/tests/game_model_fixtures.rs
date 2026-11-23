use std::collections::HashMap;

use serde::Deserialize;
use tsumego_core::solver::game_model::{
    solve_after, solve_with_trace, BoardResult, Game, Move, Position, Resources, Side, TieBreak,
    Value,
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

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Expected {
    status: Status,
    entry_resources: FixtureResources,
    passes: Vec<FixtureSide>,
    ko_threats: Vec<FixtureSide>,
}

impl From<Expected> for Value {
    fn from(expected: Expected) -> Self {
        let entry_resources = expected.entry_resources.into();
        let tie_break = TieBreak {
            passes: expected.passes.into_iter().map(Side::from).collect(),
            ko_threats: expected.ko_threats.into_iter().map(Side::from).collect(),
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
    expected: Expected,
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
            let line =
                solve_with_trace(&game, &position, root.initial_resources.into(), usize::MAX)
                    .unwrap_or_else(|error| panic!("{} / {}: {error}", fixture.name, root.name));
            let replay = solve_after(
                &game,
                &position,
                root.initial_resources.into(),
                &Vec::from(line.moves),
            )
            .unwrap();
            assert_eq!(line.value, replay, "{} / {}", fixture.name, root.name);
            assert!(root.checks.iter().any(|check| check.path.is_empty()));
            for check in root.checks {
                let path: Vec<_> = check
                    .path
                    .into_iter()
                    .map(|point| point.map_or(Move::Pass, Move::Play))
                    .collect();
                let context = format!("{} / {} / {path:?}", fixture.name, root.name);
                let actual = if path.is_empty() {
                    Ok(line.value.clone())
                } else {
                    solve_after(&game, &position, root.initial_resources.into(), &path)
                };
                let actual = actual.unwrap_or_else(|error| panic!("{context}: {error}"));
                assert_eq!(actual, Value::from(check.expected), "{context}");
            }
        }
    }
}
