//! Root position parsing.

use tsumego_sgf::parse_setup;

const MINIMAL_SGF: &str = r#"(;SZ[5]PL[B]AB[cc]AW[bc][cb]TR[cc]MA[bc])"#;

#[test]
fn load_setup_from_str() {
    let p = parse_setup(MINIMAL_SGF).unwrap().problem;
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
fn an_empty_area_is_explicit_and_survives_roundtrip() {
    let setup = parse_setup("(;SZ[3]PL[B]AB[ba]AW[aa]TR[aa]XQ[])").unwrap();
    assert!(setup.game().is_ok());
    let saved = setup.to_sgf();
    assert_eq!(parse_setup(&saved).unwrap().move_points, Some(vec![]));
}
