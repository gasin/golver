use super::super::board_graph::BoardNode;
use super::*;
use crate::solver::spec_engine::{Board, Child, Epoch, Grid, Position, Search};

#[test]
fn free_win_is_a_one_move_proof_not_a_board_terminal() {
    let attack = Config {
        board: Board([1 << 5, 1 << 8]),
        goals: 1 << 8,
        turn: Side::Attack,
        ban: None,
    };
    let root = Config {
        turn: Side::Defense,
        ..attack
    };
    let mut ctx = BoardContext::new(Grid::new(3, 3, 511).unwrap(), 1000);
    let mut graph = BoardBuilder::new(&mut ctx, root, false).unwrap();
    graph.enable_phase_proofs(true);
    graph.defer_placements = true;
    let id = graph
        .register_position(attack, &mut ctx.metrics.board_layouts)
        .unwrap() as usize;
    graph.index.terminals[0] = Some(None);
    assert_eq!(
        graph.expand_or_win(&mut ctx, id, true).unwrap(),
        Some(Move::Play(7))
    );
    assert_eq!(graph.layout_count(), 1);
    assert_eq!(graph.known_terminal(id), Some(None));
    for ko in [false, true] {
        let proof = graph.phase_proof(id, ko).unwrap();
        assert_eq!((proof.winner, proof.distance), (Side::Attack, 1));
    }
    let paid = Config {
        ban: Some(7),
        ..attack
    };
    let id = graph
        .register_position(paid, &mut ctx.metrics.board_layouts)
        .unwrap() as usize;
    assert_eq!(graph.expand_or_win(&mut ctx, id, true).unwrap(), None);
    let edges = &graph.edges[graph.nodes[id].edges()];
    assert!(edges
        .iter()
        .any(|e| e.movement() == Move::Pass && !e.deferred()));
    assert!(edges
        .iter()
        .any(|e| e.movement() == Move::Play(7) && !e.deferred()));
    assert!(graph.phase_proof(id, false).is_none());
}

#[test]
fn unresolved_moves_count_until_attached_and_attach_only_once() {
    let root = Config {
        board: Board([0, 1 << 12]),
        goals: 1 << 12,
        turn: Side::Defense,
        ban: None,
    };
    let mut ctx = BoardContext::new(Grid::new(5, 5, (1 << 25) - 1).unwrap(), 10000);
    let mut graph = BoardBuilder::new(&mut ctx, root, false).unwrap();
    graph.enable_phase_proofs(true);
    graph.defer_placements = true;
    graph.expand(&mut ctx, 0).unwrap();
    assert!(graph.edges.iter().all(|e| !e.deferred()));
    let attack = Config {
        turn: Side::Attack,
        ..root
    };
    let id = graph
        .register_position(attack, &mut ctx.metrics.board_layouts)
        .unwrap();
    graph.expand(&mut ctx, id as usize).unwrap();
    let moves = &graph.edges[graph.nodes[id as usize].edges()];
    let movement = moves.iter().find(|e| e.deferred()).unwrap().movement();
    let config = ctx
        .generate_children(attack, true)
        .find(|child| child.movement == movement)
        .unwrap()
        .config;
    let before = graph.layout_count();
    let child = graph
        .materialize(id, movement, config, &mut ctx.metrics.board_layouts)
        .unwrap();
    assert_eq!(graph.config(child as usize), config);
    assert_eq!(
        graph
            .materialize(id, movement, config, &mut ctx.metrics.board_layouts)
            .unwrap(),
        child
    );
    assert_eq!(graph.layout_count(), before + 1);
    assert_eq!(graph.layout_count() as u64, ctx.metrics.board_layouts);
    graph.prove_terminal(child as usize, Side::Attack).unwrap();
    for ko in [false, true] {
        let proof = graph.phase_proof(id as usize, ko).unwrap();
        assert_eq!((proof.winner, proof.distance), (Side::Attack, 1));
    }
}

