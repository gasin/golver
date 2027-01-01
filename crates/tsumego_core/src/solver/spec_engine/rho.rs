//! Adjudication of balanced pass laps. No main-game history
//! is shared with these reachability games. See experiments/rho/README.md.
use super::{history::KoMeans, BoardContext, Config, Move, Result, Side, Value};
use crate::solver::tsumego_spec::PassLoop;
use std::{collections::HashMap, num::NonZeroU32};
#[cfg(feature = "rho-dfpn")]
mod reach;
#[cfg(feature = "rho-dfpn")]
pub(super) use reach::Table;
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Test {
    // A can take the targets while D cannot pay. Limit(0) forbids both
    // payments. Limit(k>0) allows a first A payment after < k D passes.
    Limit(u32),
    // A can take the targets with no cap on the number of D passes.
    Capture,
    // D can force a departure from the no-payment capture region.
    Escape,
}

#[derive(Clone, Copy)]
struct Edge {
    to: Config,
    paid: bool,
    pass: bool,
}

/// Exact result for one starting turn. Only the defense start needs the
/// escape test at zero delay. Its failure proves a kill.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Rank {
    Killed,
    Zero,
    Positive(NonZeroU32),
    Infinite,
}

#[derive(Default)]
pub(super) struct Aux<'a> {
    #[cfg(feature = "rho-dfpn")]
    pub(super) graph: Option<Box<super::BoardBuilder>>,
    #[cfg(not(feature = "rho-dfpn"))]
    _model: std::marker::PhantomData<&'a ()>,
    #[cfg(feature = "rho-dfpn")]
    pub(super) order: Option<super::MoveOrder<'a>>,
    // None is a provisional node of an active least fixed point.
    answers: HashMap<(Config, Test), Option<bool>>,
    forced: HashMap<Config, std::result::Result<Side, u8>>,
    ranks: HashMap<Config, Rank>,
    edges: HashMap<Config, (usize, usize)>,
    arena: Vec<Edge>,
}

