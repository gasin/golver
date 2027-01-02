use super::*;

#[test]
fn defending_dame_is_excluded_for_marked_and_unmarked_chains() {
    let domain = 0x7fff << 5;
    let grid = Grid::new(5, 5, domain).unwrap();
    let wall = (1 << 5) | (1 << 6);
    let defenders = (0b11 << 7) | (0b11 << 12) | (0b1111 << 15) | (1 << 24);
    let ctx = BoardContext::new(grid, 100);
    let config = Config {
        board: Board([wall, defenders]),
        turn: Side::Defense,
        ban: None,
        goals: 1 << 7,
    };
    for goals in [1 << 7, 1 << 24, (1 << 7) | (1 << 24)] {
        let position = Config { goals, ..config };
        for ko in [false, true] {
            let moves: Vec<_> = ctx
                .generate_children_in(position, ko, domain)
                .map(|child| child.movement)
                .collect();
            assert!(moves.contains(&Move::Pass));
            for point in [10, 11] {
                let movement = Move::Play(point);
                assert!(!moves.contains(&movement));
                assert!(ctx
                    .generate_legal_children_in(position, ko, domain)
                    .any(|child| child.movement == movement));
            }
        }
    }
}

#[test]
fn defending_dame_on_an_unmarked_chain_remains_a_legal_first_or_trial_move() {
    // Only the lower right stone is marked. Points 10 and 11 touch
    // the upper attacking wall and the unmarked defending chain.
    let root = Config {
        board: Board([
            0b11 << 5,
            (0b11 << 7) | (0b11 << 12) | (0b1111 << 15) | (1 << 24),
        ]),
        turn: Side::Defense,
        goals: 1 << 24,
        ban: None,
    };
    let mut grid = Grid::new(5, 5, ((1 << 25) - 1) & !0b11).unwrap();
    grid.validate(root.board, root.goals).unwrap();
    grid.anchor_walls(root.board, root.goals);
    let attack = Config {
        turn: Side::Attack,
        ..root
    };
    for (initial, replay) in [(root, &[][..]), (attack, &[Move::Pass][..])] {
        let mut search = Search::new(grid.clone(), 1_000_000, ProofMode::OnDemand);
        let (_, legal, output) = search
            .continuation(initial, replay, Some(OutputMode::InitialValues))
            .unwrap();
        let values = output.unwrap().unwrap().initial.unwrap();
        assert_eq!(values.len(), legal.len());
        for q in [10, 11] {
            let m = Move::Play(q);
            assert!(legal.contains(&m));
            assert!(values.iter().any(|(point, _)| *point == m));
            let mut trial = Search::new(grid.clone(), 1_000_000, ProofMode::OnDemand);
            trial.continuation(root, &[m], None).unwrap();
        }
    }
}

#[test]
fn attack_tightens_shared_liberties_before_filling_its_own_eye() {
    // White to play after 16 moves. A7 fills the white chain's own eye.
    // C8 and A4 both put the black target in atari.
    let mut board = Board([0, 0]);
    let rows = [
        "WW.BWWW.", ".WBBWWW.", "WWBW....", "WBBW....", ".BW.....", "BBW.....", "WW......",
        "........",
    ];
    for (q, stone) in rows.into_iter().flat_map(str::bytes).enumerate() {
        match stone {
            b'W' => board.0[0] |= 1 << q,
            b'B' => board.0[1] |= 1 << q,
            _ => {}
        }
    }
    let c = Config {
        board,
        goals: 1 << 11,
        turn: Side::Attack,
        ban: None,
    };
    let mut grid = Grid::new(8, 8, 0x03030f070f3f).unwrap();
    grid.validate(board, c.goals).unwrap();
    grid.anchor_walls(board, c.goals);
    let search = Search::new(grid, 10_000, ProofMode::Disabled);
    let order = |q| {
        let mv = search
            .board
            .generate_children(c, true)
            .find(|m| m.movement == Move::Play(q))
            .unwrap();
        let child = search.board.generated_child(c, mv, None);
        search.candidate_order(c, &child, None, None)
    };
    assert!(order(2) < order(8));
    assert!(order(32) < order(8));
}

#[test]
fn an_isolated_defensive_atari_stays_ahead_of_pass_and_behind_other_plays() {
    let grid = Grid::new(3, 3, (1 << 9) - 1).unwrap();
    let search = Search::new(grid, 100, ProofMode::OnDemand);
    let config = Config {
        board: Board([(1 << 1) | (1 << 3) | (1 << 5), 1 << 8]),
        turn: Side::Defense,
        ban: None,
        goals: 1 << 8,
    };
    let order = |movement, reply| {
        let child = search
            .board
            .generate_children(config, true)
            .find(|child| child.movement == movement)
            .expect("the move is legal");
        let child = search.board.generated_child(config, child, None);
        search.candidate_order(config, &child, None, reply)
    };

    let atari = Move::Play(4);
    assert_eq!(order(atari, None), CandidateOrder::IsolatedAtari);
    assert_eq!(order(Move::Play(7), None), CandidateOrder::Ordinary);
    assert!(order(atari, None) < order(Move::Pass, None));
    assert_eq!(order(atari, Some(atari)), CandidateOrder::SiblingReply);
}

#[test]
fn a_three_stone_chain_with_one_liberty_is_ordered_after_pass() {
    let grid = Grid::new(4, 2, 0xff).unwrap();
    let mut search = Search::new(grid, 100, ProofMode::Disabled);
    let play = Move::Play(2);
    // Before the move, the upper row has the played side's stones at a
    // and b. The opposing stones below leave d as the only liberty.
    for (mover_stones, opponent_stones, large_atari) in [
        (0b0011, 0b0111_0000, true),
        (0b0010, 0b0111_0001, false),
        (0b0011, 0b0011_0000, false),
    ] {
        for turn in [Side::Attack, Side::Defense] {
            let board = if turn == Side::Attack {
                Board([mover_stones, opponent_stones])
            } else {
                Board([opponent_stones, mover_stones])
            };
            let config = Config {
                board,
                turn,
                ban: None,
                goals: 1 << board.stones(Side::Defense).trailing_zeros(),
            };
            let children = search.children(Position::root(config)).unwrap();
            let child = children
                .iter()
                .find(|child| child.movement == play)
                .unwrap();
            let pass = children
                .iter()
                .find(|child| child.movement == Move::Pass)
                .unwrap();
            assert_eq!(child.large_atari, large_atari);
            let pass_order = search.candidate_order(config, pass, Some(play), Some(play));
            let play_order = search.candidate_order(config, child, Some(play), Some(play));
            assert_eq!(play_order > pass_order, large_atari);
        }
    }
}

#[test]
fn captures_rank_between_hints_and_ordinary_moves() {
    let grid = Grid::new(4, 4, 0xffff).unwrap();
    let mut search = Search::new(grid, 100, ProofMode::Disabled);
    let capture = Move::Play(4);
    let hint = Move::Play(6);
    let ordinary = Move::Play(8);
    let atari = 1 | (1 << 15);
    for (turn, board, goals) in [
        (Side::Attack, Board([2, atari]), 1 << 15),
        (Side::Defense, Board([atari, 2]), 2),
    ] {
        let config = Config {
            board,
            turn,
            goals,
            ban: None,
        };
        let children = search.children(Position::root(config)).unwrap();
        let rank = |movement, reply| {
            let child = children
                .iter()
                .find(|child| child.movement == movement)
                .unwrap();
            search.candidate_order(config, child, Some(hint), reply)
        };
        let capture_rank = rank(capture, None);
        let hint_rank = rank(hint, None);
        let reply_rank = rank(ordinary, Some(ordinary));
        assert_eq!(capture_rank, CandidateOrder::Capture);
        assert_eq!(hint_rank, CandidateOrder::CachedHint);
        assert_eq!(reply_rank, CandidateOrder::SiblingReply);
        assert_eq!(rank(ordinary, None), CandidateOrder::Ordinary);
        assert_eq!(rank(capture, Some(capture)), CandidateOrder::SiblingReply);
        assert!(hint_rank < reply_rank && reply_rank < capture_rank);
        assert!(capture_rank < CandidateOrder::Ordinary);
    }
}

