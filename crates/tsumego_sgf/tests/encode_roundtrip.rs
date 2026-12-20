use tsumego_core::types::Point;
use tsumego_sgf::parse_setup;

fn assert_problem_eq(a: &tsumego_core::Problem, b: &tsumego_core::Problem) {
    assert_eq!(a.board.size, b.board.size);
    assert_eq!(a.to_play, b.to_play);
    assert_eq!(a.target, b.target);
    let sz = a.board.size;
    for y in 0..sz {
        for x in 0..sz {
            let p = Point::new(x, y);
            assert_eq!(a.board.cell(p), b.board.cell(p), "cell {:?}", p);
        }
    }
}

fn check_roundtrip(sgf: &str) {
    let before = parse_setup(sgf).unwrap();
    let after = parse_setup(&before.to_sgf()).unwrap();
    assert_problem_eq(&before.problem, &after.problem);
    assert_eq!(before.targets, after.targets);
    assert_eq!(before.move_points, after.move_points);
}

#[test]
fn preserves_multiple_targets_and_explicit_area() {
    check_roundtrip("(;SZ[5]PL[B]AB[cc][ee]AW[bc]TR[ee][cc]MA[bc]XQ[dd][dc])");
}

#[test]
fn roundtrip_minimal() {
    let sgf = r#"(;SZ[5]PL[B]AB[cc]AW[bc][cb]TR[cc]MA[bc])"#;
    check_roundtrip(sgf);
}

#[test]
fn roundtrip_multiline_sgf() {
    let sgf = r#"(;GM[1]FF[4]SZ[5]PL[W]
AB[bb]
AW[ab][ba]
TR[bb]
MA[ab]
)"#;
    check_roundtrip(sgf);
}