impl Aux<'_> {
    fn turns(s: Config) -> (Config, Config) {
        let other = Config {
            turn: s.turn.other(),
            ban: None,
            ..s
        };
        if s.turn == Side::Attack {
            (s, other)
        } else {
            (other, s)
        }
    }

    // Like other DFPN witnesses, a yes must be a lower bound, a no an
    // upper bound. Only replay and the final, closed interval need equality.
    #[cfg(feature = "rho-lazy")]
    pub(super) fn bound(
        &mut self,
        ctx: &mut BoardContext,
        s: Config,
        base: KoMeans,
        q: &super::dfpn::Question,
    ) -> Result<Value> {
        let (a, d) = Self::turns(s);
        if let Some(&rank) = self.ranks.get(&d) {
            // Passing gives 0 ≤ δa ≤ δd. Bound the adjustment before
            // requesting an unknown attack delay.
            if let Rank::Positive(delay) = rank {
                if !self.ranks.contains_key(&a) {
                    let quarters = i128::from(delay.get());
                    let lower = base.with_quarters(quarters);
                    if q.yes(lower) {
                        return Ok(lower);
                    }
                    let upper = base.with_quarters(2 * quarters);
                    if !q.yes(upper) {
                        return Ok(upper);
                    }
                }
            }
            return self.finish(ctx, a, rank, base).map(|(value, _)| value);
        }
        if let Some(Some(false)) = self.answers.get(&(d, Test::Capture)) {
            return Ok(Value::Alive);
        }
        // If the weakest positive rank already suffices, test only
        // whether D can avoid an unconditional kill. Infinity also wins.
        let lower = base.with_quarters(1);
        if q.yes(lower) {
            if !self.solve(ctx, d, Test::Limit(0), 0)? {
                return Ok(lower);
            }
            return Ok(if self.solve(ctx, d, Test::Escape, 0)? {
                base.without_resistance()
            } else {
                Value::Dead
            });
        }
        if !self.solve(ctx, d, Test::Capture, 0)? {
            return Ok(Value::Alive);
        }
        // Cache size need not bound the delay of a shared graph proof.
        self.adjudicate(ctx, s, base).map(|(value, _)| value)
    }

    pub(super) fn adjudicate(
        &mut self,
        ctx: &mut BoardContext,
        s: Config,
        base: KoMeans,
    ) -> Result<(Value, PassLoop)> {
        let (a, d) = Self::turns(s);
        let rank = self.rank(ctx, d)?;
        self.finish(ctx, a, rank, base)
    }

    fn finish(
        &mut self,
        ctx: &mut BoardContext,
        a: Config,
        defense_rank: Rank,
        base: KoMeans,
    ) -> Result<(Value, PassLoop)> {
        let defense = match defense_rank {
            Rank::Infinite => return Ok((Value::Alive, PassLoop::Infinite)),
            Rank::Killed => return Ok((Value::Dead, PassLoop::Zero { escaped: false })),
            Rank::Zero => return Ok((base.without_resistance(), PassLoop::Zero { escaped: true })),
            Rank::Positive(delay) => delay.get(),
        };
        let attack = match self.rank(ctx, a)? {
            Rank::Zero => 0,
            Rank::Positive(delay) => delay.get(),
            Rank::Infinite | Rank::Killed => {
                return Err(super::Stop::Error("inconsistent pass-loop rank"))
            }
        };
        let value = base.with_quarters(i128::from(attack) + i128::from(defense));
        Ok((value, PassLoop::Finite { attack, defense }))
    }

    fn rank(&mut self, ctx: &mut BoardContext, c: Config) -> Result<Rank> {
        if let Some(&v) = self.ranks.get(&c) {
            return Ok(v);
        }
        let v = if self.solve(ctx, c, Test::Limit(0), 0)? {
            if c.turn == Side::Defense && !self.solve(ctx, c, Test::Escape, 0)? {
                Rank::Killed
            } else {
                Rank::Zero
            }
        } else if !self.solve(ctx, c, Test::Capture, 0)? {
            Rank::Infinite
        } else {
            let mut k = NonZeroU32::MIN;
            while !self.solve(ctx, c, Test::Limit(k.get()), 0)? {
                k = k.checked_add(1).ok_or(super::Stop::Limit)?;
            }
            Rank::Positive(k)
        };
        self.ranks.insert(c, v);
        Ok(v)
    }

    fn children(&mut self, ctx: &mut BoardContext, c: Config) -> Result<(usize, usize)> {
        if let Some(&r) = self.edges.get(&c) {
            return Ok(r);
        }
        ctx.charge_expansion()?;
        let start = self.arena.len();
        let moves: smallvec::SmallVec<[_; 12]> = ctx
            .graph_children(c, true, c.turn == Side::Attack)
            .collect();
        for m in moves {
            let paid = matches!(m.movement,Move::Play(p) if Some(p as u8)==c.ban);
            let wins = m.terminal == Some(c.turn) && !paid;
            if wins {
                self.arena.truncate(start);
            }
            self.arena.push(Edge {
                to: m.config,
                paid,
                pass: m.movement == Move::Pass,
            });
            if wins {
                break;
            }
        }
        let r = (start, self.arena.len());
        self.edges.insert(c, r);
        Ok(r)
    }

    // Certify short board wins when the winner needs no paid moves
    // even if the opponent is allowed unlimited paid recaptures.
    fn forced(&mut self, ctx: &mut BoardContext, c: Config, depth: u8) -> Result<Option<Side>> {
        match self.forced.get(&c) {
            Some(Ok(w)) => return Ok(Some(*w)),
            Some(Err(d)) if *d >= depth => return Ok(None),
            _ => {}
        }
        if let Some(winner) = ctx.terminal(c, true)? {
            self.forced.insert(c, Ok(winner));
            return Ok(Some(winner));
        }
        if depth != 0 {
            ctx.charge_rule()?;
            let (start, end) = self.children(ctx, c)?;
            let mut lose = true;
            for j in start..end {
                let e = self.arena[j];
                let w = self.forced(ctx, e.to, depth - 1)?;
                if w == Some(c.turn) && !e.paid {
                    self.forced.insert(c, Ok(c.turn));
                    return Ok(w);
                }
                lose &= w == Some(c.turn.other());
                if !lose && depth == 1 {
                    break;
                }
            }
            if lose {
                self.forced.insert(c, Ok(c.turn.other()));
                return Ok(Some(c.turn.other()));
            }
        }
        self.forced.insert(c, Err(depth));
        Ok(None)
    }
    fn solve(&mut self, ctx: &mut BoardContext, c: Config, q: Test, depth: usize) -> Result<bool> {
        if let Some(Some(v)) = self.answers.get(&(c, q)) {
            return Ok(*v);
        }
        #[cfg(feature = "rho-dfpn")]
        if let Some(graph) = self.graph.as_deref_mut() {
            let id = graph.register_position(c, &mut ctx.metrics.board_layouts)?;
            let result = reach::Game {
                ctx,
                graph,
                order: self.order.as_mut(),
            }
            .solve(id, q, depth)?;
            // The ID cache belongs to this graph. Keep the graph-free
            // reference cache independent of graph proof sizes.
            return Ok(result);
        }
        let mut open = Vec::new();
        self.visit(ctx, c, q, &mut open, depth, false)?;
        // A back edge is unresolved, not a loss. Resolve all visited
        // dependencies (even if the root short-circuited) before caching.
        loop {
            let mut changed = false;
            for i in 0..open.len() {
                let s = open[i];
                if self.answers[&(s, q)].is_none()
                    && self.visit(ctx, s, q, &mut open, depth, true)?.is_some()
                {
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        for s in open {
            self.answers.get_mut(&(s, q)).unwrap().get_or_insert(false);
        }
        Ok(self.answers[&(c, q)].unwrap())
    }

    fn visit(
        &mut self,
        ctx: &mut BoardContext,
        c: Config,
        q: Test,
        open: &mut Vec<Config>,
        depth: usize,
        recheck: bool,
    ) -> Result<Option<bool>> {
        if !recheck {
            if let Some(&v) = self.answers.get(&(c, q)) {
                return Ok(v);
            }
        }
        // A failed proof must propagate an error instead of a guessed rank.
        if depth > 512 {
            return Err(super::Stop::Error("rho search depth exceeded"));
        }
        ctx.charge_rule()?;
        let escape = q == Test::Escape;
        let defense = c.turn == Side::Defense;
        let existential = defense == escape;
        if !recheck {
            #[cfg(feature = "rho-reuse")]
            {
                // Limit(0) implies Limit(1) and so on up to Capture.
                // Only use final answers, never pending nodes.
                let known = |test| self.answers.get(&(c, test)).copied().flatten();
                let inferred = match q {
                    Test::Limit(_) if known(Test::Capture) == Some(false) => Some(false),
                    Test::Limit(k) if k > 0 && known(Test::Limit(k - 1)) == Some(true) => {
                        Some(true)
                    }
                    Test::Capture if known(Test::Limit(0)) == Some(true) => Some(true),
                    _ => None,
                };
                if inferred.is_some() {
                    self.answers.insert((c, q), inferred);
                    return Ok(inferred);
                }
            }
            if let Some(winner) = self.forced(ctx, c, 5)? {
                let v = Some((winner == Side::Defense) == escape);
                self.answers.insert((c, q), v);
                return Ok(v);
            }
            if escape && !self.solve(ctx, c, Test::Limit(0), depth + 1)? {
                self.answers.insert((c, q), Some(true));
                return Ok(Some(true));
            }
            self.answers.insert((c, q), None);
        }
        let (start, end) = self.children(ctx, c)?;
        let mut unknown = false;
        for j in start..end {
            let e = self.arena[j];
            let next = if e.paid {
                match (q, defense) {
                    (Test::Escape, true) => q,
                    (Test::Escape, false) | (_, true) | (Test::Limit(0), false) => continue,
                    _ => Test::Capture,
                }
            } else if e.pass && defense {
                match q {
                    Test::Limit(k) if k > 0 => Test::Limit(k - 1),
                    _ => q,
                }
            } else {
                q
            };
            let value = if next != q {
                Some(self.solve(ctx, e.to, next, depth + 1)?)
            } else if recheck {
                self.answers[&(e.to, q)]
            } else {
                self.visit(ctx, e.to, q, open, depth + 1, false)?
            };
            if value == Some(existential) {
                self.answers.insert((c, q), value);
                return Ok(value);
            }
            unknown |= value.is_none();
        }
        if unknown {
            if !recheck {
                open.push(c);
            }
            Ok(None)
        } else {
            let v = Some(!existential);
            self.answers.insert((c, q), v);
            Ok(v)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(feature = "rho-lazy")]
    use crate::solver::spec_engine::dfpn::Question;
    use crate::solver::spec_engine::{Board, Grid, Rat};

    fn means(n: i128) -> KoMeans {
        KoMeans {
            pass: Rat::new(n, 4),
            threats: Rat::ZERO,
        }
    }

    fn ko(n: i128) -> Value {
        Value::Ko([Rat::new(n, 4), Rat::ZERO])
    }

    fn defense_start() -> Config {
        Config {
            board: Board([1, 2]),
            goals: 2,
            turn: Side::Defense,
            ban: Some(3),
        }
    }

    #[test]
    fn zero_and_infinite_defense_delays_need_no_attack_search() {
        let d = defense_start();
        for (escaped, expected) in [(false, Value::Dead), (true, ko(-2))] {
            let mut ctx = BoardContext::new(Grid::new(3, 3, 511).unwrap(), 0);
            let mut aux = Aux::default();
            aux.answers.insert((d, Test::Limit(0)), Some(true));
            aux.answers.insert((d, Test::Escape), Some(escaped));
            assert_eq!(
                aux.adjudicate(&mut ctx, d, means(-2)),
                Ok((expected, PassLoop::Zero { escaped }))
            );
            #[cfg(feature = "rho-lazy")]
            assert_eq!(
                aux.bound(
                    &mut ctx,
                    d,
                    means(-2),
                    &Question::attain(Side::Defense, ko(0))
                ),
                Ok(expected)
            );
        }

        let mut ctx = BoardContext::new(Grid::new(3, 3, 511).unwrap(), 0);
        let mut aux = Aux::default();
        aux.answers.insert((d, Test::Limit(0)), Some(false));
        aux.answers.insert((d, Test::Capture), Some(false));
        assert_eq!(
            aux.adjudicate(&mut ctx, d, means(-2)),
            Ok((Value::Alive, PassLoop::Infinite))
        );
    }

    #[test]
    fn zero_attack_delay_needs_no_escape_test() {
        let mut ctx = BoardContext::new(Grid::new(3, 3, 511).unwrap(), 0);
        let mut aux = Aux::default();
        let (a, d) = Aux::turns(defense_start());
        aux.answers.insert((d, Test::Limit(0)), Some(false));
        aux.answers.insert((d, Test::Capture), Some(true));
        aux.answers.insert((d, Test::Limit(1)), Some(false));
        aux.answers.insert((d, Test::Limit(2)), Some(true));
        aux.answers.insert((a, Test::Limit(0)), Some(true));
        assert_eq!(
            aux.adjudicate(&mut ctx, d, means(-2)),
            Ok((
                ko(0),
                PassLoop::Finite {
                    attack: 0,
                    defense: 2
                }
            ))
        );
    }

    #[cfg(feature = "rho-lazy")]
    #[test]
    fn pass_loop_bounds_obey_strict_and_inclusive_thresholds() {
        // Supply cached proofs only. Reading a missing rank would exhaust
        // the zero budget, even if the bound already resolves the query.
        let mut ctx = BoardContext::new(Grid::new(3, 3, 511).unwrap(), 0);
        let s = defense_start();
        let (a, d) = Aux::turns(s);
        assert_eq!(a.ban, None);
        assert_eq!(d.ban, Some(3));
        let mut aux = Aux::default();
        let ge = |n| Question::attain(Side::Defense, ko(n));
        let gt = |n| Question::attain(Side::Attack, ko(n));
        aux.answers.insert((d, Test::Limit(0)), Some(false));
        assert_eq!(aux.bound(&mut ctx, s, means(0), &ge(1)), Ok(ko(1)));
        aux.answers.insert((d, Test::Capture), Some(true));
        assert!(aux.bound(&mut ctx, s, means(0), &ge(7)).is_err());
        assert!(aux.ranks.is_empty());

        aux.ranks
            .insert(d, Rank::Positive(NonZeroU32::new(3).unwrap()));
        assert_eq!(aux.bound(&mut ctx, s, means(0), &ge(3)), Ok(ko(3)));
        assert_eq!(aux.bound(&mut ctx, s, means(0), &gt(6)), Ok(ko(6)));
        // Inside the interval a budget failure must never become an answer.
        assert!(aux.bound(&mut ctx, s, means(0), &gt(3)).is_err());
        let tied = |k| Question::attain(Side::Defense, Value::Ko([Rat::new(1, 4), Rat::new(k, 2)]));
        assert_eq!(aux.bound(&mut ctx, s, means(-2), &tied(-1)), Ok(ko(1)));
        assert!(aux.bound(&mut ctx, s, means(-2), &tied(1)).is_err());
        aux.ranks
            .insert(a, Rank::Positive(NonZeroU32::new(2).unwrap()));
        for query in [gt(3), ge(6), ge(5), gt(5)] {
            assert_eq!(aux.bound(&mut ctx, s, means(0), &query), Ok(ko(5)));
        }
    }
}
