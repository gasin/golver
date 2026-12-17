//! Reachable board graph under construction, shared by finite proof and exact search.
use super::{
    board_graph::{
        board_proofs, BoardEdge, BoardGraph, BoardIndex, BoardNodes, BoardProof, Parents, RootProofs,
    },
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
    defer_placements: bool,
    next: usize,
    root_proofs: Option<RootProofs>,
    no_ko_proofs: Option<RootProofs>,
    closed: Vec<bool>,
    moves: Vec<BoardMove>,
    region_scratch: closed_region::RegionScratch,
}

#[cfg(test)]
mod tests;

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

    pub(super) fn for_initial_values(search: &mut Search<'_>, root: &super::Position) -> Result<Self> {
        let mut graph = Self::new(search, root.config, false)?;
        graph.enable_phase_proofs(!root.resources.ko);
        graph.defer_placements = search.alpha_beta;
        Ok(graph)
    }

    pub(super) fn can_shortcut(&self, id: usize) -> bool {
        self.defer_placements && id != 0 && !self.nodes[id].expanded()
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

    // Count new layouts once on every path outside the bulk expansion loop.
    pub(super) fn register_position(&mut self, config: Config, layouts: &mut u64) -> Result<u32> {
        let before = self.layout_count();
        let id = self.index.node(config, &mut self.nodes)?;
        *layouts += (self.layout_count() - before) as u64;
        Ok(id)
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
        &mut self,
        search: &mut Search<'_>,
        id: usize,
        shortcut: bool,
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
        self.edges
            .try_reserve(self.moves.len())
            .map_err(|_| "work limit reached")?;
        self.nodes.reserve(self.moves.len())?;
        self.nodes[id].start_edges(self.edges.len());
        for child in self.moves.drain(..) {
            let point = match child.movement {
                Move::Play(q) => Some(q as u8),
                Move::Pass => None,
            };
            let paid = point.is_some() && point == config.ban;
            let child_id = if self.defer_placements
                && check_death
                && point.is_some()
                && child.terminal.is_none()
                && config.board.stones(Side::Defense) == child.config.board.stones(Side::Defense)
            {
                // The attacker did not capture and cannot win on this move.
                // Keep known transpositions visible. Test for life on first use.
                self.index
                    .existing_ordinary(child.config)
                    .unwrap_or(BoardEdge::DEFERRED)
            } else if child.movement == Move::Pass {
                self.index
                    .node_on_board(board_id, child.config, &mut self.nodes)?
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

    pub(super) fn materialize(
        &mut self,
        parent: u32,
        movement: Move,
        config: Config,
        layouts: &mut u64,
    ) -> Result<u32> {
        debug_assert!(self.defer_placements);
        let node = &self.nodes[parent as usize];
        let index = node
            .edges()
            .find(|&i| self.edges[i].movement() == movement)
            .expect("generated child");
        let edge = &self.edges[index];
        // A recursive visit can have resolved this edge under a different history.
        if !edge.deferred() {
            return Ok(edge.child());
        }
        let paid = edge.requires_ko(node.ban());
        let child = self.register_position(config, layouts)?;
        debug_assert_eq!(config.turn, Side::Defense);
        self.nodes[child as usize].mark_death_checked();
        self.edges[index].attach(child);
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
        if ko {
            self.proof(id)
        } else {
            self.no_ko_proofs.as_ref()?.proof(id)
        }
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
