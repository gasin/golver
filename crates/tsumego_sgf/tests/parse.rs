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

#[test]
fn later_nodes_and_variations_cannot_change_the_root_position() {
    let root = "(;SZ[3]PL[B]AB[ba]AW[aa]TR[aa]XQ[ab])";
    for sgf in [
        "(;SZ[3]PL[B]AB[ba]AW[aa]TR[aa]XQ[ab];PL[W])",
        "(;SZ[3]PL[B]AB[ba]AW[aa]TR[aa]XQ[ab](;B[ab])(;PL[W]AW[cc]TR[cc]XQ[bc]))",
        r"(;SZ[3]C[escaped \] and (;)]PL[B]AB[ba]AW[aa]TR[aa]XQ[ab];B[ab]TR[ab])",
    ] {
        assert_eq!(parse_setup(sgf).unwrap().to_sgf(), root);
    }
}

#[test]
fn later_nodes_cannot_supply_a_missing_playing_area() {
    let draft = parse_setup("(;SZ[3]PL[B]AB[ba]AW[aa]TR[aa];B[ab]XQ[ab])").unwrap();
    assert!(draft.move_points.is_none());
    assert!(draft.game().err().unwrap().contains("Missing XQ"));
}
