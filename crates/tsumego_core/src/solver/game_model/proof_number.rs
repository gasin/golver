//! Exact proof-number search for a single value comparison.
//!
//! Histories are replayed while descending; unfinished nodes share only at
//! irreversible transitions, where preceding states cannot be revisited.

use std::collections::HashMap;

use super::proof_numbers::{Numbers, ReplyChoice};

use super::{
    order_moves, Advance, BoardResult, Comparison, ContinuingOrder, Evaluation, Game, GrowthKey,
    History, Mode, Move, Position, PositionStatus, Replayed, Resources, Search, Side, SolveError,
    Strategy, TraceEnd, Value,
};

// A local probe yields to ordinary search before using an unbounded stack.
const MAX_PROBE_PLY: usize = 512;
const UNEXPANDED: u32 = u32::MAX;
const SOLVED_ALIVE: u32 = 0;
const SOLVED_DEAD: u32 = 1;
const SETTLE: u16 = u16::MAX;
const SETTLEMENT_WORK: usize = 4096;

// Local lower witness for the test > Dead. Never export it as a numeric
// bound: a rebased path may have a different actual Ko value.
const NONDEAD_KO: Value = Value::Ko {
    entry_resources: Resources {
        passes: i64::MIN,
        ko_threats: i64::MIN,
    },
    tie_break: super::TieBreak {
        passes: Vec::new(),
        ko_threats: Vec::new(),
    },
};

#[derive(Clone, Copy)]
struct Edge {
    action: u16,
    node: u32,
}

impl Edge {
    fn to_move(self) -> Move {
        if self.action == 0 {
            Move::Pass
        } else {
            Move::Play(usize::from(self.action - 1))
        }
    }
}

struct Node {
    numbers: Numbers,
    first_edge: u32,
    edge_count: u16,
    settlement_deferrals: u8,
    bound: u32,
}

impl Node {
    fn new(numbers: Numbers) -> Self {
        Self {
            numbers,
            first_edge: UNEXPANDED,
            edge_count: 0,
            settlement_deferrals: 0,
            bound: UNEXPANDED,
        }
    }

    fn edge_range(&self) -> std::ops::Range<usize> {
        let start = self.first_edge as usize;
        start..start + usize::from(self.edge_count)
    }
}

struct Reading<'a> {
    test: &'a Comparison,
    alive_test: bool,
    coarse_bound: bool,
    dead_reply_probe: bool,
    nodes: Vec<Node>,
    // Parallel arrays keep indices 32-bit without padding each 16-bit action.
    actions: Vec<u16>,
    children: Vec<u32>,
    growth: HashMap<GrowthKey, u32>,
    values: Vec<Value>,
}

impl<'a> Reading<'a> {
    fn new(test: &'a Comparison, can_rebase: bool) -> Self {
        let alive_test = matches!(test, Comparison::AtLeast(Value::Alive));
        let mut reading = Self {
            test,
            alive_test,
            coarse_bound: alive_test && can_rebase,
            dead_reply_probe: false,
            nodes: vec![Node::new(Numbers::OPEN), Node::new(Numbers::OPEN)],
            actions: Vec::new(),
            children: Vec::new(),
            growth: HashMap::new(),
            values: vec![Value::Alive, Value::Dead, Value::KO_CEILING, NONDEAD_KO],
        };
        reading
            .set_result(SOLVED_ALIVE, Value::Alive)
            .expect("fixed bound");
        reading
            .set_result(SOLVED_DEAD, Value::Dead)
            .expect("fixed bound");
        reading
    }

    fn new_node(&mut self) -> Result<u32, SolveError> {
        let id = self
            .nodes
            .len()
            .try_into()
            .map_err(|_| SolveError::BudgetExceeded)?;
        if id == UNEXPANDED {
            return Err(SolveError::BudgetExceeded);
        }
        self.nodes.push(Node::new(Numbers::OPEN));
        Ok(id)
    }

