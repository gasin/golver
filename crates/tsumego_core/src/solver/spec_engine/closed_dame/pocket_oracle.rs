use super::*;
use crate::solver::spec_engine::defense_order::defensive_dame;
use crate::solver::spec_engine::{Epoch, Inspection, Move, Position, ProofMode, Search, Value};
use std::collections::{HashMap, HashSet};

// Literal play, without any early life/death rules. Give defense every
// legal reply (including passing). Attack never passes. Allow one capture
// of a detached defense if the attacking stone joins a chain (no single
// stone ko recapture). Between such captures each pair of moves adds a
// defender or, after a pass, adds an attacker.
fn forced(
    grid: &Grid,
    board: Board,
    goal: Bits,
    turn: Side,
    can_take_detached: bool,
    memo: &mut HashMap<(Board, Side, bool), bool>,
) -> bool {
    if let Some(&win) = memo.get(&(board, turn, can_take_detached)) {
        return win;
    }
    let mut plays =
        points(grid.region & !board.occupied()).filter_map(|q| grid.place(board, turn, q));
    let win = match turn {
        Side::Defense => plays
            .chain(std::iter::once(board))
            .all(|b| forced(grid, b, goal, Side::Attack, can_take_detached, memo)),
        Side::Attack => plays.any(|b| {
            if b.stones(Side::Defense) & goal == 0 {
                return true;
            }
            let captured = board.stones(Side::Defense) != b.stones(Side::Defense);
            if captured {
                let old = board.stones(Side::Attack);
                let added = b.stones(Side::Attack) & !old;
                if !can_take_detached || grid.adjacent(added) & old == 0 {
                    return false;
                }
            }
            forced(
                grid,
                b,
                goal,
                Side::Defense,
                can_take_detached && !captured,
                memo,
            )
        }),
    };
    memo.insert((board, turn, can_take_detached), win);
    win
}

#[test]
fn certified_pockets_allow_forced_capture_on_actual_boards() {
    let template = Grid::new(10, 10, 0).unwrap();
    let rect = |len: usize| (0..len).fold(0u128, |acc, _| (acc << 10) | ((1 << len) - 1));
    let inside = rect(8);
    let wall = rect(9) ^ inside;
    let mut counts = [[0usize; 3]; 7];
    for (i, shapes) in polyominoes(&template).into_iter().enumerate() {
        let size = i + 1;
        if size < 4 {
            continue;
        }
        for &shape in &shapes {
            // All orientations are present. The corner, the two edges and
            // the center here cover all nine placements up to symmetry.
            for shift in [0, 1, 10, 11] {
                let area = shape << shift;
                for (k, dame) in [0, 1 << 77, (1 << 77) | (1 << 76)].into_iter().enumerate() {
                    if template.adjacent(area) & (wall | dame) != 0 {
                        continue;
                    }
                    let target = inside & !(area | dame);
                    let goal = target & target.wrapping_neg();
                    if template.connected(goal, target) != target {
                        continue;
                    }
                    let mut grid = Grid::new(10, 10, area | dame).unwrap();
                    let mut intruders = area;
                    let mut memo = HashMap::new();
                    while intruders != 0 {
                        intruders = (intruders - 1) & area;
                        let board = Board([wall | intruders, target]);
                        if grid.validate(board, goal).is_err() {
                            continue;
                        }
                        grid.anchor_walls(board, goal);

                        let table_only = !grid.matches_simple_pocket(area, intruders)
                            && grid.pocket_lookup(area, intruders);
                        let dead = grid.enclosed_target_is_dead(board, goal);
                        if table_only {
                            assert!(dead);
                            counts[size][k] += 1;
                        }
                        if !dead {
                            continue;
                        }
                        for turn in [Side::Defense, Side::Attack] {
                            assert!(
                                forced(&grid, board, goal, turn, true, &mut memo),
                                "area={area:x} intruders={intruders:x} dame={dame:x} turn={turn:?}"
                            );
                        }
                    }
                }
            }
        }
    }
    eprintln!("Table-only real-board counts per size/dame: {counts:?}");
    // A few corner placements leave no target liberty without dame,
    // so they are rejected by input validation before the lookup.
    // Of the 14 middle-pair paths at four offsets, four corner cases
    // disconnect the target. The other 52 count as table-only matches.
    assert_eq!(counts[4..], [[198; 3], [675, 677, 677], [983, 986, 986]]);
}

