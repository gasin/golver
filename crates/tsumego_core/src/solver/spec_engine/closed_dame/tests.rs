use super::*;
use crate::solver::spec_engine::{
    BoardBuilder, BoardContext, Config, Ending, Epoch, Inspection, OutputMode, Position, ProofMode,
    RootGoal, Search, Value,
};
use std::collections::HashSet;

fn surrounded_target() -> Config {
    let mut wall = 0;
    let mut target = 0;
    for y in 1..=5 {
        for x in 1..=6 {
            let point = y * 8 + x;
            if x == 1 || x == 6 || y == 1 || y == 5 {
                wall |= 1 << point;
            } else if ![18, 27, 28].contains(&point) {
                target |= 1 << point;
            }
        }
    }
    Config {
        board: Board([wall, target]),
        turn: Side::Attack,
        ban: None,
        goals: 1 << 19,
    }
}

fn target_with_eye(width: usize, eye: Bits, intruders: Bits) -> (Grid, Config) {
    let mut wall = 0;
    let mut target = 0;
    let dame = 1 << (2 * width + 2);
    for y in 1..=6 {
        for x in 1..=width - 2 {
            let point = 1 << (y * width + x);
            if x == 1 || x == width - 2 || y == 1 || y == 6 {
                wall |= point;
            } else if point & (eye | dame) == 0 {
                target |= point;
            }
        }
    }
    let config = Config {
        board: Board([wall | intruders, target]),
        turn: Side::Defense,
        ban: None,
        goals: 1 << (2 * width + 3),
    };
    let mut grid = Grid::new(width, 8, eye | dame).unwrap();
    grid.validate(config.board, config.goals).unwrap();
    grid.anchor_walls(config.board, config.goals);
    (grid, config)
}

fn assert_defense_cannot_live(grid: &Grid, config: Config) {
    let mut ctx = BoardContext::new(grid.clone(), 100_000);
    let mut pending = vec![config.board];
    let mut visited = HashSet::new();
    while let Some(board) = pending.pop() {
        if visited.insert(board) {
            assert_eq!(ctx.evaluate_board_life(board, config.goals), Ok(None));
            let plays = points(grid.region & !board.occupied())
                .filter_map(|point| grid.place(board, Side::Defense, point));
            pending.extend(plays);
        }
    }
    assert!(visited.len() > 1);
}

// Corner with a permanent attacking wall to the right
// and below. X is an attacker, O a defender, T the defending target.
fn corner<const N: usize>(rows: [&str; N]) -> (Grid, Board, Bits) {
    let width = rows[0].len();
    let stride = width + 2;
    let mut region = 0;
    let mut board = Board([0, 0]);
    let mut goals = 0;
    for (y, row) in rows.iter().enumerate() {
        assert_eq!(row.len(), width);
        for (x, cell) in row.bytes().enumerate() {
            let bit = 1 << (stride * y + x);
            region |= bit;
            match cell {
                b'X' => board.0[0] |= bit,
                b'O' => board.0[1] |= bit,
                b'T' => {
                    goals |= bit;
                    board.0[1] |= bit;
                }
                b'.' => {}
                _ => panic!("invalid test cell"),
            }
        }
        board.0[0] |= 1 << (stride * y + width);
    }
    board.0[0] |= ((1 << width) - 1) << (stride * N);
    let mut grid = Grid::new(stride, N + 2, region).unwrap();
    grid.validate(board, goals).unwrap();
    grid.anchor_walls(board, goals);
    (grid, board, goals)
}

#[test]
fn sealed_groups_require_a_joint_kill_in_every_room() {
    // Two cut-off neighbors make the false eye safe to fill. In the
    // second position the upper neighbor can instead join the wall.
    for (grid, board, goals) in [
        corner([
            "XXXX", "XXX.", "XTOO", "O.OX", "OOXX", "O.XX", ".OXX", "TOO.",
        ]),
        corner(["XXXXX", "XXX.X", "TOO.O", "OO.TX", "O.TXX", "OXXXX"]),
        corner(["T.XX", "XXXX", "XT.X", "XXXX"]),
    ] {
        assert!(grid.enclosed_target_is_dead(board, goals));
        for turn in [Side::Defense, Side::Attack] {
            let c = Config {
                board,
                turn,
                goals,
                ban: None,
            };
            let mut ctx = BoardContext::new(grid.clone(), 1000);
            assert_eq!(ctx.terminal(c, true), Ok(Some(Side::Attack)));
        }
    }
    // The second room alone has two true eyes.
    let (grid, board, goals) = corner(["T.XXX", "XXXXX", "XXXXX", "OOOOO", "O.T.O", "OOOOO"]);
    assert!(!grid.enclosed_target_is_dead(board, goals));
}

#[test]
fn wall_fill_bounds_open_pockets_for_multiple_chains() {
    // Two points, an empty square, an invaded three and an invaded pair.
    for (i, (grid, board, goals)) in [
        corner([
            "XXXXX", "XXX.X", "XTO.X", "OOO.X", "OO.TX", "..XOX", ".OXXX", "TOO.X",
        ]),
        corner(["..OO", "..OX", "O.TO", "OXXX", "OTXX"]),
        corner(["OOO", "O.O", ".XT", "O.X", "OTX"]),
        corner([
            "O.X.X", "OOTXX", "OOO.X", "O.XXX", "O.XXX", ".TOXX", "XXO.X",
        ]),
    ]
    .into_iter()
    .enumerate()
    {
        let wall = grid.current_walls(board)[0];
        let room = grid.block(goals.trailing_zeros() as usize, grid.region & !wall);
        let space = room & !board.stones(Side::Defense);
        let inside = room & board.stones(Side::Attack);
        assert!(
            grid.room_has_at_most_one_eye(room, room & !space, inside, grid.adjacent(wall), 0),
            "case {i}"
        );
        assert!(grid.enclosed_target_is_dead(board, goals), "case {i}");
    }
}

#[test]
fn separate_pockets_count_only_points_that_can_be_eyes() {
    // A wall-facing gap separates the two ends. An unprotected
    // attacker on the left may become a vacancy after capture.
    let grid = Grid::new(6, 6, (1 << 36) - 1).unwrap();
    let room = 0b1111 | (0b1111 << 6);
    let defenders = room & !0b111;
    for attackers in [0, 1] {
        assert!(!grid.room_has_at_most_one_eye(room, defenders, attackers, 0b010, 0));
    }
    assert!(!grid.room_has_at_most_one_eye(room, room & !0b1111, 0, 0b1000, 0));
}

#[test]
fn a_protected_intruder_does_not_split_a_corner_square() {
    let (grid, board, goals) = corner(["...X", "..OO", "OOTX", "OX.X", "X.XX"]);
    let wall = grid.current_walls(board)[0];
    let room = grid.block(goals.trailing_zeros() as usize, grid.region & !wall);
    let empty = grid.on_board & !board.occupied();
    let (extended, reachable) = grid.extend_closed_wall(board, empty, wall, room, goals);
    assert_eq!(extended & !wall, 1 << 19);
    assert_eq!(reachable & empty & !grid.adjacent(extended), 0xc3);
    assert!(grid.enclosed_target_is_dead(board, goals));
    check_without_enclosure(&grid, board, goals);
}

#[test]
fn invaded_pocket_with_two_exterior_false_eyes() {
    // The two-point pocket at aa-ab is bounded by X. Keeping bd or dg
    // vacant cuts off one of its neighbors, even if all attackers vanish.
    // Reconnecting around dg via eh gives a possible second eye.
    for (bottom, dead) in [("XXOOX", true), ("XXOOO", false)] {
        let (grid, board, goals) = corner([
            ".O.XX", "XOOXX", "OOTOX", "O.OXX", "XOXXX", "XTOOX", "XXO.O", bottom,
        ]);
        assert_eq!(grid.enclosed_target_is_dead(board, goals), dead);
    }
}

