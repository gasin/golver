use super::book::{self, coord};
use super::selection::{
    assess, contains, matches_original_opening, same_opening, select, solve, Decision, Puzzle,
};
use super::{checkpoint, shape, Args, Check, Json};
use clap::Parser;
use shape::Shape;
use std::{collections::BTreeMap, fs};
use tsumego_core::solver::tsumego_spec::{OutputMode, Solution, Value};
use tsumego_core::Color::{Black, White};
use tsumego_core::Point;

fn fixture(stones: &str, turn: tsumego_core::Color) -> Shape {
    let mask = stones
        .split_whitespace()
        .map(|s| shape::bit(Point::new(s.as_bytes()[0] - b'a', s.as_bytes()[1] - b'a')))
        .sum::<u32>();
    let n = mask.count_ones();
    shape::enumerate(4, n, n)
        .into_iter()
        .find(|s| s.black == mask && s.turn == turn)
        .unwrap()
}

fn candidate(shape: Shape) -> Puzzle {
    // Test deduplication on solved inputs independently of the screening budget.
    let mut args = Args::parse_from(["corner4", "unused"]);
    args.budget = args.verify_budget;
    let Decision::Keep(p) = assess(shape, &args).unwrap() else {
        panic!("expected survivor")
    };
    *p
}

#[test]
fn reflection_and_target_ties() {
    let cases = shape::enumerate(4, 1, 8);
    assert_eq!(cases.len(), 39788);
    assert_eq!(
        cases.iter().filter(|s| s.black.count_ones() >= 7).count(),
        24600
    );
    assert_eq!(fixture("ab ac ba ca", Black).target, Point::new(0, 1));
    assert_eq!(fixture("aa bc bd", White).target, Point::new(1, 2));
}

#[test]
fn wall_edits_follow_the_target() {
    let s = fixture("ad bd", Black);
    let edits: Vec<_> = s.replacements().collect();
    assert_eq!(edits.len(), 2);
    assert_eq!(edits[0].target, Point::new(1, 3));
    assert_eq!(edits[1].target, s.target);
    assert_eq!(fixture("ad", Black).replacements().count(), 0);
}

#[test]
fn keep_three_forced_decisions_even_with_a_shorter_optimal_pass_loop() {
    let shape = fixture("cb ac dc bd cd", White);
    let puzzle = candidate(shape);
    assert_eq!(puzzle.line.score, 3);
    assert_eq!(puzzle.line.value, Value::Dead);
    // Both lines preserve the value. Only the selected reply forces
    // the player to find a unique move on each of plies 1, 3 and 5.
    let game = shape.joint_setup().game().unwrap();
    let first = puzzle.solution[0];
    let after_pass = solve(&game, &[first, None], OutputMode::InitialValues, 500_000).unwrap();
    assert_eq!(after_pass.value, puzzle.line.value);
    assert!(after_pass.initial.contains(&(None, puzzle.line.value)));
    let end = game
        .continue_after(&[first, None, None], 500_000, None)
        .unwrap();
    assert!(end.legal_moves.is_empty());
    for i in [0, 2, 4] {
        assert_eq!(puzzle.line.steps[i].alternatives.len(), 1);
    }
}

#[test]
fn merge_openings_and_keep_the_longer_line() {
    let a = candidate(fixture("aa ab ad bb bc bd dd", Black));
    let b = candidate(fixture("aa ab bb bc bd db dd", Black));
    let c = candidate(fixture("aa ab ad bb bc bd db dd", White));
    assert_ne!(a.solution[0], b.solution[0]);
    // The same board after db has a new isolated stone, not an original target.
    assert_eq!(a.key[0], b.key[0]);
    assert_ne!(a.key[2], b.key[2]);
    let d = candidate(fixture("aa ab ad bb bc db dd", Black));
    assert_ne!(b.solution[0], d.solution[0]);
    assert_eq!(b.key, d.key);
    assert!(contains(&a, &c));
    let mut counts = BTreeMap::new();
    let selected = select(vec![c, b, a, d], &mut counts);
    assert_eq!(counts["converging"], 1);
    assert_eq!(counts["included"], 1);
    assert_eq!(selected.len(), 2);
    let p = &selected[0];
    assert_eq!(p.solution.len(), 8);
    let row = book::record(p, 500_000).unwrap();
    assert_eq!(row["frames"].as_array().unwrap().len(), 9);
    assert_eq!(row["solution"][0], "db");
    assert!(row["options"]["0"]["ca"]["same"].is_object());
}