#[test]
fn defending_ko_captures_compete_with_ordinary_moves_even_when_isolated() {
    let grid = Grid::new(5, 5, (1 << 25) - 1).unwrap();
    let mut search = Search::new(grid, 100, ProofMode::Disabled);
    let attackers = (1 << 7) | (1 << 11) | (1 << 13) | (1 << 17);
    let goal = 1 << 24;
    let defenders = (1 << 2) | (1 << 6) | (1 << 8) | goal;
    let config = Config {
        board: Board([attackers, defenders]),
        goals: goal,
        turn: Side::Defense,
        ban: None,
    };
    search
        .board
        .grid
        .validate(config.board, config.goals)
        .unwrap();
    let children = search.children(Position::root(config)).unwrap();
    let capture = children
        .iter()
        .find(|child| child.movement == Move::Play(12))
        .unwrap();
    assert_eq!(capture.config.ban, Some(7));
    assert_eq!(
        search.candidate_order(config, capture, None, None),
        CandidateOrder::Ordinary,
    );
    let paid = Config {
        ban: Some(12),
        ..config
    };
    let m = Some(capture.movement);
    assert_eq!(
        search.candidate_order(paid, capture, None, m),
        CandidateOrder::Ordinary
    );
    assert_eq!(
        search.candidate_order(paid, capture, m, None),
        CandidateOrder::CachedHint
    );

    // Without the stone at 7, playing the same point makes an ordinary
    // isolated atari. The resulting stones are identical, but no ban applies.
    let open = Config {
        board: Board([attackers ^ (1 << 7), defenders]),
        ..config
    };
    let isolated = search
        .children(Position::root(open))
        .unwrap()
        .into_iter()
        .find(|child| child.movement == Move::Play(12))
        .unwrap();
    assert_eq!(isolated.config.board, capture.config.board);
    assert_eq!(isolated.config.ban, None);
    assert_eq!(
        search.candidate_order(open, &isolated, None, None),
        CandidateOrder::IsolatedAtari,
    );
}

#[test]
fn attacking_ko_capture_receives_only_the_ko_penalty() {
    let grid = Grid::new(5, 5, (1 << 25) - 1).unwrap();
    let mut search = Search::new(grid, 100, ProofMode::Disabled);
    let goal = 1 << 24;
    let config = Config {
        board: Board([
            (1 << 2) | (1 << 6) | (1 << 8),
            (1 << 7) | (1 << 11) | (1 << 13) | (1 << 17) | goal,
        ]),
        goals: goal,
        turn: Side::Attack,
        ban: None,
    };
    search.board.grid.validate(config.board, goal).unwrap();
    let children = search.children(Position::root(config)).unwrap();
    let mut candidates = [12, 20, 15, 0].map(|q| {
        let child = children
            .iter()
            .find(|child| child.movement == Move::Play(q))
            .unwrap();
        Child { ..*child }
    });
    assert_eq!(candidates[0].config.ban, Some(7));
    // The ko costs two places in the score. It stays before 15 on a tie.
    attack_order::prefer_supported_attacks(&search.board.grid, config, &mut candidates);
    assert_eq!(
        candidates.map(|c| c.movement),
        [20, 12, 15, 0].map(Move::Play)
    );
}

#[test]
fn attack_siblings_agree_with_separate_enclosure_checks() {
    // Cover partial move regions, including captures that expose new
    // exterior air. Test both a single goal and all defending stones.
    let mut exposed = false;
    let mut grew = false;
    for layout in 0..3u32.pow(9) {
        let mut cells = layout;
        let mut board = Board([0; 2]);
        for point in 0..9 {
            let stone = cells % 3;
            cells /= 3;
            if stone != 0 {
                board.0[stone as usize - 1] |= 1 << point;
            }
        }
        let defense = board.stones(Side::Defense);
        if defense == 0 {
            continue;
        }
        let region = (layout.wrapping_mul(1_664_525) ^ (layout >> 3)) as Bits & 511;
        let mut grid = Grid::new(3, 3, region).unwrap();
        let goal = defense & defense.wrapping_neg();
        if grid.validate(board, goal).is_err() {
            continue;
        }
        grid.anchor_walls(board, goal);
        let ctx = BoardContext::new(grid, 100);
        let walls = ctx.grid.current_walls(board);
        for goals in [goal, defense] {
            let c = Config {
                board,
                goals,
                turn: Side::Attack,
                ban: None,
            };
            for child in ctx.plays_with_walls(c, true, region, walls, true) {
                if child.movement == Move::Pass || child.config.goals == 0 {
                    continue;
                }
                let after = child.config.board;
                let new_wall = ctx.grid.current_walls(after)[Side::Attack as usize];
                exposed |= defense & !after.occupied() & !region != 0;
                grew |= new_wall != walls[Side::Attack as usize];
                let dead = ctx.grid.enclosed_target_is_dead(after, child.config.goals);
                assert_eq!(child.terminal, dead.then_some(Side::Attack));
            }
        }
    }
    assert!(exposed && grew);
}

#[test]
fn ko_shape_matches_replaying_the_capture_on_small_boards() {
    let mut ko_count = 0;
    for layout in 0..3u32.pow(9) {
        let mut position = layout;
        let mut board = Board([0; 2]);
        for q in 0..9 {
            let cell = position % 3;
            position /= 3;
            if cell != 0 {
                board.0[cell as usize - 1] |= 1 << q;
            }
        }
        let Some(goal) = points(board.stones(Side::Defense)).next() else {
            continue;
        };
        let domain = (layout.wrapping_mul(1_664_525) ^ (layout >> 3)) as Bits & 511;
        for region in [511, domain] {
            let grid = Grid::new(3, 3, region).unwrap();
            if grid.validate(board, 1 << goal).is_err() {
                continue;
            }
            let mut reference = BoardContext::new(grid.clone(), 100);
            let mut anchored = grid;
            anchored.anchor_walls(board, 1 << goal);
            let ctx = BoardContext::new(anchored, 100);
            for turn in [Side::Attack, Side::Defense] {
                let c = Config {
                    board,
                    turn,
                    ban: None,
                    goals: 1 << goal,
                };
                let expected: Vec<_> = reference.generate_children_in(c, true, region).collect();
                let observed: Vec<_> = ctx.generate_children_in(c, true, region).collect();
                assert_eq!(expected.len(), observed.len());
                for (child, original) in observed.into_iter().zip(expected) {
                    assert_eq!(child.movement, original.movement);
                    assert_eq!(child.config, original.config);
                    assert_eq!(child.irreversible, original.irreversible);
                    if let Some(winner) = child.terminal {
                        assert_eq!(reference.terminal(child.config, false), Ok(Some(winner)));
                    }
                    let captured =
                        board.stones(turn.other()) & !child.config.board.stones(turn.other());
                    let restored = points(captured).find(|&r| {
                        reference.grid.place(child.config.board, turn.other(), r) == Some(board)
                    });
                    assert_eq!(child.config.ban, restored.map(|r| r as u8));
                    ko_count += usize::from(restored.is_some());
                }
            }
        }
    }
    assert!(ko_count > 0);
}

#[test]
fn an_immediate_paid_ko_return_resolves_the_comparison_without_expanding_the_reply_node() {
    let grid = Grid::new(5, 5, (1 << 25) - 1).unwrap();
    let ko_stones = (1 << 12) | (1 << 16) | (1 << 18) | (1 << 22);
    let other_stones = (1 << 7) | (1 << 11) | (1 << 13);
    for (mover, board, goals, expected) in [
        (
            Side::Defense,
            Board([ko_stones, other_stones]),
            1 << 7,
            "Ko(0,-1/2)",
        ),
        (
            Side::Attack,
            Board([other_stones, ko_stones]),
            1 << 16,
            "Ko(0,1/2)",
        ),
    ] {
        let config = Config {
            board,
            turn: mover,
            ban: Some(17),
            goals,
        };
        grid.validate(board, goals).unwrap();
        let mut search = Search::new(grid.clone(), 1000, ProofMode::OnDemand);
        search.graph = Some(Box::new(
            BoardBuilder::new(&mut search.board, config, RootGoal::BestValue).unwrap(),
        ));
        let parent = Position {
            node: Some(0),
            ..Position::root(config)
        };
        let child = search
            .children(parent)
            .unwrap()
            .into_iter()
            .find(|child| child.movement == Move::Play(17))
            .unwrap();
        assert!(!child.irreversible);
        let next = parent.child(&child);
        let node = next.node.unwrap() as usize;
        let reply = search
            .board
            .generate_children(next.config, true)
            .find(|reply| reply.movement == Move::Play(12))
            .unwrap();
        assert_eq!(reply.config, parent.config);
        assert!(!reply.irreversible);
        let mut epoch = Epoch::default();
        epoch.push(parent);
        let (_, bound) = next
            .paid_ko_return(parent, parent.history.checkpoint())
            .unwrap();
        assert_eq!(bound.to_string(), expected);
        let q = dfpn::Question::attain(mover.other(), bound);
        let expanded = search.board.metrics.board_states;
        assert_eq!(
            search.compare_child(parent, &child, &mut epoch, &q, &mut None),
            Ok(bound),
        );
        assert_eq!(search.board.metrics.board_states, expanded);
        assert!(!search.graph.as_deref().unwrap().nodes[node].expanded());

        // Resolve board terminals separately to count only recursive reads.
        let mut children = search.children(next).unwrap();
        assert_eq!(search.immediate_board_win(next, &mut children), Ok(None));
        let expanded = search.board.metrics.board_states;
        let evaluated = search.board.metrics.rule_states;
        assert_eq!(search.compare_position(next, &mut epoch, &q), Ok(bound));
        assert_eq!(search.board.metrics.rule_states - evaluated, 2);
        assert_eq!(search.board.metrics.board_states, expanded);
    }
}

