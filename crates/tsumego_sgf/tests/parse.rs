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
    assert_eq!(p.targets[0].x, 2);
    assert_eq!(p.targets[0].y, 2);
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

#[test]
fn reject_invalid_coordinates_before_converting_to_bytes() {
    for bad in ["1a", "aA", "Ａa", "šb", "at"] {
        for prop in ["TR", "AB", "AW", "MA", "XQ"] {
            let input = format!("(;SZ[19]PL[B]AB[aa][ab]TR[aa]{prop}[{bad}])");
            assert!(parse_setup(&input).is_err(), "{input}");
        }
    }
}

#[test]
fn compressed_points_expand_once_in_row_order_even_before_size() {
    let compact = "( ;PL[B]AB[ba:ca][ca]AW[aa]TR[aa]XQ[ab:bc][bb]MA[ba:ca]SZ[4])";
    let listed = "(;SZ[4]PL[B]AB[ba][ca]AW[aa]TR[aa]XQ[ab][bb][ac][bc]MA[ba][ca])";
    assert_eq!(
        parse_setup(compact).unwrap().to_sgf(),
        parse_setup(listed).unwrap().to_sgf()
    );
    for bad in ["ba:ea", "ca:ba", "baca", "ba:ca:da", "ba:"] {
        assert!(
            parse_setup(&compact.replace("ba:ca", bad)).is_err(),
            "{bad}"
        );
    }
}

#[test]
fn ambiguous_or_incomplete_root_is_rejected() {
    for bad in [
        "PL[B]PL[W]",
        "PL[B][W]",
        "PL[B]GM[2]",
        "PL[B]XQ[][ab]",
        "PL[B]SZ[4]",
    ] {
        assert!(
            parse_setup(&MINIMAL_SGF.replace("PL[B]", bad)).is_err(),
            "{bad}"
        );
    }
    assert!(parse_setup(MINIMAL_SGF.trim_end_matches(')')).is_err());
}
