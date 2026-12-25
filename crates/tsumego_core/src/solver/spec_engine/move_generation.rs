//! Generate plays and restore graph children. Replay uses the full legal move domain.

use super::{
    closed_dame, defense_order, points, Bits, BoardContext, BoardMove, Child, Config, Move,
    OpponentCaptures, Placement, Position, Result, Search, Side,
};

impl Search<'_> {
    pub(super) fn children(&mut self, p: Position) -> Result<Vec<Child>> {
        let c = p.config;
        let ko_enabled = p.resources.ko;
        let Some(id) = p.node.map(|id| id as usize) else {
            return Ok(self
                .board
                .generate_children(c, ko_enabled)
                .map(|child| self.board.generated_child(c, child, None))
                .collect());
        };
        self.ensure_demand_edges(id)?;
        let edges = self.graph_edges(id);
        let mut children = Vec::with_capacity(edges.len());
        children.extend(edges.iter().filter_map(|edge| {
            if !ko_enabled && edge.requires_ko(c.ban) {
                return None;
            }
            Some(self.graph_child(c, edge))
        }));
        Ok(children)
    }

    #[inline]
    pub(super) fn graph_edges(&self, id: usize) -> &[super::board_graph::BoardEdge] {
        if let Some(graph) = &self.pending_graph {
            &graph.edges[graph.nodes[id].edges()]
        } else {
            &self.board_graph.edges[self.board_graph.nodes[id].edges()]
        }
    }

    #[inline]
    pub(super) fn graph_child(&self, c: Config, edge: &super::board_graph::BoardEdge) -> Child {
        let movement = edge.movement();
        let (node, config, winner) = if edge.deferred() {
            // A deferred attack only adds one stone and clears the ban.
            debug_assert_eq!(c.turn, Side::Attack);
            let Move::Play(q) = movement else {
                unreachable!()
            };
            let mut config = Config {
                turn: Side::Defense,
                ban: None,
                ..c
            };
            config.board.0[Side::Attack as usize] |= 1 << q;
            (None, config, None)
        } else if let Some(graph) = &self.pending_graph {
            let child = edge.child() as usize;
            (
                Some(edge.child()),
                graph.config(child),
                graph.known_terminal(child).flatten(),
            )
        } else {
            let child = &self.board_graph.nodes[edge.child() as usize];
            (
                Some(edge.child()),
                child.config(&self.board_graph.layouts),
                child.terminal(),
            )
        };
        Child {
            movement,
            node,
            config,
            irreversible: edge.irreversible(),
            irreversible_if_fresh: edge.irreversible_if_fresh(),
            priority: BoardContext::move_priority(c, config, winner),
            large_atari: edge.large_atari(),
        }
    }
}

impl BoardContext {
    pub(super) fn generated_child(
        &self,
        parent: Config,
        child: BoardMove,
        node: Option<u32>,
    ) -> Child {
        let winner = child.terminal.or_else(|| {
            self.life_cache
                .get(&self.grid.terminal_key(child.config))
                .copied()
                .flatten()
        });
        Child {
            movement: child.movement,
            node,
            config: child.config,
            irreversible: child.irreversible,
            irreversible_if_fresh: child.irreversible_if_fresh,
            priority: Self::move_priority(parent, child.config, winner),
            large_atari: child.large_atari,
        }
    }

    pub(super) fn move_priority(parent: Config, child: Config, winner: Option<Side>) -> u8 {
        if winner == Some(parent.turn) || (child.goals == 0 && parent.turn == Side::Attack) {
            0
        } else if parent.goals != child.goals {
            2
        } else {
            3
        }
    }