fn polyominoes(template: &Grid) -> Vec<HashSet<Bits>> {
    let mut shapes = HashSet::from([1u128]);
    let mut all = vec![shapes.clone()];

    for _ in 2..=MAX_POCKET {
        // Grow all connected polyominoes, normalizing the top and left.
        let mut next = HashSet::new();
        for &shape in &shapes {
            let mid = shape << 11;
            for q in points(template.adjacent(mid) & !mid) {
                let mut expanded = mid | (1 << q);
                if expanded & 0x3ff == 0 {
                    expanded >>= 10;
                }
                if expanded & !template.has_west == 0 {
                    expanded >>= 1;
                }
                next.insert(expanded);
            }
        }
        shapes = next;
        all.push(shapes.clone());
    }
    assert_eq!(
        all.iter().map(HashSet::len).collect::<Vec<_>>(),
        [1, 2, 6, 19, 63, 216]
    );
    all
}

// The pocket recurrence on the original board. Keep this independent
// of the compact graph and of the build-time representation.
fn read_defense(grid: &Grid, area: Bits, a: Bits, border: Bits, dame: bool) -> bool {
    let empty = area & !a;
    if empty & !border != 0 {
        return false;
    }
    for q in points(empty) {
        let rest = area & !(1 << q);
        if rest == 0 {
            continue;
        }
        if grid.block(rest.trailing_zeros() as usize, rest) != rest {
            return false;
        }
        let surviving = grid.connected(grid.adjacent(rest & !a) & a, a);
        if !read_attack(grid, rest, surviving, border | grid.edges[q], dame) {
            return false;
        }
    }
    read_attack(grid, area, a, border, false)
}

fn read_attack(grid: &Grid, area: Bits, a: Bits, border: Bits, dame: bool) -> bool {
    let empty = area & !a;
    if empty.is_power_of_two() {
        return !dame || read_defense(grid, area, a, border, true);
    }
    points(empty).any(|q| {
        let after = a | (1 << q);
        let chain = grid.block(q, after);
        grid.adjacent(chain) & area & !after != 0 && read_defense(grid, area, after, border, dame)
    })
}

#[test]
fn lookup_matches_both_central_reads_for_every_shape() {
    let grid = Grid::new(10, 10, 0).unwrap();
    let mut added = [0; 7];
    let mut removed = 0;
    for shapes in polyominoes(&grid) {
        for shape in shapes {
            // Include positions straddling the 64-bit boundary.
            let area = shape << 43;
            let border = grid.adjacent(grid.on_board & !area);
            let mut a = area;
            loop {
                let no_dame = read_defense(&grid, area, a, border, false);
                let with_dame = read_defense(&grid, area, a, border, true);
                let found = grid.pocket_lookup(area, a);
                assert_eq!(found, no_dame && with_dame, "area={area:x} a={a:x}");
                if !grid.matches_simple_pocket(area, a) {
                    added[area.count_ones() as usize] += usize::from(found);
                    removed += usize::from(no_dame && !with_dame);
                }
                if a == 0 {
                    break;
                }
                a = (a - 1) & area;
            }
        }
    }
    assert_eq!(added, [0, 0, 0, 0, 54, 191, 286]);
    assert_eq!(removed, 126);
    eprintln!(
        "Table-only counts: {added:?}, {removed} excluded, {} table entries",
        POCKET_TABLE.len()
    );
}

#[test]
fn corner_defense_can_be_captured_without_a_ko() {
    // 6-23 at upper left. White aa does not join the target.
    // Black ab captures aa and connects to bb, leaving pattern 6-25.
    let area = 0x200c07;
    let mut grid = Grid::new(10, 10, area).unwrap();
    let board = Board([0x802, grid.on_board & !area]);
    let goal = 1 << 3;
    grid.validate(board, goal).unwrap();
    grid.anchor_walls(board, goal);
    assert!(grid.pocket_lookup(area, board.0[0]));
    let white = grid.place(board, Side::Defense, 0).unwrap();
    let black = grid.place(white, Side::Attack, 10).unwrap();
    assert_eq!(black, Board([0xc02, board.0[1]]));
    assert!(grid.pocket_lookup(area, black.0[0]));
    assert!(forced(
        &grid,
        black,
        goal,
        Side::Defense,
        false,
        &mut HashMap::new()
    ));
}

