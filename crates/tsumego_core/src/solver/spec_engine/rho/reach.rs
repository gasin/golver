//! DFPN for the auxiliary least fixed points. Board IDs, terminal tests
//! and finite board proofs are shared. No main-game history or thresholds
//! enter this game. A cycle stays pending until the fixed point closes.
use super::super::{
    attack_order, defense_order, move_slot, reply_history::ReplyHistory, BoardBuilder,
    BoardContext, CandidateOrder, Child, Move, MoveOrder, Position, Result, Search, Side,
};
use super::Test;
use std::collections::HashMap;
use std::hash::{BuildHasherDefault, Hasher};

// Only for the internal sequential board IDs. No position data is hashed here.
#[derive(Default)]
struct BoardIdHasher(u64);
impl Hasher for BoardIdHasher {
    fn write_u32(&mut self, id: u32) {
        self.0 = u64::from(id).wrapping_mul(0x9e3779b97f4a7c15);
    }
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, _: &[u8]) {
        unreachable!("the key is a board ID")
    }
}
type ById<T> = HashMap<u32, T, BuildHasherDefault<BoardIdHasher>>;

#[derive(Default, Clone, Copy, PartialEq, Eq)]
enum Memo {
    #[default]
    Fresh,
    Open,
    Known(bool),
}

#[derive(Default, Clone, Copy)]
struct Node {
    memo: [Memo; 3],
    free: Option<bool>,
    hint: Option<u8>,
}
#[derive(Default)]
pub(in crate::solver::spec_engine) struct Table {
    nodes: ById<Node>,
    higher: HashMap<(u32, u32), Memo>,
    history: ReplyHistory,
    stop: u64,
    marked: Vec<(u32, Test)>,
}

pub(super) struct Game<'a, 'm> {
    pub(super) ctx: &'a mut BoardContext,
    pub(super) graph: &'a mut BoardBuilder,
    pub(super) order: Option<&'a mut MoveOrder<'m>>,
}

#[derive(Clone, Copy)]
struct Edge {
    offset: u8,
    slot: u8,
    paid: bool,
    tier: CandidateOrder,
}
impl Edge {
    fn movement(self) -> Move {
        if self.slot == move_slot(Move::Pass) as u8 {
            Move::Pass
        } else {
            Move::Play(self.slot as usize)
        }
    }
    fn next(self, q: Test, defense: bool) -> Option<Test> {
        Some(if self.paid {
            match (q, defense) {
                (Test::Escape, true) => q,
                (Test::Escape, false) | (_, true) | (Test::Limit(0), false) => return None,
                _ => Test::Capture,
            }
        } else if self.movement() == Move::Pass && defense {
            match q {
                Test::Limit(k) if k > 0 => Test::Limit(k - 1),
                _ => q,
            }
        } else {
            q
        })
    }
}
struct Frame {
    moves: Vec<Branch>,
    unresolved: bool,
    refuted: bool,
    // Limit(0) omits paid defenses. Propagate safety through D only
    // when there is no ban and every completed reply has a certificate.
    all_replies_safe: bool,
}
struct Branch {
    edge: Edge,
    next: Test,
    started: bool,
    numbers: [u64; 2],
}
enum Status {
    Done(Memo),
    Suspended([u64; 2]),
}

impl Table {
    // A probe spans all nested tests for one main-game comparison. Keep
    // certificates but roll every unfinished dependency back on interruption.
    pub(in crate::solver::spec_engine) fn probe(&mut self, remaining: u64) {
        debug_assert!(self.marked.is_empty());
        self.stop = remaining.saturating_sub(128);
    }
    pub(in crate::solver::spec_engine) fn end_probe(&mut self) {
        self.stop = 0;
        while let Some((id, q)) = self.marked.pop() {
            let m = self.entry(id, q);
            if *m == Memo::Open {
                *m = Memo::Fresh;
            }
        }
    }

    fn charge(&self, ctx: &mut BoardContext) -> Result<()> {
        if self.stop != 0 && ctx.remaining <= self.stop {
            return Err(super::super::Stop::Deferred);
        }
        ctx.charge_rule()
    }

