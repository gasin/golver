use super::*;
use crate::solver::spec_engine::defense_order::{defensive_dame, whole_dame};
use crate::solver::spec_engine::{Config, Epoch, Move, Position, ProofMode, Search, Value};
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
fn an_open_room_uses_wall_fill_instead_of_the_full_pocket() {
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
    // Only after granting the defender the wall-facing point is the
    // three-point pocket bounded. Check the actual capture independently.
    let neighbors = grid.adjacent(grid.current_walls(board)[0]);
    assert!(grid.room_has_at_most_one_eye(grid.region | 0xf00, 0xf00, 6, neighbors, 0));
    check_literal_death(&grid, board, goal);
    assert!(grid.enclosed_target_is_dead(board, goal));
}

fn check_literal_death(grid: &Grid, board: Board, goals: Bits) {
    for turn in [Side::Defense, Side::Attack] {
        let c = Config {
            board,
            goals,
            turn,
            ban: None,
        };
        let result = super::super::captures_against_oracle::tiny_value(
            grid,
            Position::root(c),
            &mut Vec::new(),
            &mut Vec::new(),
            false,
        );
        assert_eq!(result, Value::Dead, "{turn:?}");
    }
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
        let room = grid.connected(target, (region | target) & !wall);
        let eyes = grid
            .room_eye_candidates(room, grid.adjacent(wall), board.stones(Side::Defense))
            .filter(|&p| (1 << p) & outside != 0)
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
        let possible = grid
            .room_eye_candidates(room, grid.adjacent(wall), board.stones(Side::Defense))
            .any(|p| p == d8);
        assert_eq!(possible, open);
        // The removable stone contributes zero eyes when D8 is a cut
        // point. Keep the eye when E7 supplies a path around D8.
        assert_eq!(grid.enclosed_target_is_dead(board, goal), !open);
        if !open {
            check_literal_death(&grid, board, goal);
        }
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
            None => {
                // Prove the continuation without the shortcut being tested.
                super::super::captures_against_oracle::tiny_loop(
                    &search.board.grid,
                    p,
                    p.history.means_since(before),
                ) == crate::solver::spec_engine::Value::Dead
            }
            _ => false,
        };
    }

    let prefix = epoch.push(p);
    let mut moves =
        search
            .board
            .generate_legal_children_in(p.config, p.ko_enabled, search.board.grid.region);
    let mut wins = |mv| {
        let child = search.board.generated_child(p.config, mv, None);
        corner_capture::<CONNECT>(search, p.child(&child), epoch, left - 1)
    };
    let result = match p.config.turn {
        Side::Defense => moves.all(wins),
        Side::Attack => moves.any(|mv| {
            let connects = CONNECT && matches!(mv.movement, Move::Play(q)
                if search.board.grid.edges[q] & search.board.grid.current_walls(p.config.board)[0] != 0);
            (mv.config.goals == 0 || mv.movement == Move::Pass || !p.ko_enabled || connects)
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
                    assert_eq!(grid.corner_bent_four_dead(board, goals), expected);
                    if !expected {
                        continue;
                    }
                    grid.validate(board, goals).unwrap();
                    grid.anchor_walls(board, goals);
                    for ko in [true, false] {
                        let mut p = Position::root(c);
                        p.ko_enabled = ko;

                        let search = Search::new(grid.clone(), 10_000, ProofMode::Disabled);
                        assert!(
                            corner_capture::<false>(&search, p, &mut Epoch::default(), 32),
                            "area={area:x} free={free:x} turn={turn:?} ko={ko}"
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
    let before = Position::root(c);
    let pass = search
        .board
        .generate_children(c, before.ko_enabled)
        .find(|m| m.movement == Move::Pass)
        .unwrap();
    let after = before.child(&search.board.generated_child(c, pass, None));
    let mut epoch = Epoch::default();
    let before_moves = search.board.metrics.generated_moves.get();
    assert_eq!(search.dfpn_value(after, &mut epoch), Ok(Value::Dead));
    assert_eq!(search.board.metrics.generated_moves.get(), before_moves);
    epoch.push(before);
    assert_eq!(search.dfpn_value(after, &mut epoch), Ok(Value::Dead));
    assert_eq!(search.board.metrics.generated_moves.get(), before_moves);
    // The second pass is a real revisit. Its ruling still takes priority.
    let reply = search
        .board
        .generate_children(after.config, after.ko_enabled)
        .find(|m| m.movement == Move::Pass)
        .unwrap();
    let again = after.child(&search.board.generated_child(after.config, reply, None));
    assert_eq!(again.config, c);
    epoch.push(after);
    assert!(matches!(
        search.inspect(again, &epoch).unwrap(),
        super::super::Inspection::Finish(super::super::Ending::PassLoop(Value::Dead, ..))
    ));
}

#[test]
fn corner_bent_four_excludes_other_liberties_and_other_plays() {
    let area = 0x4f;
    let extra = 1 << 28;
    let grid = Grid::new(6, 6, area | extra).unwrap();
    let board = Board([7, grid.on_board & !(area | extra)]);
    let goals = 1 << 7;
    assert!(!grid.corner_bent_four_dead(board, goals));
    let grid = Grid::new(6, 6, area).unwrap();
    assert!(!grid.corner_bent_four_dead(board, goals));
}

// Each point of a 3x3 or 4x3 corner can be empty, attacking or
// defending. Check each defending chain in turn, for both starting turns.
// The capture oracle does not use virtual walls or eye estimates.
#[test]
fn suicide_bridge_and_room_deaths_allow_capture_in_small_corners() {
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
    let mut excluded_defenders = 0;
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

            // Check pointwise and whole-region dame independently of K1.
            let neighbors = grid.adjacent(real);
            let room = grid.on_board & !(target | real);
            let eyes = points(room & !neighbors)
                .filter(|&q| {
                    let filled = grid.connected(target, room & !(1 << q));
                    grid.edges[q] & !filled == 0
                })
                .fold(0, |mask, p| mask | (1 << p));
            let shared = liberties & grid.connected(eyes, room);
            // Only complete dame components are disjoint from eye-bearing
            // regions. A point omitted by the move filter may share a
            // component with an eye, but cannot be that eye itself.
            let whole = whole_dame(&grid, board, real, region);
            assert_eq!(whole & shared, 0);
            let mut expected_dame = 0;
            for p in points(empty & region & grid.adjacent(real)) {
                let friends = grid.edges[p] & board.stones(Side::Defense);
                if friends == 0 {
                    continue;
                }
                let chain = grid.block(
                    friends.trailing_zeros() as usize,
                    board.stones(Side::Defense),
                );
                if points(grid.edges[p] & !(chain | real)).all(|q| {
                    (1 << q) & empty & region != 0
                        && grid.edges[q] & chain != 0
                        && grid.edges[q] & real != 0
                }) {
                    expected_dame |= 1 << p;
                }
            }
            let omitted = defensive_dame(&grid, board, real, region);
            assert_eq!(whole & !omitted, 0);
            assert_eq!(omitted, expected_dame);
            assert_eq!(omitted & eyes, 0);
            let excludes = grid.room_can_fit_two_eyes(area, neighbors, 0)
                && !grid.room_can_fit_two_eyes(area, neighbors, board.stones(Side::Defense));
            if (protected == 0 && !excludes) || !grid.enclosed_target_is_dead(board, goal) {
                continue;
            }
            excluded_defenders += usize::from(excludes);
            if protected != 0 {
                checked += 1;
                if !excludes {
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
                for ko in [true, false] {
                    let mut p = Position::root(config);

                    p.ko_enabled = ko;
                    assert!(
                        corner_capture::<true>(&search, p, &mut Epoch::default(), 26),
                        "board={:?} goal={goal:x} turn={turn:?} ko={ko}",
                        board.0,
                    );
                }
            }
        }
    }
    assert!(checked > 0 && beyond_geometry > 0 && excluded_defenders > 0);
}

// Read local attacks after filling outside liberties.
// Each reply must join the real target, so every pair grows it.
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
fn live_pockets_and_miai_life_match_actual_play_in_center_on_edge_and_in_corner() {
    let mut miai = [0; 3];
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
                        let air = grid.adjacent(target) & area & !stones;
                        if grid.miai_life(board, target, air) {
                            miai[i] += 1;
                            assert!(!grid.enclosed_target_is_dead(board, goal));
                            check_miai_replies(&grid, board, target, air);
                        }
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
    assert_eq!(miai, [0, 48, 168]);
}

// Check the splitting plays with real captures and the repeated-attack test, independent
// of the geometric split. After pass there must be two winning replies.
fn check_miai_replies(grid: &Grid, board: Board, target: Bits, air: Bits) {
    let area = grid.region;
    let stones = board.stones(Side::Attack);
    assert!(!grid.has_two_sealed_pockets(board, target, air));
    let attacks = points(area & !stones).filter_map(|q| grid.place(board, Side::Attack, q));
    for after in attacks.chain([board]) {
        assert_eq!(after.stones(Side::Defense), target);
        let mut wins = 0;
        for q in points(air & !after.occupied()) {
            if let Some(next) = grid.place(after, Side::Defense, q) {
                let chain = next.stones(Side::Defense);
                let liberties = grid.adjacent(chain) & !next.occupied();
                if !grid.can_fill_liberties(next, liberties) {
                    wins += 1;
                }
            }
        }
        assert!(wins >= if after == board { 2 } else { 1 });
    }
}

#[test]
fn miai_life_needs_two_playable_splits_and_a_closed_boundary() {
    // A seven-point path exceeds the L2 table. The two ends cannot split it.
    let room = 0b1111111;
    let grid = Grid::new(8, 2, room).unwrap();
    let target = grid.on_board & !room;
    let board = Board([0, target]);
    assert!(grid.miai_life(board, target, room));
    assert!(!grid.has_two_sealed_pockets(board, target, room));
    let stones = 0b0011110;
    let invaded = Board([stones, target]);
    assert!(!grid.miai_life(invaded, target, room ^ stones));
    let restricted = Grid::new(8, 2, room ^ 1).unwrap();
    assert!(!restricted.miai_life(board, target, room));

    // An unplayable opening at the corner is not a board edge.
    let room = 0b111 | (1 << 4) | (1 << 8);
    let grid = Grid::new(4, 4, room ^ 1).unwrap();
    let target = grid.on_board & !room;
    assert!(!grid.miai_life(Board([0, target]), target, room ^ 1));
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

#[test]
#[ignore = "exhaustive small corners and fixed samples of larger corners"]
fn compare_pocket_links() {
    for (w, h, tries) in [(3, 3, 0), (4, 3, 0), (4, 4, 1_500_000), (5, 4, 1_500_000)] {
        let stride = w + 2;
        let rect = |x: usize, y: usize| (0..y).fold(0u128, |b, _| (b << stride) | ((1 << x) - 1));
        let area = rect(w, h);
        let wall = rect(w + 1, h + 1) ^ area;
        let mut g = Grid::new(stride, h + 2, area).unwrap();
        let mut found = 0;
        let mut rng = 419u64;
        let layouts = if tries == 0 {
            3u64.pow(area.count_ones())
        } else {
            tries
        };
        for i in 0..layouts {
            rng ^= rng << 13;
            rng ^= rng >> 7;
            rng ^= rng << 17;
            let mut n = if tries == 0 { i } else { rng };
            let mut b = Board([wall, 0]);
            for p in points(area) {
                if n % 3 > 0 {
                    b.0[(n % 3 - 1) as usize] |= 1 << p;
                }
                n /= 3;
            }
            let mut ds = b.stones(Side::Defense);
            if ds == 0 {
                continue;
            }
            let mut markers = 0;
            while ds != 0 {
                let m = ds & ds.wrapping_neg();
                markers |= m;
                ds &= !g.connected(m, ds);
            }
            if markers.is_power_of_two() {
                continue;
            }
            for goal in points(markers).map(|q| 1 << q).chain([markers]) {
                if g.validate(b, goal).is_err() {
                    continue;
                }
                g.anchor_walls(b, goal);
                g.bypass.pocket_links = false;
                if !g.enclosed_target_is_dead(b, goal) {
                    continue;
                }
                g.bypass.pocket_links = true;
                if g.enclosed_target_is_dead(b, goal) {
                    continue;
                }
                found += 1;
                for turn in [Side::Defense, Side::Attack] {
                    let mut read = Search::new(g.clone(), 100_000, ProofMode::OnDemand);
                    let config = Config {
                        board: b,
                        goals: goal,
                        turn,
                        ban: None,
                    };
                    let value = read
                        .solve(config, super::super::OutputMode::Value)
                        .unwrap()
                        .value;
                    assert_eq!(
                        value,
                        Value::Dead,
                        "{w}x{h} {i} {:?} goal={goal:x} turn={turn:?}",
                        b.0
                    );
                }
            }
        }
        if w >= 4 {
            assert!(found > 0);
        }
        eprintln!("{w}x{h} newly decided target selections: {found}");
    }
}
