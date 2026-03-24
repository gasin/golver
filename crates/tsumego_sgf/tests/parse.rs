//! Parse and load_problem tests.

use tsumego_sgf::parse_sgf_to_problem;

const MINIMAL_SGF: &str = r#"(;SZ[5]PL[B]AB[cc]AW[bc][cb]TR[cc]MA[bc])"#;

#[test]
fn load_problem_from_str() {
    let p = parse_sgf_to_problem(MINIMAL_SGF, 400).unwrap();
    assert_eq!(p.board.size, 5);
    assert!(p
        .board
        .cell(tsumego_core::types::Point::new(2, 2))
        .unwrap()
        .is_some());
    assert_eq!(p.target.x, 2);
    assert_eq!(p.target.y, 2);
}