#[test]
fn four_point_paths_with_middle_attackers_use_the_table() {
    let grid = Grid::new(10, 10, 0).unwrap();
    let mut paths = 0;
    for &area in &polyominoes(&grid)[3] {
        let middle = points(area)
            .filter(|&q| (grid.edges[q] & area).count_ones() == 2)
            .fold(0u128, |mask, q| mask | (1 << q));
        if middle.count_ones() == 2 {
            paths += 1;
            assert!(!grid.matches_simple_pocket(area, middle));
            assert!(grid.at_most_one_eye(area, middle));
        }
    }
    assert_eq!(paths, 14);
}

#[test]
fn a_room_spanning_opposite_sides_is_not_an_ordinary_corner() {
    let grid = Grid::new(4, 4, 0).unwrap();
    // A path with two middle attackers must pass the table's edge check.
    assert!(!grid.at_most_one_eye(0xf, 0x6));
    assert!(!grid.at_most_one_eye(0x1111, 0x110));
    assert!(!grid.pocket_lookup(0xf, 0x7));
    assert!(!grid.pocket_lookup(0x1111, 0x111));
}

#[test]
fn a_room_open_to_the_attack_wall_does_not_use_the_pocket_table() {
    // . A A . W
    // D D D D W
    // W W . . W
    // W W W W W
    // W W W W W
    let mut grid = Grid::new(8, 6, 0xc000f).unwrap();
    let board = Board([0x1f1f131010 | 6, 0xf00]);
    let goal = 1 << 8;
    grid.validate(board, goal).unwrap();
    grid.anchor_walls(board, goal);
    assert!(!grid.enclosed_target_is_dead(board, goal));
}

#[test]
fn table_and_direct_shapes_use_the_same_exterior_eye_test() {
    // The inner four (A8, B8, A7, A6) contain three attacking stones.
    // E8 is detached. Leaving D8 empty isolates E8 unless E7 is open.
    let rows = [
        "WWB.BWW.", "WBBBWWW.", ".BBW....", "BBBW....", "BBWWW...", "WBW.....", "WW......",
        "........",
    ];
    let mut board = Board([0, 0]);
    for (q, stone) in rows.into_iter().flat_map(str::bytes).enumerate() {
        match stone {
            b'W' => board.0[0] |= 1 << q,
            b'B' => board.0[1] |= 1 << q,
            _ => {}
        }
    }
    let pocket = 1 | (1 << 1) | (1 << 8) | (1 << 16);
    let d8 = 3;
    let e7 = 12;
    let outside = (1 << d8) | (1 << 4);
    let goal = 1 << 11;
    for open in [false, true] {
        let mut board = board;
        if open {
            // Move the wall from E7 to E6, keeping the exterior enclosed.
            board.0[0] &= !(1 << e7);
            board.0[0] |= 1 << 20;
        }
        let region = pocket | outside | if open { 1 << e7 } else { 0 };
        let mut grid = Grid::new(8, 8, region).unwrap();
        grid.validate(board, goal).unwrap();
        grid.anchor_walls(board, goal);
        let intruders = pocket & board.stones(Side::Attack);
        assert!(!grid.matches_simple_pocket(pocket, intruders));
        assert!(grid.pocket_lookup(pocket, intruders));
        let target = grid.block(11, board.stones(Side::Defense));
        let empty = grid.on_board & !board.occupied();
        let wall = grid.external_stones(board, empty, Side::Attack);
        let liberties = grid.adjacent(target) & empty;
        let (room, inner) = grid
            .enclosure_shape(board, target, empty, liberties, wall)
            .unwrap();
        assert!(inner);
        let eyes = grid
            .eye_candidates(target, room, grid.adjacent(wall))
            .collect::<Vec<_>>();
        assert_eq!(eyes, if open { vec![d8] } else { vec![] });
        assert_eq!(grid.enclosed_target_is_dead(board, goal), !open);

        // Replace the detached defender on E8 with a removable attacker
        // on D8. After capture, D8 can be an eye only in the open shape.
        board.0[1] &= !(1 << 4);
        board.0[0] |= 1 << d8;
        grid.validate(board, goal).unwrap();
        grid.anchor_walls(board, goal);
        let empty = grid.on_board & !board.occupied();
        let wall = grid.external_stones(board, empty, Side::Attack);
        assert_eq!(wall & (1 << d8), 0);
        let shape = grid.enclosure_shape(board, target, empty, grid.adjacent(target) & empty, wall);
        assert_eq!(shape, (!open).then_some((outside, true)));
        assert_eq!(grid.enclosed_target_is_dead(board, goal), !open);
    }
}