#[test]
fn sealed_groups_allow_a_single_direct_liberty_after_a_capture() {
    // Filling ae takes five stones but ad is the only liberty.
    let (grid, board, goals) = corner([
        "OOXXX", "OXXXX", "OXXXX", "OXXOX", ".OTOO", "O.OXX", "OTXXX",
    ]);
    assert!(grid.enclosed_target_is_dead(board, goals));
    let capture = grid.place(board, Side::Attack, 4 * 7).unwrap();
    assert_eq!((board.0[1] & !capture.0[1]).count_ones(), 5);
    let retake = grid.place(capture, Side::Defense, 3 * 7).unwrap();
    assert_eq!(retake.0[0], board.0[0]);
}

#[test]
fn sealed_groups_require_all_interior_attackers_to_have_links() {
    let (grid, board, goals) = corner(["OOOXX", "OTX.O", ".OXTO", "OXX.X", "O.OXX", "OTOXX"]);
    assert!(grid.enclosed_target_is_dead(board, goals));
    let blocked = grid.place(board, Side::Defense, 7 + 3).unwrap();
    assert!(!grid.enclosed_target_is_dead(blocked, goals));
    let mut open = grid;
    open.region &= !(1 << (2 * 7));
    assert!(!open.enclosed_target_is_dead(board, goals));
}

#[test]
fn defenders_are_paths_but_never_eye_points() {
    let (grid, board, goal) = corner(["OOOX", ".OOX", "T.XX", "XXXX"]);
    let wall = grid.current_walls(board)[0];
    let room = grid.block(goal.trailing_zeros() as usize, grid.region & !wall);
    let defenders = board.stones(Side::Defense);
    // Ignoring the upper chain as occupied space adds a spurious eye.
    assert!(grid.room_can_fit_two_eyes(room, grid.adjacent(wall), goal));
    assert!(grid
        .room_eye_candidates(room, grid.adjacent(wall), defenders)
        .eq([6]));
    assert!(grid.enclosed_target_is_dead(board, goal));
}

#[test]
fn separate_defenders_can_bound_a_pocket() {
    for bottom in ["XXXX", "XXX."] {
        let (grid, board, goal) = corner(["OO.T", ".XXO", "OOOO", bottom]);
        assert!(grid.enclosed_target_is_dead(board, goal));
    }
}

#[test]
fn an_unmarked_chain_keeps_its_private_eye() {
    // Both chains touch da and cb. Only the upper chain touches aa.
    // Connecting at da leaves two eyes, aa and cb.
    let (grid, board, goal) = corner([".OO.", "OO.T", "XXOO", "XXXX"]);
    let target = grid.connected(goal, board.stones(Side::Defense));
    assert_eq!(grid.adjacent(target) & 1, 0);
    assert!(!grid.enclosed_target_is_dead(board, goal));
    let connected = grid.place(board, Side::Defense, 3).unwrap();
    let mut ctx = BoardContext::new(grid, 100);
    assert_eq!(
        ctx.evaluate_board_life(connected, goal),
        Ok(Some(Side::Defense))
    );
}

#[test]
fn independent_eyeless_regions_allow_enclosed_death() {
    for last in ["XXXX", "XXXO"] {
        let (grid, board, goal) = corner(["OOOX", "...X", "TOO.", last]);
        assert!(grid.enclosed_target_is_dead(board, goal));
    }
}

#[test]
fn a_false_eye_cannot_connect_its_own_boundary() {
    // Leaving bb open isolates bc. There is no eye even though bb
    // itself does not touch the attacking wall.
    let (grid, board, goal) = corner(["OTOO", "O.OO", "XOXO", "XXXX"]);
    let target = grid.connected(goal, board.stones(Side::Defense));
    let wall = grid.current_walls(board)[0];
    let liberties = grid.adjacent(target) & !board.occupied();
    let room = grid.connected(goal, grid.region & !wall);
    assert_eq!(liberties & !grid.adjacent(wall), 1 << 7);
    assert!(!grid.connects_around(7, target, room));
    assert!(grid.enclosed_target_is_dead(board, goal));
}

#[test]
fn a_detached_chain_can_still_be_captured() {
    let (grid, board, goal) = corner(["T.OO", "...X", "XXXX", "XXXX"]);
    // K1 does not make the unmarked stones permanent on the real board.
    assert!(grid.enclosed_target_is_dead(board, goal));
    let after = grid.place(board, Side::Attack, 1).unwrap();
    let after = grid.place(after, Side::Attack, 8).unwrap();
    assert_eq!(after.stones(Side::Defense), goal);
}

// Replay the pairing strategy on the real board. No virtual wall or
// recursive dead shortcut is used to check that the strategy succeeds.
fn check_pairs(grid: &Grid, board: Board, goal: Bits, protected: Bits, pairs: &[Bits]) {
    if board.stones(Side::Defense) & goal == 0 {
        return;
    }
    let mut ctx = BoardContext::new(grid.clone(), u64::MAX);
    assert_eq!(ctx.evaluate_board_life(board, goal), Ok(None));
    let wall = grid.current_walls(board)[0];
    assert_eq!(protected & !board.stones(Side::Attack), 0);
    if protected & !wall == 0 {
        let target = grid.connected(goal, board.stones(Side::Defense));
        let area = grid.connected(target, grid.region & !wall);
        assert_eq!(grid.adjacent(area) & !(grid.region | wall), 0);
        assert!(!grid.room_can_fit_two_eyes(
            area,
            grid.adjacent(wall),
            board.stones(Side::Defense)
        ));
        return;
    }
    let plays =
        points(grid.region & !board.occupied()).filter_map(|p| grid.place(board, Side::Defense, p));
    for reply in std::iter::once(board).chain(plays) {
        assert_eq!(ctx.evaluate_board_life(reply, goal), Ok(None));
        assert_eq!(protected & !reply.stones(Side::Attack), 0);
        let mut pending = pairs.to_vec();
        let index = pairs
            .iter()
            .position(|pair| pair & reply.occupied() != 0)
            .unwrap_or(0);
        let free = pending.remove(index) & !reply.occupied();
        let point = points(free).next().expect("there must be a free bridge");
        let after = grid
            .place(reply, Side::Attack, point)
            .expect("bridge must be legal");
        check_pairs(grid, after, goal, protected | (1 << point), &pending);
    }
}

#[test]
fn suicide_bridge_protects_two_chains_with_one_reply() {
    let (grid, board, goal) = corner(["XX.X", "..XT", "O.XO", "O..O"]);
    let wall = grid.current_walls(board)[0];
    let empty = grid.on_board & !board.occupied();
    let target = grid.connected(goal, board.stones(Side::Defense));
    let area = grid.connected(target, grid.region & !wall);
    let (added, reserved) = grid.reserve_suicide_bridges(board, empty, area, wall);
    // ca connects aa-ba and cb-cc. Keep ab and bb as distinct spares.
    assert_eq!(added, (1 << 0) | (1 << 1) | (1 << 8) | (1 << 14));
    assert_eq!(reserved, (1 << 2) | (1 << 6) | (1 << 7));
    assert!(grid.place(board, Side::Defense, 2).is_none());
    assert!(grid.room_can_fit_two_eyes(area, grid.adjacent(wall), board.stones(Side::Defense)));
    assert!(grid.enclosed_target_is_dead(board, goal));

    check_bridge_replies(&grid, board, 2, added);
}

#[test]
fn shared_suicide_bridge_precedes_a_competing_single_chain_bridge() {
    let (grid, board, goal) = corner(["T.X.", ".X.X", "..XX", "...X"]);
    let wall = grid.current_walls(board)[0];
    let empty = grid.on_board & !board.occupied();
    let area = grid.connected(goal, grid.region & !wall);
    // Choosing da first protects only ca and spends ba. Instead cb
    // connects both ca and bb, using ba and ab as distinct spares.
    let (added, reserved) = grid.reserve_suicide_bridges(board, empty, area, wall);
    assert_eq!(added, (1 << 2) | (1 << 7));
    assert_eq!(reserved, (1 << 8) | (1 << 1) | (1 << 6));
    assert!(grid.enclosed_target_is_dead(board, goal));

    check_bridge_replies(&grid, board, 8, added);
}

