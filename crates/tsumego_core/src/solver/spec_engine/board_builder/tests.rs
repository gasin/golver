use super::super::board_graph::BoardNode;
use super::*;
use crate::solver::spec_engine::{Board, Child, Epoch, Grid, Position, ProofMode, Search, Step};

#[test]
fn on_demand_proofs_only_apply_in_the_starting_ko_phase() {
    let mut root = Position::root(Config {
        board: Board([0, 1 << 12]),
        goals: 1 << 12,
        turn: Side::Defense,
        ban: None,
    });
    for (pass, ko) in [(true, true), (false, true), (false, false)] {
        root.resources.pass = pass;
        root.resources.ko = ko;
        for goal in [RootGoal::BestValue, RootGoal::AllMoves] {
            let mut ctx = BoardContext::new(Grid::new(5, 5, (1 << 25) - 1).unwrap(), 1000);
            let mut graph = BoardBuilder::on_demand(&mut ctx, &root, goal).unwrap();
            graph.prove_terminal(0, Side::Defense).unwrap();
            assert_eq!(graph.phase_proof(0, ko).unwrap().winner, Side::Defense);
            assert!(graph.phase_proof(0, !ko).is_none());
        }
    }
}

#[test]
fn free_win_is_a_one_move_proof_not_a_board_terminal() {
    for ko in [false, true] {
        check_one_move_proof(ko);
    }
}

fn check_one_move_proof(ko: bool) {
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
    let mut position = Position::root(root);
    position.resources.pass = ko;
    position.resources.ko = ko;
    let mut graph = BoardBuilder::on_demand(&mut ctx, &position, RootGoal::BestValue).unwrap();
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
    let proof = graph.phase_proof(id, ko).unwrap();
    assert_eq!((proof.winner, proof.distance), (Side::Attack, 1));
    assert!(!graph.nodes[id].expanded());
    graph.expand(&mut ctx, id).unwrap();
    let edges = &graph.edges[graph.nodes[id].edges()];
    assert_eq!(edges.len(), 1);
    assert_eq!(edges[0].movement(), Move::Play(7));
    assert_eq!(
        graph.known_terminal(edges[0].child() as usize),
        Some(Some(Side::Attack))
    );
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
    if ko {
        assert_eq!(graph.phase_proof(id, true).unwrap().winner, Side::Attack);
    }
}

#[test]
fn unresolved_moves_count_until_attached_and_attach_only_once() {
    for ko in [false, true] {
        check_deferred_attachment(ko);
    }
}

