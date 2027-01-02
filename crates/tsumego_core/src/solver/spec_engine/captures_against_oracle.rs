use super::*;
use std::collections::HashMap;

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

fn compare_domains(
    size: usize,
    board: Board,
    domains: &[Bits],
    counts: &mut (usize, usize, usize),
) {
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
        let mut ctx = BoardContext::new(grid, 1000000);
        let mut rest = board.stones(Side::Defense);
        while let Some(goal) = points(rest).next() {
            let target = ctx.grid.block(goal, rest);
            rest &= !target;
            let expected = literal(&oracle, board, goal, &mut HashMap::new());
            let observed = ctx.capturable(board, goal).unwrap();
            assert_eq!(
                observed, expected,
                "size {size} region={region:x} board={board:?} goal={goal}"
            );
            counts.0 += 1;
            let libs = ctx.grid.adjacent(target) & !board.occupied();
            if observed && !ctx.grid.can_fill_liberties(board, libs) {
                counts.1 += 1;
            }
            // The search only reaches miai after the independent eye check.
            // Compare with all liberties, including positions with fewer than
            // two winning replies, to catch a discarded move even on a miss.
            if ctx.grid.has_two_sealed_pockets(board, target, libs) {
                assert!(!observed);
                continue;
            }
            let replies = ctx
                .grid
                .life_extensions(board, target, libs)
                .fold(0, |mask, q| mask | (1 << q));
            let candidates = ctx.grid.miai_candidates(board, target, libs);
            assert_eq!(replies & !candidates, 0, "{board:?} {target:x} {region:x}");
            let miai = ctx.grid.miai_life(board, target, libs);
            let attacks = points(region & !board.occupied())
                .filter_map(|q| oracle.place(board, Side::Attack, q));
            // At least one certified reply must remain after each legal
            // attack, including pass. Enumerate without the fast filter.
            let covered = attacks
                .chain([board])
                .all(|after| replies & !after.occupied() != 0);
            assert_eq!(miai, covered, "{board:?} {target:x} {region:x} {replies:x}");
            if observed && miai {
                assert!(!ctx.grid.enclosed_target_is_dead(board, 1 << goal));
                check_miai_replies(&oracle, board, target, goal, replies);
                counts.2 += 1;
            }
        }
    }
}

#[test]
fn exhaustive_small_boards_and_restricted_move_domains() {
    let mut counts = (0, 0, 0);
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
    println!("checked {} miai positions", counts.2);
    assert!(counts.2 > 0);
}

// Check every certified point that remains open, including after pass.
// The attack can set a ko ban only on a previously occupied point.
fn check_miai_replies(grid: &Grid, board: Board, target: Bits, goal: usize, replies: Bits) {
    let empty = grid.region & !board.occupied();
    assert_eq!(replies & !(empty & grid.adjacent(target)), 0);
    let attacks = points(empty).filter_map(|q| grid.place(board, Side::Attack, q));
    let mut memo = HashMap::new();
    for after in attacks.chain([board]) {
        assert_eq!(after.stones(Side::Defense) & target, target);
        let available = replies & !after.occupied();
        assert_ne!(available, 0);
        for q in points(available) {
            let joined = grid.place(after, Side::Defense, q).unwrap();
            assert!(
                !literal(grid, joined, goal, &mut memo),
                "{board:?} {after:?} goal={goal} reply={q} region={:x}",
                grid.region
            );
        }
    }
}

// A literal minimax for tiny multi-target positions. No graph, board proof,
// history truncation or candidate restriction. Share only placement and the
// resource/revisit semantics with the production search.
fn tiny_moves(grid: &Grid, p: Position) -> impl Iterator<Item = (Move, Position)> + '_ {
    let c = p.config;
    let plays = points(grid.region & !c.board.occupied()).filter_map(move |q| {
        if !p.ko_enabled && c.ban == Some(q as u8) {
            return None;
        }
        let board = grid.place(c.board, c.turn, q)?;
        let ban = points(c.board.occupied() & !board.occupied())
            .find(|&r| grid.place(board, c.turn.other(), r) == Some(c.board))
            .map(|r| r as u8);
        Some((Move::Play(q), board, ban))
    });
    plays
        .chain([(Move::Pass, c.board, None)])
        .map(move |(movement, board, ban)| {
            let config = Config {
                board,
                turn: c.turn.other(),
                ban,
                goals: c.goals & board.stones(Side::Defense),
            };
            (
                movement,
                p.child(&Child {
                    edge_offset: None,
                    movement,
                    config,
                    node: None,
                    irreversible: false,
                    irreversible_if_fresh: false,
                    priority: 0,
                    large_atari: false,
                }),
            )
        })
}

