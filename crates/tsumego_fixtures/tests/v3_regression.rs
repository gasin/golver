//! Optional comparison against the pre-selection migration corpus.
use serde_json::{json, Value as Json};
use std::{collections::BTreeSet, fs, path::PathBuf, time::Instant};
use tsumego_core::{
    solver::tsumego_spec::{OutputMode, Value},
    Point,
};

fn exact(value: Value) -> Json {
    match value {
        Value::Ko(pair) => json!(pair.map(|x| x.to_string())),
        _ => json!(value.status_name()),
    }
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
        let mut initial = json!({});
        let mut best = BTreeSet::new();
        for (point, value) in s.initial {
            let m = point.map_or_else(|| "pass".to_owned(), |p| p.to_sgf());
            initial[&m] = exact(value);
            if s.value == value {
                best.insert(m);
            }
            moves += 1;
        }
        assert_eq!(initial, row["moves"], "{id}");
        assert_eq!(
            best,
            serde_json::from_value(row["optimal_moves"].clone()).unwrap(),
            "{id}"
        );
    }
    eprintln!("elapsed={elapsed:?} states={states:?} unresolved={unresolved:?}");
    assert!(unresolved.is_empty());
    assert_eq!((cases.len(), continued, moves), (1505, 4, 20250));
}