fn check_bridge_replies(grid: &Grid, board: Board, bridge: usize, added: Bits) {
    let moves =
        points(grid.region & !board.occupied()).filter_map(|p| grid.place(board, Side::Defense, p));
    for reply in std::iter::once(board).chain(moves) {
        let after = grid
            .place(reply, Side::Attack, bridge)
            .expect("bridge must be legal");
        assert_eq!(grid.current_walls(after)[0] & added, added);
    }
}

#[test]
fn suicide_bridge_rejects_capture_and_double_booking() {
    for (rows, captures) in [
        (["XX.X", "OOXT", "O.XO", "O..O"], true),
        (["XX.X", "O.XT", "OOXO", "..OO"], false),
    ] {
        let (grid, board, goal) = corner(rows);
        let wall = grid.current_walls(board)[0];
        let empty = grid.on_board & !board.occupied();
        let area = grid.connected(goal, grid.region & !wall);
        // In the first shape ca captures aa-ba. In the second it is
        // suicidal but bb is the only spare for both chains.
        assert_eq!(grid.place(board, Side::Defense, 2).is_some(), captures);
        assert_eq!(
            grid.reserve_suicide_bridges(board, empty, area, wall),
            (0, 0)
        );
    }
}

#[test]
fn a_third_round_can_close_the_target_room() {
    let (grid, board, goal) = corner(["..X.", ".X..", "..X.", ".T.X"]);
    let empty = grid.on_board & !board.occupied();
    let mut wall = grid.external_stones(board, empty, Side::Attack);
    let mut used = 0;
    let mut pairs = Vec::new();
    // cc via dc/cd, ca via da/cb, then bb via ba/bc.
    for (chain, a, b) in [(14, 15, 20), (2, 3, 8), (7, 1, 13)] {
        let area = grid.connected(goal, grid.region & !wall);
        let pair = grid.reserve_wall_connections(board, empty & !used, area, wall);
        assert_eq!(pair, (1 << chain, (1 << a) | (1 << b)));
        wall |= pair.0;
        used |= pair.1;
        pairs.push(pair.1);
        let room = grid.connected(goal, grid.region & !wall) & !goal;
        assert_eq!(
            grid.room_can_fit_two_eyes(
                room | goal,
                grid.adjacent(wall),
                board.stones(Side::Defense)
            ),
            chain != 7
        );
    }
    check_pairs(&grid, board, goal, wall, &pairs);
    assert!(grid.enclosed_target_is_dead(board, goal));
    assert!(grid.attack_encloses(
        board,
        goal,
        grid.current_walls(board)[0],
        &mut CachedTargetChain::default(),
    ));
}

#[test]
fn later_rounds_cannot_borrow_an_earlier_connection() {
    let (grid, board, goal) = corner([".X..", ".X..", "X.TX", ".X.."]);
    let empty = grid.on_board & !board.occupied();
    let wall = grid.external_stones(board, empty, Side::Attack);
    let area = grid.connected(goal, grid.region & !wall);
    let (first, links) = grid.reserve_wall_connections(board, empty, area, wall);
    assert_eq!(first, 1 << 12);
    let connected = grid.connected(goal, area & !first);
    // bc can connect either ac or ba–bb, but not both.
    let (_, reused) = grid.reserve_wall_connections(board, empty, connected, wall | first);
    assert_eq!(reused & links, 1 << 13);
    assert_eq!(
        grid.reserve_wall_connections(board, empty & !links, connected, wall | first),
        (0, 0),
    );
    let (extended, reachable) = grid.extend_closed_wall(board, empty, wall, area, goal);
    assert_eq!(extended, wall | first);
    // The remaining intruders are potential vacancies, not extra wall.
    // Even with these vacancies the eye bound suffices for a kill.
    assert_eq!(reachable & board.stones(Side::Attack), (1 << 1) | (1 << 7));
    assert!(grid.enclosed_target_is_dead(board, goal));
    check_without_enclosure(&grid, board, goal);
}

#[test]
fn two_chains_can_connect_through_the_same_predecessor() {
    let (grid, board, goal) = corner(["..X.", "TO.O", "X.X.", "...."]);
    let target = grid.connected(goal, board.stones(Side::Defense));
    let empty = grid.on_board & !board.occupied();
    let wall = grid.external_stones(board, empty, Side::Attack);
    let area = grid.connected(target, grid.region & !wall);
    let (a, links) = grid.reserve_wall_connections(board, empty, area, wall);
    let next = grid.connected(target, area & !a);
    let (b, more) = grid.reserve_wall_connections(board, empty & !links, next, wall | a);
    // cc connects directly. Both ca and ac depend on cc, through
    // different pairs. One exchange alone need not settle the shape.
    assert_eq!(a, 1 << 14);
    assert_eq!(b, (1 << 2) | (1 << 12));
    let ca = (1 << 3) | (1 << 8);
    let ac = (1 << 13) | (1 << 18);
    assert_eq!(more, ca | ac);
    check_pairs(&grid, board, goal, a | b, &[links, ca, ac]);
    assert!(grid.enclosed_target_is_dead(board, goal));
}

#[test]
fn two_chains_cannot_reserve_the_same_connection_points() {
    let links = (1 << 6) | (1 << 9);
    let mut grid = Grid::new(4, 4, links | (1 << 11) | (1 << 14)).unwrap();
    let wall = (1 << 2) | (1 << 8);
    let attackers = (1 << 5) | (1 << 10);
    let board = Board([wall | attackers, (1 << 1) | (1 << 4)]);
    grid.anchor_walls(board, 1 << 1);
    let empty = grid.on_board & !board.occupied();
    assert_eq!(grid.external_stones(board, empty, Side::Attack), wall);
    for attacker in points(attackers) {
        assert_eq!(
            grid.adjacent(1 << attacker) & empty & grid.adjacent(wall),
            links
        );
    }
    let (protected, reserved) = grid.reserve_wall_connections(board, empty, grid.on_board, wall);
    assert_eq!(protected.count_ones(), 1);
    assert_eq!(reserved, links);
}

#[test]
fn an_actual_wall_connection_can_cut_off_both_reserved_points() {
    let width = 6;
    let links = (1 << 3) | (1 << 9);
    let connections = links | (1 << 15);
    let protected = (1 << 2) | (1 << 8) | (1 << 14);
    let lower_liberties = 1 << 18;
    let target =
        (1 << 0) | (1 << 1) | (1 << 6) | (1 << 7) | (1 << 12) | (1 << 13) | (1 << 19) | (1 << 20);
    let wall = (1 << 4)
        | (1 << 10)
        | (1 << 16)
        | (1 << 21)
        | (1 << 24)
        | (1 << 25)
        | (1 << 26)
        | (1 << 27)
        | (1 << 28);
    let board = Board([wall | protected, target]);
    let goals = 1 << 13;
    let mut grid = Grid::new(width, width, connections | protected | lower_liberties).unwrap();
    grid.validate(board, goals).unwrap();
    grid.anchor_walls(board, goals);
    let empty = grid.on_board & !board.occupied();
    let reachable = grid.connected(target, grid.region & !wall);
    assert_eq!(
        grid.reserve_wall_connections(board, empty, reachable, wall),
        (protected, links)
    );
    let after_split = grid.connected(target, grid.region & !(wall | protected));
    assert_eq!(reachable & !protected & !after_split, connections);
    assert!(grid.enclosed_target_is_dead(board, goals));
}