// Solve the continuation by literal finite-horizon iteration. No DFPN,
// pruning, pass omissions, shared proofs or cached rank thresholds.
pub(super) fn tiny_loop(grid: &Grid, p: Position, base: history::KoMeans) -> Value {
    let mut ids = HashMap::from([(p.config, 0)]);
    let mut configs = vec![p.config];
    let mut rows = Vec::new();
    let mut values = Vec::new();
    const LIVE: i64 = i64::MAX;
    while rows.len() < configs.len() {
        let c = configs[rows.len()];
        let mut edges = Vec::new();
        let dead = c.goals == 0;
        let alive = points(c.goals).any(|goal| !literal(grid, c.board, goal, &mut HashMap::new()));
        if !dead && !alive {
            for (m, child) in tiny_moves(grid, Position::root(c)) {
                let next = *ids.entry(child.config).or_insert_with(|| {
                    configs.push(child.config);
                    configs.len() - 1
                });
                let paid = matches!(m,Move::Play(x) if c.ban==Some(x as u8));
                edges.push((next, paid, m == Move::Pass));
            }
        }
        values.push(if dead { -1 } else { LIVE });
        rows.push((c.turn == Side::Defense, edges));
    }
    // Start with D unable to pay. Extending the payment horizon can
    // subsequently change only a loss of -1 into a draw of 0.
    for allow in [false, true] {
        loop {
            let prev = values.clone();
            for (i, (defense, edges)) in rows.iter().enumerate() {
                if edges.is_empty() || (allow && prev[i] != -1) {
                    continue;
                }
                let choices = edges.iter().filter_map(|&(j, paid, pass)| {
                    let x = prev[j];
                    if paid && *defense {
                        return allow.then_some(x.min(0));
                    }
                    Some(if paid && x != LIVE {
                        1
                    } else if *defense && pass && x > 0 {
                        x.saturating_add(1)
                    } else {
                        x
                    })
                });
                values[i] = if *defense {
                    choices.max()
                } else {
                    choices.min()
                }
                .unwrap();
            }
            if prev == values {
                break;
            }
        }
    }
    if rows[0].1.is_empty() {
        return if values[0] == LIVE {
            Value::Alive
        } else {
            Value::Dead
        };
    }
    let other = values[rows[0].1.last().unwrap().0];
    let (a, d) = if rows[0].0 {
        (other, values[0])
    } else {
        (values[0], other)
    };
    match d {
        -1 => Value::Dead,
        LIVE => Value::Alive,
        _ => base.with_quarters(i128::from(a.max(0)) + i128::from(d)),
    }
}

pub(super) fn tiny_value(
    grid: &Grid,
    p: Position,
    path: &mut Vec<Position>,
    initial: &mut Vec<(Move, Value)>,
    collect: bool,
) -> Value {
    let c = p.config;
    if c.goals == 0 {
        return Value::Dead;
    }
    if points(c.goals).any(|goal| !literal(grid, c.board, goal, &mut HashMap::new())) {
        return Value::Alive;
    }
    if let Some(before) = path.iter().find(|v| v.config == c) {
        return match p.revisit(before.history.checkpoint()) {
            Some(end) => end.value(),
            None => tiny_loop(grid, p, p.history.means_since(before.history.checkpoint())),
        };
    }
    path.push(p);
    let mut best = board_result(c.turn.other());
    for (m, next) in tiny_moves(grid, p) {
        let value = tiny_value(grid, next, path, initial, false);
        if collect {
            initial.push((m, value));
        }
        best = if c.turn == Side::Defense {
            best.max(value)
        } else {
            best.min(value)
        };
        if !collect && best == board_result(c.turn) {
            break;
        }
    }
    path.pop();
    best
}