    fn child_at_boundary<B: Clone + Eq>(
        &mut self,
        history: &History<B>,
    ) -> Result<u32, SolveError> {
        // Categorical comparisons depend on cycle differences, not the
        // resource prefix. Precise comparisons only share free prefixes.
        if let Some(boundary) = history
            .boundary()
            .filter(|b| b.ply == history.len())
            .filter(|boundary| {
                self.coarse_bound
                    || self.dead_reply_probe
                    || (boundary.resources == Resources::default() && !history.has_spent_resource())
            })
        {
            if let Some(&known) = self.growth.get(&boundary.key) {
                return Ok(known);
            }
            let node = self.new_node()?;
            self.growth.insert(boundary.key.clone(), node);
            Ok(node)
        } else {
            self.new_node()
        }
    }

    fn edge(&self, index: usize) -> Edge {
        Edge {
            action: self.actions[index],
            node: self.children[index],
        }
    }

    fn numbers(&self, edge: Edge) -> Numbers {
        if edge.node == UNEXPANDED {
            Numbers::OPEN
        } else {
            self.nodes[edge.node as usize].numbers
        }
    }

    fn set_result(&mut self, node: u32, value: Value) -> Result<(), SolveError> {
        let numbers = if self.test.holds(&value) {
            Numbers::PROVEN
        } else {
            Numbers::DISPROVEN
        };
        let value = if self.coarse_bound && matches!(value, Value::Ko { .. }) {
            Value::KO_CEILING
        } else if self.dead_reply_probe && matches!(value, Value::Ko { .. }) {
            NONDEAD_KO
        } else {
            value
        };
        let bound = match value {
            Value::Alive => 0,
            Value::Dead => 1,
            value if value == Value::KO_CEILING => 2,
            value if value == NONDEAD_KO => 3,
            _ => {
                let id =
                    u32::try_from(self.values.len()).map_err(|_| SolveError::BudgetExceeded)?;
                if id == UNEXPANDED {
                    return Err(SolveError::BudgetExceeded);
                }
                self.values.push(value);
                id
            }
        };
        self.nodes[node as usize].numbers = numbers;
        self.nodes[node as usize].bound = bound;
        Ok(())
    }

    fn is_answer(&self, node: u32, want_true: bool) -> bool {
        if node == UNEXPANDED {
            return false;
        }
        let numbers = self.nodes[node as usize].numbers;
        if want_true {
            numbers.proof == 0
        } else {
            numbers.disproof == 0
        }
    }

    fn outcome(&self, node: u32) -> Option<&Value> {
        if node == UNEXPANDED {
            return None;
        }
        self.values.get(self.nodes[node as usize].bound as usize)
    }

    fn best_witness(&self, node: u32, turn: Side, want_true: bool) -> Option<Edge> {
        self.nodes[node as usize]
            .edge_range()
            .map(|index| self.edge(index))
            .filter(|edge| self.is_answer(edge.node, want_true))
            .max_by(|lhs, rhs| {
                let order = self
                    .outcome(lhs.node)
                    .unwrap()
                    .cmp(self.outcome(rhs.node).unwrap());
                if turn == Side::Defense {
                    order
                } else {
                    order.reverse()
                }
            })
    }

    fn add_actions(
        &mut self,
        node: u32,
        actions: impl Iterator<Item = u16>,
    ) -> Result<(), SolveError> {
        let first_edge = self.actions.len();
        let first_encoded = u32::try_from(first_edge).map_err(|_| SolveError::BudgetExceeded)?;
        if first_encoded == UNEXPANDED {
            return Err(SolveError::BudgetExceeded);
        }
        self.actions.extend(actions);
        self.children.resize(self.actions.len(), UNEXPANDED);
        let edge_count = u16::try_from(self.actions.len() - first_edge)
            .map_err(|_| SolveError::BudgetExceeded)?;
        let node = &mut self.nodes[node as usize];
        node.first_edge = first_encoded;
        node.edge_count = edge_count;
        Ok(())
    }
}