fn check_deferred_attachment(ko: bool) {
    let root = Config {
        board: Board([0, 1 << 12]),
        goals: 1 << 12,
        turn: Side::Defense,
        ban: None,
    };
    let mut search = Search::new(
        Grid::new(5, 5, (1 << 25) - 1).unwrap(),
        10_000,
        ProofMode::OnDemand,
    );
    let ctx = &mut search.board;
    let mut position = Position::root(root);
    position.resources.pass = ko;
    position.resources.ko = ko;
    let mut graph = BoardBuilder::on_demand(ctx, &position, RootGoal::AllMoves).unwrap();
    graph.expand(ctx, 0).unwrap();
    assert!(graph.edges.iter().all(|e| !e.deferred()));
    let attack = Config {
        turn: Side::Attack,
        ban: Some(0),
        ..root
    };
    let id = graph
        .register_position(attack, &mut ctx.metrics.board_layouts)
        .unwrap();
    graph.expand(ctx, id as usize).unwrap();
    search.graph = Some(Box::new(graph));
    let parent = Position {
        config: attack,
        node: Some(id),
        ..position
    };
    // Excluding a paid move must not renumber later edges. Ranking can
    // also move a candidate away from its original position.
    let mut children = search.children(parent).unwrap();
    assert_eq!(children.iter().any(|c| c.movement == Move::Play(0)), ko);
    children.reverse();
    let pending = children.iter().find(|child| child.node.is_none()).unwrap();
    let graph = search.graph.as_deref_mut().unwrap();
    let ctx = &mut search.board;
    let before = graph.layout_count();
    let child = graph
        .materialize(id, pending, &mut ctx.metrics.board_layouts)
        .unwrap();
    assert_eq!(graph.config(child as usize), pending.config);
    let edges = &graph.edges[graph.nodes[id as usize].edges()];
    let attached = edges
        .iter()
        .find(|edge| edge.movement() == pending.movement)
        .unwrap();
    assert_eq!(attached.child(), child);
    assert_eq!(
        graph
            .materialize(id, pending, &mut ctx.metrics.board_layouts)
            .unwrap(),
        child
    );
    assert_eq!(graph.layout_count(), before + 1);
    assert_eq!(graph.layout_count() as u64, ctx.metrics.board_layouts);
    graph.prove_terminal(child as usize, Side::Attack).unwrap();
    let proof = graph.phase_proof(id as usize, ko).unwrap();
    assert_eq!((proof.winner, proof.distance), (Side::Attack, 1));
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
                let mut s = Search::new(grid.clone(), 100000, ProofMode::OnDemand);
                let mut graph = BoardBuilder::new(&mut s.board, root, RootGoal::AllMoves).unwrap();
                graph.defer_placements = defer;
                s.graph = Some(Box::new(graph));
                let p = Position {
                    node: Some(0),
                    ..Position::root(root)
                };
                let output = s.initial_in_history(p, Epoch::default()).unwrap();
                assert!(s.initial_progress.is_empty());
                output.initial.unwrap()
            };
            let values = run(true);
            assert_eq!(run(false), values, "{root:?}");
            // The unrestricted legal generator is independent of the split
            // between graph edges and omitted moves at the displayed root.
            let legal: Vec<_> = ctx
                .generate_legal_children_in(root, true, grid.region)
                .map(|child| child.movement)
                .collect();
            assert_eq!(
                values.iter().map(|&(m, _)| m).collect::<Vec<_>>(),
                legal,
                "{root:?}"
            );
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
    let mut graph = BoardBuilder::new(&mut ctx, root, RootGoal::AllMoves).unwrap();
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
fn child_proofs_respect_revisits_resets_and_the_active_ko_phase() {
    let root = Config {
        board: Board([1, 2]),
        goals: 2,
        ban: None,
        turn: Side::Defense,
    };
    let mut ctx = BoardContext::new(Grid::new(2, 2, 15).unwrap(), 100);
    let mut graph = BoardBuilder::new(&mut ctx, root, RootGoal::AllMoves).unwrap();
    for turn in [Side::Attack, Side::Defense] {
        graph
            .nodes
            .push(BoardNode::new(Config { turn, ..root }, 0))
            .unwrap();
    }
    graph
        .root_proofs
        .win_in_one(0, Side::Defense, &graph.nodes)
        .unwrap();
    graph
        .root_proofs
        .win_in_one(1, Side::Attack, &graph.nodes)
        .unwrap();
    graph
        .root_proofs
        .win_in_one(2, Side::Defense, &graph.nodes)
        .unwrap();
    let mut epoch = Epoch::default();
    let p = Position {
        node: Some(0),
        ..Position::root(root)
    };
    let previous = epoch.push(p);
    let mut checks = epoch.proofs(&graph, true);
    assert!(checks.child(0, false).is_none());
    assert!(checks.child(0, true).is_some());
    assert!(checks.child(1, false).is_some()); // Opposite winner.
    assert!(checks.child(2, false).is_some()); // Equal rank.
    assert!(epoch.proofs(&graph, false).child(0, true).is_none());
    epoch.pop(p, previous);
    assert!(epoch.proofs(&graph, true).child(0, false).is_some());

    // Board terminals take precedence over repetition.
    let mut terminal = BoardBuilder::new(&mut ctx, root, RootGoal::AllMoves).unwrap();
    terminal.prove_terminal(0, Side::Attack).unwrap();
    epoch.push(p);
    assert_eq!(
        epoch
            .proofs(&terminal, true)
            .child(0, false)
            .unwrap()
            .distance,
        0
    );
}