#[test]
fn two_wall_connections_prevent_using_the_attacker_to_make_an_eye() {
    let (mut wall, mut region) = (0, 0);
    for y in 1..=6 {
        for x in 1..=6 {
            let point = 1 << (y * 8 + x);
            if x == 1 || x == 6 || y == 1 || y == 6 || (x, y) == (2, 2) {
                wall |= point;
            } else {
                region |= point;
            }
        }
    }
    let attacker = 1 << (3 * 8 + 3);
    let link = 1 << (2 * 8 + 3);
    let bridges = link | (1 << (3 * 8 + 2));
    let eye = 1 << (4 * 8 + 4);
    let target = region & !(attacker | bridges | eye);
    let goals = 1 << (3 * 8 + 5);
    let board = Board([wall | attacker, target]);
    let mut grid = Grid::new(8, 8, region).unwrap();
    grid.validate(board, goals).unwrap();
    grid.anchor_walls(board, goals);
    let empty = grid.on_board & !board.occupied();
    assert_eq!(grid.external_stones(board, empty, Side::Attack), wall);
    assert_eq!(
        grid.reserve_wall_connections(board, empty, grid.on_board, wall),
        (attacker, bridges)
    );
    assert!(grid.enclosed_target_is_dead(board, goals));

    let with_only_one_link = Board([wall | attacker, target | link]);
    assert!(!grid.enclosed_target_is_dead(with_only_one_link, goals));
    let config = Config {
        board: with_only_one_link,
        turn: Side::Defense,
        ban: None,
        goals,
    };
    let mut search = Search::new(grid, 10_000, ProofMode::OnDemand);
    assert_eq!(
        search.solve(config, OutputMode::Value).unwrap().value,
        Value::Alive
    );
}

#[test]
fn a_straight_or_bent_three_point_eye_with_an_attacking_center_is_dead() {
    let center = 1 << 31;
    let first_endpoint = 1 << 30;
    for last_endpoint in [1 << 32, 1 << 40] {
        let eye = center | first_endpoint | last_endpoint;
        for intruders in [center, center | first_endpoint] {
            let (grid, config) = target_with_eye(9, eye, intruders);
            assert!(grid.enclosed_target_is_dead(config.board, config.goals));
            assert_defense_cannot_live(&grid, config);
            let mut ctx = BoardContext::new(grid, 100);
            for turn in [Side::Attack, Side::Defense] {
                assert_eq!(
                    ctx.terminal(Config { turn, ..config }, true),
                    Ok(Some(Side::Attack))
                );
            }
        }
    }
}

#[test]
fn an_open_three_point_eye_center_can_be_split_into_two_eyes() {
    let first_endpoint = 1 << 30;
    for last_endpoint in [1 << 32, 1 << 40] {
        let eye = first_endpoint | (1 << 31) | last_endpoint;
        for intruders in [0, first_endpoint, first_endpoint | last_endpoint] {
            let (grid, config) = target_with_eye(9, eye, intruders);
            assert!(!grid.enclosed_target_is_dead(config.board, config.goals));
            let split = grid.place(config.board, Side::Defense, 31).unwrap();
            let mut ctx = BoardContext::new(grid, 100);
            assert_eq!(
                ctx.evaluate_board_life(split, config.goals),
                Ok(Some(Side::Defense))
            );
        }
    }
}

#[test]
fn an_empty_square_requires_unanswered_defensive_moves_to_make_two_eyes() {
    let eye = (1 << 33) | (1 << 34) | (1 << 43) | (1 << 44);
    let (grid, config) = target_with_eye(10, eye, 0);
    assert!(grid.enclosed_target_is_dead(config.board, config.goals));
    let first = grid.place(config.board, Side::Defense, 33).unwrap();
    let two_eyes = grid.place(first, Side::Defense, 44).unwrap();
    let reply = grid.place(first, Side::Attack, 44).unwrap();
    assert!(grid.enclosed_target_is_dead(reply, config.goals));
    let mut ctx = BoardContext::new(grid, 100);
    assert_eq!(
        ctx.evaluate_board_life(two_eyes, config.goals),
        Ok(Some(Side::Defense))
    );
    for turn in [Side::Attack, Side::Defense] {
        assert_eq!(
            ctx.terminal(Config { turn, ..config }, true),
            Ok(Some(Side::Attack))
        );
    }
}

#[test]
fn an_inner_eye_makes_one_exterior_liberty_candidate_significant() {
    let outside = (1 << 20) | (1 << 21) | (1 << 30);
    let goal = 1 << 29;
    for inner_eye in [0, 1 << 41] {
        let (_, mut config) = target_with_eye(9, inner_eye, 0);
        config.board.0[Side::Defense as usize] &= !outside;
        config.goals = goal;
        let mut grid = Grid::new(9, 8, outside | inner_eye).unwrap();
        grid.validate(config.board, goal).unwrap();
        grid.anchor_walls(config.board, goal);
        assert_eq!(
            grid.enclosed_target_is_dead(config.board, goal),
            inner_eye == 0
        );
    }

    let outside = outside | (1 << 41) | (1 << 42);
    let (_, mut config) = target_with_eye(9, 0, 0);
    config.board.0[Side::Defense as usize] &= !outside;
    let mut grid = Grid::new(9, 8, outside).unwrap();
    grid.validate(config.board, goal).unwrap();
    grid.anchor_walls(config.board, goal);
    assert!(!grid.enclosed_target_is_dead(config.board, goal));
}

#[test]
fn a_path_leaving_the_move_region_is_not_an_enclosed_room() {
    // T . . .    Only the first empty point touches the target.
    // A A A A    Walls may lie outside the move region.
    let target = 1;
    let wall = 0xf0;
    let board = Board([wall, target]);
    let room = 0b1110;
    for region in 0..=room {
        // The empty third row anchors the wall even when the first row is fully playable.
        let mut grid = Grid::new(4, 3, region).unwrap();
        grid.anchor_walls(board, target);
        assert_eq!(grid.enclosed_target_is_dead(board, target), region == room);
    }
}

#[test]
fn room_geometry_matches_removing_each_candidate() {
    let grid = Grid::new(3, 3, 0x1ff).unwrap();
    for room in 1..=grid.on_board {
        let wall_neighbors = grid.adjacent(grid.on_board & !room);
        let mut defenders = room;
        loop {
            let expected = points(room & !(wall_neighbors | defenders)).filter(|&p| {
                let neighbors = grid.edges[p];
                let filled = grid.block(neighbors.trailing_zeros() as usize, room & !(1 << p));
                neighbors & !filled == 0
            });
            assert!(grid
                .room_eye_candidates(room, wall_neighbors, defenders)
                .eq(expected));
            if defenders == 0 {
                break;
            }
            defenders = (defenders - 1) & room;
        }
    }
}

#[test]
fn a_point_needed_to_join_its_own_boundary_is_a_false_eye() {
    let target = (1 << 0) | (1 << 1) | (1 << 2) | (1 << 5) | (1 << 6) | (1 << 10);
    let room = (1 << 4) | (1 << 8) | (1 << 9) | (1 << 13);
    let wall = (1 << 3) | (1 << 7) | (1 << 11) | (1 << 12) | (1 << 14) | (1 << 15);
    let grid = Grid::new(4, 4, room).unwrap();
    let wall_neighbors = grid.adjacent(wall);
    assert_eq!(
        grid.room_eye_candidates(target | room, wall_neighbors, target)
            .collect::<Vec<_>>(),
        [4]
    );
    assert!(!grid.room_can_fit_two_eyes(target | room, wall_neighbors, target));
}

#[test]
fn an_enclosed_target_with_one_eye_candidate_dies_without_wall_facing_liberties() {
    let target = (1 << 0) | (1 << 1) | (1 << 2) | (1 << 6) | (1 << 7) | (1 << 12);
    let detached = (1 << 10) | (1 << 16);
    let wall =
        (1 << 3) | (1 << 8) | (1 << 13) | (1 << 15) | (1 << 17) | (1 << 18) | (1 << 21) | (1 << 22);
    let liberties = (1 << 5) | (1 << 11);
    let room = liberties | detached;
    let goals = 1 << 12;
    let board = Board([wall, target | detached]);
    let mut grid = Grid::new(5, 5, room).unwrap();
    grid.validate(board, goals).unwrap();
    grid.anchor_walls(board, goals);
    let empty = grid.on_board & !board.occupied();
    let wall_neighbors = grid.adjacent(grid.external_stones(board, empty, Side::Attack));
    assert_eq!(liberties & wall_neighbors, 0);
    assert_eq!(
        grid.room_eye_candidates(target | room, wall_neighbors, target | detached)
            .collect::<Vec<_>>(),
        [5]
    );
    assert!(grid.enclosed_target_is_dead(board, goals));
}