// Verify the corner shortcut without board terminals, graph proofs
// or move omissions. Require actual capture against every legal defense.
// With ko active, try only passes or target captures. For K4 also
// allow attack to connect to the actual wall. No virtual wall is used.
fn corner_capture<const CONNECT: bool>(
    search: &Search<'_>,
    p: Position,
    epoch: &mut Epoch,
    left: usize,
) -> bool {
    if p.config.goals == 0 {
        return true;
    }
    if left == 0 {
        return false;
    }
    if let Some(&before) = epoch.earlier(p) {
        return match p.revisit(before) {
            #[cfg(feature = "rho")]
            Inspection::Retire(_) => {
                // Prove the continuation without the shortcut being tested.
                super::super::captures_against_oracle::tiny_loop(
                    &search.board.grid,
                    p,
                    p.history.value(before),
                ) == crate::solver::spec_engine::Value::Dead
            }
            #[cfg(not(feature = "rho"))]
            Inspection::Retire(next) => {
                corner_capture::<CONNECT>(search, next, &mut Epoch::default(), left)
            }
            _ => false,
        };
    }

    let prefix = epoch.push(p);
    let mut moves =
        search
            .board
            .generate_legal_children_in(p.config, p.resources.ko, search.board.grid.region);
    let mut wins = |mv| {
        let child = search.board.generated_child(p.config, mv, None);
        corner_capture::<CONNECT>(search, p.child(&child), epoch, left - 1)
    };
    let result = match p.config.turn {
        Side::Defense => moves.all(wins),
        Side::Attack => moves.any(|mv| {
            let connects = CONNECT && matches!(mv.movement, Move::Play(q)
                if search.board.grid.edges[q] & search.board.grid.current_walls(p.config.board)[0] != 0);
            (mv.config.goals == 0 || mv.movement == Move::Pass || !p.resources.ko || connects)
                && wins(mv)
        }),
    };
    epoch.pop(p, prefix);
    result
}

#[test]
fn corner_bent_four_accepts_only_a_b_and_b_with_an_empty_corner() {
    // Exhaust all nonempty vacancy masks. In particular we reject the
    // four-stone throw-ins (C, D), the empty four (E) and A without its corner.
    let rooms: &[(&[usize], bool)] = &[
        (&[6, 0, 1, 2], false),
        (&[6, 0, 1, 2, 3], false),
        (&[12, 6, 0, 1, 2], true),
    ];
    for &(points_in_order, equal_arms) in rooms {
        for symmetry in 0..8 {
            let bit = |i: usize| {
                let (mut x, mut y) = (i % 6, i / 6);
                if symmetry & 1 != 0 {
                    std::mem::swap(&mut x, &mut y);
                }
                if symmetry & 2 != 0 {
                    x = 5 - x;
                }
                if symmetry & 4 != 0 {
                    y = 5 - y;
                }
                1u128 << (x + 6 * y)
            };
            let n = points_in_order.len();
            let area = points_in_order.iter().fold(0, |a, &q| a | bit(q));
            let mut grid = Grid::new(6, 6, area).unwrap();
            let target = grid.on_board & !area;
            let goals = bit(14);
            let ends = bit(points_in_order[0]) | bit(points_in_order[n - 1]);
            let mut free = area;
            while free != 0 {
                let board = Board([area ^ free, target]);
                let expected = (n == 5 && free == ends) || (equal_arms && free == (ends | bit(0)));
                for turn in [Side::Defense, Side::Attack] {
                    let c = Config {
                        board,
                        turn,
                        goals,
                        ban: None,
                    };
                    assert_eq!(grid.corner_bent_four_dead(c), expected);
                    if !expected {
                        continue;
                    }
                    grid.validate(board, goals).unwrap();
                    grid.anchor_walls(board, goals);
                    assert!(!grid.corner_bent_four_dead(Config {
                        ban: Some(free.trailing_zeros() as u8),
                        ..c
                    }));
                    for (pass, ko) in [(true, true), (false, true), (false, false)] {
                        let mut p = Position::root(c);
                        p.resources.ko = ko;
                        p.resources.pass = pass;
                        let search = Search::new(grid.clone(), 10_000, ProofMode::Disabled);
                        assert!(
                            corner_capture::<false>(&search, p, &mut Epoch::default(), 32),
                            "area={area:x} free={free:x} turn={turn:?} pass={pass} ko={ko}"
                        );
                    }
                }
                free = (free - 1) & area;
            }
        }
    }
}