#[test]
fn multi_chain_minimax() {
    let mut checked = 0;
    let full = Grid::new(3, 2, 63).unwrap();
    for layout in 0..3u32.pow(6) {
        let mut cells = layout;
        let mut board = Board([0; 2]);
        for i in 0..6 {
            if !cells.is_multiple_of(3) {
                board.0[(cells % 3 - 1) as usize] |= 1 << i;
            }
            cells /= 3;
        }
        for goals in 1u128..64 {
            if goals.count_ones() < 2
                || goals & !board.stones(Side::Defense) != 0
                || full.validate(board, goals).is_err()
            {
                continue;
            }
            for region in 0..64 {
                let grid = Grid::new(3, 2, region).unwrap();
                let mut anchored = grid.clone();
                anchored.anchor_walls(board, goals);
                for turn in [Side::Attack, Side::Defense] {
                    let c = Config {
                        board,
                        turn,
                        goals,
                        ban: None,
                    };
                    let mut expected = Vec::new();
                    let value = tiny_value(
                        &grid,
                        Position::root(c),
                        &mut Vec::new(),
                        &mut expected,
                        true,
                    );
                    let mut actual = Search::new(anchored.clone(), 1_000_000, ProofMode::OnDemand);
                    let output = actual
                        .continuation(c, &[], Some(OutputMode::InitialValues))
                        .unwrap()
                        .2
                        .unwrap()
                        .unwrap();
                    assert_eq!(output.value, value, "{c:?} region={region}");
                    // A new board terminal has no first moves. Reopen
                    // the board to retain the literal all-move comparison.
                    let initial = if anchored.enclosed_target_is_dead(board, goals) {
                        assert_eq!(value, Value::Dead, "{c:?} region={region}");
                        assert!(output.initial.unwrap().is_empty());
                        let mut open = anchored.clone();
                        open.bypass.enclosure = true;
                        Search::new(open, 1_000_000, ProofMode::OnDemand)
                            .continuation(c, &[], Some(OutputMode::InitialValues))
                            .unwrap()
                            .2
                            .unwrap()
                            .unwrap()
                            .initial
                            .unwrap()
                    } else {
                        output.initial.unwrap()
                    };
                    assert_eq!(initial, expected, "{c:?} region={region}");
                    let mut direct = Search::new(anchored.clone(), 1_000_000, ProofMode::OnDemand);
                    let direct = direct
                        .continuation(c, &[], Some(OutputMode::Value))
                        .unwrap()
                        .2
                        .unwrap()
                        .unwrap();
                    assert_eq!(direct.value, value, "value only: {c:?} region={region}");
                    checked += 1;
                }
            }
        }
    }
    assert_eq!(checked, 20_736);
}

#[test]
fn trapped_atari_allows_a_free_capture_after_every_defense() {
    // Enumerate the full domain and two restricted areas on each 3x3 board.
    // Allow all defenses, even a recapture. Determine a new ban independently
    // by restoring the position, then forbid *any* paid reply.
    let mut checked = 0;
    for layout in 0..3u32.pow(9) {
        let mut cells = layout;
        let mut board = Board([0; 2]);
        for i in 0..9 {
            if !cells.is_multiple_of(3) {
                board.0[(cells % 3 - 1) as usize] |= 1 << i;
            }
            cells /= 3;
        }
        let full = Grid::new(3, 3, 511).unwrap();
        let Some(goal) = points(board.stones(Side::Defense)).next() else {
            continue;
        };
        if full.validate(board, 1 << goal).is_err() {
            continue;
        }
        for region in [511, 0b011_011_011, 0b111_101_111] {
            let mut grid = Grid::new(3, 3, region).unwrap();
            for q in points(board.stones(Side::Defense)) {
                let goals = 1 << q;
                grid.anchor_walls(board, goals);
                let c = Config {
                    board,
                    goals,
                    turn: Side::Defense,
                    ban: None,
                };
                let target = grid.block(q, board.stones(Side::Defense));
                let liberty = grid.adjacent(target) & !board.occupied();
                if !liberty.is_power_of_two()
                    || liberty & region == 0
                    || !grid.trapped_in_atari(board, target, liberty, grid.current_walls(board)[0])
                {
                    continue;
                }
                checked += 1;
                for (m, mut next) in tiny_moves(&grid, Position::root(c)) {
                    next.ko_enabled = false;
                    assert!(
                        tiny_moves(&grid, next).any(|(_, end)| end.config.goals == 0),
                        "{c:?} region={region:x} defense={m:?}"
                    );
                }
            }
        }
    }
    assert!(checked > 0);
    println!("verified {checked} trapped targets");
}