#[test]
fn a_corner_square_needs_no_direct_adjacency_but_excludes_a_detached_defender() {
    let pocket = (1 << 0) | (1 << 1) | (1 << 7) | (1 << 8);
    let dame = 1 << (4 * 7 + 4);
    let goal = 1 << (3 * 7 + 4);
    let (mut wall, mut target) = (0, 0);
    for y in 0..=5 {
        for x in 0..=5 {
            let point = 1 << (y * 7 + x);
            if x == 5 || y == 5 {
                wall |= point;
            } else if point & (pocket | dame) == 0 {
                target |= point;
            }
        }
    }

    for outside_liberties in [0, dame] {
        let target = target | (dame & !outside_liberties);
        for corner_stone in [0, 1] {
            let board = Board([wall, target | corner_stone]);
            let mut grid = Grid::new(7, 7, pocket | outside_liberties).unwrap();
            grid.validate(board, goal).unwrap();
            grid.anchor_walls(board, goal);
            assert_eq!(grid.enclosed_target_is_dead(board, goal), corner_stone == 0);
            if corner_stone != 0 {
                let mut search = Search::new(grid, 10_000, ProofMode::OnDemand);
                let config = Config {
                    board,
                    turn: Side::Defense,
                    ban: None,
                    goals: goal,
                };
                assert_eq!(
                    search.solve(config, OutputMode::Value).unwrap().value,
                    Value::Alive
                );
            }
        }
    }
}

#[test]
fn a_free_enclosing_move_can_replace_only_internal_siblings() {
    use crate::solver::spec_engine::Move;

    // A three-point eye with one outside liberty. Occupying its
    // center kills by enclosure, without capturing the target yet.
    let (grid, defense) = target_with_eye(10, 0b111 << 33, 0);
    for (root, ban) in [(false, None), (true, None), (false, Some(34))] {
        let attack = Config {
            turn: Side::Attack,
            ban,
            ..defense
        };
        let mut ctx = BoardContext::new(grid.clone(), 10_000);
        let mut graph = BoardBuilder::new(
            &mut ctx,
            if root { attack } else { defense },
            RootGoal::AllMoves,
        )
        .unwrap();
        let id = graph
            .register_position(attack, &mut ctx.metrics.board_layouts)
            .unwrap() as usize;
        let before = graph.layout_count();
        graph.expand(&mut ctx, id).unwrap();
        let edges = &graph.edges[graph.nodes[id].edges()];
        assert!(edges.iter().any(|edge| edge.movement() == Move::Play(34)));
        if !root && ban.is_none() {
            assert_eq!(edges.len(), 1);
            assert_eq!(graph.layout_count(), before + 1);
            let child = edges[0].child() as usize;
            assert_eq!(graph.config(child).goals, attack.goals);
            assert_eq!(graph.known_terminal(child), Some(Some(Side::Attack)));
        } else {
            assert!(edges.iter().any(|edge| edge.movement() == Move::Pass));
        }
    }
}

#[test]
fn a_four_point_t_with_an_attacking_center_and_two_empty_arms_is_dead() {
    let center = 1 << 34;
    let eye = (1 << 33) | center | (1 << 35) | (1 << 44);
    for intruders in [center, center | (1 << 44)] {
        let (grid, config) = target_with_eye(10, eye, intruders);
        assert!(grid.enclosed_target_is_dead(config.board, config.goals));
        let next = grid.place(config.board, Side::Defense, 33).unwrap();
        assert!(grid.enclosed_target_is_dead(next, config.goals));
    }
}

#[test]
fn only_the_middle_pair_kills_a_four_point_path_for_either_turn() {
    // Straight, L and zigzag, listed in path order.
    for path in [[33, 34, 35, 36], [33, 34, 35, 45], [33, 34, 44, 45]] {
        let eye = path.iter().fold(0u128, |mask, &p| mask | (1 << p));
        for i in 0..4 {
            for j in i + 1..4 {
                let pair = (1 << path[i]) | (1 << path[j]);
                let (grid, config) = target_with_eye(10, eye, pair);
                // With attackers at both ends, either attack can be
                // answered at the other middle point, splitting the room.
                let terminal = match (i, j) {
                    (1, 2) => Some(Side::Attack),
                    (0, 3) => Some(Side::Defense),
                    _ => None,
                };
                assert_eq!(
                    grid.enclosed_target_is_dead(config.board, config.goals),
                    terminal == Some(Side::Attack)
                );
                let mut ctx = BoardContext::new(grid, 100);
                for turn in [Side::Attack, Side::Defense] {
                    assert_eq!(
                        ctx.terminal(Config { turn, ..config }, true),
                        Ok(terminal),
                        "path={path:?}, pair=({i}, {j}), turn={turn:?}"
                    );
                }
            }
        }
    }
}

#[test]
fn separated_attackers_in_a_bent_four_can_lead_to_ko() {
    // Top left, with the rest of the board occupied by the target:
    // . A . D
    // A D D D
    // D D D D
    let eye = (1 << 0) | (1 << 1) | (1 << 2) | (1 << 4);
    let attackers = (1 << 1) | (1 << 4);
    let mut grid = Grid::new(4, 3, eye).unwrap();
    let board = Board([attackers, grid.on_board & !eye]);
    let goals = 1 << 5;
    grid.validate(board, goals).unwrap();
    grid.anchor_walls(board, goals);
    assert!(!grid.enclosed_target_is_dead(board, goals));
    let config = Config {
        board,
        goals,
        turn: Side::Defense,
        ban: None,
    };
    let mut search = Search::new(grid, 10_000, ProofMode::OnDemand);
    assert!(matches!(
        search.solve(config, OutputMode::Value).unwrap().value,
        Value::Ko(_)
    ));
}

#[test]
fn a_bulky_five_and_a_rectangle_require_the_correct_attackers() {
    let square = (1 << 33) | (1 << 34) | (1 << 43) | (1 << 44);
    let five = square | (1 << 35);
    let six = five | (1 << 45);
    for (eye, vital, other) in [
        (five, 1 << 34, 1 << 33),
        (six, (1 << 34) | (1 << 44), (1 << 33) | (1 << 43)),
    ] {
        for (intruders, dead) in [(vital, true), (other, false), (0, false)] {
            let (grid, c) = target_with_eye(10, eye, intruders);
            assert_eq!(grid.enclosed_target_is_dead(c.board, c.goals), dead);
        }
    }
}

#[test]
fn diagonal_attackers_in_a_square_and_an_attacked_straight_four_can_live() {
    let square = (1 << 33) | (1 << 34) | (1 << 43) | (1 << 44);
    let straight = (1 << 33) | (1 << 34) | (1 << 35) | (1 << 36);
    for (eye, intruders, first, second) in [
        (square, (1 << 33) | (1 << 44), 34, 43),
        (straight, 1 << 34, 35, 33),
    ] {
        let (grid, config) = target_with_eye(10, eye, intruders);
        assert!(!grid.enclosed_target_is_dead(config.board, config.goals));
        let first = grid.place(config.board, Side::Defense, first).unwrap();
        let reply = grid.place(first, Side::Attack, 22).unwrap();
        let two_eyes = grid.place(reply, Side::Defense, second).unwrap();
        let mut ctx = BoardContext::new(grid, 100);
        assert_eq!(
            ctx.evaluate_board_life(two_eyes, config.goals),
            Ok(Some(Side::Defense))
        );
    }
}

