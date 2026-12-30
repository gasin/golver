//! Permanent walls, playable regions, position projection and history cuts.
use super::{Bits, Board, Config, Grid, Side, Wall};

impl Grid {
    pub(in crate::solver) fn anchor_walls(&mut self, board: Board, goals: Bits) {
        // These outside liberties can never be filled. Every initial chain
        // touching one is permanent, even at its points inside the move area.
        let outside_air = self.on_board & !self.region & !board.occupied();
        self.walls = board.0.map(|stones| {
            let permanent = self.connected(self.adjacent(outside_air) & stones, stones);
            Wall {
                stones: permanent,
                adjacent: self.adjacent(permanent),
            }
        });
        let permanent = self.walls[0].stones | self.walls[1].stones;
        let open = self.on_board & !(permanent | outside_air);
        let target_area = self.connected(goals & open, open);
        // A move in another component cannot touch a mutable target-side
        // chain. A chain spanning components through a wall is already safe.
        self.terminal_area =
            (self.region & open & !target_area != 0).then_some(target_area | permanent);
    }

    /// Canonicalize the back of an attacking wall at a fresh interval.
    /// Keep any component that can still affect a target or external air.
    pub(super) fn project_sealed_area(&self, c: Config) -> Config {
        #[cfg(test)]
        if self.bypass.regions {
            return c;
        }
        let empty = self.on_board & !c.board.occupied();
        let outside = empty & !self.region;
        if outside == 0 || c.goals == 0 {
            return c;
        }
        let wall = self.external_stones(c.board, empty, Side::Attack);
        let open = self.on_board & !(wall | outside);
        // A capture of one of several targets can leave a ko ban in
        // the detached area. Its recapture point must stay empty.
        let ban = c.ban.map_or(0, |q| 1 << q);
        let seeds = c.goals | ban | !self.region | self.adjacent(outside);
        let local = self.connected(seeds & open, open);
        // Encode the entire sealed side as solid wall. Its shape behind
        // the boundary disappears, but the boundary still has a path to
        // outside air, even when its original connecting stones were hidden.
        let sealed = open & !local;
        let board = Board([
            c.board.stones(Side::Attack) | sealed,
            c.board.stones(Side::Defense) & !sealed,
        ]);
        Config { board, ..c }
    }

    pub(super) fn terminal_key(&self, config: Config) -> (Board, Bits) {
        #[cfg(test)]
        if self.bypass.regions {
            return (config.board, config.goals);
        }
        let area = self.terminal_area.unwrap_or(Bits::MAX);
        (
            Board(config.board.0.map(|stones| stones & area)),
            config.goals,
        )
    }

    pub(super) fn current_walls(&self, board: Board) -> [Bits; 2] {
        let empty = self.on_board & !board.occupied();
        [Side::Attack, Side::Defense].map(|side| self.external_stones(board, empty, side))
    }

    pub(super) fn region_with_walls(&self, config: Config, walls: [Bits; 2]) -> Bits {
        let outside = self.on_board & !config.board.occupied() & !self.region;
        #[cfg(test)]
        if self.bypass.regions {
            return self.region;
        }
        if outside == 0 {
            return self.region;
        }
        let walls = walls[0] | walls[1];
        // Removable stones can leave a path open once they are captured.
        let open = self.on_board & !(outside | walls);
        self.region & self.connected(config.goals & open, open)
    }

    pub(super) fn external_stones(&self, board: Board, empty: Bits, side: Side) -> Bits {
        let stones = board.stones(side);
        let anchored = self.walls[side as usize].stones;
        if stones == anchored {
            return anchored;
        }
        self.connected(
            anchored | (self.adjacent(empty & !self.region) & stones),
            stones,
        )
    }

    pub(super) fn forced_connections(&self, c: Config, walls: [Bits; 2]) -> Bits {
        let empty = self.on_board & !c.board.occupied();
        let defense =
            walls[Side::Defense as usize] | self.connected(c.goals, c.board.stones(Side::Defense));
        let attack = walls[Side::Attack as usize];
        let protected = [attack, defense];
        let own = protected[c.turn as usize];
        let opponent = protected[c.turn.other() as usize];
        if own == 0 || opponent == 0 {
            return 0;
        }

        // Look backwards from our protected chains through empty points
        // bordering the opposing protected chains. Capturing a chain that
        // touches this set must extend a protected chain or fill a path to ours.
        let forced = self.region & empty & self.adjacent(opponent);
        let connected = self.connected(self.adjacent(own) & forced, forced);
        connected | self.adjacent(connected)
    }
}