    fn entry(&mut self, id: u32, q: Test) -> &mut Memo {
        let slot = match q {
            Test::Capture => 0,
            Test::Escape => 1,
            Test::Limit(0) => 2,
            Test::Limit(k) => return self.higher.entry((id, k)).or_default(),
        };
        &mut self.nodes.entry(id).or_default().memo[slot]
    }
}
impl Game<'_, '_> {
    fn edges(
        &mut self,
        id: usize,
        previous: Option<Move>,
    ) -> Result<smallvec::SmallVec<[Edge; 12]>> {
        let g = &mut self.graph;
        g.expand(self.ctx, id)?;
        let c = g.config(id);
        let ctx = &mut self.ctx;
        let mut moves: smallvec::SmallVec<[Child; 12]> = smallvec::SmallVec::new();
        for (offset, e) in g.edges(id).iter().enumerate() {
            moves.push(g.child(c, e, offset as u8));
        }
        let tier = |m: &Child| {
            let k = Search::static_order(&ctx.grid, c, m, None, None);
            if c.turn == Side::Defense
                && m.config.ban.is_none()
                && matches!(k, CandidateOrder::Capture | CandidateOrder::Ordinary)
                && m.can_be_captured_in_reply(
                    &ctx.grid,
                    super::super::Resources {
                        ko: true,
                        pass: true,
                    },
                )
            {
                CandidateOrder::CapturableDefense
            } else {
                k
            }
        };
        let mut tiers = [CandidateOrder::Ordinary; 129];
        for m in &moves {
            tiers[move_slot(m.movement)] = tier(m);
        }
        moves.sort_by_key(|m| tiers[move_slot(m.movement)]);
        let l = moves.partition_point(|m| tiers[move_slot(m.movement)] < CandidateOrder::Ordinary);
        let h = moves.partition_point(|m| tiers[move_slot(m.movement)] <= CandidateOrder::Ordinary);
        if let Some(order) = self.order.as_mut() {
            let slice = &mut moves[l..h];
            if slice.len() > 1
                && (!order.rank(
                    Position {
                        node: Some(id as u32),
                        ..Position::root(c)
                    },
                    slice,
                    ctx.grid.region,
                ) || order.uses_tactical_correction())
            {
                match c.turn {
                    Side::Attack => attack_order::prefer_supported_attacks(&ctx.grid, c, slice),
                    Side::Defense => defense_order::prefer_defensive_progress(&ctx.grid, slice),
                }
            }
        }
        g.rho.history.order(c.turn, previous, &mut moves[l..h]);
        let mut edges = smallvec::SmallVec::new();
        for m in moves {
            let paid = matches!(m.movement,Move::Play(q) if Some(q as u8)==c.ban);
            edges.push(Edge {
                offset: m.edge_offset.expect("board edge"),
                slot: move_slot(m.movement) as u8,
                paid,
                tier: tiers[move_slot(m.movement)],
            });
        }
        Ok(edges)
    }

    // Suspended branches use stable offsets into the board graph.
    // Intern the child only when the search actually follows this edge.
    fn successor(&mut self, id: u32, e: Edge) -> Result<u32> {
        let g = &mut self.graph;
        let i = g.nodes[id as usize].edges().start + usize::from(e.offset);
        let edge = &g.edges[i];
        if !edge.deferred() {
            return Ok(edge.child());
        }
        let next = g.child(g.config(id as usize), edge, e.offset);
        g.materialize(id, &next, &mut self.ctx.metrics.board_layouts)
    }

    // A ko-on proof transfers to every test only if each winning move
    // is free and every opponent reply (including paid ones) is covered.
    // Follow strictly decreasing proof ranks to exclude circular witnesses.
    fn free_proof(&mut self, id: usize, proof: super::super::BoardProof, depth: usize) -> bool {
        if proof.distance == 0 {
            return true;
        }
        if depth >= 256 {
            return false;
        }
        if let Some(b) = self.graph.rho.nodes.entry(id as u32).or_default().free {
            return b;
        }
        let c = self.graph.config(id);
        let or = c.turn == proof.winner;
        let edges = self.graph.nodes[id].edges();
        if edges.is_empty() {
            return or && proof.distance == 1;
        }
        let mut ok = !or;
        for i in edges {
            let e = &self.graph.edges[i];
            if or && e.requires_ko(c.ban) {
                continue;
            }
            let covered = if e.deferred() {
                false
            } else {
                let child = e.child() as usize;
                self.graph.phase_proof(child, true).is_some_and(|p| {
                    p.winner == proof.winner
                        && p.distance < proof.distance
                        && self.free_proof(child, p, depth + 1)
                })
            };
            if covered == or {
                ok = or;
                break;
            }
        }
        self.graph.rho.nodes.entry(id as u32).or_default().free = Some(ok);
        ok
    }