#[test]
fn one_liberty_can_capture_two_distinct_opposing_chains() {
    let grid = Grid::new(5, 3, 0x7fff).unwrap();
    let root = Config {
        board: Board([
            (1 << 1) | (1 << 3) | (1 << 5) | (1 << 9) | (1 << 11) | (1 << 13),
            (1 << 6) | (1 << 8),
        ]),
        turn: Side::Attack,
        goals: (1 << 6) | (1 << 8),
        ban: None,
    };
    grid.validate(root.board, root.goals).unwrap();
    let expected = grid.place(root.board, root.turn, 7).unwrap();
    let ctx = BoardContext::new(grid, 1_000);
    let child = ctx
        .generate_children(root, true)
        .find(|child| child.movement == Move::Play(7))
        .unwrap();
    assert_eq!(child.config.board, expected);
    assert_eq!(child.config.goals, 0);
    assert_eq!(child.config.ban, None);
    assert_eq!(child.terminal, Some(Side::Attack));
}

#[test]
fn an_outside_liberty_proves_life_for_the_connected_target() {
    let grid = Grid::new(5, 1, 0b0_1010).unwrap();
    let mut ctx = BoardContext::new(grid, 100);
    let root = Config {
        board: Board([0, 1]),
        turn: Side::Defense,
        ban: None,
        goals: 1,
    };
    let children: Vec<_> = ctx
        .generate_children_in(root, true, ctx.grid.region)
        .collect();
    assert_eq!(children[0].movement, Move::Play(1));
    assert_eq!(children[0].terminal, Some(Side::Defense));
    assert_eq!(
        ctx.terminal(children[0].config, false).unwrap(),
        Some(Side::Defense)
    );
    assert_eq!(children[1].movement, Move::Play(3));
    assert!(children[1].irreversible);
    assert!(children[1].terminal.is_none());
}

#[test]
fn extending_the_target_chain_is_irreversible_without_proving_life() {
    let ctx = BoardContext::new(Grid::new(4, 2, 0xff).unwrap(), 100);
    let root = Config {
        board: Board([0, 1]),
        turn: Side::Defense,
        ban: None,
        goals: 1,
    };
    let children: Vec<_> = ctx.generate_children(root, true).collect();
    let attached = children
        .iter()
        .find(|child| child.movement == Move::Play(1))
        .unwrap();
    assert_eq!(attached.config.goals, root.goals);
    assert_eq!(attached.terminal, None);
    assert!(attached.irreversible);
    let separate = children
        .iter()
        .find(|child| child.movement == Move::Play(3))
        .unwrap();
    assert!(!separate.irreversible);
}

#[test]
fn two_forced_connections_cut_only_a_fresh_point() {
    // The black wall has an outside liberty at (4, 0). White can
    // reach its target through (1, 1) and (2, 1), both under that wall.
    // Exercise the history rule on a legal move even when a wall cut prunes it.
    let domain = ((1 << 10) - 1) & !(1 << 4);
    let board = Board([0b0_1110, 1 << 8]);
    let goals = 1 << 8;
    let mut grid = Grid::new(5, 2, domain).unwrap();
    grid.anchor_walls(board, goals);
    grid.bypass.regions = true;
    let mut search = Search::new(grid, 1_000, ProofMode::OnDemand);
    let config = Config {
        board,
        goals,
        turn: Side::Defense,
        ban: None,
    };
    let p = Position::root(config);
    let play = Move::Play(5);
    let child = search
        .children(p)
        .unwrap()
        .into_iter()
        .find(|candidate| candidate.movement == play)
        .unwrap();
    assert!(!child.irreversible);
    assert!(child.irreversible_if_fresh);

    // Allow all legal replies and paid ko recaptures. Without an
    // already-known irreversible move, the new stone must persist.
    let after = child.config;
    let mut visited = std::collections::HashSet::from([after]);
    let mut pending = vec![after];
    while let Some(config) = pending.pop() {
        assert_ne!(config.board.stones(Side::Defense) & (1 << 5), 0);
        for next in search
            .board
            .generate_legal_children_in(config, true, domain)
        {
            if !next.irreversible && visited.insert(next.config) {
                pending.push(next.config);
            }
        }
    }

    let mut epoch = Epoch::default();
    epoch.push(p);
    assert!(child.resets_history(&epoch));
    let earlier = Config {
        board: Board([board.0[0], board.0[1] | (1 << 5)]),
        ..config
    };
    let visited = Position::root(earlier);
    let saved = epoch.push(visited);
    assert!(!child.resets_history(&epoch));
    epoch.pop(visited, saved);
    assert!(child.resets_history(&epoch));
    assert!(!child.resets_history(&Epoch::from_seen(
        [(earlier, visited.history.checkpoint())].into(),
    )));

    let with_gap = Config {
        board: Board([board.0[0] & !(1 << 1), board.0[1]]),
        ..config
    };
    let mut grid = Grid::new(5, 2, domain).unwrap();
    grid.anchor_walls(with_gap.board, goals);
    grid.bypass.regions = true;
    let mut search = Search::new(grid, 1_000, ProofMode::OnDemand);
    let child = search
        .children(Position::root(with_gap))
        .unwrap()
        .into_iter()
        .find(|candidate| candidate.movement == play)
        .unwrap();
    assert!(!child.irreversible_if_fresh);
}

#[test]
fn capturing_an_outside_stone_is_an_irreversible_change() {
    let ctx = BoardContext::new(Grid::new(3, 2, 0b11_0110).unwrap(), 100);
    let root = Config {
        board: Board([1 << 3, (1 << 5) | 1]),
        turn: Side::Attack,
        ban: None,
        goals: 1 << 5,
    };
    let capture = ctx
        .generate_children(root, true)
        .find(|child| child.movement == Move::Play(1))
        .unwrap();
    assert_eq!(capture.config.board.stones(Side::Defense), root.goals);
    assert_eq!(capture.config.goals, root.goals);
    assert!(capture.irreversible);
}

#[test]
fn replay_generates_only_the_requested_move_and_never_substitutes_pass() {
    let board = BoardContext::new(Grid::new(5, 5, (1 << 24) - 1).unwrap(), 1000);
    let config = Config {
        board: Board([0, 1 << 12]),
        goals: 1 << 12,
        turn: Side::Attack,
        ban: Some(23),
    };
    let play = |q, ko| board.legal_child(config, ko, Move::Play(q));
    assert!(play(12, true).is_none()); // occupied
    assert!(play(24, true).is_none()); // outside the playing area
    assert!(play(23, false).is_none()); // cannot pay for the recapture
    let before = board.metrics.generated_moves.get();
    assert_eq!(play(23, true).unwrap().movement, Move::Play(23));
    assert_eq!(
        board
            .legal_child(config, false, Move::Pass)
            .unwrap()
            .movement,
        Move::Pass
    );
    assert_eq!(board.metrics.generated_moves.get() - before, 2);
}

#[test]
fn registered_and_graph_free_dfpn_agree_after_a_replayed_move() {
    for layout in 0..3_u32.pow(6) {
        let mut cells = layout;
        let mut board = Board([0; 2]);
        for point in 0..6 {
            let stone = cells % 3;
            if stone != 0 {
                board.0[(stone - 1) as usize] |= 1 << point;
            }
            cells /= 3;
        }
        let Some(target) = points(board.stones(Side::Defense)).next() else {
            continue;
        };
        let goals = 1 << target;
        let mut grid = Grid::new(3, 2, 63).unwrap();
        if grid.validate(board, goals).is_err() {
            continue;
        }
        grid.anchor_walls(board, goals);

        for turn in [Side::Attack, Side::Defense] {
            let config = Config {
                board,
                goals,
                turn,
                ban: None,
            };
            let root = Position::root(config);
            let mut reference = BoardContext::new(grid.clone(), 100_000);
            if reference.terminal(config, true).unwrap().is_some() {
                continue;
            }
            let children: Vec<_> = reference
                .generate_legal_children_in(config, true, reference.grid.region)
                .collect();
            for child in children {
                let movement = child.movement;
                let child = reference.generated_child(config, child, None);
                let after = root.child(&child);
                let mut epoch = Epoch::default();
                if !child.irreversible {
                    epoch.push(root);
                }

                let mut exact = Search::new(grid.clone(), 100_000, ProofMode::OnDemand);
                let expected = exact.dfpn_value(after, &mut epoch.clone()).unwrap();
                let mut bounded = Search::new(grid.clone(), 100_000, ProofMode::OnDemand);
                let actual = bounded.solve_open_position(after, epoch, OutputMode::Value);
                assert_eq!(actual.unwrap().value, expected, "{config:?}, {movement:?}");
            }
        }
    }
}

#[test]
fn an_upper_bound_of_dead_is_an_exact_cached_value() {
    let mut search = Search::new(Grid::new(2, 2, 15).unwrap(), 100, ProofMode::OnDemand);
    let config = Config {
        board: Board([0, 0]),
        turn: Side::Defense,
        ban: None,
        goals: 0,
    };
    search.graph = Some(Box::new(
        BoardBuilder::new(&mut search.board, config, RootGoal::BestValue).unwrap(),
    ));
    let p = Position {
        node: Some(0),
        ..Position::root(config)
    };
    let q = dfpn::Question::attain(Side::Attack, Value::Dead);
    assert_eq!(
        search.compare_position(p, &mut Epoch::default(), &q),
        Ok(Value::Dead)
    );
    let evaluated = search.board.metrics.rule_states;
    assert_eq!(search.dfpn_value(p, &mut Epoch::default()), Ok(Value::Dead));
    assert_eq!(search.board.metrics.rule_states, evaluated);
    assert_eq!(search.entries.winner(0), Some(Side::Attack));
}