impl<G: Game> Search<'_, G> {
    pub(super) fn proof_number_comparison(
        &self,
        root: &Position<G::Board>,
        path: &[Move],
    ) -> Result<Evaluation, SolveError> {
        self.proof_number_comparison_impl(root, path, false)
    }

    pub(super) fn prove_dead_reply(
        &self,
        root: &Position<G::Board>,
        path: &[Move; 2],
    ) -> Result<bool, SolveError> {
        debug_assert!(matches!(
            self.strategy,
            Strategy::Compare(Comparison::GreaterThan(Value::Dead))
        ));
        self.proof_number_comparison_impl(root, path, true)
            .map(|line| line.value == Value::Dead)
    }

    fn proof_number_comparison_impl(
        &self,
        root: &Position<G::Board>,
        path: &[Move],
        dead_reply_probe: bool,
    ) -> Result<Evaluation, SolveError> {
        let (position, resources, mut history) = match self.replay(root, path)? {
            Replayed::Position {
                position,
                resources,
                history,
            } => (position, resources, history),
            Replayed::Terminal(result) => {
                return Ok(Evaluation::leaf(result.into(), TraceEnd::Board))
            }
        };
        let Strategy::Compare(test) = &self.strategy else {
            unreachable!("proof-number comparison")
        };
        let mut reading = Reading::new(test, self.can_rebase_bounds);
        reading.dead_reply_probe = dead_reply_probe && self.can_rebase_bounds;
        let node = reading.new_node()?;
        let result = self.proof_visit(
            node,
            &position,
            resources,
            &mut history,
            false,
            Numbers::UNLIMITED,
            &mut reading,
        );
        if path.is_empty() {
            self.remember_proof_number_edges(&reading, node, &position, resources, &mut history)?;
        }
        result?;
        let value = reading.outcome(node).ok_or(SolveError::BudgetExceeded)?;
        Ok(Evaluation::leaf(value.clone(), TraceEnd::Board))
    }

    fn remember_proof_number_edges(
        &self,
        reading: &Reading<'_>,
        node: u32,
        position: &Position<G::Board>,
        resources: Resources,
        history: &mut History<G::Board>,
    ) -> Result<(), SolveError> {
        let want_true = position.turn == Side::Defense;
        if let Some(edge) = reading
            .best_witness(node, position.turn, want_true)
            .filter(|e| e.action != SETTLE && e.action != 0)
        {
            if let Some(key) = self.game.move_order_key(&position.board) {
                self.move_hints
                    .borrow_mut()
                    .insert((key, position.turn), edge.to_move());
            }
        }
        for index in reading.nodes[node as usize].edge_range() {
            let edge = reading.edge(index);
            let Some(bound) = reading.outcome(edge.node).filter(|_| edge.action != SETTLE) else {
                continue;
            };
            let played = edge.to_move();
            let board = self
                .board_after(position, played)
                .expect("proved legal edge");
            if let Advance::Next(next, balance) =
                self.advance(position, resources, played, board)?
            {
                let undo = self.record_move(history, position, resources, played, &next, balance);
                self.remember_proof_number_bound(reading.test, history, bound);
                history.undo(undo);
            }
        }
        Ok(())
    }

    fn remember_proof_number_bound(
        &self,
        test: &Comparison,
        history: &History<G::Board>,
        bound: &Value,
    ) {
        if bound == &NONDEAD_KO {
            return;
        }
        if let Some(stored) = self.local_bound(bound, history, Mode::Normal, true) {
            self.proof_bounds.borrow_mut().record(
                self.proof_key(history),
                test.holds(bound),
                stored,
            );
        }
    }

    fn proof_number_bound(&self, test: &Comparison, history: &History<G::Board>) -> Option<Value> {
        let cache = self.proof_bounds.borrow();
        let bounds = cache.get(&self.proof_key(history))?;
        self.with_restored_bounds(bounds, history, Mode::Normal, |bounds| {
            bounds.comparison_cutoff(test).cloned()
        })
    }

    fn proof_visit(
        &self,
        node: u32,
        position: &Position<G::Board>,
        resources: Resources,
        history: &mut History<G::Board>,
        board_only: bool,
        limits: Numbers,
        reading: &mut Reading<'_>,
    ) -> Result<(), SolveError> {
        if reading.nodes[node as usize].numbers.reaches(limits) {
            return Ok(());
        }
        if history.len() > MAX_PROBE_PLY {
            return Err(SolveError::BudgetExceeded);
        }
        let (allow_pass, can_settle, wait) = if board_only {
            (false, false, None)
        } else {
            match self.inspect_position(position, history, Mode::Normal) {
                PositionStatus::Board(result) => {
                    return reading.set_result(node, result.into());
                }
                PositionStatus::Repeat(earlier) => {
                    let value = if reading.alive_test
                        && self.can_rebase_bounds
                        && resources == earlier.resources
                    {
                        Value::KO_CEILING
                    } else if reading.dead_reply_probe && resources == earlier.resources {
                        NONDEAD_KO
                    } else {
                        self.repetition_value(resources, history, earlier, Mode::Normal)?
                            .value
                    };
                    return reading.set_result(node, value);
                }
                PositionStatus::InfinitePass(earlier, span) => (true, false, Some((earlier, span))),
                PositionStatus::BoardPlayOrSettle => (false, true, None),
                PositionStatus::Continue => {
                    if let Some(result) = self.game.cached_terminal_proof(
                        &position.board,
                        position.turn,
                        &mut history.earlier(),
                    ) {
                        return reading.set_result(node, result.into());
                    }
                    (true, false, None)
                }
                PositionStatus::Adjudicate => unreachable!("AttackDuty waits offer settlement"),
            }
        };
        // A previously proved bound can cross a growth boundary or a change
        // of threshold. Rebase both the resources and the consumption prefix.
        // The attack-only settlement alternatives are not this full state.
        let growth = self.can_rebase_bounds
            && !board_only
            && history
                .boundary()
                .is_some_and(|boundary| boundary.ply == history.len());
        if growth && reading.nodes[node as usize].first_edge == UNEXPANDED {
            if let Some(bound) = self.proof_number_bound(reading.test, history) {
                return reading.set_result(node, bound);
            }
        }
        let result = if let Some((earlier, span)) = wait {
            let saved = history.set_wait(earlier, Some(span));
            let result = self.proof_choices(
                node, position, resources, history, allow_pass, can_settle, limits, reading,
            );
            history.set_wait(earlier, saved);
            result
        } else {
            self.proof_choices(
                node, position, resources, history, allow_pass, can_settle, limits, reading,
            )
        };
        if growth && result.is_ok() {
            if let Some(bound) = reading.outcome(node) {
                self.remember_proof_number_bound(reading.test, history, bound);
            }
        }
        result
    }

    fn proof_choices(
        &self,
        node: u32,
        position: &Position<G::Board>,
        resources: Resources,
        history: &mut History<G::Board>,
        allow_pass: bool,
        can_settle: bool,
        limits: Numbers,
        reading: &mut Reading<'_>,
    ) -> Result<(), SolveError> {
        if reading.nodes[node as usize].first_edge == UNEXPANDED {
            if let Some((point, board)) = self
                .game
                .cached_winning_play(&position.board, position.turn)
            {
                self.count_child(Mode::Normal)?;
                self.game.record_board_visit(&board);
                let _ = point;
                return reading.set_result(
                    node,
                    if position.turn == Side::Defense {
                        Value::Alive
                    } else {
                        Value::Dead
                    },
                );
            }
            let moves = order_moves(
                self.game,
                position,
                self.plays(position)
                    .chain(allow_pass.then(|| (Move::Pass, position.board.clone()))),
                ContinuingOrder::Comparison,
                if history.len() == 0 {
                    self.game.move_order_key(&position.board).and_then(|key| {
                        self.move_hints.borrow().get(&(key, position.turn)).copied()
                    })
                } else {
                    None
                },
            );
            if moves.as_slice().is_empty() && position.turn == Side::Attack {
                // Empty attack-only choices mean Alive. The same holds for
                // the attacking phase that offers only those plays or settlement.
                return reading.set_result(node, Value::Alive);
            }
            // On the attacking phase, settlement is the minimum of the board
            // moves already available. The Alive comparison ignores the
            // secondary pass-adjudication check, which can only lower a Ko.
            let settle = (can_settle && (!reading.alive_test || position.turn == Side::Defense))
                .then_some(SETTLE);
            reading.add_actions(
                node,
                moves
                    .map(|(played, _)| match played {
                        Move::Pass => 0,
                        Move::Play(point) => u16::try_from(point + 1)
                            .expect("local board has at most 255² intersections"),
                    })
                    .chain(settle),
            )?;
            if history.len() == 0 {
                self.seed_proof_number_root(reading, node, position, resources, history)?;
            }
        }

        let turn = position.turn;
        let proving = turn == Side::Defense;
        let relative_limit = limits.relative(proving);
        loop {
            let choice = ReplyChoice::new(reading.nodes[node as usize].edge_range().map(|index| {
                (
                    index,
                    reading.numbers(reading.edge(index)).relative(proving),
                )
            }));
            let absolute = choice.numbers.relative(proving);
            reading.nodes[node as usize].numbers = absolute;
            if absolute.proof == 0 || absolute.disproof == 0 {
                let witness = reading
                    .best_witness(node, turn, absolute.proof == 0)
                    .expect("resolved children certify the bound");
                reading.nodes[node as usize].bound = reading.nodes[witness.node as usize].bound;
            }
            if choice.numbers.reaches(relative_limit) {
                return Ok(());
            }
            let limit = choice.next_limits(relative_limit).relative(proving);
            self.proof_follow_edge(reading, choice.index, position, resources, history, limit)?;
        }
    }

    fn seed_proof_number_root(
        &self,
        reading: &mut Reading<'_>,
        node: u32,
        position: &Position<G::Board>,
        resources: Resources,
        history: &mut History<G::Board>,
    ) -> Result<(), SolveError> {
        if self.proof_bounds.borrow().is_empty() {
            return Ok(());
        }
        for index in reading.nodes[node as usize].edge_range() {
            let edge = reading.edge(index);
            let played = edge.to_move();
            let board = self.board_after(position, played).expect("legal root move");
            self.count_child(Mode::Normal)?;
            let Advance::Next(next, balance) = self.advance(position, resources, played, board)?
            else {
                continue;
            };
            let undo = self.record_move(history, position, resources, played, &next, balance);
            let result = (|| {
                let bound = self.proof_number_bound(reading.test, history);
                if let Some(bound) = bound {
                    let child = reading.new_node()?;
                    reading.set_result(child, bound)?;
                    reading.children[index] = child;
                }
                Ok(())
            })();
            history.undo(undo);
            result?;
        }
        Ok(())
    }

    fn probe_reply_settlement(
        &self,
        reading: &mut Reading<'_>,
        index: usize,
        position: &Position<G::Board>,
        resources: Resources,
        history: &mut History<G::Board>,
    ) -> Result<(), SolveError> {
        let node = if reading.children[index] == UNEXPANDED {
            let node = reading.new_node()?;
            reading.children[index] = node;
            node
        } else {
            reading.children[index]
        };
        let node = node as usize;
        let deferrals = reading.nodes[node].settlement_deferrals;
        let work = SETTLEMENT_WORK.saturating_mul(4_usize.saturating_pow(u32::from(deferrals)));
        let outer = self.scout_limit.get();
        let local = self
            .stats
            .get()
            .total_moves()
            .checked_add(work)
            .filter(|&limit| {
                outer.is_none_or(|parent| limit < parent)
                    && self.move_budget.is_none_or(|budget| limit < budget)
            });
        self.scout_limit.set(local.or(outer));
        let result = self.settle_after_passes(position, resources, history, Mode::Normal);
        self.scout_limit.set(outer);
        match result {
            Ok(line) => reading.set_result(node as u32, line.value.clone()),
            Err(SolveError::BudgetExceeded) if local == Some(self.stats.get().total_moves()) => {
                let entry = &mut reading.nodes[node];
                entry.settlement_deferrals = deferrals.saturating_add(1);
                // The costs postpone the reply; an unfinished reply has no bound.
                let cost = u32::try_from(work / 256)
                    .unwrap_or(u32::MAX - 1)
                    .clamp(2, u32::MAX - 1);
                entry.numbers = Numbers {
                    proof: cost,
                    disproof: cost,
                };
                Ok(())
            }
            Err(error) => Err(error),
        }
    }

    fn proof_follow_edge(
        &self,
        reading: &mut Reading<'_>,
        index: usize,
        position: &Position<G::Board>,
        resources: Resources,
        history: &mut History<G::Board>,
        limits: Numbers,
    ) -> Result<(), SolveError> {
        let edge = reading.edge(index);
        if edge.action == SETTLE {
            if reading.dead_reply_probe {
                return self.probe_reply_settlement(reading, index, position, resources, history);
            }
            if !reading.alive_test {
                let answer =
                    self.settle_after_passes(position, resources, history, Mode::Normal)?;
                let node = reading.new_node()?;
                reading.set_result(node, answer.line.value)?;
                reading.children[index] = node;
                return Ok(());
            }
            let node = if edge.node == UNEXPANDED {
                let node = reading.new_node()?;
                reading.children[index] = node;
                node
            } else {
                edge.node
            };
            let (attack, balance, pass) = history.take_last_pass(self.game.point_count());
            let result = self.proof_visit(node, &attack, balance, history, true, limits, reading);
            history.restore_last_pass(pass);
            return result;
        }
        self.count_child(Mode::Normal)?;
        let played = edge.to_move();
        let board = self
            .board_after(position, played)
            .expect("generated legal child");
        match self.advance(position, resources, played, board)? {
            Advance::Done(result) => {
                reading.children[index] = if result == BoardResult::Alive {
                    SOLVED_ALIVE
                } else {
                    SOLVED_DEAD
                };
                Ok(())
            }
            Advance::Next(next, updated) => {
                let undo = self.record_move(history, position, resources, played, &next, updated);
                let result = (|| {
                    let node = if edge.node == UNEXPANDED {
                        let node = reading.child_at_boundary(history)?;
                        reading.children[index] = node;
                        node
                    } else {
                        edge.node
                    };
                    self.proof_visit(node, &next, updated, history, false, limits, reading)
                })();
                history.undo(undo);
                result
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::solver::game_model::{Bounds, Comparison, PassRule, Strategy};

    struct Graph([[Option<u8>; 2]; 4]);

    impl Game for Graph {
        type Board = u8;

        fn point_count(&self) -> usize {
            2
        }
        fn terminal(&self, board: &u8) -> Option<BoardResult> {
            match *board {
                2 => Some(BoardResult::Alive),
                3 => Some(BoardResult::Dead),
                _ => None,
            }
        }
        fn place(&self, board: &u8, side: Side, point: usize) -> Option<u8> {
            self.0[usize::from(*board) * 2 + usize::from(side == Side::Defense)][point]
        }
    }

    #[test]
    fn irreversible_join_shares_only_when_the_comparison_allows_the_prefix() {
        use super::super::Boundary;
        let attack = Position::initial(0, Side::Attack, 1);
        let defense = Position::initial(0, Side::Defense, 1);
        let start = GrowthKey::new(1, Side::Defense, &[false]);
        let mut free = History::default();
        let mut charged = History::default();
        let zero = Resources::default();
        charged.push(&attack, zero, Move::Pass, None);
        charged.push(
            &defense,
            Resources {
                passes: -1,
                ko_threats: 0,
            },
            Move::Pass,
            None,
        );
        for (history, ply) in [(&mut free, 1), (&mut charged, 3)] {
            history.push(
                &attack,
                zero,
                Move::Play(0),
                Some(Boundary {
                    ply,
                    key: start.clone(),
                    resources: zero,
                }),
            );
        }

        let alive = Comparison::AtLeast(Value::Alive);
        let mut coarse = Reading::new(&alive, true);
        let shared = coarse.child_at_boundary(&free).unwrap();
        coarse.set_result(shared, Value::NEUTRAL_KO).unwrap();
        assert_eq!(coarse.child_at_boundary(&charged).unwrap(), shared);
        assert_eq!(coarse.outcome(shared), Some(&Value::KO_CEILING));

        let neutral = Comparison::AtLeast(Value::NEUTRAL_KO);
        let mut precise = Reading::new(&neutral, true);
        let uncharged = precise.child_at_boundary(&free).unwrap();
        assert_ne!(precise.child_at_boundary(&charged).unwrap(), uncharged);
        assert_eq!(precise.child_at_boundary(&free).unwrap(), uncharged);

        let mut extreme_balance = Reading::new(&alive, false);
        let node = extreme_balance.child_at_boundary(&free).unwrap();
        extreme_balance.set_result(node, Value::NEUTRAL_KO).unwrap();
        assert_eq!(extreme_balance.outcome(node), Some(&Value::NEUTRAL_KO));
        assert_ne!(extreme_balance.child_at_boundary(&charged).unwrap(), node);
    }

    #[test]
    fn growth_bounds_follow_resource_and_consumption_prefixes_across_windows() {
        use crate::solver::game_model::{history::Boundary, PassConsumption, TieBreak};

        let graph = Graph([[None; 2]; 4]);
        let search = Search::new(
            &graph,
            Resources {
                passes: 4,
                ko_threats: 1,
            },
            None,
            false,
            PassRule::AttackDuty,
        );
        let attack = Position::initial(0, Side::Attack, 2);
        let defense = Position::initial(0, Side::Defense, 2);
        let growth = GrowthKey::new(1, Side::Attack, &[false; 2]);

        let mut first = History::default();
        let first_delta = Resources {
            passes: -1,
            ko_threats: 0,
        };
        first.push(&attack, Resources::default(), Move::Pass, None);
        first.push(
            &defense,
            first_delta,
            Move::Play(0),
            Some(Boundary {
                ply: 2,
                key: growth.clone(),
                resources: first_delta,
            }),
        );
        let mut second = History::default();
        let second_delta = Resources {
            passes: 1,
            ko_threats: 0,
        };
        second.push(&attack, Resources::default(), Move::Play(1), None);
        second.push(&defense, Resources::default(), Move::Pass, None);
        second.push(&attack, second_delta, Move::Play(1), None);
        second.push(
            &defense,
            second_delta,
            Move::Play(0),
            Some(Boundary {
                ply: 4,
                key: growth,
                resources: second_delta,
            }),
        );

        let ko = |passes, first_pass| Value::Ko {
            entry_resources: Resources {
                passes,
                ko_threats: 1,
            },
            tie_break: TieBreak {
                passes: vec![
                    PassConsumption::Once(first_pass),
                    PassConsumption::Once(Side::Defense),
                ],
                ko_threats: vec![Side::Attack],
            },
        };
        let first_value = ko(5, Side::Attack);
        let second_value = ko(7, Side::Defense);
        search.remember_proof_number_bound(
            &Comparison::GreaterThan(first_value.clone()),
            &first,
            &first_value,
        );
        assert_eq!(
            search.proof_number_bound(&Comparison::GreaterThan(second_value.clone()), &second),
            Some(second_value.clone())
        );
        assert_eq!(
            search.proof_number_bound(&Comparison::AtLeast(second_value.clone()), &second),
            None
        );
        search.remember_proof_number_bound(
            &Comparison::AtLeast(second_value.clone()),
            &second,
            &second_value,
        );
        assert_eq!(
            search.proof_number_bound(&Comparison::AtLeast(first_value.clone()), &first),
            Some(first_value)
        );
    }

    #[test]
    fn rebased_ko_bound_preserves_wait_markers_before_and_after_growth() {
        use crate::solver::game_model::{
            history::Boundary, repetition::PassSpan, PassConsumption, TieBreak,
        };

        let graph = Graph([[None; 2]; 4]);
        let zero = Resources::default();
        let search = Search::new(&graph, zero, None, false, PassRule::AttackDuty);
        let growth = GrowthKey::new(1, Side::Defense, &[false; 2]);
        let waiting_history = |starts: Side| {
            let start = Position::initial(0, starts, 2);
            let reply = Position::initial(0, starts.opponent(), 2);
            let mut history = History::default();
            history.push(&start, zero, Move::Pass, None);
            history.push(
                &reply,
                Resources {
                    passes: starts.defender_sign(),
                    ko_threats: 0,
                },
                Move::Pass,
                None,
            );
            history.set_wait(0, Some(PassSpan::Two));
            let growth_turn = if starts == Side::Attack {
                &start
            } else {
                history.push(&start, zero, Move::Play(1), None);
                &reply
            };
            let boundary = Boundary {
                ply: history.len() + 1,
                key: growth.clone(),
                resources: zero,
            };
            history.push(growth_turn, zero, Move::Play(0), Some(boundary));
            history
        };
        let bound = |starts: Side| Value::Ko {
            entry_resources: zero,
            tie_break: TieBreak {
                passes: vec![
                    PassConsumption::Infinite(starts),
                    PassConsumption::Infinite(Side::Defense),
                    PassConsumption::Once(Side::Attack),
                ],
                ko_threats: vec![Side::Defense],
            },
        };
        let first = bound(Side::Attack);
        search.remember_proof_number_bound(
            &Comparison::GreaterThan(first.clone()),
            &waiting_history(Side::Attack),
            &first,
        );
        let second = bound(Side::Defense);
        let Some(Value::Ko {
            entry_resources,
            tie_break,
        }) = search.proof_number_bound(
            &Comparison::GreaterThan(second.clone()),
            &waiting_history(Side::Defense),
        )
        else {
            panic!("the rebased upper bound must decide the strict comparison");
        };
        assert_eq!(entry_resources, zero);
        assert_eq!(
            tie_break.passes,
            [
                PassConsumption::Infinite(Side::Defense),
                PassConsumption::Infinite(Side::Defense),
                PassConsumption::Once(Side::Attack),
            ]
        );
        assert_eq!(tie_break.ko_threats, [Side::Defense]);
    }

    #[test]
    fn proof_number_matches_exact_history_values_and_preserves_bounds() {
        let mut state: u64 = 14987;
        for _ in 0..120 {
            let board = Graph(std::array::from_fn(|_| {
                std::array::from_fn(|_| {
                    state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
                    let next = ((state >> 27) % 5) as u8;
                    (next < 4).then_some(next)
                })
            }));
            for turn in [Side::Attack, Side::Defense] {
                for path in [
                    vec![],
                    vec![Move::Pass],
                    vec![Move::Pass; 2],
                    vec![Move::Pass; 3],
                    vec![Move::Play(0)],
                    vec![Move::Pass, Move::Play(1)],
                    vec![Move::Play(1), Move::Pass, Move::Play(0), Move::Pass],
                ] {
                    let root = Position::initial(0, turn, board.point_count());
                    let mut search = Search::new(
                        &board,
                        Resources::default(),
                        None,
                        false,
                        PassRule::AttackDuty,
                    );
                    let exact = search.continuation(&root, &path, Bounds::default());
                    for test in [
                        Comparison::AtLeast(Value::Alive),
                        Comparison::AtLeast(Value::NEUTRAL_KO),
                        Comparison::GreaterThan(Value::NEUTRAL_KO),
                        Comparison::GreaterThan(Value::Dead),
                        Comparison::AtLeast(Value::Ko {
                            entry_resources: Resources {
                                passes: -1,
                                ko_threats: 1,
                            },
                            tie_break: super::super::TieBreak {
                                passes: Vec::new(),
                                ko_threats: vec![Side::Defense, Side::Attack],
                            },
                        }),
                    ] {
                        search.strategy = Strategy::Compare(test);
                        let Strategy::Compare(test) = &search.strategy else {
                            unreachable!()
                        };
                        let proof = search.proof_number_comparison_impl(
                            &root,
                            &path,
                            matches!(test, Comparison::GreaterThan(Value::Dead)),
                        );
                        match (&exact, proof) {
                            (Ok(exact), Ok(bound)) => {
                                let holds = test.holds(&exact.value);
                                assert_eq!(
                                    holds,
                                    test.holds(&bound.value),
                                    "graph {:?}, turn {turn:?}, path {path:?}",
                                    board.0
                                );
                                assert!(
                                    if holds {
                                        bound.value <= exact.value
                                    } else {
                                        bound.value >= exact.value
                                    },
                                    "invalid witness bound {:?} vs {:?}",
                                    bound.value,
                                    exact.value
                                );
                            }
                            (Err(expected), Err(actual)) => assert_eq!(expected, &actual),
                            (expected, actual) => panic!(
                                "graph {:?}, turn {turn:?}, path {path:?}: {:?} vs {:?}",
                                board.0,
                                expected.as_ref().map(|line| &line.value),
                                actual.as_ref().map(|line| &line.value)
                            ),
                        }
                    }
                }
            }
        }
    }
}
