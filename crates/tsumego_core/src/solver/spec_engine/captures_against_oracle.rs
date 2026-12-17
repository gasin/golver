use super::*;

fn literal(grid: &Grid, board: Board, goal: usize, memo: &mut HashMap<Board, bool>) -> bool {
    if board.stones(Side::Defense) & (1 << goal) == 0 {
        return true;
    }
    if let Some(&answer) = memo.get(&board) {
        return answer;
    }
    let answer = points(grid.region & !board.occupied()).any(|q| {
        grid.place(board, Side::Attack, q)
            .is_some_and(|next| literal(grid, next, goal, memo))
    });
    memo.insert(board, answer);
    answer
}

fn compare_domains(size: usize, board: Board, domains: &[Bits], counts: &mut (usize, usize)) {
    let Some(target) = points(board.stones(Side::Defense)).next() else {
        return;
    };
    let full = (1 << (size * size)) - 1;
    if Grid::new(size, size, full)
        .unwrap()
        .validate(board, 1 << target)
        .is_err()
    {
        return;
    }
    for &region in domains {
        let oracle = Grid::new(size, size, region).unwrap();
        let mut grid = oracle.clone();
        grid.anchor_walls(board, 1 << target);
        let mut search = Search::new(grid, 1000000, true, true);
        let mut rest = board.stones(Side::Defense);
        while let Some(goal) = points(rest).next() {
            let target = search.grid.block(goal, rest);
            rest &= !target;
            let expected = literal(&oracle, board, goal, &mut HashMap::new());
            let observed = search.capturable(board, goal).unwrap();
            assert_eq!(
                observed, expected,
                "size {size} region={region:x} board={board:?} goal={goal}"
            );
            counts.0 += 1;
            let libs = search.grid.adjacent(target) & !board.occupied();
            if observed && !search.grid.can_fill_liberties(board, libs) {
                counts.1 += 1;
            }
        }
    }
}

#[test]
fn exhaustive_small_boards_and_restricted_move_domains() {
    let mut counts = (0, 0);
    for layout in 0..3u32.pow(9) {
        let mut n = layout;
        let mut b = Board([0; 2]);
        for i in 0..9 {
            if n % 3 > 0 {
                b.0[(n % 3 - 1) as usize] |= 1 << i;
            }
            n /= 3;
        }
        let rand = layout.wrapping_mul(1_664_525) ^ layout.rotate_left(3);
        compare_domains(
            3,
            b,
            &[511, (rand & 511) as Bits, ((rand >> 9) & 511) as Bits],
            &mut counts,
        );
    }
    let mut rnd = 4u32;
    let mut next = || {
        rnd = rnd.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        rnd >> 8
    };
    for i in 0..4000 {
        let mut b = Board([0; 2]);
        for q in 0..16 {
            let n = next() % 3;
            if n > 0 {
                b.0[(n - 1) as usize] |= 1 << q;
            }
        }
        let mask = Bits::from(next() & 65535);
        let d = if i % 10 == 0 { 65535 } else { mask };
        compare_domains(4, b, &[d], &mut counts);
    }
    println!(
        "compared {} capture queries; {} needed another chain first",
        counts.0, counts.1
    );
    assert!(counts.1 > 0);
}