#[test]
fn a_permanent_wall_separates_moves_and_board_terminal_facts() {
    let wall = (0..5).fold(0, |stones, y| stones | (1 << (y * 5 + 2)));
    let root = Config {
        board: Board([wall, 1]),
        turn: Side::Attack,
        goals: 1,
        ban: None,
    };
    let grid = Grid::new(5, 5, ((1 << 25) - 1) & !(1 << 3)).unwrap();
    let mut reference = BoardContext::new(grid.clone(), 100);
    let mut anchored = grid;
    anchored.anchor_walls(root.board, root.goals);
    assert_eq!(anchored.walls[Side::Attack as usize].stones, wall);
    let mut ctx = BoardContext::new(anchored, 100);
    let remote = ctx
        .generate_children_in(root, true, ctx.grid.region)
        .find(|child| child.movement == Move::Play(4))
        .unwrap()
        .config;
    assert!(!ctx
        .generate_children(root, true)
        .any(|child| child.movement == Move::Play(4)));
    assert_ne!(root.board, remote.board);
    let terminal = ctx.terminal(root, true).unwrap();
    let attack_states = ctx.metrics.attack_states;
    assert_eq!(ctx.terminal(remote, true), Ok(terminal));
    assert_eq!(ctx.metrics.attack_states, attack_states);
    assert_eq!(reference.terminal(root, true), Ok(terminal));
    assert_eq!(reference.terminal(remote, true), Ok(terminal));
    assert!(reference.metrics.attack_states > attack_states);
}

#[test]
fn wall_cut_absorbs_attackers_but_preserves_other_targets_and_trial_moves() {
    // .....   outside the move area
    // XXXXX   permanent attacking wall
    // O....   target at 10, cut at 12
    // ..XX.   17 and 18 join the wall only after the cut
    let domain = ((1 << 20) - 1) & !0x1f;
    let root = Config {
        board: Board([0x1f << 5 | 3 << 17, 1 << 10]),
        turn: Side::Attack,
        goals: 1 << 10,
        ban: None,
    };
    let mut grid = Grid::new(5, 4, domain).unwrap();
    grid.validate(root.board, root.goals).unwrap();
    grid.anchor_walls(root.board, root.goals);
    let ctx = BoardContext::new(grid.clone(), 100_000);
    let mask = |c| ctx.candidate_region(c, grid.current_walls(c.board)) & !c.board.occupied();
    let all = domain & !root.board.occupied();
    let detached = (3 << 13) | (1 << 19);
    assert_eq!(mask(root), all & !detached);
    let defense = Config {
        turn: Side::Defense,
        ..root
    };
    assert_eq!(mask(defense), all & !detached);
    // A ban anywhere suspends the defensive cut rule, even away from the cut.
    assert_eq!(
        mask(Config {
            ban: Some(11),
            ..defense
        }),
        all
    );
    for ko_enabled in [false, true] {
        let has = |c| {
            ctx.generate_children(c, ko_enabled)
                .any(|child| child.movement == Move::Play(14))
        };
        assert!(!has(defense));
        assert!(has(Config {
            ban: Some(11),
            ..defense
        }));
    }
    // A second target behind the cut keeps the right side in play.
    let both = Config {
        board: Board([root.board.0[0], root.board.0[1] | 1 << 19]),
        goals: root.goals | 1 << 19,
        ..root
    };
    assert_eq!(mask(both), all & !(1 << 19));
    assert_eq!(
        mask(Config {
            turn: Side::Defense,
            ..both
        }),
        all & !(1 << 19)
    );

    // Exercise actual first-move enumeration even if an early death
    // shortcut would otherwise settle this small shape.
    grid.bypass.enclosure = true;
    for start in [root, defense] {
        let mut search = Search::new(grid.clone(), 100_000, ProofMode::OnDemand);
        let (_, legal, result) = search
            .continuation(start, &[], Some(OutputMode::InitialValues))
            .unwrap();
        let initial = result.unwrap().unwrap().initial.unwrap();
        assert_eq!(legal.len(), initial.len());
        for point in [13, 14, 19] {
            let movement = Move::Play(point);
            assert!(initial.iter().any(|(m, _)| *m == movement));
            let mut replay = Search::new(grid.clone(), 100_000, ProofMode::OnDemand);
            let (after, _, _) = replay.continuation(start, &[movement], None).unwrap();
            assert_ne!(after.board.stones(start.turn) & (1 << point), 0);
        }
    }
}

#[test]
fn wall_cut_keeps_a_witness_when_two_plays_connect_the_same_chain() {
    // .....   outside the move area
    // XXXXX   wall
    // .....   every point connects the lower chain and cuts off all others
    // XXXXX   mutable chain
    // ..O..
    let domain = ((1 << 25) - 1) & !0x1f;
    let root = Config {
        board: Board([0x1f << 5 | 0x1f << 15, 1 << 22]),
        turn: Side::Attack,
        goals: 1 << 22,
        ban: None,
    };
    let mut grid = Grid::new(5, 5, domain).unwrap();
    grid.validate(root.board, root.goals).unwrap();
    grid.anchor_walls(root.board, root.goals);
    let walls = grid.current_walls(root.board);
    let ctx = BoardContext::new(grid, 1000);
    let remaining = ctx.candidate_region(root, walls);
    assert_eq!(remaining & (0x1f << 10), 1 << 10);
    // Each point has a different attacking reply that seals it off.
    let defense = Config {
        turn: Side::Defense,
        ..root
    };
    assert_eq!(ctx.candidate_region(defense, walls) & (0x1f << 10), 0);
}

#[test]
fn first_move_values_include_legal_moves_outside_the_search_region() {
    let wall = (0..5).fold(0, |stones, y| stones | (1 << (y * 5 + 2)));
    let root = Config {
        board: Board([wall, 1]),
        turn: Side::Attack,
        goals: 1,
        ban: None,
    };
    let domain = ((1 << 25) - 1) & !(1 << 3);
    let mut grid = Grid::new(5, 5, domain).unwrap();
    grid.anchor_walls(root.board, root.goals);
    let mut search = Search::new(grid.clone(), 100_000, ProofMode::OnDemand);
    let (_, legal, output) = search
        .continuation(root, &[], Some(OutputMode::InitialValues))
        .unwrap();
    let output = output.unwrap().unwrap();
    let values = output.initial.unwrap();
    assert_eq!(values.len(), legal.len());
    assert!(legal
        .iter()
        .all(|movement| values.iter().any(|(m, _)| m == movement)));
    assert_eq!(
        values.iter().map(|&(_, value)| value).min(),
        Some(output.value)
    );

    let remote = Move::Play(4);
    assert!(legal.contains(&remote));
    assert!(!search
        .children(Position {
            node: Some(0),
            ..Position::root(root)
        })
        .unwrap()
        .iter()
        .any(|child| child.movement == remote));
    let mut replay = Search::new(grid, 100_000, ProofMode::OnDemand);
    let (position, _, _) = replay.continuation(root, &[remote], None).unwrap();
    assert_ne!(position.board.stones(Side::Attack) & (1 << 4), 0);
}

#[test]
fn small_target_eyes_are_pruned_only_in_defensive_search() {
    // ..O.
    // OOO.
    // ....
    let root = Config {
        board: Board([0, (1 << 2) | (0b111 << 4)]),
        turn: Side::Defense,
        goals: 1 << 2,
        ban: None,
    };
    // On three rows 7 and 10 are miai. Add an open fourth row so
    // the lower edge can no longer supply the second eye.
    let closed = Grid::new(4, 3, 0xfff).unwrap();
    assert_eq!(
        BoardContext::new(closed, 100_000).terminal(root, true),
        Ok(Some(Side::Defense))
    );
    let grid = Grid::new(4, 4, 0xfff).unwrap();
    let ctx = BoardContext::new(grid.clone(), 100_000);
    let attack = Config {
        turn: Side::Attack,
        ..root
    };
    for point in [0, 1] {
        let play = Move::Play(point);
        assert!(!ctx
            .generate_children(root, true)
            .any(|c| c.movement == play));
        assert!(ctx
            .generate_children(attack, true)
            .any(|c| c.movement == play));
        let mut replay = Search::new(grid.clone(), 100_000, ProofMode::OnDemand);
        let (after, _, _) = replay.continuation(root, &[play], None).unwrap();
        assert_ne!(after.board.stones(Side::Defense) & (1 << point), 0);
        assert!(!ctx
            .generate_children(
                Config {
                    turn: Side::Defense,
                    ..after
                },
                true
            )
            .any(|c| c.movement == Move::Play(1 - point)));
    }
    assert!(ctx
        .generate_children(root, true)
        .any(|c| c.movement == Move::Pass));
    let intruder = Move::Play(0);
    let capture = Move::Play(1);
    let invaded = ctx
        .generate_children(attack, true)
        .find(|child| child.movement == intruder)
        .unwrap()
        .config;
    assert!(!ctx
        .generate_children(invaded, true)
        .any(|c| c.movement == capture));
    let mut replay = Search::new(grid.clone(), 100_000, ProofMode::OnDemand);
    let (after, _, _) = replay
        .continuation(attack, &[intruder, capture], None)
        .unwrap();
    assert_eq!(after.board.stones(Side::Attack), 0);

    for (initial, prefix) in [
        (root, &[][..]),
        (attack, &[Move::Pass][..]),
        (attack, &[intruder][..]),
    ] {
        let mut search = Search::new(grid.clone(), 100_000, ProofMode::OnDemand);
        let (_, legal, output) = search
            .continuation(initial, prefix, Some(OutputMode::InitialValues))
            .unwrap();
        let values = output.unwrap().unwrap().initial.unwrap();
        assert!(legal.contains(&capture) && legal.contains(&Move::Pass));
        assert_eq!(legal.contains(&intruder), prefix != [intruder]);
        assert!(values.iter().map(|&(m, _)| m).eq(legal));
    }
}