#[test]
fn unresolved_is_not_a_rejection() {
    let args = Args::parse_from(["corner4", "unused", "--budget", "1"]);
    assert!(matches!(
        assess(fixture("aa ab ad bb bc bd dd", Black), &args),
        Err("screen budget")
    ));
}

#[test]
fn export_requires_current_screen_even_with_the_same_rules_and_threshold() {
    for source in [
        include_str!("../../../collections/corner4/run.json"),
        include_str!("../../../collections/corner5x4/run.json"),
    ] {
        let mut run: Json = serde_json::from_str(source).unwrap();
        super::collection::check_run(&run).unwrap();
        run["screen_revision"] = Json::from(1);
        assert!(super::collection::check_run(&run).is_err());
        run.as_object_mut().unwrap().remove("screen_revision");
        assert!(super::collection::check_run(&run).is_err());
    }
}

#[test]
fn published_corner4_has_unique_optimal_openings() {
    let puzzles: Vec<Json> =
        serde_json::from_str(include_str!("../../../collections/corner4/puzzles.json")).unwrap();
    let expected: Vec<Json> =
        serde_json::from_str(include_str!("../../../collections/corner4/expected.json")).unwrap();
    let run: Json =
        serde_json::from_str(include_str!("../../../collections/corner4/run.json")).unwrap();
    let budget = run["verify_budget"].as_u64().unwrap();
    assert_eq!(
        puzzles.len(),
        run["counts"]["kept"].as_u64().unwrap() as usize
    );
    assert_eq!(puzzles.len(), expected.len());
    let answers: BTreeMap<_, _> = expected
        .iter()
        .map(|row| (row["id"].as_str().unwrap(), row))
        .collect();
    assert_eq!(answers.len(), puzzles.len());
    for puzzle in puzzles {
        let id = puzzle["id"].as_str().unwrap();
        let answer = answers[id];
        let setup = tsumego_sgf::parse_setup(puzzle["sgf"].as_str().unwrap()).unwrap();
        let mask = u32::from_str_radix(id.split('-').nth(1).unwrap(), 16).unwrap();
        let shape = Shape::from_mask(4, mask, setup.problem.to_play).unwrap();
        assert_eq!(setup.to_sgf(), shape.joint_setup().to_sgf(), "{id}");
        let game = setup.game().unwrap();
        let result = solve(&game, &[], OutputMode::InitialValues, budget).unwrap();
        assert_eq!(answer["value"], result.value.to_string(), "{id}");
        let best: Vec<_> = result
            .initial
            .iter()
            .filter(|&&(_, value)| value == result.value)
            .map(|&(point, _)| coord(point))
            .collect();
        assert_eq!(best, [answer["first"].as_str().unwrap()], "{id}");
        let first = best[0].as_bytes();
        assert!(
            matches_original_opening(
                shape,
                Point::new(first[0] - b'a', first[1] - b'a'),
                result.value,
                budget
            )
            .unwrap(),
            "{id}"
        );
    }
}

fn wide(stones: &str, turn: tsumego_core::Color) -> Shape {
    let mask = stones
        .split_whitespace()
        .map(|s| shape::bit(Point::new(s.as_bytes()[0] - b'a', s.as_bytes()[1] - b'a')))
        .sum();
    Shape::from_mask(5, mask, turn).unwrap()
}

#[test]
fn rectangular_room_preserves_the_fifth_column() {
    assert_eq!(shape::enumerate(5, 1, 8).len(), 527898);
    let s = wide("da ea ed", Black);
    let board = s.joint_setup();
    assert_eq!(board.move_points.unwrap().len(), 20);
    assert_eq!(s.replacements().count(), 2);
    assert_eq!(s.cropped().unwrap().black, shape::bit(Point::new(3, 0)));
    assert!(wide("ea eb", White).cropped().is_none());
    assert!(wide("da ea eb ec dc", Black).cropped().is_none());
    assert_eq!(
        board
            .problem
            .board
            .cell(Point::new(4, 3))
            .unwrap()
            .unwrap()
            .color,
        Black
    );
    assert_eq!(
        board
            .problem
            .board
            .cell(Point::new(5, 3))
            .unwrap()
            .unwrap()
            .color,
        White
    );
}

