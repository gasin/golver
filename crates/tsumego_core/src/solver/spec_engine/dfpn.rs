//! Path-local df-pn. Every comparison owns its frontier. Only the regular
//! empty-epoch cache and board proofs may cross paths or comparisons.
use super::{
    board_order::{BoardInput, Observation},
    board_result, move_slot, CandidateOrder, Child, Epoch, Inspection, Move, Position, Result,
    Search, Side, Value,
};

#[derive(Clone, Copy)]
pub(super) struct Question {
    pivot: Value,
    strict: bool,
}

impl Question {
    // Defense attains the target with >=, attack with <= (a refutation of >).
    pub(super) fn attain(side: Side, pivot: Value) -> Self {
        Self {
            pivot,
            strict: side == Side::Attack,
        }
    }

    pub(super) fn yes(&self, value: Value) -> bool {
        value > self.pivot || (!self.strict && value == self.pivot)
    }

    pub(super) fn wins(&self, side: Side, value: Value) -> bool {
        self.yes(value) == (side == Side::Defense)
    }
}

// Relative to the side to move. A proved or disproved child is removed,
// so all sums are finite and every active proof number is positive.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Numbers {
    proof: u64,
    disproof: u64,
}

impl Numbers {
    #[cfg(test)]
    const LEAF: Self = Self {
        proof: 1,
        disproof: 1,
    };
    const ROOT: Self = Self {
        proof: u64::MAX,
        disproof: u64::MAX,
    };
}

// A frame never moves to another parent or epoch. The graph appends edge
// lists and may fill in deferred IDs, but never reorders an existing list.
// At most 128 points and pass fit in one list.
struct Branch {
    prior: u16,
    slot: u8,
    offset: Option<u8>,
    tier: CandidateOrder,
    // Only ordinary moves waiting for ranking need the original reply score.
    score: i16,
    pending: Option<Box<Frame>>,
}

impl Branch {
    fn restore(&self, search: &Search<'_>, p: Position) -> Child {
        let Some(parent) = p.node else {
            // Independent training probes and the graph-free test oracle.
            let movement = if usize::from(self.slot) == move_slot(Move::Pass) {
                Move::Pass
            } else {
                Move::Play(usize::from(self.slot))
            };
            return search
                .board
                .legal_child(p.config, p.allows_paid_ko(), movement)
                .expect("generated move survives suspension");
        };
        let offset = self.offset.expect("graph branch has a parent edge");
        let graph = search.graph();
        let edge = &graph.edges(parent as usize)[usize::from(offset)];
        debug_assert_eq!(move_slot(edge.movement()), usize::from(self.slot));
        graph.child(p.config, edge, offset)
    }

    fn numbers(&self) -> Numbers {
        self.pending.as_ref().map_or(
            Numbers {
                proof: 1,
                disproof: self.prior.into(),
            },
            |f| f.numbers,
        )
    }
}

// Collected only for training. Suspended moves are not observations until
// their comparison resolves. An observation may still be a one-sided bound.
#[derive(Default)]
struct Samples {
    tried: Vec<Child>,
    observed: Vec<Observation>,
}

// Ordering inputs used only on the first visit, never stored on suspension.
struct FrameOrder {
    previous: Option<Move>,
    reply: Option<Move>,
    disproof: u64,
}

struct Frame {
    samples: Option<Box<Samples>>,
    open: Vec<Branch>,
    numbers: Numbers,
    choice: usize,
    second: u64,
    // A refuted choice can only be the losing endpoint or a ko bound.
    // Leave the endpoint implicit rather than carrying four fractions in
    // every suspended frame. The witness still records the first loss.
    best: Option<Box<Value>>,
    witness: Option<Move>,
    sibling: Option<Move>,
    // Contiguous, unopened ordinary placements. Priors belong to the
    // slots in this range, not to the moves that will occupy them.
    unranked: std::ops::Range<usize>,
}

impl Frame {
    fn best_bound(&self, side: Side) -> Value {
        self.best
            .as_deref()
            .copied()
            .unwrap_or_else(|| board_result(side.other()))
    }