#[test]
fn small_target_eyes_stay_playable_while_multiple_markers_survive() {
    // ..O.   Both O chains are targets. The upper left pocket is
    // OOO.   enclosed entirely by the first chain.
    // ...O
    let root = Config {
        board: Board([0, (1 << 2) | (0b111 << 4) | (1 << 11)]),
        turn: Side::Defense,
        goals: (1 << 2) | (1 << 11),
        ban: None,
    };
    let grid = Grid::new(4, 3, 0xfff).unwrap();
    grid.validate(root.board, root.goals).unwrap();
    let ctx = BoardContext::new(grid, 100_000);
    let play = |c, movement| {
        ctx.generate_children(c, true)
            .find(|child| child.movement == movement)
            .map(|child| child.config)
    };
    let pass = |c| play(c, Move::Pass).unwrap();
    for point in [0, 1] {
        let fill = play(root, Move::Play(point)).unwrap();
        assert!(play(pass(fill), Move::Play(1 - point)).is_some());
        let invaded = play(pass(root), Move::Play(point)).unwrap();
        let captured = play(invaded, Move::Play(1 - point)).unwrap();
        assert_eq!(captured.board.stones(Side::Attack), 0);
    }
    // A merge preserves both markers. A capture removes one and restores D3.
    let joined = pass(play(root, Move::Play(7)).unwrap());
    assert_eq!(joined.goals, root.goals);
    assert!(play(joined, Move::Play(0)).is_some());
    let atari = play(pass(root), Move::Play(7)).unwrap();
    let one_left = play(pass(atari), Move::Play(10)).unwrap();
    assert_eq!(one_left.goals, 1 << 2);
    assert!(play(one_left, Move::Play(0)).is_none());
}

#[test]
fn attack_dame_is_reduced_in_search_but_each_first_move_is_reported() {
    let root = Config {
        board: Board([
            (1 << 5) | (1 << 6),
            (0b11 << 7) | (0b11 << 12) | (0b1111 << 15),
        ]),
        turn: Side::Attack,
        goals: 1 << 7,
        ban: None,
    };
    let mut grid = Grid::new(5, 5, ((1 << 25) - 1) & !0b11).unwrap();
    grid.anchor_walls(root.board, root.goals);
    let first = Move::Play(10);
    let second = Move::Play(11);
    let search = Search::new(grid.clone(), 100_000, ProofMode::OnDemand);
    for ko_enabled in [false, true] {
        let moves = search
            .board
            .generate_children(root, ko_enabled)
            .map(|child| child.movement)
            .collect::<Vec<_>>();
        assert!(moves.contains(&first) && !moves.contains(&second));
    }

    let before_pass = Config {
        turn: Side::Defense,
        ..root
    };
    for (initial, replay) in [(root, &[][..]), (before_pass, &[Move::Pass][..])] {
        let mut search = Search::new(grid.clone(), 100_000, ProofMode::OnDemand);
        let (_, legal, output) = search
            .continuation(initial, replay, Some(OutputMode::InitialValues))
            .unwrap();
        let values = output.unwrap().unwrap().initial.unwrap();
        assert!(legal.contains(&first) && legal.contains(&second));
        assert_eq!(values.len(), legal.len());
        assert!(legal
            .iter()
            .all(|movement| values.iter().any(|(m, _)| m == movement)));
    }
}

#[test]
fn attack_dame_keeps_one_per_current_chain_even_without_a_marker() {
    // .......  Outside XQ
    // XXXXXXX  Attacking wall
    // ..X.X..  Two dame on each side
    // OOO.OOO  Playing at 24 merges the two defending chains
    // .......
    let board = Board([0x7f << 7 | 0b0010100 << 14, 0b1110111 << 21]);
    let left = 1 << 21;
    let right = 1 << 27;
    let mut grid = Grid::new(7, 5, ((1 << 35) - 1) & !0x7f).unwrap();
    grid.validate(board, left | right).unwrap();
    grid.anchor_walls(board, left | right);
    let ctx = BoardContext::new(grid, 1000);
    let slots = 0b1100011 << 14;
    for goals in [left, right, left | right] {
        let c = Config {
            board,
            turn: Side::Attack,
            goals,
            ban: None,
        };
        let candidates = |c: Config| ctx.candidate_region(c, ctx.grid.current_walls(c.board));
        assert_eq!(candidates(c) & slots, (1 << 14) | (1 << 19));
        let defense = Config {
            turn: Side::Defense,
            ..c
        };
        let joined = ctx
            .generate_children(defense, true)
            .find(|child| child.movement == Move::Play(24))
            .unwrap()
            .config;
        assert_eq!(joined.goals, goals);
        // All three disconnected dame regions now belong to one chain.
        assert_eq!(candidates(joined) & (slots | (1 << 17)), 1 << 14);
        // Excluding a point from the search must not lose the next choice.
        let reduced = ctx.grid.region & !(1 << 14);
        let retained = ctx
            .generate_children_in(joined, true, reduced)
            .filter_map(|m| match m.movement {
                Move::Play(q) if q < 21 => Some(q),
                _ => None,
            })
            .collect::<Vec<_>>();
        assert_eq!(retained, [15]);
    }
}