#[test]
fn shrinking_the_wall_detects_an_unchanged_opening() {
    let args = Args::parse_from([
        "corner5x4",
        "unused",
        "--budget",
        "200000",
        "--verify-budget",
        "5000000",
    ]);
    assert!(matches!(
        assess(wide("ac ba cb cc cd db dc ed", White), &args),
        Ok(Decision::Reject("same_as_4x4"))
    ));
    let Decision::Keep(p) = assess(wide("ad ba bb bc cb cc cd ed", Black), &args).unwrap() else {
        panic!("fifth column is essential")
    };
    assert_eq!(p.solution[0], Some(Point::new(4, 1)));
    let row = book::record(&p, args.verify_budget).unwrap();
    assert_eq!(row["frames"][0].as_str().unwrap().len(), 20);
    assert_eq!(row["white"].as_array().unwrap().len(), 10);
}

#[test]
fn require_unique_player_moves_through_ply_five() {
    let args = Args::parse_from([
        "corner5x4",
        "unused",
        "--budget",
        "2000000",
        "--verify-budget",
        "5000000",
    ]);
    for (stones, expected) in [
        ("ab ac bc bd ca db eb ed", 1),
        ("ab ac ad bd ca cd ea", 2),
        ("bb ca cd da dd ea ec", 3),
    ] {
        let shape = wide(stones, White);
        let line = shape
            .joint_setup()
            .game()
            .unwrap()
            .forced_line(args.budget)
            .unwrap()
            .unwrap();
        assert_eq!(line.score, expected);
        assert!(line.stop_moves.len() > 1);
        let result = assess(shape, &args).unwrap();
        if expected < 3 {
            assert!(matches!(result, Decision::Reject("early_choice")));
        } else {
            let Decision::Keep(p) = result else {
                panic!("a choice on ply seven is allowed")
            };
            for i in [0, 2, 4] {
                assert_eq!(p.line.steps[i].alternatives.len(), 1);
            }
        }
    }
}

#[test]
fn checkpoint_retries_unresolved_and_rechecks_survivors() {
    use checkpoint::{batch, Screen};
    let path = std::env::temp_dir().join(format!("golver-corner5-{}.json", std::process::id()));
    let cases = [
        wide("ac ba cb cc cd db dc ed", White),
        wide("ad ba bb bc cb cc cd ed", Black),
    ];
    let mut args = Args::parse_from([
        "corner5x4",
        "unused",
        "--budget",
        "1",
        "--verify-budget",
        "5000000",
    ]);
    let screen = |args: &Args| batch(args, &cases, Some(&path)).unwrap();
    assert!(screen(&args)
        .iter()
        .all(|d| matches!(d, Screen::Pending(_))));
    args.budget = 200_000;
    for _ in 0..2 {
        let rows = screen(&args);
        assert!(matches!(&rows[0],Screen::Rejected(s) if s=="same_as_4x4"));
        assert!(matches!(&rows[1], Screen::Candidate(_)));
    }
    assert!(batch(&args, &cases[1..], Some(&path)).is_err());
    let mut snapshot: Json = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    for index in [0, 1] {
        let original = snapshot[index].clone();
        snapshot[index] = if index == 0 {
            Json::from("old")
        } else {
            Json::from(0)
        };
        fs::write(&path, snapshot.to_string()).unwrap();
        assert!(batch(&args, &cases, Some(&path)).is_err());
        snapshot[index] = original;
    }
    fs::remove_file(path).unwrap();
}

#[test]
fn fast_screen_matches_full_refutations() {
    // Both players, outright wins and ko, plus a short line and non-unique openings.
    for shape in [
        fixture("ab ac cb dc dd", Black),
        fixture("ab bd da db dc dd", White),
        fixture("ab cd da db", Black),
        fixture("aa ad bc bd cc db", White),
        fixture("aa ab ac bc cd da db", Black),
        fixture("aa ab ac bc cd da db", White),
        fixture("aa ab ad bb bc bd dd", White),
        wide("ad ba bb bc cb cc cd ed", Black),
        wide("ac ba cb cc cd db dc ed", White),
    ] {
        let game = shape.joint_setup().game().unwrap();
        let full = game.score_puzzle(5_000_000, true).unwrap().unwrap();
        let screen = game.puzzle_opening(2_000_000, 5_000_000).unwrap();
        let expected = full.steps.first().and_then(|s| s.play);
        assert_eq!(screen.as_ref().map(|s| s.answer), expected, "{shape:?}");
        let Some(opening) = screen else { continue };
        assert_eq!(opening.value, full.value);
        let mistakes: Vec<_> = full
            .refutations
            .iter()
            .filter(|r| !r.replies.is_empty())
            .filter_map(|r| {
                let alt = r
                    .replies
                    .iter()
                    .find(|(m, _)| *m == expected)
                    .map(|&(_, v)| v);
                if alt.is_some_and(|v| v.cmp(&full.value) == r.value.cmp(&full.value)) {
                    None
                } else {
                    Some((r.mistake, alt))
                }
            })
            .collect();
        assert_eq!(opening.mistakes, mistakes, "{shape:?}");
    }
}

