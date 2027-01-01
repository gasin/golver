//! Resource accounting, revisit adjudication, and the exact ordering of values.
use std::fmt;

use super::{Child, Config, Move};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rat(i128, i128);

impl Rat {
    #[cfg(test)]
    pub(super) const ZERO: Self = Self(0, 1);

    pub(super) fn new(num: i128, den: i128) -> Self {
        assert!(den > 0);
        let (mut a, mut b) = (num.abs(), den);
        while b != 0 {
            (a, b) = (b, a % b);
        }
        Self(num / a, den / a)
    }

    fn shifted(self, delta: i128) -> Self {
        // gcd(n + delta * d, d) = gcd(n, d). An integer shift preserves reduction.
        Self(self.0 + delta * self.1, self.1)
    }
}

impl Ord for Rat {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        // For N = MAX_WORK, event sums and delays are O(N), area <= N².
        // Denominators divide 4 * lap length (or 4 for a finite stream).
        // Integer prefix shifts keep that divisor. Cross products are
        // O(4² N³), well within i128 at N = 10^9.
        (self.0 * other.1).cmp(&(other.0 * self.1))
    }
}

impl PartialOrd for Rat {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for Rat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.1 == 1 {
            write!(f, "{}", self.0)
        } else {
            write!(f, "{}/{}", self.0, self.1)
        }
    }
}

pub(super) const WIDTH: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Value {
    Dead,
    Ko([Rat; WIDTH]),
    Alive,
}

impl Value {
    pub fn status_name(self) -> &'static str {
        match self {
            Self::Alive => "Alive",
            Self::Dead => "Dead",
            Self::Ko(_) => "Ko",
        }
    }
}

impl fmt::Display for Value {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Dead => f.write_str("Dead"),
            Self::Alive => f.write_str("Alive"),
            Self::Ko([u, k]) => write!(f, "Ko({u},{k})"),
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Moments {
    n: i128,
    s: i128,
    a: i128,
}

impl Moments {
    fn append(mut self, x: i8) -> Self {
        if x != 0 {
            self.n += 1;
            self.s += i128::from(x);
            self.a += self.s;
        }
        self
    }

    fn close(self, before: Self) -> Rat {
        let len = self.n - before.n;
        assert_eq!(self.s, before.s);
        if len == 0 {
            Rat::new(self.s, 1)
        } else {
            Rat::new(self.a - before.a, len)
        }
    }
}

/// Unadjusted means of a balanced lap. Only the resulting Value can be
/// compared against a search threshold or stored in the entry cache.
#[derive(Clone, Copy)]
pub(super) struct KoMeans {
    pub(super) pass: Rat,
    pub(super) threats: Rat,
}

impl KoMeans {
    pub(super) fn without_resistance(self) -> Value {
        Value::Ko([self.pass, self.threats])
    }

