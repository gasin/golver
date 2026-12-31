//! Native reference checks and an optional comparison against the pre-selection corpus.
use serde_json::{json, Value as Json};
use std::{collections::BTreeSet, fs, path::PathBuf, time::Instant};
use tsumego_core::{
    solver::tsumego_spec::{
        OutputMode, PassLoop, RevisitReason, Solution, Value, DEFAULT_MOVE_BUDGET, SPEC_VERSION,
    },
    Point,
};

fn exact(value: Value) -> Json {
    match value {
        Value::Ko(pair) => json!(pair.map(|x| x.to_string())),
        _ => json!(value.status_name()),
    }
}

fn check_opening(id: &str, s: &Solution, row: &Json) {
    let mut initial = json!({});
    let mut best = BTreeSet::new();
    for &(point, value) in &s.initial {
        let m = move_name(point);
        initial[&m] = exact(value);
        if s.value == value {
            best.insert(m);
        }
    }
    assert_eq!(initial, row["moves"], "{id}");
    assert_eq!(
        best,
        serde_json::from_value(row["optimal_moves"].clone()).unwrap(),
        "{id}"
    );
}

fn ruling_json(ruling: PassLoop) -> Json {
    match ruling {
        PassLoop::Infinite => json!({"kind": "infinite"}),
        PassLoop::Zero { escaped } => json!({"kind": "zero", "escaped": escaped}),
        PassLoop::Finite { attack, defense } => {
            json!({"kind": "finite", "attack": attack, "defense": defense})
        }
    }
}

#[test]
fn native_reference_lines_and_rulings() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let suite: Json =
        serde_json::from_str(include_str!("../../../fixtures/benchmarks/spec-v3.json")).unwrap();
    let fixtures: Json = serde_json::from_str(include_str!(
        "../../../fixtures/benchmarks/reference-v3.json"
    ))
    .unwrap();
    assert_eq!(suite["spec_version"], SPEC_VERSION);
    let cases = fixtures.as_object().unwrap();
    let mut moves = 0;
    for (id, expected) in cases {
        let path = suite["cases"][id.to_ascii_lowercase()].as_str().unwrap();
        let game = tsumego_sgf::load_setup(&root.join(path))
            .unwrap()
            .game()
            .unwrap();
        let line = expected["line"].as_array().unwrap();
        let mut prefix = Vec::new();
        // Follow the reference's tie choices, retaining the full ko and pass history.
        for ply in 0..=line.len() {
            let state = game
                .continue_after(
                    &prefix,
                    DEFAULT_MOVE_BUDGET,
                    Some(OutputMode::InitialValues),
                )
                .unwrap_or_else(|e| panic!("{id} ply {ply}: {e}"));
            let solution = state
                .report
                .unwrap()
                .solution
                .filter(|s| s.initial_complete)
                .unwrap_or_else(|| panic!("{id} ply {ply}: incomplete search"));
            assert_eq!(exact(solution.value), expected["value"], "{id} ply {ply}");
            if ply == 0 {
                check_opening(id, &solution, expected);
                moves += solution.initial.len();
            }
            if let Some(next) = line.get(ply) {
                let &(point, value) = solution
                    .initial
                    .iter()
                    .find(|(point, _)| *next == move_name(*point))
                    .unwrap_or_else(|| panic!("{id} ply {ply}: illegal move {next}"));
                assert_eq!(value, solution.value, "{id} ply {ply}: {next}");
                prefix.push(point);
                continue;
            }

            assert!(
                state.legal_moves.is_empty() && solution.initial.is_empty(),
                "{id}"
            );
            let lap = state.revisits.last();
            let (reason, ruling) = match lap.map(|r| r.reason) {
                None => ("board", Json::Null),
                Some(RevisitReason::BalancedPassLoop(ruling)) => {
                    ("balanced_pass_loop", ruling_json(ruling))
                }
                Some(_) => ("repetition", Json::Null),
            };
            assert_eq!(expected["reason"], reason, "{id}");
            assert_eq!(
                expected["first_seen_at"],
                json!(lap.map(|r| r.first_seen_at)),
                "{id}"
            );
            assert_eq!(expected["ruling"], ruling, "{id}");
        }
    }
    assert_eq!((cases.len(), moves), (14, 46));
}

fn move_name(point: Option<Point>) -> String {
    point.map_or_else(|| "pass".to_owned(), |p| p.to_sgf())
}

#[test]
#[ignore = "requires GOLVER_V3_PLAN pointing to the migration corpus"]
fn preselection_corpus() {
    let dir = PathBuf::from(std::env::var_os("GOLVER_V3_PLAN").unwrap());
    let read = |name| fs::read_to_string(dir.join(name)).unwrap();
    let rows = |name| {
        read(name)
            .lines()
            .map(|s| serde_json::from_str::<Json>(s).unwrap())
            .collect::<Vec<_>>()
    };
    let mut cases = rows("regression1500.jsonl");
    let extra: Vec<Json> = serde_json::from_str(&read("extra-results.json")).unwrap();
    for mut row in rows("extra5.jsonl") {
        let expected = extra.iter().find(|r| r["id"] == row["id"]).unwrap();
        row.as_object_mut()
            .unwrap()
            .extend(expected.as_object().unwrap().clone());
        cases.push(row);
    }
    let mut moves = 0;
    let mut continued = 0;
    let mut states = [0; 3];
    let mut elapsed = std::time::Duration::ZERO;
    let mut unresolved = vec![];
    for row in &cases {
        let id = row["id"].as_str().unwrap();
        let game = tsumego_sgf::parse_setup(row["sgf"].as_str().unwrap())
            .unwrap()
            .game()
            .unwrap();
        let prefix = row["prefix"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| {
                let m = m.as_str().unwrap();
                (m != "pass").then(|| Point::new(m.as_bytes()[0] - b'a', m.as_bytes()[1] - b'a'))
            })
            .collect::<Vec<_>>();
        continued += usize::from(!prefix.is_empty());
        let start = Instant::now();
        let state = game
            .continue_after(&prefix, 8_000_000, Some(OutputMode::InitialValues))
            .unwrap();
        elapsed += start.elapsed();
        if let Some(turn) = row["turn_after_prefix"].as_str() {
            assert_eq!(state.turn.as_str(), turn, "{id}");
        }
        let report = state.report.unwrap();
        states[0] += report.rule_states;
        states[1] += report.attack_states;
        states[2] += report.board_states;
        let Some(s) = report.solution.filter(|s| s.initial_complete) else {
            unresolved.push(id);
            continue;
        };
        assert_eq!(exact(s.value), row["value"], "{id}");
        check_opening(id, &s, row);
        moves += s.initial.len();
    }
    eprintln!("elapsed={elapsed:?} states={states:?} unresolved={unresolved:?}");
    assert!(unresolved.is_empty());
    assert_eq!((cases.len(), continued, moves), (1505, 4, 20250));
}