    pub(super) fn generate_children(
        &self,
        c: Config,
        ko_enabled: bool,
    ) -> impl Iterator<Item = BoardMove> + '_ {
        self.graph_children(c, ko_enabled, false)
    }

    pub(super) fn graph_children(
        &self,
        c: Config,
        ko_enabled: bool,
        check_death: bool,
    ) -> impl Iterator<Item = BoardMove> + '_ {
        let walls = self.grid.current_walls(c.board);
        let region = self.candidate_region(c, walls);
        self.plays_with_walls(c, ko_enabled, region, walls, check_death)
    }

    // Both the graph and the displayed root must agree on which points
    // were omitted. Only the displayed root evaluates their complement.
    pub(super) fn candidate_region(&self, c: Config, walls: [Bits; 2]) -> Bits {
        let region = self.grid.region_with_walls(c, walls);
        // R1 sets the domain. D1–D3 remove dame and small eye fills
        // before R2/R3 consider possible wall extensions.
        let candidates =
            region & !self.dame_and_eye_omissions(c, region, walls[Side::Attack as usize]);
        if c.turn == Side::Defense && c.ban.is_some() {
            return candidates;
        }
        #[cfg(test)]
        if self.grid.bypass.regions {
            return candidates;
        }
        // R3 considers all attacking cuts, even at points omitted by D1/D3.
        let extensions = match c.turn {
            Side::Attack => candidates,
            Side::Defense => region,
        };
        candidates & !self.behind_wall_cut(c, walls, candidates, extensions)
    }

    /// Skip moves cut off from every target by a different attacking wall play.
    /// Keep the original targets as seeds: merely capturing one is not a cut.
    fn behind_wall_cut(
        &self,
        c: Config,
        walls: [Bits; 2],
        candidates: Bits,
        extensions: Bits,
    ) -> Bits {
        let grid = &self.grid;
        let empty = grid.on_board & !c.board.occupied();
        let outside = empty & !grid.region;
        if outside == 0 {
            return 0;
        }
        let open = grid.on_board & !(outside | walls[0] | walls[1]);
        let targets = c.goals & open;
        let plays = candidates & empty;
        // A liberty next to a surviving marker cannot be separated from it.
        let mut remote = plays & !grid.adjacent(targets);
        let mut cuts = extensions & empty & grid.adjacent(walls[Side::Attack as usize] | outside);
        let attackers = open & c.board.stones(Side::Attack);
        let mut omitted = 0;
        while cuts != 0 && remote != 0 {
            let q = cuts.trailing_zeros() as usize;
            let point = 1 << q;
            cuts &= cuts - 1;
            let others = remote & !point;
            if others == 0 {
                continue;
            }
            // The new wall absorbs every adjacent attacking chain. All other
            // mutable stones stay traversable, including any captured defenders.
            let extension = grid.connected(point, attackers);
            let reached = grid.fill_until(targets, open & !extension, others);
            let lost = others & !reached;
            omitted |= lost;
            remote &= !lost;
            // For attacks keep one witness when two cuts isolate each other.
            // For defense both cuts are available to the opponent.
            if c.turn == Side::Attack {
                cuts &= !lost;
            }
        }
        omitted
    }

    fn dame_and_eye_omissions(&self, c: Config, region: Bits, attack: Bits) -> Bits {
        #[cfg(test)]
        if self.grid.bypass.moves {
            return 0;
        }
        if c.turn == Side::Defense {
            let dame = defense_order::defensive_dame(&self.grid, c.board, attack, region);
            // An eye fill can matter to another target.
            return if c.goals.is_power_of_two() {
                dame | defense_order::small_target_eyes(&self.grid, c.board, c.goals)
            } else {
                dame
            };
        }
        // Every dame touches the attacking wall. A ko recapture point
        // cannot touch an attacker after a single-stone capture.
        let empty = region & !c.board.occupied();
        if empty == 0 || empty.is_power_of_two() {
            return 0;
        }
        defense_order::redundant_attack_dame(&self.grid, c.board, attack, region)
    }

    #[cfg(test)]
    pub(super) fn generate_children_in(
        &self,
        c: Config,
        ko_enabled: bool,
        region: Bits,
    ) -> impl Iterator<Item = BoardMove> + '_ {
        let walls = self.grid.current_walls(c.board);
        let omitted = self.dame_and_eye_omissions(c, region, walls[Side::Attack as usize]);
        self.plays_with_walls(c, ko_enabled, region & !omitted, walls, false)
    }

    pub(super) fn generate_legal_children_in(
        &self,
        c: Config,
        ko_enabled: bool,
        region: Bits,
    ) -> impl Iterator<Item = BoardMove> + '_ {
        self.plays_with_walls(
            c,
            ko_enabled,
            region,
            self.grid.current_walls(c.board),
            false,
        )
    }

    pub(super) fn plays_with_walls(
        &self,
        c: Config,
        ko_enabled: bool,
        region: Bits,
        walls: [Bits; 2],
        check_death: bool,
    ) -> impl Iterator<Item = BoardMove> + '_ {
        let turn = c.turn.other();
        // All candidate plays start from the same board. Different opposing
        // chains do not share edges, so one capture cannot open a liberty
        // for a different opposing chain.
        let mut captures = OpponentCaptures::default();
        let mut forced_connections = None;
        let mut room = closed_dame::AttackRoom::default();
        let plays = points(region & !c.board.occupied()).filter_map(move |q| {
            if !ko_enabled && c.ban == Some(q as u8) {
                return None;
            }
            let captured = captures.at(&self.grid, c.board, turn, q, walls[turn as usize]);
            let mut after = c.board;
            after.0[c.turn as usize] |= 1 << q;
            after.0[turn as usize] &= !captured;
            let Placement {
                board,
                local_chain: block,
                liberties,
                on_wall,
            } = self.grid.finish_placement(after, c.turn, q)?;
            // A restoring play removes only the newly placed stone. It must
            // stand alone with the captured point as its sole liberty. Other
            // friendly chains keep an old liberty because they did not join it.
            let ban = (!on_wall
                && block.is_power_of_two()
                && captured.is_power_of_two()
                && liberties == captured
                && captured & self.grid.region != 0)
                .then(|| captured.trailing_zeros() as u8);
            let goals = c.goals & board.stones(Side::Defense);
            let external_liberty = on_wall || liberties & !self.grid.region != 0;
            let joins_goal = c.turn == Side::Defense && block & goals != 0;
            let terminal = if goals == 0 {
                Some(Side::Attack)
            } else if joins_goal
                && (external_liberty
                    || !liberties.is_power_of_two()
                        && ((liberties & !self.grid.adjacent(self.grid.on_board & !block))
                            .count_ones()
                            >= 2
                            || self.grid.sealed_life::<true>(board, block, liberties)
                            || self
                                .grid
                                .shared_eye_joins(board, block, liberties)
                                .any(|joined| self.grid.joined_chain_has_board_life(joined))))
            {
                // The defender has outside air, sealed life or a shared eye.
                Some(Side::Defense)
            } else {
                None
            };
            let large_atari = if on_wall && liberties.count_ones() <= 1 {
                // Placement uses only the local segment of a chain on a wall.
                let chain = self.grid.block(q, board.stones(c.turn));
                chain.count_ones() >= 3
                    && (self.grid.adjacent(chain) & !board.occupied()).is_power_of_two()
            } else {
                liberties.is_power_of_two() && block.count_ones() >= 3
            };
            // A stone added to a goal's chain or to a chain with outside
            // stones can only leave with that chain. Lost goals and captured
            // outside stones cannot return to the configuration.
            let irreversible = external_liberty
                || goals != c.goals
                || joins_goal
                || (captured | block) & !self.grid.region != 0;
            // For a remaining move the protected chains survive. All
            // originally empty connection points other than q are still
            // empty, and q is now in block.
            let irreversible_if_fresh = !irreversible
                && block
                    & *forced_connections
                        .get_or_insert_with(|| self.grid.forced_connections(c, walls))
                    != 0;
            let terminal = if check_death && terminal.is_none() {
                debug_assert_eq!(c.turn, Side::Attack);
                // Only the played chain can join the existing wall, unless a
                // capture opened new exterior liberties for other chains too.
                let wall = if captured & !self.grid.region != 0 {
                    self.grid
                        .external_stones(board, self.grid.on_board & !board.occupied(), c.turn)
                } else {
                    walls[c.turn as usize] | if external_liberty { block } else { 0 }
                };
                #[cfg(any(test, debug_assertions))]
                assert_eq!(wall, self.grid.current_walls(board)[Side::Attack as usize]);
                self.grid
                    .attack_encloses(board, goals, wall, walls[0], &mut room)
                    .then_some(Side::Attack)
            } else {
                terminal
            };
            Some(BoardMove {
                movement: Move::Play(q),
                config: Config {
                    board,
                    turn,
                    ban,
                    goals,
                },
                irreversible,
                irreversible_if_fresh,
                terminal,
                large_atari,
            })
        });
        plays
            .chain(std::iter::once(BoardMove {
                movement: Move::Pass,
                config: Config {
                    turn,
                    ban: None,
                    ..c
                },
                irreversible: false,
                irreversible_if_fresh: false,
                terminal: None,
                large_atari: false,
            }))
            .inspect(|_| {
                self.metrics
                    .generated_moves
                    .set(self.metrics.generated_moves.get() + 1)
            })
    }

    pub(super) fn opponent_terminal_points(&self, config: Config, candidates: Bits) -> Bits {
        let opponent = config.turn.other();
        let targets = self
            .grid
            .connected(config.goals, config.board.stones(Side::Defense));
        let liberties = self.grid.adjacent(targets) & !config.board.occupied();
        // A single capture must fill the last liberty of every surviving goal.
        if opponent == Side::Attack && !liberties.is_power_of_two() {
            return 0;
        }
        // The current ban restricts this mover. The hypothetical extra play
        // belongs to the other side and is neither a pass nor a resource use.
        let hypothetical = Config {
            turn: opponent,
            ban: None,
            ..config
        };
        let region = liberties & candidates;
        let walls = self.grid.current_walls(config.board);
        let omitted = if opponent == Side::Defense {
            self.dame_and_eye_omissions(hypothetical, region, walls[0])
        } else {
            0
        };
        self.plays_with_walls(hypothetical, false, region & !omitted, walls, false)
            .filter_map(|reply| match reply.movement {
                Move::Play(point) if reply.terminal == Some(opponent) => Some(1 << point),
                _ => None,
            })
            .fold(0, |threats, point| threats | point)
    }
}