#[test]
fn attack_dame_yields_only_to_a_wall_liberty_of_the_same_chain() {
    // ........  Outside XQ
    // XXXXXXXX
    // ..X..X..  16,17 and 22,23 are dame. Of 19,20 only 19 touches a chain.
    // OOOOXXOO
    // ........
    let root = Config {
        board: Board([0xff << 8 | 0b00100100 << 16 | 0b11 << 28, 0b11001111 << 24]),
        turn: Side::Attack,
        goals: 1 << 30,
        ban: None,
    };
    let domain = ((1 << 40) - 1) & !0xff;
    let mut grid = Grid::new(8, 5, domain).unwrap();
    grid.validate(root.board, root.goals).unwrap();
    grid.anchor_walls(root.board, root.goals);
    let ctx = BoardContext::new(grid, 1000);
    let row = |region| {
        ctx.generate_children_in(root, false, region)
            .filter_map(|child| match child.movement {
                Move::Play(point @ 16..=23) => Some(point),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(row(domain), [19, 20, 22]);
    // A wall-adjacent empty point that is not a liberty cannot substitute.
    assert_eq!(row(domain & !(1 << 19)), [16, 20, 22]);
    // Removing 20 from the candidates must not turn 19 into dame.
    assert_eq!(row(domain & !(1 << 20)), [19, 22]);
    // Opening 28 and 29 also gives the right chain a wall liberty at 29.
    let open = Board([root.board.0[0] & !(0b11 << 28), root.board.0[1]]);
    let mut grid = Grid::new(8, 5, domain).unwrap();
    grid.anchor_walls(open, root.goals);
    let wall = grid.current_walls(open)[Side::Attack as usize];
    assert_eq!(
        defense_order::redundant_attack_dame(&grid, open, wall, domain),
        0b11000011 << 16
    );
    for point in [16, 17, 22, 23] {
        assert!(ctx
            .generate_legal_children_in(root, false, domain)
            .any(|child| child.movement == Move::Play(point)));
    }
}

#[test]
fn attack_dame_reduction_preserves_a_separate_ko_recapture() {
    // X attacks. O takes the ko at 22, leaving a ban at 14.
    // Only points 0 and 1 are outside the move domain.
    // ......O.
    // XXOO.OXO
    // ..OO.X.X
    // OOOO..X.
    // ........
    let root = Config {
        board: Board([
            (0b11 << 8) | (1 << 14) | (1 << 21) | (1 << 23) | (1 << 30),
            (1 << 6) | (0b11 << 10) | (1 << 13) | (1 << 15) | (0b11 << 18) | (0b1111 << 24),
        ]),
        turn: Side::Defense,
        goals: 1 << 10,
        ban: None,
    };
    let mut grid = Grid::new(8, 5, ((1 << 40) - 1) & !0b11).unwrap();
    grid.anchor_walls(root.board, root.goals);
    let ctx = BoardContext::new(grid, 1000);
    let attack = ctx
        .generate_children(root, true)
        .find(|child| child.movement == Move::Play(22))
        .unwrap()
        .config;
    assert_eq!(attack.ban, Some(14));
    for ko_enabled in [false, true] {
        let moves = ctx
            .generate_children(attack, ko_enabled)
            .map(|child| child.movement)
            .collect::<Vec<_>>();
        assert!(moves.contains(&Move::Play(16)));
        assert!(!moves.contains(&Move::Play(17)));
        assert_eq!(moves.contains(&Move::Play(14)), ko_enabled);
    }
}

#[test]
fn a_region_containing_a_non_liberty_is_not_dame() {
    // .....
    // XXXO.
    // ..OX.
    // XXXO.
    // .....
    let root = Config {
        board: Board([
            0b111 << 5 | 1 << 13 | 0b111 << 15,
            1 << 8 | 1 << 12 | 1 << 18,
        ]),
        turn: Side::Attack,
        goals: 1 << 12,
        ban: None,
    };
    let mut grid = Grid::new(5, 5, ((1 << 25) - 1) & !(0b11 | 0b11 << 20)).unwrap();
    grid.anchor_walls(root.board, root.goals);
    assert_eq!(
        defense_order::defensive_dame(
            &grid,
            root.board,
            grid.current_walls(root.board)[0],
            grid.region
        ) & (0b11 << 10),
        0
    );
    let mut search = Search::new(grid, 100_000, ProofMode::OnDemand);
    let capture = search
        .board
        .generate_children(root, true)
        .find(|child| child.movement == Move::Play(11))
        .unwrap();
    assert_eq!(capture.terminal, Some(Side::Attack));
    assert_eq!(
        search.solve(root, OutputMode::Value).unwrap().value,
        Value::Dead
    );
}

#[test]
fn extending_a_permanent_wall_removes_moves_beyond_the_new_partition() {
    let domain = ((1 << 25) - 1) & !(1 << 3);
    let root = Config {
        board: Board([(1 << 2) | (1 << 7) | (1 << 17) | (1 << 22), 1]),
        turn: Side::Attack,
        goals: 1,
        ban: None,
    };
    let mut grid = Grid::new(5, 5, domain).unwrap();
    grid.anchor_walls(root.board, root.goals);
    let ctx = BoardContext::new(grid, 100);
    let remote = Move::Play(4);
    // R1 still reaches point 4. R2 already excludes it because 12 can
    // connect the two attacking chains and close the partition.
    let walls = ctx.grid.current_walls(root.board);
    assert_ne!(ctx.grid.region_with_walls(root, walls) & (1 << 4), 0);
    assert!(!ctx
        .generate_children(root, true)
        .any(|child| child.movement == remote));
    let closure = ctx
        .generate_children(root, true)
        .find(|child| child.movement == Move::Play(12))
        .unwrap();
    assert!(closure.irreversible);
    assert!(ctx
        .generate_children_in(closure.config, true, domain)
        .any(|child| child.movement == remote));
    let moves: Vec<_> = ctx
        .generate_children(closure.config, true)
        .map(|child| child.movement)
        .collect();
    assert!(!moves.contains(&remote));
    assert!(moves.contains(&Move::Play(1)) && moves.contains(&Move::Pass));
}

#[test]
fn shifted_neighbors_match_point_adjacency_on_rectangles() {
    for width in 1..=26 {
        for height in 1..=26 {
            if width * height > 128 {
                continue;
            }
            let grid = Grid::new(width, height, 0).unwrap();
            for (index, &neighbors) in grid.edges.iter().enumerate() {
                assert_eq!(
                    grid.adjacent(1 << index),
                    neighbors,
                    "{width}x{height} at {index}"
                );
            }
        }
    }
}

#[test]
fn can_capture_a_chain_after_removing_another_chain_first() {
    let grid = Grid::new(4, 4, 0xffff).unwrap();
    let board = Board([27136, 1460]);
    let target = 2;
    grid.validate(board, 1 << target).unwrap();
    let chain = grid.block(target, board.stones(Side::Defense));
    let liberties = grid.adjacent(chain) & !board.occupied();
    assert!(!grid.can_fill_liberties(board, liberties));
    let mut ctx = BoardContext::new(grid, 100);
    assert!(ctx.capturable(board, target).unwrap());
    assert!(ctx.metrics.attack_states > 1);
}

#[test]
fn two_chains_can_share_an_empty_two_point_eye_and_a_second_eye() {
    // A and B mark separate defending chains. The pair marked 1 touches
    // the top edge only. Both chains also have the corner liberty 2.
    // A1B.
    // A1B.
    // 2BB.
    let grid = Grid::new(4, 3, 0xfff).unwrap();
    let board = Board([0, 17 | 1604]);
    let goal = 1;
    grid.validate(board, goal).unwrap();
    let target = grid.block(0, board.stones(Side::Defense));
    let liberties = grid.adjacent(target) & !board.occupied();
    assert!(!grid.has_two_sealed_pockets(board, target, liberties));
    assert!(grid
        .shared_eye_joins(board, target, liberties)
        .any(|joined| grid.joined_chain_has_board_life(joined)));

    let mut ctx = BoardContext::new(grid.clone(), 100);
    for turn in [Side::Attack, Side::Defense] {
        let config = Config {
            board,
            goals: goal,
            turn,
            ban: None,
        };
        assert_eq!(ctx.terminal(config, false), Ok(Some(Side::Defense)));
    }
    let before = Board([0, board.stones(Side::Defense) & !(1 << 4)]);
    let root = Config {
        board: before,
        goals: goal,
        turn: Side::Defense,
        ban: None,
    };
    let child = ctx
        .generate_children(root, true)
        .find(|child| child.movement == Move::Play(4))
        .unwrap();
    assert_eq!(child.terminal, Some(Side::Defense));

    let occupied = grid.place(board, Side::Attack, 1).unwrap();
    let liberties = grid.adjacent(target) & !occupied.occupied();
    assert!(grid
        .shared_eye_joins(occupied, target, liberties)
        .next()
        .is_none());
}

#[test]
fn the_other_chain_can_supply_the_second_eye() {
    // A1B2
    // A1BB
    // XBB.
    // ....
    let grid = Grid::new(4, 4, 0xffff).unwrap();
    let board = Board([1 << 8, 17 | 1732]);
    grid.validate(board, 1).unwrap();
    let mut ctx = BoardContext::new(grid.clone(), 100);
    assert!(ctx.capturable(board, 0).unwrap());
    for turn in [Side::Attack, Side::Defense] {
        let config = Config {
            board,
            goals: 1,
            turn,
            ban: None,
        };
        assert_eq!(ctx.terminal(config, false), Ok(Some(Side::Defense)));
    }
    let played = grid.place(board, Side::Attack, 1).unwrap();
    let captured = grid.place(played, Side::Attack, 5).unwrap();
    assert_eq!(captured.stones(Side::Defense) & 1, 0);
    let connected = grid.place(played, Side::Defense, 5).unwrap();
    assert!(!ctx.capturable(connected, 0).unwrap());
}

#[test]
fn miai_life_can_pair_an_eye_with_a_connection_to_an_unmarked_chain() {
    // .OO.O.   3 connects to the outside via the stone at 4.
    // OOXX..   18 closes a second eye at 12.
    // .OXX..
    // .OXX..
    // XXXX..
    // ......
    let target = (1 << 1) | (1 << 2) | (1 << 6) | (1 << 7) | (1 << 13) | (1 << 19);
    let air = 1 | (1 << 3) | (1 << 12) | (1 << 18);
    let attackers = (3 << 8) | (3 << 14) | (3 << 20) | (15 << 24);
    let mut grid = Grid::new(6, 6, target | air | (1 << 4)).unwrap();
    let board = Board([attackers, target | (1 << 4)]);
    grid.validate(board, 1 << 1).unwrap();
    grid.anchor_walls(board, 1 << 1);
    // Filling the existing eye at 0 gains nothing. Playing 12 leaves
    // 18 open to the wall at 24. Skip both before flooding.
    assert_eq!(
        grid.miai_candidates(board, target, air),
        (1 << 3) | (1 << 18)
    );
    assert!(grid.life_extensions(board, target, air).eq([3, 18]));
    assert!(grid.miai_life(board, target, air));
}

#[test]
fn miai_life_preserves_a_sealed_eye_with_a_distant_attacker() {
    // X.O..   The stone at 0 cannot be captured by either connection.
    // .OO..   Its two liberties already touch the target.
    // OO...
    // ..OOO
    // ...O.
    let target = (1 << 2) | (3 << 6) | (3 << 10);
    let partner = (7 << 17) | (1 << 23);
    let board = Board([1, target | partner]);
    let grid = Grid::new(5, 5, (1 << 25) - 1).unwrap();
    grid.validate(board, 1 << 2).unwrap();
    let air = grid.adjacent(target) & !board.occupied();
    assert!(grid.life_extensions(board, target, air).eq([12, 16]));
}

#[test]
fn miai_life_accepts_one_connection_only_when_attack_cannot_play_it() {
    // .T.O.   The only saving play is 2, joining T to the outside at 3.
    // XXOXX   With 12 vacant the attack at 2 is suicide. Filling 12 lets
    // .....   it capture 7. Replacing 7 with X lets it join the wall.
    // .....
    let target = 1 << 1;
    let wall = (3 << 5) | (3 << 8);
    let air = 1 | (1 << 2);
    let region = 0b1111 | (1 << 7);
    for (extra, partner, safe) in [
        (0, 1 << 7, true),
        (1 << 12, 1 << 7, false),
        (1 << 7, 0, false),
    ] {
        let board = Board([wall | extra, target | (1 << 3) | partner]);
        let mut grid = Grid::new(5, 4, region).unwrap();
        grid.validate(board, target).unwrap();
        grid.anchor_walls(board, target);
        assert!(grid.life_extensions(board, target, air).eq([2]));
        assert_eq!(grid.place(board, Side::Attack, 2).is_none(), safe);
        assert_eq!(grid.miai_life(board, target, air), safe);
        if safe {
            for turn in [Side::Attack, Side::Defense] {
                let c = Config {
                    board,
                    turn,
                    goals: target,
                    ban: None,
                };
                let mut search = Search::new(grid.clone(), 100_000, ProofMode::OnDemand);
                let result = search.solve(c, OutputMode::InitialValues).unwrap();
                assert_eq!(result.value, Value::Alive);
                assert!(result.initial.unwrap().is_empty());
                let mut reference = grid.clone();
                reference.bypass.miai = true;
                let mut search = Search::new(reference, 100_000, ProofMode::OnDemand);
                let result = search.solve(c, OutputMode::InitialValues).unwrap();
                assert_eq!(result.value, Value::Alive);
                assert!(!result.initial.unwrap().is_empty());
            }
        }
    }
}

#[test]
fn miai_lone_reply_can_secure_eyes_without_outside_air() {
    // .TqO.   Only q connects the two chains. The attacker at 7 has
    // TTXOO   no other liberty, and neither defender is in atari.
    let grid = Grid::new(5, 2, (1 << 10) - 1).unwrap();
    let target = (1 << 1) | (3 << 5);
    let partner = (1 << 3) | (3 << 8);
    let board = Board([1 << 7, target | partner]);
    grid.validate(board, 1 << 1).unwrap();
    let air = grid.adjacent(target) & !board.occupied();
    assert!(grid.life_extensions(board, target, air).eq([2]));
    assert!(grid.place(board, Side::Attack, 2).is_none());
    assert!(grid.miai_life(board, target, air));

    let joined = grid.place(board, Side::Defense, 2).unwrap();
    let chain = joined.stones(Side::Defense);
    let air = grid.adjacent(chain) & !joined.occupied();
    assert!(grid.has_two_sealed_pockets(joined, chain, air));
}

#[test]
fn miai_lone_reply_excludes_the_played_point_from_attackers_air() {
    // .TqO.   The attacker at 7 is local. Its liberty q disappears on
    // .TXO.   placement, so attack can play q only when a is also empty.
    // ..a..
    // .....
    let target = (1 << 1) | (1 << 6);
    let partner = (1 << 3) | (1 << 8);
    let region = 0b01111_01111_01111_01111;
    for extra in [0, 1 << 12] {
        let board = Board([1 << 7, target | partner | extra]);
        let mut grid = Grid::new(5, 4, region).unwrap();
        grid.validate(board, 1 << 1).unwrap();
        grid.anchor_walls(board, 1 << 1);
        let air = grid.adjacent(target) & !board.occupied();
        assert_eq!(grid.walls[Side::Attack as usize].stones, 0);
        assert!(grid.life_extensions(board, target, air).eq([2]));
        let suicide = grid.place(board, Side::Attack, 2).is_none();
        assert_eq!(suicide, extra != 0);
        assert_eq!(grid.miai_life(board, target, air), suicide);
    }
}

#[test]
fn miai_connection_needs_distinct_moves_and_independent_eyes() {
    // Two safe partners at 2 and 6, but they share the same connection at 7.
    let target = 1 << 12;
    let board = Board([1 << 11, target | (1 << 2) | (1 << 6)]);
    let air = (1 << 7) | (1 << 13) | (1 << 17);
    let mut grid = Grid::new(5, 5, air | target).unwrap();
    grid.validate(board, target).unwrap();
    grid.anchor_walls(board, target);
    assert!(!grid.miai_life(board, target, air));

    // Diagonal connections at 6 and 9. Only the upper left eye remains
    // after removing stone 14. Neither connecting point can pay for an eye.
    let grid = Grid::new(4, 4, 0xffff).unwrap();
    let target = (1 << 1) | (1 << 4) | (1 << 5);
    let partner = (1 << 10) | (1 << 11);
    for (extra, live) in [(0, false), (1 << 14, true)] {
        let board = Board([0, target | partner | extra]);
        grid.validate(board, 1 << 5).unwrap();
        let air = grid.adjacent(target) & !board.occupied();
        assert_eq!(grid.miai_life(board, target, air), live);
    }
}

#[test]
fn flood_fill_matches_the_neighbor_table_across_word_boundaries() {
    for (width, height) in [(1, 7), (5, 6), (8, 8), (13, 5), (8, 16)] {
        let grid = Grid::new(width, height, 0).unwrap();
        for seed in 0..width * height {
            for side in [grid.on_board, grid.on_board & 0xffb7_efe7_577f_dd77] {
                let mut reached = 1 << seed;
                loop {
                    let next = points(reached).fold(reached, |mask, q| mask | grid.edges[q] & side);
                    if next == reached {
                        break;
                    }
                    reached = next;
                }
                assert_eq!(grid.connected(1 << seed, side), reached);
                assert_eq!(grid.block(seed, side), reached);
                for goal in [grid.edges[seed], 1 << (width * height - 1), 1 | (1 << 64)] {
                    let partial = grid.fill_until(1 << seed, side, goal);
                    assert_eq!(partial & !reached, 0);
                    assert!(goal & !partial == 0 || partial == reached);
                }
            }
        }
    }
}

#[test]
fn a_win_missed_during_move_generation_is_found_before_ordering() {
    // O.OO
    // XO.O
    // .OO.
    // ....
    let mut grid = Grid::new(4, 4, 0xffff).unwrap();
    // Miai finds a different win at 1 during generation. Isolate the
    // deferred win at 8 to exercise the fallback and its proof cache.
    grid.bypass.miai = true;
    let attackers = 1 << 4;
    let defenders = [0, 2, 3, 5, 7, 9, 10].iter().map(|&point| 1 << point).sum();
    let root = Config {
        board: Board([attackers, defenders]),
        turn: Side::Defense,
        ban: None,
        goals: 1 << 10,
    };
    grid.validate(root.board, root.goals).unwrap();
    let mut search = Search::new(grid, 100, ProofMode::OnDemand);
    let mut position = Position::root(root);

    position.ko_enabled = false;
    position.node = Some(0);
    let graph = BoardBuilder::on_demand(&mut search.board, &position, RootGoal::AllMoves).unwrap();
    search.graph = Some(Box::new(graph));
    let mut children = search.children(position).unwrap();
    let capture = children
        .iter()
        .find(|child| child.movement == Move::Play(8))
        .unwrap();
    assert_ne!(capture.priority, 0);
    let id = capture.node.unwrap() as usize;
    assert_eq!(
        search.immediate_board_win(position, &mut children),
        Ok(Some(Move::Play(8)))
    );
    let graph = search.graph.as_deref().unwrap();
    assert_eq!(graph.known_terminal(id), Some(Some(Side::Defense)));
    assert_eq!(graph.phase_proof(id, false).unwrap().distance, 0);
    let charged = search.board.metrics.rule_states;
    assert_eq!(
        search.immediate_board_win(position, &mut children),
        Ok(Some(Move::Play(8)))
    );
    assert_eq!(search.board.metrics.rule_states, charged);
}

#[test]
fn a_shared_pair_cannot_connect_a_chain_touching_only_one_point() {
    let grid = Grid::new(4, 3, 0xfff).unwrap();
    let board = Board([1 << 4, 1 | (1 << 3) | (0b111 << 5)]);
    grid.validate(board, 1).unwrap();
    let mut ctx = BoardContext::new(grid.clone(), 100);
    assert_eq!(ctx.evaluate_board_life(board, 1), Ok(None));
    let captured = grid.place(board, Side::Attack, 1).unwrap();
    assert_eq!(captured.stones(Side::Defense) & 1, 0);
}

#[test]
fn a_winning_move_cut_preserves_the_root_choices() {
    let grid = Grid::new(3, 3, 0b111_111_111).unwrap();
    let root = Config {
        board: Board([(1 << 1) | (1 << 3) | (1 << 5), 1 << 4]),
        turn: Side::Defense,
        goals: 1 << 4,
        ban: None,
    };
    let expected = Search::new(grid.clone(), 2_000_000, ProofMode::Disabled)
        .solve(root, OutputMode::InitialValues)
        .unwrap();
    let value = Search::new(grid.clone(), 2_000_000, ProofMode::OnDemand)
        .solve(root, OutputMode::Value)
        .unwrap()
        .value;
    assert_eq!(value, expected.value);
    let mut search = Search::new(grid, 2_000_000, ProofMode::OnDemand);
    let actual = search.solve(root, OutputMode::InitialValues).unwrap();
    assert_eq!(actual.value, expected.value);
    assert_eq!(actual.initial, expected.initial);
    assert!(actual.line.is_none());

    let graph = search.graph.as_deref().unwrap();
    let pass = graph.edges[graph.nodes[0].edges()]
        .iter()
        .find(|edge| edge.movement() == Move::Pass)
        .unwrap();
    let id = pass.child() as usize;
    let node = &graph.nodes[id];
    let config = graph.config(id);
    assert!(node.edges().len() < search.board.generate_children(config, true).count());
}

#[test]
fn opponent_capture_promotes_the_current_play_at_the_same_point() {
    let grid = Grid::new(3, 3, 0x1ff).unwrap();
    let mut search = Search::new(grid, 100, ProofMode::OnDemand);
    let config = Config {
        board: Board([(1 << 1) | (1 << 3) | (1 << 5), 1 << 4]),
        turn: Side::Defense,
        ban: None,
        goals: 1 << 4,
    };
    let mut children = search.children(Position::root(config)).unwrap();
    assert_ne!(children[0].movement, Move::Play(7));
    assert_eq!(search.prefer_threat_points(config, &mut children), 1);
    assert_eq!(children[0].movement, Move::Play(7));

    let banned = Config {
        ban: Some(7),
        ..config
    };
    let mut p = Position::root(banned);
    p.ko_enabled = false;
    let mut children = search.children(p).unwrap();
    assert_eq!(search.prefer_threat_points(banned, &mut children), 0);
    assert!(!children.iter().any(|child| child.movement == Move::Play(7)));
}

#[test]
fn opponent_life_uses_the_current_board_with_the_other_side_to_move() {
    let region = (1 << 7) | (1 << 11) | (1 << 12) | (1 << 13) | (1 << 17);
    let grid = Grid::new(5, 5, region).unwrap();
    let ctx = BoardContext::new(grid, 100);
    let config = Config {
        board: Board([0, 1 << 12]),
        turn: Side::Attack,
        ban: Some(13),
        goals: 1 << 12,
    };
    let candidates = 1 << 13;
    assert_eq!(ctx.opponent_terminal_points(config, candidates), candidates);
}

#[test]
fn closing_two_separate_pockets_certifies_life_during_move_generation() {
    let region = (1 << 18) - 1;
    let opening = (1 << 7) | (1 << 8) | (1 << 9) | (1 << 10);
    let mut ctx = BoardContext::new(Grid::new(6, 3, region).unwrap(), 100);
    for intruder in [0, 1 << 8] {
        let config = Config {
            board: Board([intruder, region & !opening]),
            turn: Side::Defense,
            ban: None,
            goals: 1,
        };
        // An empty four-point path already lives by answering at a
        // middle point. With 8 occupied the defender has to act now.
        let target = config.board.stones(Side::Defense);
        assert!(!ctx
            .grid
            .has_two_sealed_pockets(config.board, target, opening & !intruder));
        assert_eq!(
            ctx.terminal(config, false),
            Ok((intruder == 0).then_some(Side::Defense))
        );

        // Closing point 9 separates a two-point pocket from point 10.
        // The larger pocket can contain an attacker with one liberty.
        let child = ctx
            .generate_children(config, true)
            .find(|child| child.movement == Move::Play(9))
            .unwrap();
        assert_eq!(child.terminal, Some(Side::Defense));
        assert_eq!(ctx.terminal(child.config, false), Ok(Some(Side::Defense)));
    }
}

#[test]
fn joining_a_target_with_two_isolated_eyes_certifies_life() {
    let grid = Grid::new(3, 3, 0b111_111_111).unwrap();
    let mut ctx = BoardContext::new(grid, 100);
    let root = Config {
        board: Board([0, 0b101_101_101]),
        turn: Side::Defense,
        goals: 1,
        ban: None,
    };
    let child = ctx
        .generate_children(root, true)
        .find(|child| child.movement == Move::Play(4))
        .unwrap();
    assert_eq!(child.terminal, Some(Side::Defense));
    assert_eq!(ctx.terminal(child.config, false), Ok(Some(Side::Defense)));
}

#[test]
fn only_a_limit_can_leave_optional_work_unfinished() {
    assert_eq!(optional_work(Ok(7)), Ok(Some(7)));
    assert_eq!(optional_work::<()>(Err(Stop::Limit)), Ok(None));
    for stop in [
        Stop::Error("work limit reached"),
        Stop::RootProven(Side::Defense),
    ] {
        assert_eq!(optional_work::<()>(Err(stop)), Err(stop));
    }
}

#[test]
fn point_dame_respects_the_eye_frontier_and_keeps_legal_openings() {
    // Black is the target. With C5 filled, B4 and C4 are dame, but D4
    // can secure an eye at E4. With C5 vacant, C4 loses target contact.
    // Then even B4 matters: it can make C4 a liberty of the target.
    let mut grid = Grid::new(7, 7, (1 << 35) - 1).unwrap();
    let wall = (0xf << 28) | (0x7f << 35);
    let first_two: Bits = 0b11 << 22;
    let d4 = 1 << 24;
    for c5 in [0, 1 << 16] {
        let empty = (1 << 8) | (0xf << 22) | c5;
        let board = Board([wall, grid.region & !(empty | wall)]);
        let goals = 1;
        grid.validate(board, goals).unwrap();
        grid.anchor_walls(board, goals);
        let expected = if c5 == 0 { first_two } else { 0 };
        assert_eq!(
            defense_order::defensive_dame(&grid, board, wall, grid.region),
            expected
        );
        // D5 still needs a whole region on the hypothetical board.
        assert_eq!(
            defense_order::whole_dame(&grid, board, wall, grid.region),
            0
        );
        assert_eq!(
            defense_order::redundant_attack_dame(&grid, board, wall, grid.region),
            expected
        );
        if c5 == 0 {
            // Without D4 in the candidates retain only B4. Geometry still
            // uses all of XQ, so C4 does not cease to be dame.
            assert_eq!(
                defense_order::redundant_attack_dame(&grid, board, wall, grid.region & !d4),
                1 << 23
            );
        }
        for turn in [Side::Defense, Side::Attack] {
            let root = Config {
                board,
                goals,
                turn,
                ban: None,
            };
            let before_pass = Config {
                turn: turn.other(),
                ..root
            };
            for (start, prefix) in [(root, &[][..]), (before_pass, &[Move::Pass][..])] {
                let mut search = Search::new(grid.clone(), 100_000, ProofMode::OnDemand);
                let (_, legal, report) = search
                    .continuation(start, prefix, Some(OutputMode::InitialValues))
                    .unwrap();
                let initial = report.unwrap().unwrap().initial.unwrap();
                assert!(initial.iter().map(|&(m, _)| m).eq(legal));
                let at = |q| initial.iter().find(|(m, _)| *m == Move::Play(q)).unwrap().1;
                assert_eq!(at(24), board_result(turn));
                for q in [22, 23] {
                    let value = if c5 == 0 && turn == Side::Defense {
                        Value::Dead
                    } else {
                        Value::Alive
                    };
                    assert_eq!(at(q), value);
                    // Fix the displayed move in the same history and solve it independently.
                    let mut moves = prefix.to_vec();
                    moves.push(Move::Play(q));
                    let mut trial = Search::new(grid.clone(), 100_000, ProofMode::OnDemand);
                    let (_, _, fixed) = trial
                        .continuation(start, &moves, Some(OutputMode::Value))
                        .unwrap();
                    assert_eq!(fixed.unwrap().unwrap().value, at(q));
                }
            }
        }
    }
}

#[test]
fn point_dame_applies_to_unmarked_split_and_merged_chains() {
    // F7 and G6 separate G7 from A7. Connecting at F7 puts both markers
    // on one chain without changing the dame frontier at B4 and C4.
    let mut grid = Grid::new(7, 7, (1 << 35) - 1).unwrap();
    let wall = (0xf << 28) | (0x7f << 35);
    let a7 = 1;
    let f7 = 1 << 5;
    let g7 = 1 << 6;
    let g6 = 1 << 13;
    let empty = (1 << 8) | (0xf << 22) | f7 | g6;
    let split = Board([wall, grid.region & !(empty | wall)]);
    let merged = Board([wall, split.stones(Side::Defense) | f7]);
    let b4_c4 = 0b11 << 22;
    grid.validate(split, a7 | g7).unwrap();
    grid.anchor_walls(split, a7 | g7);
    for (board, goals) in [
        (split, a7 | g7),
        (split, g7),
        (split, a7),
        (merged, a7 | g7),
    ] {
        for turn in [Side::Attack, Side::Defense] {
            let c = Config {
                board,
                turn,
                goals,
                ban: None,
            };
            let ctx = BoardContext::new(grid.clone(), 100_000);
            for q in points(b4_c4 | (1 << 24)) {
                let at_q = |child: BoardMove| child.movement == Move::Play(q);
                assert!(ctx
                    .generate_legal_children_in(c, false, grid.region)
                    .any(at_q));
                assert_eq!(
                    ctx.generate_children_in(c, false, grid.region).any(at_q),
                    q == 24
                );
            }
        }
    }
}
