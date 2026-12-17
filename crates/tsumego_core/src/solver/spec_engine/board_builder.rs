//! Reachable board graph under construction, shared by finite proof and exact search.
use super::{
    board_graph::{board_proofs, BoardEdge, BoardGraph, BoardIndex, BoardNodes, BoardProof,
        Parents, RootProofs},
    BoardMove, Config, Move, Result, Search, Side,
};
mod closed_region;

pub(super) struct BoardBuilder {
    index: BoardIndex,
    pub(super) nodes: BoardNodes,
    pub(super) edges: Vec<BoardEdge>,
    value_only: bool,
    // Limited to the dynamic all-moves search. Full graph consumers need
    // all child IDs for reverse edges and strongly connected components.
    pub(super) defer_placements: bool,
    next: usize,
    root_proofs: Option<RootProofs>,
    no_ko_proofs: Option<RootProofs>,
    closed: Vec<bool>,
    moves: Vec<BoardMove>,
    region_scratch: closed_region::RegionScratch,
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::board_graph::BoardNode;
    use crate::solver::spec_engine::{Board, Child, Epoch, Grid, Position};

    #[test]
    fn free_win_is_a_one_move_proof_not_a_board_terminal() {
        let attack = Config {
            board: Board([1 << 5, 1 << 8]),
            goals: 1 << 8,
            turn: Side::Attack,
            ban: None,
        };
        let root = Config { turn: Side::Defense, ..attack };
        let mut search = Search::new(Grid::new(3, 3, 511).unwrap(), 1000, true, true);
        let mut graph = BoardBuilder::new(&mut search, root, false).unwrap();
        graph.enable_phase_proofs(true);
        graph.defer_placements = true;
        let id = graph.register_position(attack).unwrap() as usize;
        graph.index.terminals[0] = Some(None);
        assert_eq!(graph.expand_or_win(&mut search, id, true).unwrap(), Some(Move::Play(7)));
        assert_eq!(graph.layout_count(), 1);
        assert_eq!(graph.known_terminal(id), Some(None));
        for ko in [false, true] {
            let proof = graph.phase_proof(id, ko).unwrap();
            assert_eq!((proof.winner, proof.distance), (Side::Attack, 1));
        }
        let paid = Config { ban: Some(7), ..attack };
        let id = graph.register_position(paid).unwrap() as usize;
        assert_eq!(graph.expand_or_win(&mut search, id, true).unwrap(), None);
        let edges = &graph.edges[graph.nodes[id].edges()];
        assert!(edges.iter().any(|e| e.movement() == Move::Pass && !e.deferred()));
        assert!(edges.iter().any(|e| e.movement() == Move::Play(7) && !e.deferred()));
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
        let mut search = Search::new(Grid::new(5, 5, (1 << 25) - 1).unwrap(), 10000, true, true);
        let mut graph = BoardBuilder::new(&mut search, root, false).unwrap();
        graph.enable_phase_proofs(true);
        graph.defer_placements = true;
        graph.expand(&mut search, 0).unwrap();
        assert!(graph.edges.iter().all(|e| !e.deferred()));
        let attack = Config { turn: Side::Attack, ..root };
        let id = graph.register_position(attack).unwrap();
        graph.expand(&mut search, id as usize).unwrap();
        let moves = &graph.edges[graph.nodes[id as usize].edges()];
        let movement = moves.iter().find(|e| e.deferred()).unwrap().movement();
        let config = search.generate_children(attack, true)
            .find(|child| child.movement == movement).unwrap().config;
        let before = graph.layout_count();
        let child = graph.materialize(id, movement, config).unwrap();
        assert_eq!(graph.config(child as usize), config);
        assert_eq!(graph.materialize(id, movement, config).unwrap(), child);
        assert_eq!(graph.layout_count(), before + 1);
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
                let root = Config { board, goals, turn, ban: None };
                let mut search = Search::new(grid.clone(), 100000, true, true);
                if search.board_end(root, true).unwrap().is_some() {
                    continue;
                }
                let run = |defer| {
                    let mut s = Search::new(grid.clone(), 100000, true, true);
                    s.record_initial_values = true;
                    let mut graph = BoardBuilder::new(&mut s, root, false).unwrap();
                    graph.enable_phase_proofs(false);
                    graph.defer_placements = defer;
                    s.pending_graph = Some(Box::new(graph));
                    let p = Position { node: Some(0), ..Position::root(root) };
                    let mut values = s.initial_values(p, None, Epoch::default()).unwrap();
                    values.extend(s.extra_initial_values(p, &mut Epoch::default()).unwrap());
                    values
                };
                assert_eq!(run(false), run(true), "{root:?}");
                compared += 1;
            }
        }
        assert!(compared > 100);
    }

    #[test]
    fn a_winning_child_needs_no_sibling_layouts_without_trace_ties() {
        let grid = Grid::new(3, 3, 0x1ff).unwrap();
        let attack = Config {
            board: Board([1 << 5, 1 << 8]),
            goals: 1 << 8,
            turn: Side::Attack,
            ban: None,
        };
        let root = Config { turn: Side::Defense, ..attack };
        for full_trace in [false, true] {
            let mut search = Search::new(grid.clone(), 1000, true, true);
            search.full_trace = full_trace;
            let mut graph = BoardBuilder::new(&mut search, root, false).unwrap();
            let id = graph.register_position(attack).unwrap() as usize;
            graph.index.terminals[0] = Some(None);
            let first = search.generate_children(attack, true).next().unwrap();
            assert_ne!(first.movement, Move::Play(7));
            graph.expand(&mut search, id).unwrap();

            let edges = &graph.edges[graph.nodes[id].edges()];
            assert_eq!(edges.last().unwrap().movement(), Move::Play(7));
            assert_eq!(edges.len() == 1, !full_trace);
            if !full_trace {
                assert_eq!(graph.layout_count(), 2);
            }
        }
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
        let passed = Config { turn: Side::Defense, ban: None, ..config };
        let after_pass = index.node_on_board(board, passed, &mut nodes).unwrap();
        assert_ne!(after_pass, root);
        assert_eq!(index.layouts.len(), 1);
        assert_eq!(nodes[after_pass as usize].config(&index.layouts), passed);

        for point in 3..80 {
            let other = Config { board: Board([1 << point, 6]), ..config };
            index.node(other, &mut nodes).unwrap();
        }
        assert_eq!(index.node(config, &mut nodes).unwrap(), root);
        assert_eq!(index.node(passed, &mut nodes).unwrap(), after_pass);
        let other_goal = index.node(Config { goals: 4, ..config }, &mut nodes).unwrap();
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
        let mut search = Search::new(Grid::new(2, 2, 15).unwrap(), 100, true, true);
        let mut graph = BoardBuilder::new(&mut search, config, true).unwrap();
        graph.enable_phase_proofs(true);
        let defender = Config { turn: Side::Defense, ..config };
        graph.nodes.push(BoardNode::new(defender, 0)).unwrap();
        graph.nodes.push(BoardNode::new(config, 0)).unwrap();
        let ancestor = Position { node: Some(0), ..Position::root(config) };
        let current = Position { node: Some(1), ..Position::root(defender) };
        let mut epoch = Epoch::default();
        epoch.push(ancestor, None);

        // 1 needs to pass through the already visited 0 to reach terminal 2.
        graph.nodes[0].start_edges(0);
        graph.nodes[1].start_edges(1);
        graph.nodes[0].set_counts([1; 2]);
        graph.nodes[1].set_counts([1; 2]);
        graph.edges = [2, 0].into_iter().map(|child| BoardEdge::new(child, None, false)).collect();
        let proofs = graph.root_proofs.as_mut().unwrap();
        proofs.expanded(0, &graph.nodes, &graph.edges, true).unwrap();
        proofs.expanded(1, &graph.nodes, &graph.edges, true).unwrap();
        graph.prove_terminal(2, Side::Attack).unwrap();
        search.pending_graph = Some(Box::new(graph));

        assert!(search.accepted_proof(current, &epoch).is_none());
        assert_eq!(search.accepted_proof(current, &Epoch::default()).unwrap().distance, 2);

        let children = [Child {
            movement: Move::Pass,
            node: Some(1),
            config: defender,
            irreversible: false,
            irreversible_if_fresh: false,
            priority: 3,
            large_atari: false,
        }];
        assert_eq!(search.prove_children(ancestor, &epoch, &children, &mut [false; 129]), None);
        let mut epoch = Epoch::default();
        epoch.push(current, None);
        assert_eq!(search.prove_children(ancestor, &epoch, &children, &mut [false; 129]), None);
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
        let mut search = Search::new(grid, 100, true, true);
        let mut graph = BoardBuilder::new(&mut search, config, false).unwrap();
        graph.index.terminals[0] = Some(None);
        graph.expand(&mut search, 0).unwrap();
        graph.expand(&mut search, 1).unwrap();
        assert_eq!(search.generated_moves.get(), 2);
        assert_eq!(search.board_layouts, 1);
        assert_eq!(search.board_states, 2);

        search.pending_graph = Some(Box::new(graph));
        let root = Position { node: Some(0), ..Position::root(config) };
        assert_eq!(search.children(root).unwrap().len(), 1);
        assert_eq!(search.generated_moves.get(), 2);
    }
}