fn same_joint_opening(shape: Shape, answer: Point, value: Value, budget: u64) -> Check<bool> {
    let game = shape.joint_setup().game()?;
    let joint = solve(&game, &[], OutputMode::InitialValues, budget)?;
    Ok(same_opening(&joint, answer, value)
        && matches_original_opening(shape, answer, value, budget)?)
}

#[test]
fn white_kills_must_work_against_all_initial_chains_at_once() {
    // The original B8 kills the marked chain but leaves others alive.
    let partial = wide("aa ea ab cc ec ad bd dd", White);
    let b8 = Point::new(1, 1);
    assert_eq!(partial.joint_setup().problem.targets.len(), 6);
    assert!(!same_joint_opening(partial, b8, Value::Dead, 5_000_000).unwrap());
    assert!(same_joint_opening(partial, b8, Value::Dead, 1).is_err());

    // B7 kills every target separately, but together they can force ko.
    let incompatible = wide("ba da ea eb ac ec cd ed", White);
    let b7 = Point::new(1, 2);
    assert!(!same_joint_opening(incompatible, b7, Value::Dead, 5_000_000).unwrap());
    let complete = fixture("ca ab db ac dc cd", White);
    assert!(same_joint_opening(complete, b7, Value::Dead, 5_000_000).unwrap());
}

#[test]
fn joint_opening_preserves_the_exact_value_and_the_only_answer() {
    let budget = 5_000_000;
    for (shape, keep) in [
        // The marked chain lives only at bb. Another chain can live at bc.
        (fixture("ab bd db dc", Black), false),
        // cc and bc now both yield the original ko.
        (wide("aa ad ba da ea eb ec ed", Black), false),
        // bb stays unique, but the ko resource value changes.
        (fixture("bd cc db", Black), false),
        (fixture("ab ac cb dc dd", Black), true),
        (fixture("ab bd da db dc dd", White), true),
    ] {
        let game = shape.single_setup().game().unwrap();
        let opening = game.puzzle_opening(budget, budget).unwrap().unwrap();
        assert_eq!(
            same_joint_opening(shape, opening.answer, opening.value, budget).unwrap(),
            keep,
            "{shape:?}"
        );
    }
}

#[test]
fn joint_targets_can_change_the_correct_continuations() {
    let shape = fixture("aa da cb ac cd", Black);
    let prefix = [Some(Point::new(1, 1)), Some(Point::new(1, 0))];
    let replies = |setup: tsumego_sgf::Setup| {
        let game = setup.game().unwrap();
        let result = solve(&game, &prefix, OutputMode::InitialValues, 5_000_000).unwrap();
        assert_eq!(result.value, Value::Alive);
        let mut moves: Vec<_> = result
            .initial
            .iter()
            .filter(|(_, value)| *value == result.value)
            .map(|(m, _)| coord(*m))
            .collect();
        moves.sort();
        moves
    };
    assert_eq!(replies(shape.single_setup()), ["ca"]);
    assert_eq!(
        replies(shape.joint_setup()),
        ["ad", "bc", "bd", "ca", "cc", "db"]
    );
}

#[test]
fn joint_opening_counts_a_tied_pass() {
    let answer = Point::new(1, 1);
    let tied = Solution {
        value: Value::Alive,
        initial: vec![(Some(answer), Value::Alive), (None, Value::Alive)],
        initial_complete: true,
        line: None,
    };
    assert!(!same_opening(&tied, answer, Value::Alive));
}

#[test]
fn formerly_tied_lines_now_reach_a_terminal() {
    for (stones, decisions) in [
        ("ab ac ad ca cd dc dd ea", 4),
        ("ba cd da dc dd ea eb ec", 8),
    ] {
        let game = wide(stones, White).joint_setup().game().unwrap();
        let line = game.forced_line(2_000_000).unwrap().unwrap();
        assert_eq!(line.score, decisions);
        assert!(line.stop_moves.is_empty());
        let path = line.steps.iter().map(|s| s.play).collect::<Vec<_>>();
        let end = solve(&game, &path, OutputMode::InitialValues, 2_000_000).unwrap();
        assert!(end.initial.is_empty());
        assert_eq!(end.value, line.value);
    }
}