#[test]
fn corner_bent_four_checks_the_pass_revisit() {
    // The published game can exhaust both resources. The draft ends at
    // the first balanced pass pair and still permits a forced capture.
    let area = 0x4f;
    let mut grid = Grid::new(6, 6, area).unwrap();
    let board = Board([7, grid.on_board & !area]);
    let goals = 1 << 7;
    grid.anchor_walls(board, goals);
    let mut search = Search::new(grid, 10_000, ProofMode::Disabled);
    let c = Config {
        board,
        goals,
        turn: Side::Attack,
        ban: None,
    };
    let mut before = Position::root(c);
    before.resources.pass = cfg!(feature = "rho");
    before.resources.ko = cfg!(feature = "rho");
    let pass = search
        .board
        .generate_children(c, before.resources.ko)
        .find(|m| m.movement == Move::Pass)
        .unwrap();
    let after = before.child(&search.board.generated_child(c, pass, None));
    let mut epoch = Epoch::default();
    let before_moves = search.board.metrics.generated_moves.get();
    assert_eq!(search.dfpn_value(after, &mut epoch), Ok(Value::Dead));
    assert_eq!(search.board.metrics.generated_moves.get(), before_moves);
    epoch.push(before);
    let expected = if cfg!(feature = "rho") {
        Value::Dead
    } else {
        Value::Alive
    };
    assert_eq!(search.dfpn_value(after, &mut epoch), Ok(expected));
}

#[test]
fn corner_bent_four_excludes_other_liberties_and_other_plays() {
    let area = 0x4f;
    let extra = 1 << 28;
    let grid = Grid::new(6, 6, area | extra).unwrap();
    let board = Board([7, grid.on_board & !(area | extra)]);
    let c = Config {
        board,
        goals: 1 << 7,
        turn: Side::Attack,
        ban: None,
    };
    assert!(!grid.corner_bent_four_dead(c));
    let grid = Grid::new(6, 6, area).unwrap();
    assert!(!grid.corner_bent_four_dead(c));
}

// Each point of a 3x3 or 4x3 corner can be empty, attacking or
// defending. Check each defending chain in turn, for both starting turns.
// The capture oracle does not use virtual walls or eye estimates.
#[test]
fn suicide_bridge_and_shared_defender_deaths_allow_capture_in_small_corners() {
    for width in [3, 4] {
        check_enclosed_corner(width);
    }
}