impl BoardBuilder {
    pub(super) fn new(search: &mut Search<'_>, root: Config, value_only: bool) -> Result<Self> {
        let mut index = BoardIndex::new(&search.grid, root);
        let mut nodes = BoardNodes::default();
        index.node(root, &mut nodes)?;
        search.board_layouts += index.layouts.len() as u64;
        let key = search.grid.terminal_key(root);
        index.terminals[0] = if search.grid.terminal_area.is_some() {
            search.end.get(&key).copied()
        } else {
            search.end.remove(&key)
        };
        Ok(Self {
            index,
            nodes,
            edges: Vec::new(),
            value_only,
            defer_placements: false,
            next: 0,
            root_proofs: value_only.then(RootProofs::default),
            no_ko_proofs: None,
            closed: Vec::new(),
            moves: Vec::new(),
            region_scratch: closed_region::RegionScratch::default(),
        })
    }

    pub(super) fn enable_phase_proofs(&mut self, include_ko_disabled: bool) {
        self.root_proofs.get_or_insert_with(RootProofs::default);
        self.no_ko_proofs = include_ko_disabled.then(RootProofs::default);
    }

    pub(super) fn stop_phase_proofs(&mut self) {
        self.no_ko_proofs = None;
        if !self.value_only {
            self.root_proofs = None;
        }
    }