    fn refute(&mut self, side: Side, i: usize, movement: Move, value: Value) {
        let best = self.best_bound(side);
        if self.witness.is_none()
            || (if side == Side::Defense {
                value > best
            } else {
                value < best
            })
        {
            self.witness = Some(movement);
            if value != board_result(side.other()) {
                debug_assert!(matches!(value, Value::Ko(_)));
                self.best = Some(Box::new(value));
            }
        }
        debug_assert!(!self.unranked.contains(&i));
        if i < self.unranked.start {
            self.unranked.start -= 1;
            self.unranked.end -= 1;
        }
        self.open.remove(i);
        // A proved endpoint loss removes the reason for charging the new
        // front candidate its old rank. A ko bound only refutes this query.
        // Never replace a suspended subtree's actual proof numbers.
        if i == 0 && value == board_result(side.other()) {
            if let Some(next) = self.open.first_mut().filter(|b| b.pending.is_none()) {
                next.prior = 1;
            }
        }
    }

    fn preempt(&mut self, reply: Option<Move>) {
        // Try occupying the point that refuted a sibling. Only exchange
        // unvisited peers. A suspended branch keeps its own proof numbers.
        let Some(Move::Play(point)) = reply else {
            return;
        };
        let Some(j) = self.open.iter().position(|b| {
            usize::from(b.slot) == point
                && b.pending.is_none()
                && b.tier <= CandidateOrder::Ordinary
        }) else {
            return;
        };
        let Some(i) = self.open[..j]
            .iter()
            .position(|b| b.pending.is_none() && b.tier == self.open[j].tier)
        else {
            return;
        };
        let (left, right) = self.open.split_at_mut(j);
        std::mem::swap(&mut left[i].prior, &mut right[0].prior);
        self.open.swap(i, j);
    }

    // Only a change to a child can change the best and runner-up costs.
    // Resumption changes the limits but leaves this summary intact.
    fn refresh(&mut self) {
        let (mut best, mut second, mut index, mut sum) = (u64::MAX, u64::MAX, 0, 0);
        for (i, b) in self.open.iter().enumerate() {
            let n = b.numbers();
            sum += n.proof;

            if n.disproof < best {
                second = best;
                best = n.disproof;
                index = i;
            } else {
                second = second.min(n.disproof);
            }
        }
        self.numbers = Numbers {
            proof: best,
            disproof: sum,
        };
        self.choice = index;
        self.second = second;
    }

    fn choose(&self, limit: Numbers, extend: bool) -> Option<(usize, Numbers)> {
        let index = self.choice;
        let second = self.second;
        let Numbers {
            proof: best,
            disproof: sum,
        } = self.numbers;
        if best >= limit.proof || sum >= limit.disproof {
            return None;
        }
        // Delay switching only within the caller's threshold. A single
        // remaining branch has no runner-up, represented by u64::MAX.
        // Switch early until this comparison has refuted at least one move.
        let second = if extend && self.witness.is_some() {
            second.saturating_mul(2)
        } else {
            second
        };
        Some((
            index,
            Numbers {
                proof: limit.disproof - (sum - self.open[index].numbers().proof),
                disproof: limit.proof.min(second.saturating_add(1)),
            },
        ))
    }
}