#[test]
fn deferred_and_eager_initial_values_match_on_small_boards() {
    let mut compared = 0;
    for mut layout in 0..3u32.pow(6) {
        let mut board = Board([0, 0]);
        for q in 0..6 {
            match layout % 3 {
                1 => board.0[0] |= 1 << q,
                2 => board.0[1] |= 1 << q,
                _ => {}
            }
            layout /= 3;
        }
        let goals = board.0[1] & board.0[1].wrapping_neg();
        let grid = Grid::new(3, 2, 63).unwrap();
        if grid.validate(board, goals).is_err() {
            continue;
        }
        for turn in [Side::Attack, Side::Defense] {
            let root = Config {
                board,
                goals,
                turn,
                ban: None,
            };
            let mut ctx = BoardContext::new(grid.clone(), 100000);
            if ctx.terminal(root, true).unwrap().is_some() {
                continue;
            }
            let run = |defer| {
                let mut s = Search::new(grid.clone(), 100000, true);
                let mut graph = BoardBuilder::new(&mut s.board, root, false).unwrap();
                graph.enable_phase_proofs(false);
                graph.defer_placements = defer;
                s.pending_graph = Some(Box::new(graph));
                let p = Position {
                    node: Some(0),
                    ..Position::root(root)
                };
                let mut values = s.initial_values(p, Epoch::default()).unwrap();
                values.extend(s.extra_initial_values(p, &mut Epoch::default()).unwrap());
                values
            };
            let values = run(true);
            assert_eq!(run(false), values, "{root:?}");
            // The unrestricted legal generator is independent of the split
            // between graph edges and omitted moves at the displayed root.
            let legal: Vec<_> = ctx
                .generate_legal_children_in(root, true, grid.region)
                .map(|child| child.movement)
                .collect();
            assert_eq!(values.len(), legal.len(), "{root:?}");
            for movement in legal {
                assert_eq!(
                    values.iter().filter(|(m, _)| *m == movement).count(),
                    1,
                    "{root:?} {movement:?}"
                );
            }
            compared += 1;
        }
    }
    assert!(compared > 100);
}

#[test]
fn a_winning_child_needs_no_sibling_layouts() {
    let grid = Grid::new(3, 3, 0x1ff).unwrap();
    let attack = Config {
        board: Board([1 << 5, 1 << 8]),
        goals: 1 << 8,
        turn: Side::Attack,
        ban: None,
    };
    let root = Config {
        turn: Side::Defense,
        ..attack
    };
    let mut ctx = BoardContext::new(grid.clone(), 1000);
    let mut graph = BoardBuilder::new(&mut ctx, root, false).unwrap();
    let id = graph
        .register_position(attack, &mut ctx.metrics.board_layouts)
        .unwrap() as usize;
    graph.index.terminals[0] = Some(None);
    let first = ctx.generate_children(attack, true).next().unwrap();
    assert_ne!(first.movement, Move::Play(7));
    graph.expand(&mut ctx, id).unwrap();

    let edges = &graph.edges[graph.nodes[id].edges()];
    assert_eq!(edges.last().unwrap().movement(), Move::Play(7));
    assert_eq!(edges.len(), 1);
    assert_eq!(graph.layout_count(), 2);
}

#[test]
fn pass_reuses_the_layout_key_through_index_growth() {
    let config = Config {
        board: Board([1, 6]),
        turn: Side::Attack,
        ban: Some(3),
        goals: 2,
    };
    let mut index = BoardIndex::default();
    let mut nodes = BoardNodes::default();
    let root = index.node(config, &mut nodes).unwrap();
    let board = nodes[root as usize].board_id;
    let passed = Config {
        turn: Side::Defense,
        ban: None,
        ..config
    };
    let after_pass = index.node_on_board(board, passed, &mut nodes).unwrap();
    assert_ne!(after_pass, root);
    assert_eq!(index.layouts.len(), 1);
    assert_eq!(nodes[after_pass as usize].config(&index.layouts), passed);

    for point in 3..80 {
        let other = Config {
            board: Board([1 << point, 6]),
            ..config
        };
        index.node(other, &mut nodes).unwrap();
    }
    assert_eq!(index.node(config, &mut nodes).unwrap(), root);
    assert_eq!(index.node(passed, &mut nodes).unwrap(), after_pass);
    let other_goal = index
        .node(Config { goals: 4, ..config }, &mut nodes)
        .unwrap();
    assert_ne!(nodes[other_goal as usize].board_id, board);
}