    fn quick(&mut self, id: u32, q: Test, depth: usize) -> Result<Option<bool>> {
        #[cfg(feature = "rho-reuse")]
        {
            let mut known = |t| *self.graph.rho.entry(id, t);
            match q {
                Test::Limit(_) if known(Test::Capture) == Memo::Known(false) => {
                    return Ok(Some(false))
                }
                Test::Limit(k) if k > 0 && known(Test::Limit(k - 1)) == Memo::Known(true) => {
                    return Ok(Some(true))
                }
                Test::Capture if known(Test::Limit(0)) == Memo::Known(true) => {
                    return Ok(Some(true))
                }
                _ => {}
            }
        }
        let escape = q == Test::Escape;
        let i = id as usize;
        if let Some(p) = self.graph.phase_proof(i, true) {
            // Capture lets only A pay. Escape lets only D pay.
            if (q == Test::Capture && p.winner == Side::Attack)
                || (escape && p.winner == Side::Defense)
            {
                return Ok(Some(true));
            }
            if self.free_proof(i, p, depth) {
                if cfg!(feature = "rho-safety") && q == Test::Limit(0) && p.winner == Side::Attack {
                    self.record_no_escape(id);
                }
                return Ok(Some((p.winner == Side::Defense) == escape));
            }
        }
        if let Some(w) = self.graph.terminal(self.ctx, i)? {
            self.graph.prove_terminal(i, w)?;
            if cfg!(feature = "rho-safety") && q == Test::Limit(0) && w == Side::Attack {
                self.record_no_escape(id);
            }
            return Ok(Some((w == Side::Defense) == escape));
        }
        if escape && !self.solve(id, Test::Limit(0), depth + 1)? {
            return Ok(Some(true));
        }
        if cfg!(feature = "rho-safety")
            && escape
            && *self.graph.rho.entry(id, Test::Escape) == Memo::Known(false)
        {
            return Ok(Some(false));
        }
        Ok(None)
    }

    // Delta.no_escape_step. One free attack into a proven safe child
    // suffices. At D all replies must be safe, including paid ones.
    // Never replace an active dependency or infer safety from a back edge.
    fn record_no_escape(&mut self, id: u32) {
        let m = self.graph.rho.entry(id, Test::Escape);
        if *m == Memo::Fresh {
            *m = Memo::Known(false);
        }
    }

    fn finish(&mut self, id: u32, q: Test, v: bool) -> Status {
        *self.graph.rho.entry(id, q) = Memo::Known(v);
        Status::Done(Memo::Known(v))
    }