fn corner_false_eye() -> Config {
    Config {
        board: Board([
            (1 << 2) | (1 << 5) | (1 << 6) | (1 << 10) | (1 << 12) | (1 << 13),
            (1 << 1) | (1 << 4) | (1 << 8),
        ]),
        turn: Side::Defense,
        ban: None,
        goals: 1 << 4,
    }
}

#[test]
fn a_corner_false_eye_and_a_dame_are_board_death() {
    let config = corner_false_eye();
    let mut grid = Grid::new(4, 4, 1 | (1 << 1) | (1 << 9)).unwrap();
    grid.validate(config.board, config.goals).unwrap();
    grid.anchor_walls(config.board, config.goals);
    assert!(grid.enclosed_target_is_dead(config.board, config.goals));

    let captured_rim = grid.place(config.board, Side::Attack, 0).unwrap();
    assert!(grid.enclosed_target_is_dead(captured_rim, config.goals));

    for turn in [Side::Attack, Side::Defense] {
        let config = Config { turn, ..config };
        let mut ctx = BoardContext::new(grid.clone(), 100);
        let mut graph = BoardBuilder::new(&mut ctx, config, RootGoal::BestValue).unwrap();
        graph.expand(&mut ctx, 0).unwrap();
        assert_eq!(graph.nodes[0].terminal(), Some(Side::Attack));
        assert!(graph.nodes[0].edges().is_empty());
    }
    assert_defense_cannot_live(&grid, config);
}

#[test]
fn a_corner_false_eye_can_be_repaired_by_connecting_around_it() {
    let mut config = corner_false_eye();
    config.board.0[Side::Attack as usize] &= !(1 << 5);
    let mut grid = Grid::new(4, 4, 1 | (1 << 1) | (1 << 5) | (1 << 9)).unwrap();
    grid.anchor_walls(config.board, config.goals);
    let target = grid.block(4, config.board.stones(Side::Defense));
    let empty = grid.on_board & !config.board.occupied();
    let wall = grid.external_stones(config.board, empty, Side::Attack);
    let room = grid.connected(target, grid.region & !wall) & !target;
    assert_eq!(
        grid.room_eye_candidates(
            target | room,
            grid.adjacent(wall),
            config.board.stones(Side::Defense)
        )
        .collect::<Vec<_>>(),
        [0]
    );
    assert!(grid.enclosed_target_is_dead(config.board, config.goals));
}

#[test]
fn an_outside_defender_reachable_through_the_false_eye_can_live() {
    let mut config = corner_false_eye();
    config.board.0[Side::Attack as usize] &= !(1 << 2);
    let mut grid = Grid::new(4, 4, 1 | (1 << 1) | (1 << 9)).unwrap();
    grid.anchor_walls(config.board, config.goals);
    assert!(!grid.enclosed_target_is_dead(config.board, config.goals));
}

#[test]
fn an_eye_beyond_the_current_liberties_is_still_possible() {
    let mut wall = 0;
    let mut region = 0;
    for y in 1..=5 {
        for x in 1..=5 {
            let point = 1 << (y * 7 + x);
            if x == 1 || x == 5 || y == 1 || y == 5 {
                wall |= point;
            } else {
                region |= point;
            }
        }
    }
    let target = 1 << 16;
    let board = Board([wall, target]);
    let mut grid = Grid::new(7, 7, region).unwrap();
    grid.anchor_walls(board, target);
    assert_eq!(grid.adjacent(target) & (1 << 24), 0);
    assert_eq!(
        grid.room_eye_candidates(region, grid.adjacent(wall), target)
            .collect::<Vec<_>>(),
        [24]
    );
    assert!(grid.enclosed_target_is_dead(board, target));
}

#[test]
fn two_adjacent_liberty_candidates_inside_a_permanent_wall_are_dead() {
    let mut wall = 0;
    let mut region = 0;
    let mut target = 0;
    for y in 1..=6 {
        for x in 1..=5 {
            let point = 1 << (y * 8 + x);
            if x == 1 || x == 5 || y == 1 || y == 6 {
                wall |= point;
            } else {
                region |= point;
                if ![(3, 2), (4, 2), (3, 3), (3, 4)].contains(&(x, y)) {
                    target |= point;
                }
            }
        }
    }
    let goals = 1 << (3 * 8 + 2);
    let board = Board([wall, target]);
    let mut grid = Grid::new(8, 8, region).unwrap();
    grid.validate(board, goals).unwrap();
    grid.anchor_walls(board, goals);
    let candidates = region & !(target | grid.adjacent(wall));
    assert_eq!(candidates, (1 << (3 * 8 + 3)) | (1 << (4 * 8 + 3)));
    // Each candidate can form one eye on its own.
    for point in points(candidates) {
        let filled = grid.connected(target, region & !(1 << point));
        assert_eq!(grid.edges[point] & !filled, 0);
    }
    for intruders in [0, 1 << (3 * 8 + 3), candidates] {
        let board = Board([wall | intruders, target]);
        grid.validate(board, goals).unwrap();
        assert!(grid.enclosed_target_is_dead(board, goals));
        assert_defense_cannot_live(
            &grid,
            Config {
                board,
                turn: Side::Defense,
                ban: None,
                goals,
            },
        );
    }

    // These unattached stones lie in disconnected areas even if their
    // liberties are in the move domain and they are not external stones.
    let remote_attack = 1 << 63;
    let remote_defense = 1 << 7;
    let remote_liberties = (1 << 6) | (1 << 15) | (1 << 55) | (1 << 62);
    let extra = Board([wall | remote_attack, target | remote_defense]);
    let mut grid = Grid::new(8, 8, region | remote_liberties).unwrap();
    grid.validate(extra, goals).unwrap();
    grid.anchor_walls(extra, goals);
    assert_eq!(grid.walls[Side::Attack as usize].stones, wall);
    assert_eq!(grid.walls[Side::Defense as usize].stones, 0);
    assert!(grid.enclosed_target_is_dead(extra, goals));
}

#[test]
fn adjacent_shared_liberties_can_be_seki_against_removable_stones() {
    let board = Board([0x1f, 0xff80]);
    let goals = 1 << 9;
    let mut grid = Grid::new(4, 4, 0x60).unwrap();
    grid.validate(board, goals).unwrap();
    grid.anchor_walls(board, goals);
    assert!(!grid.enclosed_target_is_dead(board, goals));
    let config = Config {
        board,
        turn: Side::Attack,
        ban: None,
        goals,
    };
    let mut search = Search::new(grid, 10_000, ProofMode::OnDemand);
    assert_eq!(
        search.solve(config, OutputMode::Value).unwrap().value,
        Value::Alive
    );
}

#[test]
fn the_enclosure_is_a_board_terminal_for_either_turn_and_ko_ban() {
    let config = surrounded_target();
    let mut grid = Grid::new(8, 7, (1 << 18) | (1 << 27) | (1 << 28)).unwrap();
    grid.anchor_walls(config.board, config.goals);
    for turn in [Side::Attack, Side::Defense] {
        for ban in [None, Some(18), Some(27)] {
            let config = Config {
                turn,
                ban,
                ..config
            };
            let mut search = Search::new(grid.clone(), 100_000, ProofMode::OnDemand);
            assert_eq!(search.board.terminal(config, true), Ok(Some(Side::Attack)));
            let position = Position::root(config);
            let mut epoch = Epoch::default();
            epoch.push(position);
            assert!(matches!(
                search.inspect(position, &epoch),
                Ok(Inspection::Finish(Ending::Board(Value::Dead)))
            ));
            let mut graph =
                BoardBuilder::new(&mut search.board, config, RootGoal::BestValue).unwrap();
            graph.expand(&mut search.board, 0).unwrap();
            assert_eq!(graph.nodes[0].terminal(), Some(Side::Attack));
            assert!(graph.nodes[0].edges().is_empty());
        }
    }
    assert_defense_cannot_live(&grid, config);
}

