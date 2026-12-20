//! Parse and load_problem tests.

use tsumego_sgf::parse_sgf_to_problem;

const MINIMAL_SGF: &str = r#"(;SZ[5]PL[B]AB[cc]AW[bc][cb]TR[cc]MA[bc])"#;

#[test]
fn load_problem_from_str() {
    let p = parse_sgf_to_problem(MINIMAL_SGF).unwrap();
    assert_eq!(p.board.size, 5);
    assert!(p
        .board
        .cell(tsumego_core::types::Point::new(2, 2))
        .unwrap()
        .is_some());
    assert_eq!(p.target.x, 2);
    assert_eq!(p.target.y, 2);
}

#[test]
fn single_target_reader_rejects_multiple_targets() {
    let sgf = include_str!("../../../fixtures/sgf/cases/target_multiple/problem.sgf");
    assert_eq!(
        parse_sgf_to_problem(sgf).err().unwrap().stable_tag(),
        "TargetMultiple"
    );
}

#[test]
fn an_empty_area_is_explicit_and_survives_roundtrip() {
    let setup = tsumego_sgf::parse_setup("(;SZ[3]PL[B]AB[ba]AW[aa]TR[aa]XQ[])").unwrap();
    assert!(setup.game().is_ok());
    let saved = tsumego_sgf::setup_to_sgf(&setup.problem, &setup.targets, setup.move_points.as_deref());
    assert_eq!(
        tsumego_sgf::parse_setup(&saved).unwrap().move_points,
        Some(vec![])
    );
}