    pub(super) fn fifo_next(&mut self) -> Option<usize> {
        while let Some(node) = self.nodes.get(self.next) {
            if !node.expanded() {
                return Some(self.next);
            }
            self.next += 1;
        }
        None
    }

    pub(super) fn layout_count(&self) -> usize {
        self.index.layouts.len()
    }

    pub(super) fn register_position(&mut self, config: Config) -> Result<u32> {
        self.index.node(config, &mut self.nodes)
    }

    pub(super) fn config(&self, id: usize) -> Config {
        self.nodes[id].config(&self.index.layouts)
    }

    pub(super) fn expanded_nonterminal(&self, id: usize) -> bool {
        let node = &self.nodes[id];
        node.expanded() && node.terminal().is_none()
    }

    pub(super) fn known_terminal(&self, id: usize) -> Option<Option<Side>> {
        self.index.terminals[self.nodes[id].board_id as usize]
    }

    pub(super) fn inspect_child_terminal(
        &mut self,
        search: &mut Search<'_>,
        id: usize,
    ) -> Result<Option<Side>> {
        match self.known_terminal(id) {
            Some(None) => return Ok(None),
            Some(Some(_)) => {}
            None => {
                search.charge()?;
                search.rule_states += 1;
            }
        }
        let winner = self.terminal(search, id)?;
        if let Some(winner) = winner {
            self.prove_terminal(id, winner)?;
        }
        Ok(winner)
    }