#[test]
fn a_capturable_attacker_inside_the_eye_is_allowed() {
    let mut config = surrounded_target();
    config.board.0[Side::Attack as usize] |= 1 << 27;
    let mut grid = Grid::new(8, 7, (1 << 18) | (1 << 27) | (1 << 28)).unwrap();
    grid.validate(config.board, config.goals).unwrap();
    grid.anchor_walls(config.board, config.goals);
    assert!(grid.enclosed_target_is_dead(config.board, config.goals));
    assert_defense_cannot_live(&grid, config);
}

#[test]
fn a_detached_defender_in_dame_can_be_counted_unless_it_opens_an_escape() {
    let mut board = Board([0, 0]);
    for (point, stone) in ["......", ".BBBB.", ".B.WB.", ".BWBB.", ".BBBB.", "......"]
        .into_iter()
        .flat_map(str::bytes)
        .enumerate()
    {
        match stone {
            b'B' => board.0[0] |= 1 << point,
            b'W' => board.0[1] |= 1 << point,
            _ => {}
        }
    }
    let goal = 1 << 20;
    let bridge = 14;
    let region = goal | (1 << bridge) | (1 << 15);
    for escape in [false, true] {
        let mut board = board;
        if escape {
            board.0[0] &= !(1 << 16);
        }
        let mut grid = Grid::new(6, 6, region).unwrap();
        grid.validate(board, goal).unwrap();
        grid.anchor_walls(board, goal);
        assert_eq!(grid.enclosed_target_is_dead(board, goal), !escape);
        if escape {
            let joined = grid.place(board, Side::Defense, bridge).unwrap();
            let mut ctx = BoardContext::new(grid, 100);
            assert_eq!(
                ctx.evaluate_board_life(joined, goal),
                Ok(Some(Side::Defense))
            );
        } else {
            let filled = grid.place(board, Side::Attack, bridge).unwrap();
            assert_eq!(filled.stones(Side::Defense), 0);
        }
    }
}

#[test]
fn a_remote_capturable_attacker_does_not_block_the_inner_shape_check() {
    let mut config = surrounded_target();
    let corner = 1 | (1 << 1) | (1 << 8);
    let mut grid = Grid::new(8, 7, corner | (1 << 18) | (1 << 27) | (1 << 28)).unwrap();
    grid.anchor_walls(config.board, config.goals);
    assert!(grid.enclosed_target_is_dead(config.board, config.goals));

    config.board.0[Side::Attack as usize] |= 1;
    grid.validate(config.board, config.goals).unwrap();
    grid.anchor_walls(config.board, config.goals);
    assert!(grid.enclosed_target_is_dead(config.board, config.goals));
}

#[test]
fn extending_the_wall_separates_a_removable_attacker_from_the_inner_eye() {
    // . A . D A - -    + closes the gap. A dash is outside the move area.
    // D D D D A - .    The three-point pocket is separate from the gap.
    // D D D . + . A    The rightmost A remains removable after closure.
    let goals = 1 << 3;
    let target = goals | (0b1111 << 7) | (0b111 << 14);
    let remote = 1 << 20;
    let board = Board([(1 << 1) | (1 << 4) | (1 << 11) | remote, target]);
    let mut grid = Grid::new(7, 3, 0b111 | (1 << 13) | (0b1111 << 17)).unwrap();
    grid.validate(board, goals).unwrap();
    grid.anchor_walls(board, goals);
    assert!(!grid.enclosed_target_is_dead(board, goals));
    let closed = grid.place(board, Side::Attack, 18).unwrap();
    let empty = grid.on_board & !closed.occupied();
    let wall = grid.external_stones(closed, empty, Side::Attack);
    assert_ne!(wall & (1 << 18), 0);
    assert_eq!(wall & remote, 0);
    assert!(grid.enclosed_target_is_dead(closed, goals));
    let mut without_remote = closed;
    without_remote.0[Side::Attack as usize] &= !remote;
    assert!(grid.enclosed_target_is_dead(without_remote, goals));
}

#[test]
fn an_enclosed_attacker_need_not_share_a_liberty_with_the_target() {
    // . A D . D    The only target liberty is at 3. The removable
    // A A D D D    attackers touch the target but breathe only at 0.
    // D D D D D
    let corner = (1 << 1) | (1 << 5) | (1 << 6);
    let grid = Grid::new(5, 3, corner | 1 | (1 << 3)).unwrap();
    let target = grid.on_board & !grid.region;
    let board = Board([corner, target]);
    grid.validate(board, 1 << 2).unwrap();
    assert_eq!(grid.adjacent(target) & !board.occupied(), 1 << 3);
    assert!(!grid.enclosed_target_is_dead(board, 1 << 2));
}

#[test]
fn an_empty_region_reaching_an_outside_point_is_excluded() {
    let mut config = surrounded_target();
    config.board.0[Side::Attack as usize] &= !(1 << 17);
    let mut grid = Grid::new(8, 7, (1 << 18) | (1 << 27) | (1 << 28)).unwrap();
    grid.anchor_walls(config.board, config.goals);
    assert!(!grid.enclosed_target_is_dead(config.board, config.goals));
}

#[test]
fn adjacent_exterior_liberty_candidates_can_be_filled_without_an_inner_eye() {
    let mut config = surrounded_target();
    config.board.0[Side::Defense as usize] &= !(1 << 26);
    let mut grid = Grid::new(8, 7, (1 << 18) | (1 << 26) | (1 << 27) | (1 << 28)).unwrap();
    grid.anchor_walls(config.board, config.goals);
    assert!(grid.enclosed_target_is_dead(config.board, config.goals));
    assert_defense_cannot_live(&grid, config);
}

#[test]
fn a_capturable_attacker_can_open_an_escape_despite_the_dame() {
    let mut grid = Grid::new(4, 4, (1 << 0) | (1 << 1) | (1 << 8)).unwrap();
    let config = Config {
        board: Board([(1 << 0) | (1 << 5) | (1 << 9) | (1 << 12), 1 << 4]),
        turn: Side::Defense,
        ban: None,
        goals: 1 << 4,
    };
    grid.anchor_walls(config.board, config.goals);
    assert!(!grid.enclosed_target_is_dead(config.board, config.goals));
    let mut search = Search::new(grid, 100_000, ProofMode::OnDemand);
    let value = search.dfpn_value(Position::root(config), &mut Epoch::default());
    assert_eq!(value, Ok(Value::Alive));
}

#[test]
fn sealed_room_checks_future_vacancies_and_cut_points() {
    // Even after removing X at ca, leaving ca empty isolates da.
    // Leaving ae or af empty disconnects the white groups or cuts off ag.
    // Only aa remains after excluding defending stones.
    let (grid, board, goals) = corner([".OX.", "OOTX", "OXO.", "OXXX", ".OXX", ".TOX", ".XO."]);
    let wall = grid.current_walls(board)[0];
    let room = grid.block(0, grid.region & !wall);
    assert!(!grid.room_can_fit_two_eyes(room, grid.adjacent(wall), board.stones(Side::Defense)));
    assert!(grid.enclosed_target_is_dead(board, goals));

    // An interior attacker may disappear. A defender is excluded.
    let (grid, board, _) = corner(["TX.O", "OOOO"]);
    let wall = grid.current_walls(board)[0];
    let room = grid.block(0, grid.region & !wall);
    assert!(grid
        .room_eye_candidates(room, grid.adjacent(wall), board.stones(Side::Defense))
        .eq([1, 2]));
}

