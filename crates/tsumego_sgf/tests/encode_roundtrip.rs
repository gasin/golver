use tsumego_core::types::Point;
use tsumego_sgf::{parse_sgf_to_problem, problem_to_sgf};

fn assert_problem_eq(a: &tsumego_core::Problem, b: &tsumego_core::Problem) {
    assert_eq!(a.board.size, b.board.size);
    assert_eq!(a.to_play, b.to_play);
    assert_eq!(a.target, b.target);
    assert_eq!(a.max_region_points, b.max_region_points);
    let sz = a.board.size;
    for y in 0..sz {
        for x in 0..sz {
            let p = Point::new(x, y);
            assert_eq!(a.board.cell(p), b.board.cell(p), "cell {:?}", p);
        }
    }
}

#[test]
fn roundtrip_minimal() {
    let sgf = r#"(;SZ[5]PL[B]AB[cc]AW[bc][cb]TR[cc]MA[bc])"#;
    let p = parse_sgf_to_problem(sgf, 400).unwrap();
    let out = problem_to_sgf(&p);
    let p2 = parse_sgf_to_problem(&out, 400).unwrap();
    assert_problem_eq(&p, &p2);
}

#[test]
fn roundtrip_multiline_sgf() {
    let sgf = r#"(;GM[1]FF[4]SZ[5]PL[W]
AB[bb]
AW[ab][ba]
TR[bb]
MA[ab]
)"#;
    let p = parse_sgf_to_problem(sgf, 400).unwrap();
    let out = problem_to_sgf(&p);
    let p2 = parse_sgf_to_problem(&out, 400).unwrap();
    assert_problem_eq(&p, &p2);
}
