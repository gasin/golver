use super::*;
use tsumego_core::Color::{Black, White};

fn fixture(stones: &str, turn: tsumego_core::Color) -> Shape {
    let mask = stones
        .split_whitespace()
        .map(|s| shape::bit(Point::new(s.as_bytes()[0] - b'a', s.as_bytes()[1] - b'a')))
        .sum::<u16>();
    let n = mask.count_ones();
    shape::enumerate(n, n)
        .into_iter()
        .find(|s| s.black == mask && s.turn == turn)
        .unwrap()
}

fn candidate(shape: Shape) -> Puzzle {
    let args = Args::parse_from(["corner4", "unused"]);
    let Decision::Keep(p) = assess(shape, &args).unwrap() else {
        panic!("expected survivor")
    };
    *p
}

#[test]
fn reflection_and_target_ties() {
    let cases = shape::enumerate(1, 8);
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
fn reject_short_alternative_even_when_recorded_line_is_long() {
    let shape = fixture("aa ab ac bc cd da db", Black);
    let game = shape.setup().game().unwrap();
    let path = game.forced_line(20_000).unwrap().unwrap();
    assert_eq!(path.steps.len(), 6);
    assert!(short_finish(&game, &mut vec![path.steps[0].play], path.value, 500_000).unwrap());
}

#[test]
fn merge_openings_and_keep_the_longer_line() {
    let a = candidate(fixture("aa ab ad bb bc bd dd", Black));
    let b = candidate(fixture("aa ab bb bc bd db dd", Black));
    let c = candidate(fixture("aa ab ad bb bc bd db dd", White));
    assert_ne!(a.solution[0], b.solution[0]);
    assert_eq!(a.key, b.key);
    assert!(contains(&a, &c));
    let mut counts = BTreeMap::new();
    let selected = select(vec![c, b, a], &mut counts);
    assert_eq!(counts["converging"], 1);
    assert_eq!(counts["included"], 1);
    assert_eq!(selected.len(), 1);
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
        let game = tsumego_sgf::parse_setup(puzzle["sgf"].as_str().unwrap())
            .unwrap()
            .game()
            .unwrap();
        let result = solve(&game, &[], OutputMode::InitialValues, budget).unwrap();
        assert_eq!(answer["value"], result.value.to_string(), "{id}");
        let best: Vec<_> = result
            .initial
            .iter()
            .filter(|&&(_, value)| value == result.value)
            .map(|&(point, _)| coord(point))
            .collect();
        assert_eq!(best, [answer["first"].as_str().unwrap()], "{id}");
    }
}