fn check_enclosed_corner(width: usize) {
    let rect = |w, h| (0..h).fold(0u128, |bits, _| (bits << 6) | ((1u128 << w) - 1));
    let region = rect(width, 3);
    let wall = rect(width + 1, 4) ^ region;
    let mut grid = Grid::new(6, 5, region).unwrap();
    let unanchored = grid.clone();
    let mut checked = 0;
    let mut beyond_geometry = 0;
    let mut retained = 0;
    let mut merged = 0;
    let mut exterior_attacks = 0;
    for mut code in 0..3usize.pow(region.count_ones()) {
        let mut board = Board([wall, 0]);
        for p in points(region) {
            let cell = code % 3;
            code /= 3;
            if cell != 0 {
                board.0[cell - 1] |= 1 << p;
            }
        }
        let mut defenders = board.stones(Side::Defense);
        let empty = grid.on_board & !board.occupied();
        while defenders != 0 {
            let goal = defenders & defenders.wrapping_neg();
            let target = grid.connected(goal, defenders);
            defenders &= !target;
            if grid.validate(board, goal).is_err() {
                break;
            }
            grid.anchor_walls(board, goal);
            let real = grid.current_walls(board)[0];
            let area = grid.connected(target, region & !real);
            let (protected, _) = grid.reserve_suicide_bridges(board, empty, area, real);
            let liberties = grid.adjacent(target) & empty;
            // Omitting permanent wall stones from the pocket fill must
            // agree with flooding through the entire attacking chain.
            assert_eq!(
                grid.sealed_life::<true>(board, target, liberties),
                unanchored.sealed_life::<true>(board, target, liberties)
            );
            assert_eq!(
                grid.has_two_sealed_pockets(board, target, liberties),
                unanchored.has_two_sealed_pockets(board, target, liberties)
            );

            // Independently leave each potential eye empty, fill from the
            // real target, then collect all liberties connected to any eye.
            let neighbors = grid.adjacent(real);
            let room = grid.on_board & !(target | real);
            let mut eyes = 0;
            for q in points(room & !neighbors) {
                let filled = grid.connected(target, room & !(1 << q));
                if grid.edges[q] & !filled == 0 {
                    eyes |= 1 << q;
                }
            }
            let shared = liberties & grid.connected(eyes, room);
            assert_eq!(
                grid.eye_region_liberties(target, room, liberties, neighbors),
                shared
            );
            // Only complete dame components are disjoint from eye-bearing
            // regions. A point omitted by the move filter may share a
            // component with an eye, but cannot be that eye itself.
            let whole = defensive_dame(&grid, board, real, 0, region);
            assert_eq!(whole & shared, 0);
            let mut expected_dame = whole;
            for p in points(liberties & region) {
                if grid.edges[p] & real != 0
                    && points(grid.edges[p] & !(target | real)).all(|q| {
                        (1 << q) & empty & region != 0
                            && grid.edges[q] & target != 0
                            && grid.edges[q] & real != 0
                    })
                {
                    expected_dame |= 1 << p;
                }
            }
            let omitted = defensive_dame(&grid, board, real, goal, region);
            assert_eq!(omitted, expected_dame);
            assert_eq!(omitted & eyes, 0);
            let joined = grid.virtual_target(board, target, liberties, real, neighbors);
            let mut expected = target;
            let mut others = board.stones(Side::Defense) & !target;
            while shared != 0 && others != 0 {
                let chain = grid.block(others.trailing_zeros() as usize, others);
                if shared & !grid.adjacent(chain) == 0 {
                    expected |= chain;
                }
                others &= !chain;
            }
            assert_eq!(joined, expected);
            let joined_liberties = grid.adjacent(joined) & empty;
            let shape = grid.enclosure_shape(board, joined, empty, joined_liberties, real);
            let exterior_attack =
                shape.is_some_and(|(outside, _)| outside & board.stones(Side::Attack) != 0);
            if protected == 0 && joined == target && !exterior_attack {
                continue;
            }
            if !grid.enclosed_target_is_dead(board, goal) {
                continue;
            }
            if exterior_attack {
                exterior_attacks += 1;
            }
            if joined != target {
                retained += 1;
                if shape.is_some()
                    && grid
                        .enclosure_shape(board, target, empty, liberties, real)
                        .is_none()
                {
                    merged += 1;
                }
            }
            if protected != 0 {
                checked += 1;
                if grid.has_enough_eyes(target, area & !target, grid.adjacent(real), false) {
                    beyond_geometry += 1;
                }
            }
            // First give defense free recaptures. Only if this stronger
            // opponent resists do we need the resource and revisit rules.
            let mut memo = HashMap::new();
            for turn in [Side::Defense, Side::Attack] {
                if forced(&grid, board, goal, turn, true, &mut memo) {
                    continue;
                }
                let search = Search::new(grid.clone(), 10_000, ProofMode::Disabled);
                let config = Config {
                    board,
                    goals: goal,
                    turn,
                    ban: None,
                };
                for (pass, ko) in [(true, true), (false, true), (false, false)] {
                    let mut p = Position::root(config);
                    p.resources.pass = pass;
                    p.resources.ko = ko;
                    assert!(
                        corner_capture::<true>(&search, p, &mut Epoch::default(), 26),
                        "board={:?} goal={goal:x} turn={turn:?} pass={pass} ko={ko}",
                        board.0,
                    );
                }
            }
        }
    }
    eprintln!(
        "{width}x3 suicide bridge deaths: {checked}, beyond geometric check: {beyond_geometry}"
    );
    eprintln!("{width}x3 deaths with shared defenders: {retained}, virtual shapes: {merged}");
    eprintln!("{width}x3 deaths with removable exterior attackers: {exterior_attacks}");
    assert!(beyond_geometry > 0 && retained > 0 && merged > 0 && exterior_attacks > 0);
}

