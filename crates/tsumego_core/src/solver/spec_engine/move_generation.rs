//! Generate plays and restore graph children. Replay uses the full legal move domain.

use super::{
    closed_dame, defense_order, points, Bits, BoardContext, BoardMove, Child, Config, Move,
    OpponentCaptures, Placement, Position, Result, Search, Side,
};

impl Search<'_> {
    pub(super) fn children(&mut self, p: Position) -> Result<Vec<Child>> {
        self.expand_demand(p, false)?;
        Ok(self.expanded_children(p))
    }

    // DFPN can finish during expansion. Once it has ruled out that shortcut,
    // read the existing edges without checking for expansion a second time.
    pub(super) fn expanded_children(&self, p: Position) -> Vec<Child> {
        let c = p.config;
        let ko_enabled = p.resources.ko;
        let Some(id) = p.node.map(|id| id as usize) else {
            return self
                .board
                .generate_children(c, ko_enabled)
                .map(|child| self.board.generated_child(c, child, None))
                .collect();
        };
        let graph = self.graph();
        let edges = graph.edges(id);
        let mut children = Vec::with_capacity(edges.len());
        children.extend(edges.iter().enumerate().filter_map(|(offset, edge)| {
            if !ko_enabled && edge.requires_ko(c.ban) {
                return None;
            }
            Some(graph.child(c, edge, offset as u8))
        }));
        children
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
            edge_offset: None,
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
        let kept = candidates & !self.behind_wall_cut(c, walls, candidates, extensions);
        #[cfg(feature = "wall-dame")]
        if c.turn == Side::Defense {
            #[cfg(test)]
            if self.grid.bypass.moves || self.grid.bypass.wall_dame {
                return kept;
            }
            let kept = kept & !self.wall_dame_omissions(c, walls[0], kept, region);
            #[cfg(all(test, feature = "wall-dame-areas"))]
            if self.grid.bypass.wall_dame_areas {
                return kept;
            }
            #[cfg(feature = "wall-dame-areas")]
            let kept = kept & !defense_order::new_wall_dame(&self.grid, c, walls[0], kept, region);
            return kept;
        }
        kept
    }

    /// Experimental only. With no current ban, look for a permanent attack
    /// reply that erases the play or leaves just a defensive dame fill.
    /// This is a board test, not a proof of dominance under revisit scoring.
    #[cfg(feature = "wall-dame")]
    fn wall_dame_omissions(&self, c: Config, wall: Bits, kept: Bits, region: Bits) -> Bits {
        debug_assert!(c.turn == Side::Defense && c.ban.is_none());
        let grid = &self.grid;
        let b = c.board;
        let empty = grid.on_board & !b.occupied();
        let replies = region & empty & grid.adjacent(wall);
        let defense = b.stones(Side::Defense);
        let attack = b.stones(Side::Attack);
        let mut omitted = 0;
        for x in points(kept & empty & grid.adjacent(replies)) {
            // Restrict the trial to a single exit. Check the whole board,
            // including outside liberties, not just the pruned move domain.
            let neighbors = grid.edges[x];
            let exit = neighbors & empty;
            if !exit.is_power_of_two() {
                continue;
            }
            let y = exit.trailing_zeros() as usize;
            let point = 1 << x;
            // Do not allow y to capture any pre-existing defender.
            if grid.edges[y] & defense != 0
                && grid
                    .place(b, Side::Attack, y)
                    .map(|a| a.stones(Side::Defense))
                    != Some(defense)
            {
                continue;
            }
            let friends = neighbors & defense;
            let mutable = neighbors & attack & !wall;
            if friends == 0 {
                // x has only y as a liberty unless it captures an attacker.
                if mutable == 0
                    || grid
                        .place(b, Side::Defense, x)
                        .map(|a| a.stones(Side::Attack))
                        == Some(attack)
                {
                    omitted |= point;
                }
                continue;
            }
            // Single-point defensive_dame after y. Any adjacent mutable
            // attacker must join y, so it has liberty y when x is played.
            if mutable != 0 && mutable & !grid.connected(exit, attack & !wall) != 0 {
                continue;
            }
            let chain = grid.block(friends.trailing_zeros() as usize, defense);
            if friends & !chain == 0
                && chain & c.goals == 0
                && grid.adjacent(chain) & empty & !(point | exit) != 0
            {
                omitted |= point;
            }
        }
        omitted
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
            let dame = defense_order::defensive_dame(&self.grid, c.board, attack, c.goals, region);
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
        defense_order::redundant_attack_dame(&self.grid, c.board, attack, c.goals, region)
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

    // Replay and graph-free resumption already know the move. Restrict
    // generation to its point, retaining all legality and capture checks.
    pub(super) fn legal_child(&self, c: Config, ko_enabled: bool, movement: Move) -> Option<Child> {
        let region = match movement {
            Move::Play(q) => self.grid.region & (1 << q),
            Move::Pass => 0,
        };
        // The generator always appends pass, even for an illegal placement.
        self.generate_legal_children_in(c, ko_enabled, region)
            .next()
            .filter(|child| child.movement == movement)
            .map(|child| self.generated_child(c, child, None))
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
            let placement = self.grid.finish_placement(after, c.turn, q)?;
            let Placement {
                board,
                local_chain: block,
                liberties,
                on_wall,
            } = placement;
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
            let config = Config {
                board,
                turn,
                ban,
                goals,
            };
            let terminal = self.grid.placement_terminal(
                config,
                &placement,
                captured,
                check_death.then_some((walls[Side::Attack as usize], &mut room)),
            );
            Some(BoardMove {
                movement: Move::Play(q),
                config,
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

#[cfg(all(test, feature = "wall-dame"))]
mod wall_dame_tests {
    use super::super::{Board, Grid};
    use super::*;

    fn each_layout(mut check: impl FnMut(&BoardContext, Config)) {
        // All 3x3 layouts with an additional open row above the move domain.
        let region = 0x1ff << 3;
        let mut ctx = BoardContext::new(Grid::new(3, 4, region).unwrap(), 100);
        for layout in 0..3u32.pow(9) {
            let mut code = layout;
            let mut board = Board([0, 0]);
            for p in points(region) {
                if code % 3 != 0 {
                    board.0[(code % 3 - 1) as usize] |= 1 << p;
                }
                code /= 3;
            }
            let grid = &ctx.grid;
            let empty = grid.on_board & !board.occupied();
            if board.0.iter().any(|&stones| {
                points(stones).any(|p| grid.adjacent(grid.block(p, stones)) & empty == 0)
            }) {
                continue;
            }
            let white = board.stones(Side::Defense);
            let Some(goal) = points(white).next() else {
                continue;
            };
            let c = Config {
                board,
                turn: Side::Defense,
                goals: 1 << goal,
                ban: None,
            };
            ctx.grid.anchor_walls(board, c.goals);
            check(&ctx, c);
        }
    }

    #[test]
    fn wall_dame_matches_replaying_both_orders() {
        let mut found = [0; 2];
        each_layout(|ctx, c| {
            let board = c.board;
            let white = board.stones(Side::Defense);
            let region = ctx.grid.region;
            let empty = ctx.grid.on_board & !board.occupied();
            let grid = &ctx.grid;
            let wall = grid.current_walls(board)[0];
            let mut expected = 0;
            for x in points(region & empty) {
                let exit = grid.edges[x] & empty;
                if !exit.is_power_of_two() || exit & region & grid.adjacent(wall) == 0 {
                    continue;
                }
                let y = exit.trailing_zeros() as usize;
                let Some(w) = grid.place(board, Side::Defense, x) else {
                    continue;
                };
                let Some(b) = grid.place(board, Side::Attack, y) else {
                    continue;
                };
                if w.0[0] != board.0[0] || b.0[1] != white || grid.block(x, w.0[1]) & c.goals != 0 {
                    continue;
                }
                let after = grid.place(w, Side::Attack, y).unwrap();
                if after == b {
                    found[0] += 1;
                    expected |= 1 << x;
                } else if grid.place(b, Side::Defense, x) == Some(after)
                    && defense_order::defensive_dame(
                        grid,
                        b,
                        grid.current_walls(b)[0],
                        c.goals,
                        1 << x,
                    ) != 0
                {
                    found[1] += 1;
                    expected |= 1 << x;
                }
            }
            assert_eq!(
                ctx.wall_dame_omissions(c, wall, region, region),
                expected,
                "{c:?}"
            );
            let with_ban = Config { ban: Some(3), ..c };
            let walls = grid.current_walls(board);
            let domain = grid.region_with_walls(with_ban, walls);
            assert_eq!(
                ctx.candidate_region(with_ban, walls),
                domain & !ctx.dame_and_eye_omissions(with_ban, domain, wall)
            );
        });
        assert!(found.iter().all(|&n| n > 0));
    }

    #[cfg(feature = "wall-dame-areas")]
    #[test]
    fn area_omissions_match_simulating_all_wall_replies() {
        let mut extra = 0;
        each_layout(|ctx, c| {
            let board = c.board;
            let white = board.stones(Side::Defense);
            let region = ctx.grid.region;
            let empty = ctx.grid.on_board & !board.occupied();
            let g = &ctx.grid;
            let walls = g.current_walls(board);
            let domain = g.region_with_walls(c, walls);
            let kept = domain
                & empty
                & !ctx.dame_and_eye_omissions(c, domain, walls[0])
                & !ctx.behind_wall_cut(c, walls, domain, domain);
            let mut expected = 0;
            for y in points(domain & empty & g.adjacent(walls[0])) {
                let Some(b) = g.place(board, Side::Attack, y) else {
                    continue;
                };
                if b.stones(Side::Defense) != white {
                    continue;
                }
                let dame =
                    defense_order::defensive_dame(g, b, g.current_walls(b)[0], c.goals, region);
                for x in points(kept & !(1 << y)) {
                    let Some(w) = g.place(board, Side::Defense, x) else {
                        continue;
                    };
                    if w.0[0] != board.0[0] || g.block(x, w.0[1]) & c.goals != 0 {
                        continue;
                    }
                    let after = g.place(w, Side::Attack, y).unwrap();
                    if after == b
                        || (dame & (1 << x) != 0 && g.place(b, Side::Defense, x) == Some(after))
                    {
                        expected |= 1 << x;
                    }
                }
            }
            let result = ctx.candidate_region(c, walls) & empty;
            assert_eq!(result, kept & !expected, "{c:?}");
            extra += (expected & !ctx.wall_dame_omissions(c, walls[0], kept, domain)).count_ones();
        });
        assert!(extra > 0);
    }
}