    // Numbers are relative to the side to move, just like the main
    // comparison search. Only suspended frames retain unfinished work.
    #[allow(clippy::too_many_arguments)]
    fn visit(
        &mut self,
        id: u32,
        q: Test,
        depth: usize,
        open: &mut Vec<u32>,
        suspended: &mut ById<Frame>,
        limit: [u64; 2],
        previous: Option<Move>,
    ) -> Result<Status> {
        let memo = *self.graph.rho.entry(id, q);
        if memo != Memo::Fresh {
            return Ok(Status::Done(memo));
        }
        if depth > 512 {
            return Err(super::super::Stop::Error("rho search depth exceeded"));
        }
        let side = self.graph.config(id as usize).turn;
        let defense = side == Side::Defense;
        let existential = defense == (q == Test::Escape);
        // On an existential turn with no ban, the opponent can answer
        // pass with pass, returning to the same state (or a weaker limit).
        // In Escape, quick has already checked membership in Limit(0),
        // so the free pass cannot itself leave that region. A finite
        // reachability witness can omit this pair. Keep universal passes.
        let skip_pass = existential && self.graph.config(id as usize).ban.is_none();
        let mut f = if let Some(f) = suspended.remove(&id) {
            f
        } else {
            self.graph.rho.charge(self.ctx)?;
            if let Some(v) = self.quick(id, q, depth)? {
                return Ok(self.finish(id, q, v));
            }
            let range = self.edges(id as usize, previous)?;
            let width = range.len();
            // Expanding a position may have completed a board proof.
            if self.graph.phase_proof(id as usize, true).is_some() {
                if let Some(v) = self.quick(id, q, depth)? {
                    return Ok(self.finish(id, q, v));
                }
            }
            let mut moves = Vec::with_capacity(width);
            for edge in range {
                if skip_pass && edge.movement() == Move::Pass {
                    continue;
                }
                if let Some(next) = edge.next(q, defense) {
                    moves.push(Branch {
                        edge,
                        next,
                        started: false,
                        numbers: [1, 1 + (width * moves.len()) as u64],
                    })
                }
            }
            Frame {
                moves,
                unresolved: false,
                refuted: false,
                all_replies_safe: cfg!(feature = "rho-safety")
                    && q == Test::Limit(0)
                    && defense
                    && self.graph.config(id as usize).ban.is_none(),
            }
        };
        if self.graph.rho.stop != 0 {
            self.graph.rho.marked.push((id, q));
        }
        *self.graph.rho.entry(id, q) = Memo::Open;
        while !f.moves.is_empty() {
            let (mut best, mut second, mut at, mut sum) = (u64::MAX, u64::MAX, 0, 0);
            for (i, b) in f.moves.iter().enumerate() {
                sum += b.numbers[0];
                if b.numbers[1] < best {
                    second = best;
                    best = b.numbers[1];
                    at = i;
                } else {
                    second = second.min(b.numbers[1]);
                }
            }
            if best >= limit[0] || sum >= limit[1] {
                *self.graph.rho.entry(id, q) = Memo::Fresh;
                suspended.insert(id, f);
                return Ok(Status::Suspended([best, sum]));
            }
            if f.refuted {
                second = second.saturating_mul(2);
            }
            let b = &mut f.moves[at];
            let edge = b.edge;
            let to = self.successor(id, edge)?;
            let child_limit = [
                limit[1] - (sum - b.numbers[0]),
                limit[0].min(second.saturating_add(1)),
            ];
            // Each suspended node has a single scheduling parent. A second
            // incoming edge must not repeatedly revise the same thresholds
            // around a cycle. Finish it here, or leave a deep dependency
            // for the closure sweep, which retries it without thresholds.
            let shared = q == b.next && !b.started && suspended.contains_key(&to);
            let status = if shared && depth > 32 {
                Status::Done(Memo::Open)
            } else if q == b.next {
                self.visit(
                    to,
                    q,
                    depth + 1,
                    open,
                    suspended,
                    if shared { [u64::MAX; 2] } else { child_limit },
                    Some(edge.movement()),
                )?
            } else {
                // Changes of test form a DAG, so finish the nested game.
                Status::Done(Memo::Known(self.solve(to, b.next, depth + 1)?))
            };
            match status {
                Status::Suspended(n) => {
                    b.started = true;
                    b.numbers = n;
                    continue;
                }
                Status::Done(Memo::Known(v)) if v == existential => {
                    self.graph
                        .rho
                        .history
                        .record(side, previous, edge.movement());
                    self.graph.rho.nodes.entry(id).or_default().hint = Some(edge.slot);
                    if cfg!(feature = "rho-safety")
                        && q == Test::Limit(0)
                        && v
                        && *self.graph.rho.entry(to, Test::Escape) == Memo::Known(false)
                    {
                        self.record_no_escape(id);
                    }
                    return Ok(self.finish(id, q, v));
                }
                Status::Done(Memo::Open) => f.unresolved = true,
                Status::Done(Memo::Known(_)) => {
                    self.graph
                        .rho
                        .history
                        .record_loss(side, previous, edge.movement());
                    if f.all_replies_safe
                        && *self.graph.rho.entry(to, Test::Escape) != Memo::Known(false)
                    {
                        f.all_replies_safe = false;
                    }
                    f.refuted = true
                }
                Status::Done(Memo::Fresh) => unreachable!(),
            }
            f.moves.remove(at);
            // A reply that refuted a sibling is a useful candidate. Only
            // exchange unopened moves within the same priority tier.
            {
                if let Some(point) = self
                    .graph
                    .rho
                    .nodes
                    .entry(to)
                    .or_default()
                    .hint
                    .filter(|&p| p as usize != move_slot(Move::Pass))
                {
                    if let Some(j) = f.moves.iter().position(|b| {
                        b.edge.slot == point
                            && !b.started
                            && b.edge.tier <= CandidateOrder::Ordinary
                    }) {
                        if let Some(i) = f.moves[..j]
                            .iter()
                            .position(|b| !b.started && b.edge.tier == f.moves[j].edge.tier)
                        {
                            let (left, right) = f.moves.split_at_mut(j);
                            std::mem::swap(&mut left[i].numbers, &mut right[0].numbers);
                            f.moves.swap(i, j);
                        }
                    }
                }
            }
            if at == 0 {
                if let Some(b) = f.moves.first_mut().filter(|b| !b.started) {
                    b.numbers[1] = 1;
                }
            }
        }
        if f.unresolved {
            open.push(id);
            Ok(Status::Done(Memo::Open))
        } else {
            if f.all_replies_safe {
                self.record_no_escape(id);
            }
            Ok(self.finish(id, q, !existential))
        }
    }