// Verify L2 using full placements and captures. There are no outside
// liberties. The defender waits on a pass, and always joins the real
// target in reply to a local move. Each pair strictly grows the target.
fn survives_local_attacks(grid: &Grid, board: Board, goal: Bits) -> bool {
    let target = board.stones(Side::Defense);
    let liberties = grid.adjacent(target) & !board.occupied();
    if !grid.can_fill_liberties(board, liberties) {
        return true;
    }
    points(grid.region & !board.occupied()).all(|attack| {
        let Some(after) = grid.place(board, Side::Attack, attack) else {
            return true;
        };
        after.stones(Side::Defense) & goal != 0
            && points(liberties & !after.occupied()).any(|reply| {
                grid.place(after, Side::Defense, reply)
                    .is_some_and(|next| survives_local_attacks(grid, next, goal))
            })
    })
}

#[test]
fn live_pockets_match_actual_play_in_center_on_edge_and_in_corner() {
    let template = Grid::new(10, 10, 0).unwrap();
    let mut accepted = [0; 3];
    for shapes in polyominoes(&template) {
        for shape in shapes {
            for (i, shift) in [43, 1, 0].into_iter().enumerate() {
                let area = shape << shift;
                let grid = Grid::new(10, 10, area).unwrap();
                let target = grid.on_board & !area;
                let goal = target & target.wrapping_neg();
                if grid.connected(goal, target) != target {
                    continue;
                }
                let mut stones = area;
                while stones != 0 {
                    stones = (stones - 1) & area;
                    let board = Board([stones, target]);
                    if grid.validate(board, goal).is_err() {
                        continue;
                    }
                    let found = grid.live_pocket(target, area, stones);
                    if area & !grid.adjacent(target) != 0 {
                        assert!(!found);
                        continue;
                    }
                    assert_eq!(
                        found,
                        survives_local_attacks(&grid, board, goal),
                        "room={area:x} attackers={stones:x}"
                    );
                    if found {
                        accepted[i] += 1;
                        assert!(!grid.enclosed_target_is_dead(board, goal));
                    }
                }
            }
        }
    }
    eprintln!("L2 real-board counts (center, edge, corner): {accepted:?}");
    assert_eq!(accepted, [10672, 9469, 2766]);
}

#[test]
fn live_pocket_with_three_attackers_can_wait_and_capture_four() {
    // O O X X O    Either attack at a dot can be answered at the
    // O . X O O    other dot. Capturing four leaves a path of four.
    // O O . O O    Filling a dot first as defender would lose.
    // O O O O O
    let stones = (1 << 2) | (1 << 3) | (1 << 7);
    let air = (1 << 6) | (1 << 12);
    let room = stones | air;
    let bridge = 17;
    let grid = Grid::new(5, 4, room | (1 << bridge)).unwrap();
    let target = grid.on_board & !room;
    let goal = 1 << 11;
    let board = Board([stones, target]);
    grid.validate(board, goal).unwrap();
    assert!(!grid.has_two_sealed_pockets(board, target, air));
    assert!(grid.live_pocket(target, room, stones));
    for q in points(air) {
        let filled = grid.place(board, Side::Defense, q).unwrap();
        let other = (air ^ (1 << q)).trailing_zeros() as usize;
        assert_eq!(
            grid.place(filled, Side::Attack, other)
                .unwrap()
                .stones(Side::Defense),
            0
        );
        let attack = grid.place(board, Side::Attack, q).unwrap();
        let reply = grid.place(attack, Side::Defense, other).unwrap();
        assert_eq!(reply.stones(Side::Attack), 0);
        assert!(survives_local_attacks(&grid, reply, goal));
    }
    let mut ctx = super::super::BoardContext::new(grid, 100);
    for turn in [Side::Attack, Side::Defense] {
        let c = Config {
            board,
            goals: goal,
            turn,
            ban: None,
        };
        assert_eq!(ctx.terminal(c, true), Ok(Some(Side::Defense)));
    }
    let before = Board([stones, target ^ (1 << bridge)]);
    ctx.grid.validate(before, goal).unwrap();
    let c = Config {
        board: before,
        goals: goal,
        turn: Side::Defense,
        ban: None,
    };
    let child = ctx
        .generate_children(c, true)
        .find(|mv| mv.movement == Move::Play(bridge))
        .unwrap();
    assert_eq!(child.terminal, Some(Side::Defense));
    // A point occupied by an attacker may become necessary after capture.
    let restricted = Grid::new(5, 4, room ^ (1 << 2)).unwrap();
    assert!(!restricted.live_pocket(target, room, stones));
}