    pub(super) fn terminal(&mut self, search: &mut Search<'_>, id: usize) -> Result<Option<Side>> {
        let node = &mut self.nodes[id];
        let saved = &mut self.index.terminals[node.board_id as usize];
        let terminal = if let Some(winner) = *saved {
            winner
        } else {
            let config = node.config(&self.index.layouts);
            let local = search.grid.terminal_area.is_some();
            let winner = if node.checked_death() {
                search.board_life(config, local)?
            } else {
                search.board_end(config, local)?
            };
            *saved = Some(winner);
            winner
        };
        node.set_terminal(terminal);
        Ok(terminal)
    }

    pub(super) fn prove_terminal(&mut self, id: usize, winner: Side) -> Result<()> {
        for proofs in self.root_proofs.iter_mut().chain(self.no_ko_proofs.iter_mut()) {
            proofs.register_terminal(id as u32, winner, &self.nodes)?;
        }
        Ok(())
    }

    pub(super) fn expand(&mut self, search: &mut Search<'_>, id: usize) -> Result<()> {
        self.expand_or_win(search, id, false).map(|_| ())
    }

    pub(super) fn expand_or_win(
        &mut self, search: &mut Search<'_>, id: usize, shortcut: bool,
    ) -> Result<Option<Move>> {
        if self.nodes[id].expanded() {
            return Ok(None);
        }
        search.charge()?;
        search.board_states += 1;
        let terminal = self.terminal(search, id)?;
        let config = self.config(id);
        let board_id = self.nodes[id].board_id;
        let before_layouts = self.layout_count();
        // Check enclosure before interning siblings. Only an unpaid win
        // can replace all edges, since this list also serves ko-off searches.
        // The root and full traces retain all their original choices.
        let check_death = id != 0 && !search.full_trace && config.turn == Side::Attack;
        if terminal.is_none() {
            // A free winning terminal suffices in either ko phase. Keep
            // all first moves at the root and earlier ties for full traces.
            let cut_on_win = self.value_only || id != 0;
            let discard_siblings = self.value_only || !search.full_trace;
            for child in search.graph_children(config, true, check_death) {
                if cut_on_win
                    && child.terminal == Some(config.turn)
                    && !matches!(child.movement, Move::Play(q) if config.ban == Some(q as u8))
                {
                    if shortcut {
                        // A proof of rank one belongs to the parent position.
                        // Its board is not terminal and must still check revisits.
                        debug_assert!(self.defer_placements && id != 0);
                        self.moves.clear();
                        for proofs in self.root_proofs.iter_mut().chain(self.no_ko_proofs.iter_mut()) {
                            proofs.win_in_one(id, config.turn, &self.nodes)?;
                        }
                        return Ok(Some(child.movement));
                    }
                    if discard_siblings {
                        self.moves.clear();
                    }
                    self.moves.push(child);
                    break;
                }
                self.moves.push(child);
            }
        }
        // Allocate before marking the position expanded. A stopped
        // expansion must not leave a partial list of replies.
        self.edges.try_reserve(self.moves.len()).map_err(|_| "work limit reached")?;
        self.nodes.reserve(self.moves.len())?;
        self.nodes[id].start_edges(self.edges.len());
        for child in self.moves.drain(..) {
            let point = match child.movement {
                Move::Play(q) => Some(q as u8),
                Move::Pass => None,
            };
            let paid = point.is_some() && point == config.ban;
            let child_id = if self.defer_placements && check_death && point.is_some()
                && child.terminal.is_none()
                && config.board.stones(Side::Defense) == child.config.board.stones(Side::Defense)
            {
                // The attacker did not capture and cannot win on this move.
                // Keep known transpositions visible. Test for life on first use.
                self.index.existing_ordinary(child.config).unwrap_or(BoardEdge::DEFERRED)
            } else if child.movement == Move::Pass {
                self.index.node_on_board(board_id, child.config, &mut self.nodes)?
            } else {
                self.index.node(child.config, &mut self.nodes)?
            };
            if child_id != BoardEdge::DEFERRED && check_death && point.is_some() && child.terminal.is_none() {
                self.nodes[child_id as usize].mark_death_checked();
            }
            if let Some(winner) = child.terminal {
                let node = &mut self.nodes[child_id as usize];
                node.set_terminal(Some(winner));
                let saved = &mut self.index.terminals[node.board_id as usize];
                debug_assert!(saved.is_none_or(|value| value == Some(winner)));
                *saved = Some(Some(winner));
            }
            let mut edge = BoardEdge::new(child_id, point, child.irreversible);
            edge.mark_large_atari_if(child.large_atari);
            edge.mark_irreversible_if_fresh(child.irreversible_if_fresh);
            self.edges.push(edge);
            self.nodes[id].add_edge(paid);
        }
        search.board_layouts += (self.layout_count() - before_layouts) as u64;
        if let Some(proofs) = &mut self.root_proofs {
            proofs.expanded(id, &self.nodes, &self.edges, true)?;
        }
        if let Some(proofs) = &mut self.no_ko_proofs {
            proofs.expanded(id, &self.nodes, &self.edges, false)?;
        }
        Ok(None)
    }