#[test]
fn shared_room_extends_the_wall_across_target_chains() {
    // The bridge at ba protects aa and bb with distinct spares ab and bc.
    // In the second room ac and bc connect ab-bb, then ba and da connect ca.
    for (index, (grid, board, goals)) in [
        corner(["X.XX", ".XTO", "T.OO"]),
        corner(["T.X.", "XXTO", "..OO"]),
    ]
    .into_iter()
    .enumerate()
    {
        let wall = grid.current_walls(board)[0];
        let empty = grid.on_board & !board.occupied();
        let room = grid.region & !wall;
        let inside = room & board.stones(Side::Attack);
        let (direct, _) = grid.reserve_wall_connections(board, empty, room, wall);
        assert_ne!(inside, direct);
        let (bridged, reserved) = grid.reserve_suicide_bridges(board, empty, room, wall);
        if index == 0 {
            assert_eq!(bridged, inside);
            assert_eq!(reserved.count_ones(), 3);
        } else {
            assert_eq!(bridged, 0);
            assert_ne!(direct, 0);
        }
        let (extended, reachable) = grid.extend_closed_wall(board, empty, wall, room, goals);
        assert_eq!(extended, wall | inside);
        assert_eq!(goals & !reachable, 0);
        assert!(grid.enclosed_target_is_dead(board, goals));
    }
}

#[test]
fn bent_four_counts_as_one_eye_with_or_without_a_ko_ban() {
    // Two separate target chains. At least one move outside the corner
    // remains. An unrelated second eye invalidates the joint conclusion.
    let (grid, board, goals) = corner(["XXX.T", ".OOOO", "OOOO.", "OO..T"]);
    assert!(goals.count_ones() > 1);
    assert!(!grid.enclosed_target_is_dead(board, goals));
    assert!(grid.corner_bent_four_dead(board, goals));
    for turn in [Side::Attack, Side::Defense] {
        for ban in [None, Some(3)] {
            let c = Config {
                board,
                turn,
                goals,
                ban,
            };
            let mut search = Search::new(grid.clone(), 10_000, ProofMode::Disabled);
            let p = Position::root(c);
            assert_eq!(search.dfpn_value(p, &mut Epoch::default()), Ok(Value::Dead));
            assert_eq!(search.board.metrics.generated_moves.get(), 0);
        }
    }
    let (grid, board, goals) = corner(["XXX.T", ".OOOO", "OO.OO", "OOOOO"]);
    assert!(!grid.corner_bent_four_dead(board, goals));
}

#[test]
fn joining_a_cut_off_rim_reduces_a_five_point_pocket_to_a_square() {
    // The top right target can join the lower target only through ca.
    // Replacing db with a defender opens a bypass and White can live.
    for (second, expected) in [("..TX", true), ("..OO", false)] {
        let (mut grid, board, goals) = corner(["...T", second, "OOOX"]);
        assert_eq!(grid.enclosed_target_is_dead(board, goals), expected);
        grid.bypass.pocket_links = true;
        assert!(!grid.enclosed_target_is_dead(board, goals));
        for turn in [Side::Defense, Side::Attack] {
            let c = Config {
                board,
                goals,
                turn,
                ban: None,
            };
            let mut search = Search::new(grid.clone(), 100_000, ProofMode::OnDemand);
            let value = search.solve(c, OutputMode::Value).unwrap().value;
            assert_eq!(
                value,
                if expected || turn == Side::Attack {
                    Value::Dead
                } else {
                    Value::Alive
                }
            );
        }
    }
}

fn check_without_enclosure(grid: &Grid, board: Board, goals: Bits) {
    let mut grid = grid.clone();
    grid.bypass.enclosure = true;
    for turn in [Side::Attack, Side::Defense] {
        let mut read = Search::new(grid.clone(), 1_000_000, ProofMode::OnDemand);
        let c = Config {
            board,
            goals,
            turn,
            ban: None,
        };
        assert_eq!(read.solve(c, OutputMode::Value).unwrap().value, Value::Dead);
    }
}

#[test]
fn separated_rooms_combine_atari_and_enclosure() {
    // Left: ca is the only liberty and extending there leaves only da.
    // The open space beyond da is too large for the one-eye bound.
    // Right: a lone target with one eye cannot qualify for trapped atari.
    for (grid, board, goals) in [
        corner(["TO.....XT.", "XXX....XXX", "XXX....XXX"]),
        corner(["T.XTO.....", "XXXXXX....", "XXXXXX...."]),
    ] {
        assert_eq!(goals.count_ones(), 2);
        let wall = grid.current_walls(board)[Side::Attack as usize];
        let first = grid.attack_room(
            grid.block(goals.trailing_zeros() as usize, board.stones(Side::Defense)),
            wall,
        );
        assert_eq!((first & goals).count_ones(), 1);
        assert!(grid.enclosed_target_is_dead(board, goals));
        check_without_enclosure(&grid, board, goals);
    }
}

#[test]
fn a_real_wall_must_separate_the_other_targets() {
    for (grid, board, goals) in [
        corner(["TO.....XT.O.O", "XXX....XOOOOO", "XXX....XXXXXX"]),
        corner(["TO......T.O.O", "XXX....OOOOOO", "XXX....XXXXXX"]),
    ] {
        assert!(!grid.enclosed_target_is_dead(board, goals));
        let mut ctx = BoardContext::new(grid, 1000);
        assert_eq!(
            ctx.evaluate_board_life(board, goals),
            Ok(Some(Side::Defense))
        );
    }
}

#[test]
fn playing_on_the_wall_can_split_a_joint_check() {
    let (grid, board, goals) = corner(["TO......T.", "XXX....XXX", "XXX....XXX"]);
    assert!(!grid.enclosed_target_is_dead(board, goals));
    let next = grid.place(board, Side::Attack, 7).unwrap();
    assert!(grid.enclosed_target_is_dead(next, goals));
    check_without_enclosure(&grid, next, goals);
}

#[test]
fn life_check_does_not_simulate_an_unrelated_capture() {
    // The right target can be captured. No such capture can open
    // either of the left target's two eyes through the real wall.
    let (grid, board, goals) = corner(["T.O.OXT.", "OOOOOXXX"]);
    let mut ctx = BoardContext::new(grid, 1);
    assert_eq!(
        ctx.evaluate_board_life(board, goals),
        Ok(Some(Side::Defense))
    );
    assert_eq!(ctx.metrics.attack_states, 1);
}

#[test]
fn a_single_local_chain_can_bound_its_room_outside_the_move_mask() {
    let (grid, board, goals) = corner(["T.XT."]);
    let mut grid = Grid::new(grid.width, 3, grid.region & !goals).unwrap();
    grid.anchor_walls(board, goals);
    assert!(grid.enclosed_target_is_dead(board, goals));
    check_without_enclosure(&grid, board, goals);
}

#[test]
fn local_eye_links_agree_with_a_full_flood() {
    // Include corners, sides, one-dimensional grids, longer detours,
    // and a neighborhood crossing the two words of the bitboard.
    for (width, height) in [(1, 5), (5, 1), (2, 2), (3, 3), (4, 4), (8, 16)] {
        let grid = Grid::new(width, height, 0).unwrap();
        for p in 0..width * height {
            let n = grid.edges[p];
            let bit = 1u128 << p;
            let mut variable = if width * height <= 16 {
                grid.on_board & !bit
            } else {
                (n | grid.adjacent(n)) & !bit
            };
            let mask = variable;
            loop {
                let room = bit | variable;
                let got = grid.room_eye_candidates(room, 0, variable).next().is_some();
                assert_eq!(
                    got,
                    grid.connects_around(p, n & n.wrapping_neg(), room),
                    "{width}x{height} point={p} room={room:x}"
                );
                if variable == 0 {
                    break;
                }
                variable = (variable - 1) & mask;
            }
        }
    }
}

#[test]
fn merged_targets_need_only_one_survival_check() {
    let (grid, board, goals) = corner(["T.T.", "XXXX"]);
    let joined = grid.place(board, Side::Defense, 1).unwrap();
    assert_eq!(goals.count_ones(), 2);
    let mut ctx = BoardContext::new(grid, 1);
    assert_eq!(ctx.evaluate_board_life(joined, goals), Ok(None));
    assert_eq!(ctx.metrics.attack_states, 1);
}
