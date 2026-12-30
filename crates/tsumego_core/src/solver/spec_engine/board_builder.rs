//! Incremental graph used by df-pn and the proof-cost training collector.
use super::{
    board_graph::{BoardEdge, BoardIndex, BoardNodes},
    board_proofs::{BoardProof, RootProofs},
    board_terminal::Checked,
    BoardContext, BoardMove, Child, Config, Move, Result, Side, Stop,
};

/// Determines whether a free win can replace the other moves at node zero.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum RootGoal {
    BestValue,
    AllMoves,
}

pub(super) struct BoardBuilder {
    #[cfg(feature = "rho-dfpn")]
    pub(super) rho: super::rho::Table,
    index: BoardIndex,
    pub(super) nodes: BoardNodes,
    pub(super) edges: Vec<BoardEdge>,
    root_goal: RootGoal,
    // Only the training collector needs every child registered in FIFO order.
    defer_placements: bool,
    // The table covers exactly the ko availability at the search root.
    proof_ko: bool,
    root_proofs: RootProofs,
    moves: Vec<BoardMove>,
}

#[cfg(test)]
mod tests;

impl BoardBuilder {
    pub(super) fn new(ctx: &mut BoardContext, root: Config, root_goal: RootGoal) -> Result<Self> {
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
            #[cfg(feature = "rho-dfpn")]
            rho: super::rho::Table::default(),
            index,
            nodes,
            edges: Vec::new(),
            root_goal,
            defer_placements: false,
            proof_ko: true,
            root_proofs: RootProofs::default(),
            moves: Vec::new(),
        })
    }

    pub(super) fn on_demand(
        ctx: &mut BoardContext,
        root: &super::Position,
        goal: RootGoal,
    ) -> Result<Self> {
        let mut graph = Self::new(ctx, root.config, goal)?;
        graph.proof_ko = root.allows_paid_ko();
        graph.defer_placements = true;
        Ok(graph)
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
        self.root_proofs
            .register_terminal(id as u32, winner, &self.nodes)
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
            let cut_on_win = self.root_goal == RootGoal::BestValue || id != 0;
            for child in ctx.graph_children(config, true, check_death) {
                if cut_on_win
                    && child.terminal == Some(config.turn)
                    && !matches!(child.movement, Move::Play(q) if config.ban == Some(q as u8))
                {
                    if shortcut && self.defer_placements && id != 0 {
                        // A proof of rank one belongs to the parent position.
                        // Its board is not terminal and must still check revisits.
                        self.moves.clear();
                        self.root_proofs.win_in_one(id, config.turn, &self.nodes)?;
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
            .map_err(|_| Stop::Limit)?;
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
        self.root_proofs
            .expanded(id, &self.nodes, &self.edges, self.proof_ko)?;
        Ok(None)
    }

    fn edge_index(&self, parent: u32, child: &Child) -> usize {
        let offset = child.edge_offset.expect("deferred move has a parent edge");
        let edges = self.nodes[parent as usize].edges();
        let index = edges.start + usize::from(offset);
        debug_assert!(edges.contains(&index));
        debug_assert_eq!(self.edges[index].movement(), child.movement);
        index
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
        let index = self.edge_index(parent, child);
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
        child: &Child,
        layouts: &mut u64,
    ) -> Result<u32> {
        self.attach_edge(
            parent,
            self.edge_index(parent, child),
            child.config,
            layouts,
        )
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
        if self.proof_ko || !paid {
            self.root_proofs.attach(parent, child, &self.nodes)?;
        }
        Ok(child)
    }

    pub(super) fn check_root_proof(&self, stop_on_proof: bool) -> Result<()> {
        if stop_on_proof {
            if let Some(winner) = self.root_winner() {
                return Err(Stop::RootProven(winner));
            }
        }
        Ok(())
    }

    pub(super) fn root_winner(&self) -> Option<Side> {
        self.root_proofs.proof(0).map(|proof| proof.winner)
    }

    pub(super) fn phase_proof(&self, id: usize, ko: bool) -> Option<BoardProof> {
        // Only reuse proofs with the same ko permissions.
        if ko != self.proof_ko {
            return None;
        }
        self.root_proofs.proof(id)
    }

    pub(super) fn edges(&self, id: usize) -> &[BoardEdge] {
        debug_assert!(self.nodes[id].expanded());
        &self.edges[self.nodes[id].edges()]
    }

    #[inline]
    pub(super) fn child(&self, c: Config, edge: &BoardEdge, offset: u8) -> Child {
        let movement = edge.movement();
        let (node, config, winner) = if edge.deferred() {
            (None, edge.deferred_config(c), None)
        } else {
            let id = edge.child() as usize;
            (
                Some(edge.child()),
                self.config(id),
                self.known_terminal(id).flatten(),
            )
        };
        Child {
            movement,
            edge_offset: Some(offset),
            node,
            config,
            irreversible: edge.irreversible(),
            irreversible_if_fresh: edge.irreversible_if_fresh(),
            priority: BoardContext::move_priority(c, config, winner),
            large_atari: edge.large_atari(),
        }
    }

    pub(super) fn inspect_position(
        &mut self,
        ctx: &mut BoardContext,
        id: usize,
        stop_on_proof: bool,
    ) -> Result<Option<Side>> {
        if self.expanded_nonterminal(id) {
            return Ok(None);
        }
        let winner = self.terminal(ctx, id)?;
        if let Some(winner) = winner {
            self.prove_terminal(id, winner)?;
            self.check_root_proof(stop_on_proof)?;
        }
        Ok(winner)
    }
}