    pub(super) fn materialize(&mut self, parent: u32, movement: Move, config: Config) -> Result<u32> {
        debug_assert!(self.defer_placements);
        let node = &self.nodes[parent as usize];
        let edge = self.edges[node.edges()].iter_mut()
            .find(|edge| edge.movement() == movement).expect("generated child");
        // A recursive visit can have resolved this edge under a different history.
        if !edge.deferred() {
            return Ok(edge.child());
        }
        let paid = edge.requires_ko(node.ban());
        let child = self.index.node(config, &mut self.nodes)?;
        debug_assert_eq!(config.turn, Side::Defense);
        self.nodes[child as usize].mark_death_checked();
        edge.attach(child);
        if let Some(proofs) = &mut self.root_proofs {
            proofs.attach(parent, child, &self.nodes)?;
        }
        if let Some(proofs) = self.no_ko_proofs.as_mut().filter(|_| !paid) {
            proofs.attach(parent, child, &self.nodes)?;
        }
        Ok(child)
    }

    pub(super) fn root_winner(&self) -> Option<Side> {
        self.proof(0).map(|proof| proof.winner)
    }

    pub(super) fn proof_revision(&self) -> usize {
        self.root_proofs.as_ref().map_or(0, |proofs| proofs.revision)
    }

    pub(super) fn proof(&self, id: usize) -> Option<BoardProof> {
        self.root_proofs.as_ref()?.proof(id)
    }

    pub(super) fn phase_proof(&self, id: usize, ko: bool) -> Option<BoardProof> {
        if ko { self.proof(id) } else { self.no_ko_proofs.as_ref()?.proof(id) }
    }

    pub(super) fn root_board_proof(&self) -> Option<Side> {
        let parents = Parents::new(&self.nodes, &self.edges);
        board_proofs(&self.nodes, &parents, true)[0].map(|proof| proof.winner)
    }

    pub(super) fn finish(self) -> BoardGraph {
        debug_assert!(!self.defer_placements);
        let Self {
            mut index,
            nodes,
            mut edges,
            root_proofs,
            no_ko_proofs,
            moves,
            region_scratch,
            ..
        } = self;
        let layouts = std::mem::take(&mut index.layouts);
        drop((index, root_proofs, no_ko_proofs, moves, region_scratch));
        let parents = Parents::new(&nodes, &edges);
        let without_ko = board_proofs(&nodes, &parents, false);
        let with_ko = board_proofs(&nodes, &parents, true);
        parents.mark_component_exits(&nodes, &mut edges);
        BoardGraph {
            layouts,
            nodes,
            edges,
            proofs: [without_ko, with_ko],
        }
    }
}