impl Search<'_> {
    // Ranking can be postponed while an earlier tactical move is read.
    // Restore the reply scores as of expansion, since other branches may
    // have updated the history table during the suspension.
    fn rank_remaining(&mut self, p: Position, previous: Option<Move>, frame: &mut Frame) {
        let slice = &mut frame.open[std::mem::take(&mut frame.unranked)];
        debug_assert!(slice.iter().all(|b| b.pending.is_none()));
        let mut scores = [0; 128];
        let mut children = Vec::with_capacity(slice.len());
        for b in slice.iter() {
            scores[b.slot as usize] = b.score;
            children.push(b.restore(self, p));
        }
        self.rank_ordinary(p, &mut children, previous, Some(&scores));
        for (b, c) in slice.iter_mut().zip(children) {
            b.slot = move_slot(c.movement) as u8;
            b.offset = c.edge_offset;
        }
    }

    pub(super) fn dfpn_initial(
        &mut self,
        parent: Position,
        child: &Child,
        epoch: &mut Epoch,
        sibling: &mut Option<Move>,
    ) -> Result<Value> {
        Self::resolve(child.config.turn, |q| {
            self.compare_child(parent, child, epoch, q, sibling)
        })
    }

    pub(super) fn dfpn_value(&mut self, p: Position, epoch: &mut Epoch) -> Result<Value> {
        Self::resolve(p.config.turn, |q| self.compare_position(p, epoch, q))
    }

    pub(super) fn compare_position(
        &mut self,
        p: Position,
        epoch: &mut Epoch,
        q: &Question,
    ) -> Result<Value> {
        self.df_visit(p, epoch, q, Numbers::ROOT, &mut None, &mut None, None, None)
            .map(|v| v.expect("unlimited proof thresholds resolve a comparison"))
    }

    pub(super) fn compare_child(
        &mut self,
        parent: Position,
        child: &Child,
        epoch: &mut Epoch,
        q: &Question,
        sibling: &mut Option<Move>,
    ) -> Result<Value> {
        self.df_child(parent, child, epoch, q, Numbers::ROOT, &mut None, sibling)
            .map(|v| v.expect("unlimited proof thresholds resolve a comparison"))
    }

    // Check both endpoints, starting with a win for the previous mover.
    // After that, ask the responder to attain its optimistic bound. Each
    // comparison either proves equality or strictly narrows the interval.
    fn resolve(turn: Side, mut compare: impl FnMut(&Question) -> Result<Value>) -> Result<Value> {
        let (mut lo, mut hi) = (Value::Dead, Value::Alive);
        let mut endpoints = [turn.other(), turn].into_iter();
        loop {
            let q = match endpoints.next() {
                Some(side) => Question::attain(side, board_result(side)),
                None => Question::attain(turn, if turn == Side::Defense { hi } else { lo }),
            };
            let v = compare(&q)?;
            if q.yes(v) {
                lo = lo.max(v);
            } else {
                hi = hi.min(v);
            }
            assert!(lo <= hi);
            if lo == hi {
                return Ok(lo);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn df_child(
        &mut self,
        parent: Position,
        child: &Child,
        epoch: &mut Epoch,
        q: &Question,
        limit: Numbers,
        pending: &mut Option<Box<Frame>>,
        reply: &mut Option<Move>,
    ) -> Result<Option<Value>> {
        let p = self.child_position(parent, child)?;
        let reset = child.resets_history(epoch);
        let mut empty;
        let epoch = if reset {
            empty = Epoch::default();
            &mut empty
        } else {
            epoch
        };
        let mut shortcut = None;
        if pending.is_none()
            && !reset
            && parent.allows_paid_ko()
            && matches!(child.movement, Move::Play(pt) if parent.config.ban == Some(pt as u8))
        {
            shortcut = epoch
                .earlier(parent)
                .and_then(|&before| p.paid_ko_return(parent, before))
                .filter(|&(_, bound)| q.wins(p.config.turn, bound));
        }
        self.df_visit(
            p,
            epoch,
            q,
            limit,
            pending,
            reply,
            Some(child.movement),
            shortcut,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn df_visit(
        &mut self,
        p: Position,
        epoch: &mut Epoch,
        q: &Question,
        limit: Numbers,
        pending: &mut Option<Box<Frame>>,
        reply: &mut Option<Move>,
        previous: Option<Move>,
        shortcut: Option<(Move, Value)>,
    ) -> Result<Option<Value>> {
        let entry = epoch.is_empty();
        if entry {
            if let Some(v) = self.entries.reuse(p, q) {
                return Ok(Some(v));
            }
        }
        // Give a balanced pass loop a short try before making its siblings
        // wait for a full fixed point. Only the first visit can yield. A
        // deferred leaf has no child list, unlike a suspended comparison.
        const AUX_WEIGHT: u64 = 8192;
        let limited = cfg!(feature = "rho-dfpn")
            && (limit.proof <= AUX_WEIGHT || limit.disproof <= AUX_WEIGHT);
        if limited && pending.as_ref().is_some_and(|f| f.open.is_empty()) {
            return Ok(None);
        }
        // Suspended frames already passed the immutable terminal test.
        let inspected = if pending.is_some() {
            match epoch.earlier(p) {
                Some(&old) => self.inspect_cycle(p, old, Some(q), false),
                None => Ok(Inspection::Choose),
            }
        } else {
            self.inspect_query(p, epoch, Some(q), limited)
        };
        #[cfg(feature = "rho-dfpn")]
        if matches!(inspected, Err(super::Stop::Deferred)) {
            debug_assert!(limited && pending.is_none());
            // These are scheduling estimates, never bounds on the value.
            *pending = Some(Box::new(Frame {
                numbers: Numbers {
                    proof: AUX_WEIGHT,
                    disproof: AUX_WEIGHT,
                },
                choice: 0,
                second: 0,
                open: Vec::new(),
                samples: None,
                best: None,
                witness: None,
                sibling: None,
                unranked: 0..0,
            }));
            return Ok(None);
        }
        let inspected = inspected?;
        let outcome = match inspected {
            Inspection::Finish(end) => Some(end.value()),
            Inspection::Choose => {
                if pending.is_none()
                    && self
                        .board
                        .grid
                        .corner_bent_four_dead(p.config.board, p.config.goals)
                {
                    Some(Value::Dead)
                } else if let Some((m, bound)) = shortcut {
                    *reply = Some(m);
                    self.hints.record(p, m);
                    return Ok(Some(bound));
                } else if let Some(proof) = self.accepted_proof(p, epoch) {
                    Some(board_result(proof.winner))
                } else {
                    let prefix = epoch.push(p);
                    let r = self.df_search(p, epoch, q, limit, pending, reply, previous);
                    epoch.pop(p, prefix);
                    r?
                }
            }
        };
        if entry {
            if let Some(v) = outcome {
                self.entries.record(p, v, q);
            }
        }
        Ok(outcome)
    }

    // A sibling may have completed a proof while this frame was suspended.
    // Recheck only branches we actually entered. Unopened moves retain their
    // original priority. A lone branch will be checked directly by df_visit.
    fn refresh_suspended(
        &mut self,
        p: Position,
        epoch: &Epoch,
        frame: &mut Frame,
    ) -> Option<(Move, Value)> {
        let side = p.config.turn;
        let width = frame.open.len();
        let mut i = 0;
        let mut losses = [false; 129];
        while i < frame.open.len() {
            let branch = &frame.open[i];
            if branch.pending.is_none() {
                i += 1;
                continue;
            }
            debug_assert!(!frame.unranked.contains(&i));
            let child = branch.restore(self, p);
            let m = child.movement;
            if self
                .prove_children(p, epoch, std::slice::from_ref(&child), &mut losses)
                .is_some()
            {
                return Some((m, board_result(side)));
            }
            if losses[move_slot(m)] {
                frame.refute(side, i, m, board_result(side.other()));
            } else {
                i += 1;
            }
        }
        if frame.open.is_empty() {
            return Some((frame.witness.unwrap(), frame.best_bound(side)));
        }
        if frame.open.len() != width {
            frame.refresh();
        }
        None
    }

    // Training data is emitted once the comparison at the parent closes.
    fn record_samples(
        &mut self,
        p: Position,
        samples: &Samples,
        reply: Option<Move>,
        winning_ordinary: bool,
    ) {
        if winning_ordinary {
            if let Some(order) = &mut self.move_order {
                order.record(
                    p,
                    &samples.tried,
                    self.board.grid.region,
                    self.hints.get(p),
                    reply,
                );
            }
        }
        if let Some(examples) = &mut self.board_examples {
            examples.record(
                BoardInput::new(&self.board.grid, p, self.board.grid.region),
                p,
                &samples.observed,
                None,
            );
        }
    }

    // Only a fresh visit orders children and collects training probes.
    // A suspended frame retains its priors, sibling suggestion and samples.
    fn open_frame(
        &mut self,
        p: Position,
        epoch: &Epoch,
        q: &Question,
        mut children: Vec<Child>,
        losses: &[bool; 129],
        order: FrameOrder,
    ) -> Result<Frame> {
        let FrameOrder {
            previous,
            reply,
            disproof,
        } = order;
        let side = p.config.turn;
        let priorities = self.candidate_priorities(p, epoch, &children, self.hints.get(p), reply);
        let tier = |c: &Child| priorities[move_slot(c.movement)];
        children.sort_by_key(tier);
        let start = children.partition_point(|c| tier(c) < CandidateOrder::Ordinary);
        let end = children.partition_point(|c| tier(c) <= CandidateOrder::Ordinary);
        let width = children.len();
        if self.move_targets.is_some() && p.history.ply > 0 {
            self.collect_move_targets(p, epoch, &children)?;
        }
        if self.board_examples.is_some() {
            self.probe_order(p, epoch, &children[start..end], q);
        }
        let ordinary = &mut children[start..end];
        let mut unranked = 0..0;
        if ordinary.len() > 1 {
            let promoted = if self.threat_order {
                self.prefer_threat_points(p.config, ordinary)
            } else {
                0
            };
            let promoted = if promoted == 0
                && self
                    .similar_order
                    .as_ref()
                    .is_some_and(|order| order.prefer(&self.board.grid, p, ordinary, losses))
            {
                1
            } else {
                promoted
            };
            let candidates = &mut ordinary[promoted..];
            // An unopened child contributes exactly one to the sum.
            // No move will be selected on this visit if it already
            // meets the disproof threshold.
            let defer = start + promoted > 0 || width as u64 >= disproof;
            if defer && candidates.len() > 1 {
                unranked = start + promoted..end;
            } else {
                self.rank_ordinary(p, candidates, previous, None);
            }
        }
        // One step in the original order costs one local branching
        // factor. This estimate disappears after the first expansion.
        let scores = previous.and_then(|m| self.reply_history.scores(side, m));
        let collect = self
            .move_order
            .as_ref()
            .is_some_and(|order| order.collecting())
            || self
                .board_examples
                .as_ref()
                .is_some_and(|examples| examples.wants_observations(p));
        Ok(Frame {
            samples: collect.then(Box::default),
            open: children
                .into_iter()
                .enumerate()
                .map(|(i, child)| Branch {
                    // Maximum prior is 1 + 128 * 129.
                    prior: (1 + i * width) as u16,
                    offset: child.edge_offset,
                    slot: move_slot(child.movement) as u8,
                    tier: tier(&child),
                    score: if unranked.contains(&i) {
                        scores.map_or(0, |r| r[move_slot(child.movement)])
                    } else {
                        0
                    },
                    pending: None,
                })
                .collect(),
            // The first prior is one and unopened priors are sorted.
            numbers: Numbers {
                proof: 1,
                disproof: width as u64,
            },
            choice: 0,
            second: if width == 1 {
                u64::MAX
            } else {
                1 + width as u64
            },
            best: None,
            witness: None,
            sibling: None,
            unranked,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn df_search(
        &mut self,
        p: Position,
        epoch: &mut Epoch,
        q: &Question,
        limit: Numbers,
        pending: &mut Option<Box<Frame>>,
        reply: &mut Option<Move>,
        previous: Option<Move>,
    ) -> Result<Option<Value>> {
        let side = p.config.turn;
        // Give the side trying to force the endpoint more time to
        // complete a proof. For an interior comparison either side can
        // establish a useful bound.
        let extend = matches!(q.pivot, Value::Ko(_)) || q.pivot == board_result(side);
        // Allocate a box only on the first suspension and resume it in place.
        let mut first_frame = None;
        let frame = if let Some(f) = pending.as_deref_mut() {
            if f.open.len() > 1 {
                if let Some((m, v)) = self.refresh_suspended(p, epoch, f) {
                    self.hints.record(p, m);
                    if q.wins(side, v) {
                        *reply = Some(m);
                    }
                    return Ok(Some(v));
                }
            }
            f
        } else {
            if let Some(m) = self.expand_demand(p, true)? {
                *reply = Some(m);
                self.hints.record(p, m);
                return Ok(Some(board_result(side)));
            }
            let mut children = self.expanded_children(p);
            let mut losses = [false; 129];
            if let Some(m) = self
                .immediate_board_win(p, &mut children)?
                .or_else(|| self.prove_children(p, epoch, &children, &mut losses))
            {
                *reply = Some(m);
                self.hints.record(p, m);
                return Ok(Some(board_result(side)));
            }
            children.retain(|c| !losses[move_slot(c.movement)]);
            if children.is_empty() {
                return Ok(Some(board_result(side.other())));
            }
            first_frame = Some(self.open_frame(
                p,
                epoch,
                q,
                children,
                &losses,
                FrameOrder {
                    previous,
                    reply: *reply,
                    disproof: limit.disproof,
                },
            )?);
            first_frame.as_mut().unwrap()
        };
        loop {
            let Some((i, child_limit)) = frame.choose(limit, extend) else {
                if let Some(f) = first_frame {
                    *pending = Some(Box::new(f));
                }
                return Ok(None);
            };
            if frame.unranked.contains(&i) {
                self.rank_remaining(p, previous, frame);
            }
            let b = &mut frame.open[i];
            let child = b.restore(self, p);
            let before = self.board.metrics.board_states;
            let mut response = frame.sibling;
            if let Some(v) = self.df_child(
                p,
                &child,
                epoch,
                q,
                child_limit,
                &mut b.pending,
                &mut response,
            )? {
                if v == board_result(side.other()) {
                    frame.sibling = response;
                }
                let m = child.movement;
                if let Some(samples) = frame.samples.as_mut() {
                    if b.tier == CandidateOrder::Ordinary {
                        samples.tried.push(child);
                        samples.observed.extend(Observation::new(m, v, q, 0));
                    }
                    let win = q.wins(side, v);
                    let winning_ordinary = win && b.tier == CandidateOrder::Ordinary;
                    if win || frame.open.len() == 1 {
                        self.record_samples(p, samples, *reply, winning_ordinary);
                    }
                }
                if q.wins(side, v) {
                    *reply = Some(m);
                    self.hints.record(p, m);
                    if v == board_result(side) {
                        if let Some(order) = &mut self.similar_order {
                            order.record(p, m);
                        }
                    }
                    if before != self.board.metrics.board_states {
                        self.reply_history.record(side, previous, m);
                    }
                    return Ok(Some(v));
                }
                // Losing this comparison at a ko bound does not make the
                // reply a losing move. Only the opposite endpoint does.
                if v == board_result(side.other()) {
                    self.reply_history.record_loss(side, previous, m);
                }
                frame.refute(side, i, m, v);
                // A sibling reply can swap two unopened moves. Materialize
                // their original order first if the suggested point is in
                // the deferred range.
                if !frame.unranked.is_empty()
                    && response.is_some_and(|m| {
                        frame.open[frame.unranked.clone()]
                            .iter()
                            .any(|b| b.slot as usize == move_slot(m))
                    })
                {
                    self.rank_remaining(p, previous, frame);
                }
                frame.preempt(response);
                if frame.open.is_empty() {
                    self.hints.record(p, frame.witness.unwrap());
                    return Ok(Some(frame.best_bound(side)));
                }
            }
            frame.refresh();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn branch(proof: u64, disproof: u64) -> Branch {
        Branch {
            tier: CandidateOrder::Ordinary,
            score: 0,
            offset: None,
            slot: 0,
            prior: 1,
            pending: Some(Box::new(Frame {
                samples: None,
                open: Vec::new(),
                numbers: Numbers { proof, disproof },
                best: None,
                witness: None,
                sibling: None,
                unranked: 0..0,
                choice: 0,
                second: u64::MAX,
            })),
        }
    }

    #[test]
    fn a_cached_reply_loss_requires_a_history_reset_and_the_same_phase() {
        use super::super::{Board, BoardBuilder, Config, Grid, ProofMode, RootGoal};
        let config = Config {
            board: Board([1, 2]),
            turn: Side::Defense,
            ban: None,
            goals: 2,
        };
        let mut search = Search::new(Grid::new(2, 2, 15).unwrap(), 100, ProofMode::OnDemand);
        let mut graph = BoardBuilder::new(&mut search.board, config, RootGoal::BestValue).unwrap();
        let mut parent = Position {
            node: Some(0),
            ..Position::root(config)
        };
        let after = Config {
            board: Board([1, 6]),
            turn: Side::Attack,
            ..config
        };
        let node = graph
            .register_position(after, &mut search.board.metrics.board_layouts)
            .unwrap();
        search.graph = Some(Box::new(graph));
        let mut child = Child {
            edge_offset: None,
            movement: Move::Play(2),
            node: Some(node),
            config: after,
            irreversible: false,
            irreversible_if_fresh: false,
            priority: 3,
            large_atari: false,
        };
        let epoch = Epoch::default();
        search.entries.record(
            parent.child(&child),
            Value::Dead,
            &Question::attain(Side::Attack, Value::Dead),
        );
        let excluded = |parent, child: &Child| {
            let mut losses = [false; 129];
            assert_eq!(
                search.prove_children(parent, &epoch, std::slice::from_ref(child), &mut losses),
                None
            );
            losses[2]
        };
        assert!(!excluded(parent, &child));
        child.irreversible = true;
        assert!(excluded(parent, &child));
        parent.ko_enabled = false;
        assert!(!excluded(parent, &child));
    }

    #[test]
    fn thresholds_switch_to_a_sibling_and_preserve_the_pending_branch() {
        let mut f = Frame {
            samples: None,
            open: vec![branch(3, 1), branch(5, 4), branch(2, 7)],
            numbers: Numbers::LEAF,
            best: None,
            witness: None,
            sibling: None,
            unranked: 0..0,
            choice: 0,
            second: u64::MAX,
        };
        f.refresh();
        let limit = Numbers {
            proof: 9,
            disproof: 14,
        };
        assert_eq!(
            f.choose(limit, false),
            Some((
                0,
                Numbers {
                    proof: 7,
                    disproof: 5
                }
            ))
        );
        assert_eq!(
            f.numbers,
            Numbers {
                proof: 1,
                disproof: 10
            }
        );
        assert_eq!(f.choose(Numbers::ROOT, true).unwrap().1.disproof, 5);
        f.witness = Some(Move::Pass);
        assert_eq!(f.choose(Numbers::ROOT, true).unwrap().1.disproof, 9);
        assert_eq!(
            f.choose(Numbers { proof: 6, ..limit }, true)
                .unwrap()
                .1
                .disproof,
            6
        );
        f.open[0].pending.as_mut().unwrap().numbers.disproof = 5;
        f.refresh();
        assert_eq!(
            f.choose(limit, false),
            Some((
                1,
                Numbers {
                    proof: 9,
                    disproof: 6
                }
            ))
        );
        assert_eq!(f.choose(Numbers { proof: 4, ..limit }, false), None);
        assert_eq!(
            f.choose(
                Numbers {
                    disproof: 10,
                    ..limit
                },
                false
            ),
            None
        );
        f.open.remove(1);
        f.refresh();
        assert_eq!(
            f.choose(limit, false),
            Some((
                0,
                Numbers {
                    proof: 12,
                    disproof: 8
                }
            ))
        );
    }

    #[test]
    fn suggestion_does_not_displace_a_suspended_branch() {
        let mut f = Frame {
            samples: None,
            open: (0..3)
                .map(|i| Branch {
                    slot: i,
                    offset: Some(i),
                    prior: 1 + u16::from(i) * 3,
                    tier: CandidateOrder::Ordinary,
                    score: 0,
                    pending: None,
                })
                .collect(),
            numbers: Numbers::LEAF,
            best: None,
            witness: None,
            sibling: None,
            unranked: 0..0,
            choice: 0,
            second: u64::MAX,
        };
        f.open[0].pending = branch(3, 8).pending;
        f.preempt(Some(Move::Play(2)));
        assert_eq!(
            f.open.iter().map(|b| (b.slot, b.prior)).collect::<Vec<_>>(),
            [(0, 1), (2, 4), (1, 7)]
        );
        assert_eq!(f.open[0].numbers().disproof, 8);
        f.open.truncate(1);
        f.refresh();
        assert_eq!(f.choose(Numbers::ROOT, true).unwrap().1, Numbers::ROOT);
    }

    fn delayed_frame() -> Frame {
        Frame {
            samples: None,
            open: (0..4)
                .map(|slot| Branch {
                    slot,
                    offset: Some(slot),
                    prior: 1 + 4 * u16::from(slot),
                    tier: CandidateOrder::Ordinary,
                    score: 0,
                    pending: None,
                })
                .collect(),
            numbers: Numbers::LEAF,
            choice: 0,
            second: 5,
            best: None,
            witness: None,
            sibling: None,
            unranked: 1..3,
        }
    }

    #[test]
    fn preemption_keeps_pass_and_lower_priority_moves_in_place() {
        let mut f = delayed_frame();
        f.unranked = 0..0;
        f.open[3].tier = CandidateOrder::LargeAtari;
        let slots = |frame: &Frame| frame.open.iter().map(|b| b.slot).collect::<Vec<_>>();
        f.preempt(Some(Move::Play(3)));
        f.preempt(Some(Move::Pass));
        assert_eq!(slots(&f), [0, 1, 2, 3]);
        f.preempt(Some(Move::Play(2)));
        assert_eq!(slots(&f), [2, 1, 0, 3]);
    }

    #[test]
    fn reprices_only_the_unopened_front_after_an_endpoint_loss() {
        for side in [Side::Defense, Side::Attack] {
            let mut f = delayed_frame();
            f.refute(side, 0, Move::Play(0), board_result(side.other()));
            f.refresh();
            assert_eq!(f.unranked, 0..2);
            assert_eq!(
                f.numbers,
                Numbers {
                    proof: 1,
                    disproof: 3
                }
            );
            assert_eq!(f.second, 9);
            assert!(f
                .choose(
                    Numbers {
                        proof: 2,
                        disproof: 4
                    },
                    false
                )
                .is_some());

            let mut f = delayed_frame();
            f.unranked = 2..3;
            f.open[1].pending = branch(2, 7).pending;
            f.refute(side, 0, Move::Play(0), board_result(side.other()));
            f.refresh();
            assert_eq!(f.open[0].prior, 5);
            assert_eq!(f.numbers.proof, 7);
        }
    }

    #[test]
    fn removal_before_delayed_ranking_shifts_slots_and_preserves_the_runner_up() {
        let mut f = delayed_frame();
        f.refute(Side::Defense, 0, Move::Play(0), Value::Dead);
        f.refute(Side::Defense, 2, Move::Pass, Value::Dead);
        assert_eq!(f.unranked, 0..2);
        assert_eq!(f.witness, Some(Move::Play(0)));
        f.refresh();
        assert_eq!(
            f.numbers,
            Numbers {
                proof: 1,
                disproof: 2
            }
        );
        assert_eq!(
            f.choose(
                Numbers {
                    proof: 9,
                    disproof: 2
                },
                false
            ),
            None
        );
        assert_eq!(f.choose(Numbers::ROOT, false).unwrap().1.disproof, 10);
    }
}