    // A finite ruling or a bound adds (δa + δd) / 4 to the pass mean.
    pub(super) fn with_quarters(self, quarters: i128) -> Value {
        let Rat(n, d) = self.pass;
        Value::Ko([Rat::new(4 * n + quarters * d, 4 * d), self.threats])
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct History {
    pass: Moments,
    ko: Moments,
    pub(super) ply: usize,
}

/// Frozen prefix at a previous occurrence of a position.
#[derive(Clone, Copy)]
pub(super) struct Visit(History);

impl Visit {
    pub(super) fn ply(&self) -> usize {
        self.0.ply
    }
}

impl History {
    pub(super) fn checkpoint(self) -> Visit {
        Visit(self)
    }

    fn step(mut self, state: Config, m: Move, ko_enabled: bool) -> Self {
        self.ply += 1;
        match m {
            Move::Pass => {
                self.pass = self.pass.append(state.turn.sign());
            }
            Move::Play(p) if state.ban == Some(p as u8) => {
                assert!(ko_enabled);
                self.ko = self.ko.append(-state.turn.sign());
            }
            Move::Play(_) => {}
        }
        self
    }

    pub(super) fn rebase(self, value: Value, restore: bool) -> Value {
        let Value::Ko([u, k]) = value else {
            return value;
        };
        // For the same first revisit and ruling a common prefix translates
        // both coordinates by its net balances and preserves every tie.
        let delta = |sum: i128| if restore { sum } else { -sum };
        Value::Ko([u.shifted(delta(self.pass.s)), k.shifted(delta(self.ko.s))])
    }

    pub(super) fn means_since(self, Visit(before): Visit) -> KoMeans {
        KoMeans {
            pass: self.pass.close(before.pass),
            threats: self.ko.close(before.ko),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct Position {
    pub(super) config: Config,
    // Present when configurations and transitions come from the prepared graph.
    pub(super) node: Option<u32>,
    // Only the differential tests run a whole game with free moves alone.
    #[cfg(test)]
    pub(super) ko_enabled: bool,
    pub(super) history: History,
}

impl Position {
    // v3 allows paid recaptures throughout the main game. Auxiliary proofs
    // restrict moves independently and never consult the main-game caches.
    pub(super) fn allows_paid_ko(&self) -> bool {
        #[cfg(test)]
        {
            self.ko_enabled
        }
        #[cfg(not(test))]
        {
            true
        }
    }

    /// Preserve the trained model's channel layout. Passes always count in v3.
    pub(super) fn model_phase(self) -> usize {
        1 + 2 * usize::from(self.allows_paid_ko())
            + 4 * usize::from(self.config.turn == super::Side::Defense)
    }

    pub(super) fn root(config: Config) -> Self {
        Self {
            config,
            node: None,
            #[cfg(test)]
            ko_enabled: true,
            history: History::default(),
        }
    }

    pub(super) fn child(self, successor: &Child) -> Self {
        Self {
            config: successor.config,
            node: successor.node,
            history: self
                .history
                .step(self.config, successor.movement, self.allows_paid_ko()),
            #[cfg(test)]
            ko_enabled: self.ko_enabled,
        }
    }

    /// Evaluate the reply to a paid recapture when it restores the preceding configuration.
    pub(super) fn paid_ko_return(self, previous: Self, before: Visit) -> Option<(Move, Value)> {
        let played = previous.config.ban?;
        let reply = self.config.ban?;
        let mover = previous.config.turn;
        let mut restored = self.config.board;
        restored.0[mover as usize] ^= 1 << played;
        restored.0[mover.other() as usize] ^= 1 << reply;
        if restored != previous.config.board || self.config.goals != previous.config.goals {
            return None;
        }

        let movement = Move::Play(usize::from(reply));
        let history = self
            .history
            .step(self.config, movement, self.allows_paid_ko());
        let end = Self {
            history,
            ..previous
        }
        .revisit(before)?;
        Some((movement, end.value()))
    }

    /// A balanced pass loop needs the auxiliary game. All other revisits end here.
    pub(super) fn revisit(self, visit: Visit) -> Option<Ending> {
        let Visit(before) = visit;
        let h = self.history;
        let diff = [h.pass.s - before.pass.s, h.ko.s - before.ko.s];
        let finish = |v| Some(Ending::Cycle(v, before.ply, diff));
        if diff != [0, 0] {
            return finish(if diff > [0, 0] {
                Value::Alive
            } else {
                Value::Dead
            });
        }
        if h.ko.n > before.ko.n {
            return finish(h.means_since(visit).without_resistance());
        }
        if h.pass.n == before.pass.n {
            return finish(Value::Alive);
        }
        None
    }
}

#[derive(Clone, Copy)]
pub(in crate::solver) enum Ending {
    Board(Value),
    Cycle(Value, usize, [i128; 2]),
    PassLoop(Value, usize, crate::solver::tsumego_spec::PassLoop),
}

impl Ending {
    pub(super) fn value(self) -> Value {
        match self {
            Self::PassLoop(v, _, _) => v,
            Self::Board(v) | Self::Cycle(v, _, _) => v,
        }
    }
}

pub(super) enum Inspection {
    Finish(Ending),
    Choose,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn different_pass_means_can_tie_after_a_ruling() {
        let low = KoMeans {
            pass: Rat::new(-1, 2),
            threats: Rat::new(3, 2),
        };
        let high = Value::Ko([Rat::new(1, 2), Rat::new(3, 2)]);
        assert_eq!(
            low.without_resistance(),
            Value::Ko([Rat::new(-1, 2), Rat::new(3, 2)])
        );
        assert!(low.with_quarters(3) < high);
        assert_eq!(low.with_quarters(4), high);
        assert!(low.with_quarters(5) > high);
        assert_eq!(low.with_quarters(3).to_string(), "Ko(1/4,3/2)");
    }

    #[test]
    fn integer_shifts_match_full_reduction() {
        for numerator in -12..=12 {
            for denominator in 1..=12 {
                let x = Rat::new(numerator, denominator);
                for delta in [-7, -1, 0, 1, 7] {
                    assert_eq!(
                        x.shifted(delta),
                        Rat::new(numerator + delta * denominator, denominator)
                    );
                }
            }
        }
    }

    #[test]
    fn a_finite_prefix_round_trips_a_ko_bound() {
        let history = History {
            ko: Moments::default().append(1).append(-1).append(1),
            pass: Moments::default().append(1),
            ..History::default()
        };
        // The infinite ko suffix is (+,-) repeated. The actual ko sequence
        // prepends (+,-,+), with one pass.
        let relative = Value::Ko([Rat::new(3, 4), Rat::new(1, 2)]);
        let absolute = Value::Ko([Rat::new(7, 4), Rat::new(3, 2)]);
        assert_eq!(history.rebase(relative, true), absolute);
        assert_eq!(history.rebase(absolute, false), relative);
    }
}