    pub(super) fn solve(&mut self, id: u32, q: Test, depth: usize) -> Result<bool> {
        if let Memo::Known(v) = *self.graph.rho.entry(id, q) {
            return Ok(v);
        }
        let mut open = Vec::new();
        let mut suspended = ById::default();
        self.visit(id, q, depth, &mut open, &mut suspended, [u64::MAX; 2], None)?;
        loop {
            // A cutoff can leave pending nodes with dependencies inside a
            // discarded frame. They are not safe to cache as disproved.
            if let Memo::Known(v) = *self.graph.rho.entry(id, q) {
                for key in open {
                    let m = self.graph.rho.entry(key, q);
                    if *m == Memo::Open {
                        *m = Memo::Fresh
                    }
                }
                return Ok(v);
            }
            // Resolve all edges of the remaining component. A missing
            // dependency is a suspended position, never a back edge.
            let mut changed = false;
            let before = open.len();
            for i in 0..before {
                let key = open[i];
                if *self.graph.rho.entry(key, q) != Memo::Open {
                    continue;
                }
                self.graph.rho.charge(self.ctx)?;
                let defense = self.graph.config(key as usize).turn == Side::Defense;
                let existential = defense == (q == Test::Escape);
                let mut unknown = false;
                let mut value = !existential;
                // The closure needs every legal dependency, in any order.
                let config = self.graph.config(key as usize);
                for offset in 0..self.graph.edges(key as usize).len() {
                    let e = &self.graph.edges(key as usize)[offset];
                    let edge = Edge {
                        offset: offset as u8,
                        slot: move_slot(e.movement()) as u8,
                        paid: e.requires_ko(config.ban),
                        tier: CandidateOrder::Ordinary,
                    };
                    if existential && config.ban.is_none() && edge.movement() == Move::Pass {
                        continue;
                    }
                    let Some(next) = edge.next(q, defense) else {
                        continue;
                    };
                    let to = self.successor(key, edge)?;
                    if next != q {
                        self.solve(to, next, depth + 1)?;
                    } else if *self.graph.rho.entry(to, q) == Memo::Fresh {
                        self.visit(
                            to,
                            q,
                            depth + 1,
                            &mut open,
                            &mut suspended,
                            [u64::MAX; 2],
                            None,
                        )?;
                    }
                    match *self.graph.rho.entry(to, next) {
                        Memo::Known(v) if v == existential => {
                            value = v;
                            unknown = false;
                            break;
                        }
                        Memo::Open => unknown = true,
                        Memo::Known(_) => {}
                        Memo::Fresh => unreachable!(),
                    }
                }
                if !unknown {
                    self.finish(key, q, value);
                    changed = true;
                }
            }
            if !changed && before == open.len() {
                // No new proof can enter this closed set. All remaining
                // nodes are false in the least fixed point.
                for key in open {
                    let m = self.graph.rho.entry(key, q);
                    if *m == Memo::Open {
                        *m = Memo::Known(false)
                    }
                }
                return Ok(false);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Aux, Config};
    use super::*;
    use crate::solver::spec_engine::{Board, Grid};

    #[test]
    fn compare_reachability_with_graph_free_fixed_points() {
        // Every valid single-target 3x2 layout, both turns. Reuse the
        // graph across tests, including tests that may pay for a ko.
        let grid = Grid::new(3, 2, 63).unwrap();
        let mut checked = 0;
        let mut reused = 0;
        for mask in 0..3u32.pow(6) {
            let mut board = Board([0, 0]);
            for i in 0..6 {
                let cell = mask / 3u32.pow(i) % 3;
                if cell != 0 {
                    board.0[(cell - 1) as usize] |= 1 << i;
                }
            }
            let goals = board.stones(Side::Defense) & board.stones(Side::Defense).wrapping_neg();
            if grid.validate(board, goals).is_err() {
                continue;
            }
            for turn in [Side::Defense, Side::Attack] {
                let c = Config {
                    board,
                    goals,
                    turn,
                    ban: None,
                };
                let mut control = Aux::default();
                let mut reference = BoardContext::new(grid.clone(), 1_000_000);
                let mut ctx = BoardContext::new(grid.clone(), 1_000_000);
                let mut graph = BoardBuilder::on_demand(
                    &mut ctx,
                    &Position::root(c),
                    crate::solver::spec_engine::RootGoal::AllMoves,
                )
                .unwrap();
                let mut game = Game {
                    ctx: &mut ctx,
                    graph: &mut graph,
                    order: None,
                };
                for q in [
                    Test::Capture,
                    Test::Limit(0),
                    Test::Escape,
                    Test::Limit(2),
                    Test::Limit(1),
                ] {
                    let expected = control.solve(&mut reference, c, q, 0).unwrap();
                    if q == Test::Escape && *game.graph.rho.entry(0, q) == Memo::Known(false) {
                        reused += 1;
                        assert!(!expected, "{c:?}");
                    }
                    assert_eq!(game.solve(0, q, 0), Ok(expected), "{c:?}");
                }
                checked += 1;
            }
        }
        assert!(checked > 300);
        assert_eq!(reused > 0, cfg!(feature = "rho-safety"));
    }
    #[test]
    fn interrupted_tests_can_restart_with_a_shared_graph() {
        // Include actual ko bans generated by a legal capture. The first
        // probe for a test may end during a different, nested fixed point.
        let grid = Grid::new(3, 3, 511).unwrap();
        let mut interruptions = 0;
        let mut bans = 0;
        let mut cases = 0;
        for mask in (0..3u32.pow(9)).step_by(17) {
            let mut board = Board([0, 0]);
            for i in 0..9 {
                let cell = mask / 3u32.pow(i) % 3;
                if cell != 0 {
                    board.0[(cell - 1) as usize] |= 1 << i;
                }
            }
            let goals = board.stones(Side::Defense);
            if grid.validate(board, goals).is_err() {
                continue;
            }
            for turn in [Side::Defense, Side::Attack] {
                let c = Config {
                    board,
                    goals,
                    turn,
                    ban: None,
                };
                let generator = BoardContext::new(grid.clone(), 1_000_000);
                let kos = generator.generate_children(c, true).filter_map(|child| {
                    (child.config.ban.is_some() && child.config.goals != 0).then_some(child.config)
                });
                for root in std::iter::once(c).chain(kos) {
                    bans += usize::from(root.ban.is_some());
                    cases += 1;
                    let mut control = Aux::default();
                    let mut reference = BoardContext::new(grid.clone(), 1_000_000);
                    let mut ctx = BoardContext::new(grid.clone(), 1_000_000);
                    let mut graph = BoardBuilder::on_demand(
                        &mut ctx,
                        &Position::root(root),
                        crate::solver::spec_engine::RootGoal::AllMoves,
                    )
                    .unwrap();
                    let mut game = Game {
                        ctx: &mut ctx,
                        graph: &mut graph,
                        order: None,
                    };
                    for q in [
                        Test::Escape,
                        Test::Limit(2),
                        Test::Limit(0),
                        Test::Capture,
                        Test::Limit(1),
                    ] {
                        let expected = control.solve(&mut reference, root, q, 0).unwrap();
                        game.graph.rho.stop = game.ctx.remaining - 3;
                        let first = game.solve(0, q, 0);
                        game.graph.rho.end_probe();
                        if first == Err(crate::solver::spec_engine::Stop::Deferred) {
                            interruptions += 1;
                        } else {
                            assert_eq!(first, Ok(expected), "{root:?}");
                        }
                        assert!(game
                            .graph
                            .rho
                            .nodes
                            .values()
                            .all(|n| !n.memo.contains(&Memo::Open)));
                        assert!(game.graph.rho.higher.values().all(|&m| m != Memo::Open));
                        assert_eq!(game.solve(0, q, 0), Ok(expected), "{root:?}");
                    }
                }
            }
        }
        assert!(
            cases > 300 && bans > 0 && interruptions > 50,
            "{cases}, {bans}, {interruptions}"
        );
    }
}
