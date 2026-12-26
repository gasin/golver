//! Reachable board graph under construction, shared by finite proof and exact search.
use super::{
    board_graph::{
        board_proofs, BoardEdge, BoardGraph, BoardIndex, BoardNodes, BoardProof, Parents,
        RootProofs,
    },
    board_terminal::Checked,
    BoardContext, BoardMove, Child, Config, Move, Result, Side,
};
/// The displayed root must retain all siblings even after finding a free win.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum RootGoal {
    BestValue,
    AllMoves,
}

pub(super) struct BoardBuilder {
    index: BoardIndex,
    pub(super) nodes: BoardNodes,
    pub(super) edges: Vec<BoardEdge>,
    cut_root_on_win: bool,
    // All on-demand searches can defer quiet moves. Full graph consumers need
    // all child IDs for reverse edges and strongly connected components.
    defer_placements: bool,
    next: usize,
    root_proofs: Option<RootProofs>,
    no_ko_proofs: Option<RootProofs>,
    moves: Vec<BoardMove>,
}

#[cfg(test)]
mod tests;

impl BoardBuilder {
    pub(super) fn new(ctx: &mut BoardContext, root: Config, cut_root_on_win: bool) -> Result<Self> {
        let mut index = BoardIndex::new(&ctx.grid, root);
        let mut nodes = BoardNodes::default();
        index.node(root, &mut nodes)?;
        ctx.metrics.board_layouts += index.layouts.len() as u64;
        let key = ctx.grid.terminal_key(root);
        index.terminals[0] = if ctx.grid.terminal_area.is_some() {
            ctx.life_cache.get(&key).copied()
        } else {
            ctx.life_cache.remove(&key)
        };
        Ok(Self {
            index,
            nodes,
            edges: Vec::new(),
            cut_root_on_win,
            defer_placements: false,
            next: 0,
            root_proofs: cut_root_on_win.then(RootProofs::default),
            no_ko_proofs: None,
            moves: Vec::new(),
        })
    }

    pub(super) fn on_demand(
        ctx: &mut BoardContext,
        root: &super::Position,
        goal: RootGoal,
    ) -> Result<Self> {
        let best_only = goal == RootGoal::BestValue;
        let mut graph = Self::new(ctx, root.config, best_only)?;
        graph.enable_phase_proofs(best_only || !root.resources.ko);
        graph.defer_placements = true;
        Ok(graph)
    }

    // Probe frames retain a local edge offset, stable even when expansion
    // reallocates the edge array or df-pn attaches a child in the meantime.
    pub(super) fn probe_child(
        &mut self,
        parent: usize,
        slot: u8,
        layouts: &mut u64,
    ) -> Result<usize> {
        let index = self.nodes[parent].first_edge() + usize::from(slot);
        let edge = &self.edges[index];
        if !edge.deferred() {
            return Ok(edge.child() as usize);
        }
        let config = edge.deferred_config(self.config(parent));
        Ok(self.attach_edge(parent as u32, index, config, layouts)? as usize)
    }

    pub(super) fn enable_phase_proofs(&mut self, include_ko_disabled: bool) {
        self.root_proofs.get_or_insert_with(RootProofs::default);
        self.no_ko_proofs = include_ko_disabled.then(RootProofs::default);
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
        ctx: &mut BoardContext,
        id: usize,
    ) -> Result<Option<Side>> {
        match self.known_terminal(id) {
            Some(None) => return Ok(None),
            Some(Some(_)) => {}
            None => {
                ctx.charge_rule()?;
            }
        }
        let winner = self.terminal(ctx, id)?;
        if let Some(winner) = winner {
            self.prove_terminal(id, winner)?;
        }
        Ok(winner)
    }

    pub(super) fn terminal(&mut self, ctx: &mut BoardContext, id: usize) -> Result<Option<Side>> {
        let node = &mut self.nodes[id];
        let saved = &mut self.index.terminals[node.board_id as usize];
        let terminal = if let Some(winner) = *saved {
            winner
        } else {
            let config = node.config(&self.index.layouts);
            let local = ctx.grid.terminal_area.is_some();
            let checked = if node.checked_death() {
                Checked::Death
            } else {
                Checked::Nothing
            };
            let winner = ctx.finish_terminal(config, local, checked)?;
            *saved = Some(winner);
            winner
        };
        node.set_terminal(terminal);
        Ok(terminal)
    }

    pub(super) fn prove_terminal(&mut self, id: usize, winner: Side) -> Result<()> {
        for proofs in self
            .root_proofs
            .iter_mut()
            .chain(self.no_ko_proofs.iter_mut())
        {
            proofs.register_terminal(id as u32, winner, &self.nodes)?;
        }
        Ok(())
    }

    pub(super) fn expand(&mut self, ctx: &mut BoardContext, id: usize) -> Result<()> {
        self.expand_or_win(ctx, id, false).map(|_| ())
    }