#[test]
fn a_late_proof_cannot_cross_an_active_ancestor() {
    let config = Config {
        board: Board([1, 2]),
        turn: Side::Attack,
        ban: None,
        goals: 2,
    };
    let mut search = Search::new(Grid::new(2, 2, 15).unwrap(), 100, true);
    let mut graph = BoardBuilder::new(&mut search.board, config, true).unwrap();
    graph.enable_phase_proofs(true);
    let defender = Config {
        turn: Side::Defense,
        ..config
    };
    graph.nodes.push(BoardNode::new(defender, 0)).unwrap();
    graph.nodes.push(BoardNode::new(config, 0)).unwrap();
    let ancestor = Position {
        node: Some(0),
        ..Position::root(config)
    };
    let current = Position {
        node: Some(1),
        ..Position::root(defender)
    };
    let mut epoch = Epoch::default();
    epoch.push(ancestor, None);

    // 1 needs to pass through the already visited 0 to reach terminal 2.
    graph.nodes[0].start_edges(0);
    graph.nodes[1].start_edges(1);
    graph.nodes[0].set_counts([1; 2]);
    graph.nodes[1].set_counts([1; 2]);
    graph.edges = [2, 0]
        .into_iter()
        .map(|child| BoardEdge::new(child, None, false))
        .collect();
    let proofs = graph.root_proofs.as_mut().unwrap();
    proofs
        .expanded(0, &graph.nodes, &graph.edges, true)
        .unwrap();
    proofs
        .expanded(1, &graph.nodes, &graph.edges, true)
        .unwrap();
    graph.prove_terminal(2, Side::Attack).unwrap();
    search.pending_graph = Some(Box::new(graph));

    assert!(search.accepted_proof(current, &epoch).is_none());
    assert_eq!(
        search
            .accepted_proof(current, &Epoch::default())
            .unwrap()
            .distance,
        2
    );

    let children = [Child {
        movement: Move::Pass,
        node: Some(1),
        config: defender,
        irreversible: false,
        irreversible_if_fresh: false,
        priority: 3,
        large_atari: false,
    }];
    assert_eq!(
        search.prove_children(ancestor, &epoch, &children, &mut [false; 129]),
        None
    );
    let mut epoch = Epoch::default();
    epoch.push(current, None);
    assert_eq!(
        search.prove_children(ancestor, &epoch, &children, &mut [false; 129]),
        None
    );
    assert_eq!(
        search.prove_children(ancestor, &Epoch::default(), &children, &mut [false; 129]),
        Some(Move::Pass),
    );

    let returning = [Child {
        movement: Move::Play(0),
        node: Some(0),
        config,
        irreversible: false,
        irreversible_if_fresh: false,
        priority: 3,
        large_atari: false,
    }];
    let mut losses = [false; 129];
    let mut before_return = Epoch::default();
    before_return.push(ancestor, None);
    assert_eq!(
        search.prove_children(current, &before_return, &returning, &mut losses),
        None,
    );
    assert!(!losses[0]);
    assert_eq!(
        search.prove_children(current, &Epoch::default(), &returning, &mut losses),
        None,
    );
    assert!(losses[0]);
}

#[test]
fn search_metrics_count_pass_candidates_and_share_the_same_board_layout() {
    let grid = Grid::new(2, 2, 0).unwrap();
    let config = Config {
        board: Board([0, 1]),
        turn: Side::Defense,
        goals: 1,
        ban: None,
    };
    let mut search = Search::new(grid, 100, true);
    let mut graph = BoardBuilder::new(&mut search.board, config, false).unwrap();
    graph.index.terminals[0] = Some(None);
    graph.expand(&mut search.board, 0).unwrap();
    graph.expand(&mut search.board, 1).unwrap();
    assert_eq!(search.board.metrics.generated_moves.get(), 2);
    assert_eq!(search.board.metrics.board_layouts, 1);
    assert_eq!(search.board.metrics.board_states, 2);

    search.pending_graph = Some(Box::new(graph));
    let root = Position {
        node: Some(0),
        ..Position::root(config)
    };
    assert_eq!(search.children(root).unwrap().len(), 1);
    assert_eq!(search.board.metrics.generated_moves.get(), 2);
}