#[test]
fn a_late_proof_cannot_cross_an_active_ancestor() {
    let config = Config {
        board: Board([1, 2]),
        turn: Side::Attack,
        ban: None,
        goals: 2,
    };
    let mut search = Search::new(Grid::new(2, 2, 15).unwrap(), 100, ProofMode::OnDemand);
    let mut graph = BoardBuilder::new(&mut search.board, config, RootGoal::BestValue).unwrap();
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
    epoch.push(ancestor);

    // 1 needs to pass through the already visited 0 to reach terminal 2.
    graph.nodes[0].start_edges(0);
    graph.nodes[1].start_edges(1);
    graph.nodes[0].set_counts([1; 2]);
    graph.nodes[1].set_counts([1; 2]);
    graph.edges = [2, 0]
        .into_iter()
        .map(|child| BoardEdge::new(child, None, false))
        .collect();
    let proofs = &mut graph.root_proofs;
    proofs
        .expanded(0, &graph.nodes, &graph.edges, true)
        .unwrap();
    proofs
        .expanded(1, &graph.nodes, &graph.edges, true)
        .unwrap();
    graph.prove_terminal(2, Side::Attack).unwrap();
    search.graph = Some(Box::new(graph));

    assert!(search.accepted_proof(current, &epoch).is_none());
    assert_eq!(
        search
            .accepted_proof(current, &Epoch::default())
            .unwrap()
            .distance,
        2
    );

    let children = [Child {
        edge_offset: None,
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
    epoch.push(current);
    assert_eq!(
        search.prove_children(ancestor, &epoch, &children, &mut [false; 129]),
        None
    );
    assert_eq!(
        search.prove_children(ancestor, &Epoch::default(), &children, &mut [false; 129]),
        Some(Move::Pass),
    );

    let returning = [Child {
        edge_offset: None,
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
    before_return.push(ancestor);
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
    let mut search = Search::new(grid, 100, ProofMode::OnDemand);
    let mut graph = BoardBuilder::new(&mut search.board, config, RootGoal::AllMoves).unwrap();
    graph.index.terminals[0] = Some(None);
    graph.expand(&mut search.board, 0).unwrap();
    graph.expand(&mut search.board, 1).unwrap();
    assert_eq!(search.board.metrics.generated_moves.get(), 2);
    assert_eq!(search.board.metrics.board_layouts, 1);
    assert_eq!(search.board.metrics.board_states, 2);

    search.graph = Some(Box::new(graph));
    let root = Position {
        node: Some(0),
        ..Position::root(config)
    };
    assert_eq!(search.children(root).unwrap().len(), 1);
    assert_eq!(search.board.metrics.generated_moves.get(), 2);
}

#[test]
fn wall_closure_shares_a_layout_without_erasing_trial_stones() {
    // 7 .......   outside XQ
    // 6 XXXXXXX
    // 5 ...X...
    // 4 .OO*.O.   B4 is the target, Black closes the wall at D4
    // 3 .O.X...
    // 2 ...X..X
    // 1 ...X...
    let target = 1 << 22;
    let white = 1 << 26;
    let black = 1 << 41;
    let cut = 24;
    let domain = ((1 << 49) - 1) & !0x7f;
    let wall = (0x7f << 7) | (1 << 17) | (1 << 31) | (1 << 38) | (1 << 45);
    let group = target | (1 << 23) | (1 << 29);
    let root = Config {
        board: Board([wall | black, group | white]),
        goals: target,
        turn: Side::Attack,
        ban: None,
    };
    let mut grid = Grid::new(7, 7, domain).unwrap();
    grid.validate(root.board, target).unwrap();
    grid.anchor_walls(root.board, target);
    assert_eq!(grid.project_sealed_area(root), root);
    let mut ctx = BoardContext::new(grid, 10000);
    let mut graph = BoardBuilder::new(&mut ctx, root, RootGoal::AllMoves).unwrap();
    let other = Config {
        board: Board([wall, group]),
        ..root
    };
    let second = graph
        .register_position(other, &mut ctx.metrics.board_layouts)
        .unwrap();
    // E3 extends the lower arm of the wall on the side away from B4.
    let thicker = Config {
        board: Board([wall | (1 << 32), group]),
        ..root
    };
    let third = graph
        .register_position(thicker, &mut ctx.metrics.board_layouts)
        .unwrap();
    assert_ne!(second, 0);
    assert_ne!(third, second);
    let mut close = |id: usize| {
        graph.expand(&mut ctx, id).unwrap();
        graph.edges[graph.nodes[id].edges()]
            .iter()
            .find(|e| e.movement() == Move::Play(cut))
            .unwrap()
            .child()
    };
    let after = close(0);
    assert_eq!(after, close(second as usize));
    assert_eq!(after, close(third as usize));
    let local = graph.config(after as usize);
    let back = (2..7).fold(0, |area, row| area | (0b1110000 << (row * 7)));
    assert_eq!(local.board, Board([wall | (1 << cut) | back, group]));
    assert_eq!(ctx.grid.project_sealed_area(local), local);
    // C3 changes the target-facing boundary and must remain distinguishable.
    let inside = Config {
        board: Board([local.board.0[0] | (1 << 30), group]),
        ..local
    };
    assert_ne!(ctx.grid.project_sealed_area(inside), local);
    let trial = ctx
        .generate_legal_children_in(root, true, domain)
        .find(|c| c.movement == Move::Play(cut))
        .unwrap();
    assert!(trial.irreversible);
    assert_eq!(
        trial.config.board,
        Board([wall | black | (1 << cut), group | white])
    );
    let step = Step::replay(&ctx.grid, root.board, root, Move::Play(cut)).unwrap();
    assert_eq!(step.board, trial.config.board);
    assert_ne!(step.board, local.board);
    let pass = Step::replay(&ctx.grid, step.board, local, Move::Pass).unwrap();
    assert_eq!(pass.board, trial.config.board);
    let reachable = |c: Config| {
        ctx.grid
            .region_with_walls(c, ctx.grid.current_walls(c.board))
    };
    assert_eq!(reachable(trial.config), reachable(local));
    assert_eq!(ctx.grid.current_walls(local.board)[0], local.board.0[0]);
    let both = Config {
        goals: target | white,
        ..trial.config
    };
    assert_eq!(ctx.grid.project_sealed_area(both), both);
}

#[test]
fn wall_projection_preserves_a_ko_after_one_target_is_captured() {
    // O.XO*O   * captures the right marker and leaves a ko at index 3
    // ..XXO.
    // XXXXXX
    // ......   outside XQ
    let root = Config {
        board: Board([
            (1 << 2) | (3 << 8) | (0x3f << 12),
            1 | (1 << 3) | (1 << 5) | (1 << 10),
        ]),
        goals: 1 | (1 << 3),
        turn: Side::Attack,
        ban: None,
    };
    let domain = (1 << 18) - 1;
    let mut grid = Grid::new(6, 4, domain).unwrap();
    grid.validate(root.board, root.goals).unwrap();
    grid.anchor_walls(root.board, root.goals);
    let ctx = BoardContext::new(grid, 1000);
    let capture = ctx
        .generate_legal_children_in(root, true, domain)
        .find(|child| child.movement == Move::Play(4))
        .unwrap();
    assert!(capture.irreversible);
    let after = capture.config;
    assert_eq!(after.goals, 1);
    assert_eq!(after.ban, Some(3));
    assert_eq!(ctx.grid.project_sealed_area(after), after);
    let cleared = Config { ban: None, ..after };
    assert_ne!(ctx.grid.project_sealed_area(cleared), cleared);
}

#[test]
fn wall_boundary_distinguishes_a_reachable_notch() {
    // Initial wall is row 6 only. Compare two later positions in one game.
    //    ABCDEFG        ABCDEFG
    // 7  .......        .......   outside XQ
    // 6  XXXXXXX        XXXXXXX
    // 5  ...X...        ....X..   C5 reaches D5 only on the right
    // 4  .OOX...        .OOXX..
    // 3  .OXX...        .OXX...
    // 2  ...X...        ...X...
    // 1  ...X...        ...X...
    let row = 0x7f << 7;
    let group = (1 << 22) | (1 << 23) | (1 << 29);
    let domain = ((1 << 49) - 1) & !0x7f;
    let mut grid = Grid::new(7, 7, domain).unwrap();
    let target = 1 << 22;
    grid.anchor_walls(Board([row, group]), target);
    let c5 = 1 << 16;
    let d5 = 1 << 17;
    let base = row | (1 << 24) | (1 << 30) | (1 << 31) | (1 << 38) | (1 << 45);
    let left = base | d5;
    let right = base | (1 << 18) | (1 << 25);
    let make = |stones| Config {
        board: Board([stones, group]),
        goals: target,
        turn: Side::Defense,
        ban: None,
    };
    let area = |c: Config| grid.region_with_walls(c, grid.current_walls(c.board));
    assert_eq!(area(make(right)) ^ area(make(left)), d5);
    let a = grid.project_sealed_area(make(left));
    let b = grid.project_sealed_area(make(right));
    assert_eq!(a.board.0[0] ^ b.board.0[0], d5);
    assert!(a.layout() != b.layout());
    let ctx = BoardContext::new(grid.clone(), 1000);
    // White D5 is legal, but a black reply at C5 would seal it off.
    // R3 skips it only during internal search without a ko ban.
    assert!(!ctx
        .generate_children(b, true)
        .any(|m| m.movement == Move::Play(17)));
    assert!(ctx
        .generate_children(Config { ban: Some(0), ..b }, true)
        .any(|m| m.movement == Move::Play(17)));
    assert!(ctx
        .generate_legal_children_in(make(right), true, domain)
        .any(|m| m.movement == Move::Play(17)));
    // Move the black stone from C3 to C5 on both boards. D5 is now
    // inaccessible. Closing at D4 must intern the same node in both lines.
    let left = (left & !(1 << 30)) | c5;
    let right = (right & !(1 << 30)) | c5;
    assert_eq!(area(make(left)), area(make(right)));
    assert_eq!(
        grid.project_sealed_area(make(left)),
        grid.project_sealed_area(make(right))
    );
    assert!(!ctx
        .generate_legal_children_in(make(right), true, domain)
        .any(|m| m.movement == Move::Play(17)));
    let before = |stones: u128| Config {
        turn: Side::Attack,
        ..make(stones & !(1 << 24))
    };
    let mut ctx = ctx;
    let mut graph = BoardBuilder::new(&mut ctx, before(left), RootGoal::AllMoves).unwrap();
    let other = graph
        .register_position(before(right), &mut ctx.metrics.board_layouts)
        .unwrap();
    assert_ne!(other, 0);
    let mut close = |id: usize| {
        graph.expand(&mut ctx, id).unwrap();
        graph.edges[graph.nodes[id].edges()]
            .iter()
            .find(|e| e.movement() == Move::Play(24))
            .unwrap()
            .child()
    };
    let id = close(0);
    assert_eq!(id, close(other as usize));
    assert_eq!(
        graph.config(id as usize),
        grid.project_sealed_area(make(right))
    );
}

#[test]
fn new_defenses_defer_registration_but_keep_the_nonterminal_check() {
    let root = Config {
        board: Board([0, 1 << 12]),
        goals: 1 << 12,
        turn: Side::Attack,
        ban: None,
    };
    let defense = Config {
        turn: Side::Defense,
        ..root
    };
    let mut search = Search::new(
        Grid::new(5, 5, (1 << 25) - 1).unwrap(),
        10000,
        ProofMode::OnDemand,
    );
    let ctx = &mut search.board;
    let mut graph =
        BoardBuilder::on_demand(ctx, &Position::root(root), RootGoal::AllMoves).unwrap();
    let parent = graph
        .register_position(defense, &mut ctx.metrics.board_layouts)
        .unwrap();
    let after = |q: usize| Config {
        board: Board([0, (1 << 12) | (1u128 << q)]),
        ..root
    };
    let existing = graph
        .register_position(after(0), &mut ctx.metrics.board_layouts)
        .unwrap();
    graph.expand(ctx, parent as usize).unwrap();
    let moves = &graph.edges[graph.nodes[parent as usize].edges()];
    let edge = |m| moves.iter().find(|e| e.movement() == m).unwrap();
    assert_eq!(edge(Move::Play(0)).child(), existing);
    assert_eq!(edge(Move::Pass).child(), 0);
    let play = Move::Play(11);
    assert!(edge(play).deferred());
    assert!(graph.index.existing_ordinary(after(11)).is_none());
    assert!(graph.phase_proof(parent as usize, true).is_none());
    search.graph = Some(Box::new(graph));
    let p = Position {
        node: Some(parent),
        ..Position::root(defense)
    };
    let mut children = search.children(p).unwrap();
    let child = children.iter_mut().find(|m| m.movement == play).unwrap();
    assert_eq!(child.config, after(11));
    assert_eq!(child.node, None);

    // Running out of budget must not mark the placement as checked.
    let graph = search.graph.as_deref_mut().unwrap();
    search.board.remaining = 0;
    assert_eq!(
        graph.inspect_deferred_defense(&mut search.board, parent, child),
        Err(Stop::Limit)
    );
    search.board.remaining = 100;
    assert_eq!(search.immediate_board_win(p, &mut children), Ok(None));
    let graph = search.graph.as_deref().unwrap();
    assert!(graph.index.existing_ordinary(after(11)).is_none());
    assert!(graph.phase_proof(parent as usize, true).is_none());
    search.board.remaining = 0;
    assert_eq!(search.immediate_board_win(p, &mut children), Ok(None));
    let child = children.iter().find(|m| m.movement == play).unwrap();
    let next = search.child_position(p, child).unwrap();
    let id = next.node.unwrap() as usize;
    let graph = search.graph.as_deref_mut().unwrap();
    assert_eq!(graph.config(id), after(11));
    assert_eq!(graph.known_terminal(id), Some(None));
    assert_eq!(
        graph.inspect_child_terminal(&mut search.board, id),
        Ok(None)
    );
}