    pub(super) fn expand_or_win(
        &mut self,
        ctx: &mut BoardContext,
        id: usize,
        shortcut: bool,
    ) -> Result<Option<Move>> {
        if self.nodes[id].expanded() {
            return Ok(None);
        }
        ctx.charge_expansion()?;
        let terminal = self.terminal(ctx, id)?;
        let config = self.config(id);
        let board_id = self.nodes[id].board_id;
        let before_layouts = self.layout_count();
        // Check enclosure before interning siblings. Only an unpaid win
        // can replace all edges, since this list also serves ko-off searches.
        // Retain every choice at a displayed root.
        let check_death = id != 0 && config.turn == Side::Attack;
        if terminal.is_none() {
            // A free winning terminal suffices in either ko phase.
            let cut_on_win = self.cut_root_on_win || id != 0;
            for child in ctx.graph_children(config, true, check_death) {
                if cut_on_win
                    && child.terminal == Some(config.turn)
                    && !matches!(child.movement, Move::Play(q) if config.ban == Some(q as u8))
                {
                    if shortcut && self.defer_placements && id != 0 {
                        // A proof of rank one belongs to the parent position.
                        // Its board is not terminal and must still check revisits.
                        self.moves.clear();
                        for proofs in self
                            .root_proofs
                            .iter_mut()
                            .chain(self.no_ko_proofs.iter_mut())
                        {
                            proofs.win_in_one(id, config.turn, &self.nodes)?;
                        }
                        return Ok(Some(child.movement));
                    }
                    self.moves.clear();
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
            let local =
                if config.turn == Side::Attack && child.irreversible && child.terminal.is_none() {
                    ctx.grid.project_sealed_area(child.config)
                } else {
                    child.config
                };
            let child_id = if self.defer_placements
                && local.board == child.config.board
                && id != 0
                && point.is_some()
                && child.terminal.is_none()
                && config.board.stones(config.turn.other())
                    == child.config.board.stones(config.turn.other())
            {
                self.index
                    .existing_ordinary(child.config)
                    .unwrap_or(BoardEdge::DEFERRED)
            } else if child.movement == Move::Pass {
                self.index
                    .node_on_board(board_id, child.config, &mut self.nodes)?
            } else {
                self.index.node(local, &mut self.nodes)?
            };
            if child_id != BoardEdge::DEFERRED
                && check_death
                && point.is_some()
                && child.terminal.is_none()
            {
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
        ctx.metrics.board_layouts += (self.layout_count() - before_layouts) as u64;
        if let Some(proofs) = &mut self.root_proofs {
            proofs.expanded(id, &self.nodes, &self.edges, true)?;
        }
        if let Some(proofs) = &mut self.no_ko_proofs {
            proofs.expanded(id, &self.nodes, &self.edges, false)?;
        }
        Ok(None)
    }

    fn edge_index(&self, parent: u32, movement: Move) -> usize {
        self.nodes[parent as usize]
            .edges()
            .find(|&i| self.edges[i].movement() == movement)
            .expect("generated child")
    }

    // Run the usual one-ply check in move order. Only a terminal or an
    // existing transposition needs an ID before recursive traversal.
    pub(super) fn inspect_deferred_defense(
        &mut self,
        ctx: &mut BoardContext,
        parent: u32,
        child: &mut Child,
    ) -> Result<Option<Side>> {
        debug_assert_eq!(child.config.turn, Side::Attack);
        let index = self.edge_index(parent, child.movement);
        if self.edges[index].checked_nonterminal() {
            return Ok(None);
        }
        let terminal = if self.index.existing_ordinary(child.config).is_some() {
            None
        } else {
            ctx.charge_rule()?;
            let Move::Play(q) = child.movement else {
                unreachable!("passes are never deferred")
            };
            let Some(winner) = ctx.finish_terminal(
                child.config,
                ctx.grid.terminal_area.is_some(),
                Checked::DefenseAt(q),
            )?
            else {
                self.edges[index].mark_nonterminal();
                return Ok(None);
            };
            Some(winner)
        };
        let id = self.attach_edge(parent, index, child.config, &mut ctx.metrics.board_layouts)?;
        child.node = Some(id);
        if let Some(winner) = terminal {
            let slot = &mut self.index.terminals[self.nodes[id as usize].board_id as usize];
            debug_assert!(slot.is_none_or(|saved| saved == Some(winner)));
            *slot = Some(Some(winner));
        }
        self.inspect_child_terminal(ctx, id as usize)
    }

    pub(super) fn materialize(
        &mut self,
        parent: u32,
        movement: Move,
        config: Config,
        layouts: &mut u64,
    ) -> Result<u32> {
        self.attach_edge(parent, self.edge_index(parent, movement), config, layouts)
    }

    fn attach_edge(
        &mut self,
        parent: u32,
        index: usize,
        config: Config,
        layouts: &mut u64,
    ) -> Result<u32> {
        debug_assert!(self.defer_placements);
        let node = &self.nodes[parent as usize];
        let edge = &self.edges[index];
        // A recursive visit can have resolved this edge under a different history.
        if !edge.deferred() {
            return Ok(edge.child());
        }
        let paid = edge.requires_ko(node.ban());
        let checked_nonterminal = edge.checked_nonterminal();
        let child = self.register_position(config, layouts)?;
        if config.turn == Side::Defense {
            self.nodes[child as usize].mark_death_checked();
        } else if checked_nonterminal {
            let slot = &mut self.index.terminals[self.nodes[child as usize].board_id as usize];
            debug_assert!(slot.is_none_or(|saved| saved.is_none()));
            slot.get_or_insert(None);
        }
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
        self.root_proofs
            .as_ref()
            .map_or(0, |proofs| proofs.revision)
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

    pub(super) fn finish(self) -> BoardGraph {
        debug_assert!(!self.defer_placements);
        let Self {
            mut index,
            nodes,
            mut edges,
            root_proofs,
            no_ko_proofs,
            moves,
            ..
        } = self;
        let layouts = std::mem::take(&mut index.layouts);
        drop((index, root_proofs, no_ko_proofs, moves));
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
