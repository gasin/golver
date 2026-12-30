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
}

impl Ord for Rat {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        // Arithmetic is bounded by MAX_WORK, see solve().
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

pub(super) const WIDTH: usize = 5;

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
            Self::Ko(values) => {
                write!(f, "Ko(")?;
                for (i, x) in values.iter().enumerate() {
                    if i != 0 {
                        write!(f, ",")?;
                    }
                    write!(f, "{x}")?;
                }
                write!(f, ")")
            }
        }
    }
}

#[derive(Clone, Copy, Default)]
struct Moments {
    n: i128,
    s: i128,
    a: i128,
    b: i128,
}

impl Moments {
    fn append(mut self, x: i8) -> Self {
        if x != 0 {
            self.n += 1;
            self.s += i128::from(x);
            self.a += self.s;
            self.b += self.a;
        }
        self
    }

    fn finite(self) -> [Rat; 2] {
        [Rat::new(self.s, 1), Rat::new(self.a - self.n * self.s, 1)]
    }

    fn close(self, before: Self) -> [Rat; 2] {
        let len = self.n - before.n;
        if len == 0 {
            return self.finite();
        }
        assert_eq!(self.s, before.s);
        let area = self.a - before.a;
        let volume = self.b - before.b;
        [
            Rat::new(area, len),
            Rat::new(2 * volume - area * (2 * before.n + len + 1), 2 * len),
        ]
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct History {
    pass: Moments,
    ko: Moments,
    pub(super) ply: usize,
}

#[derive(Clone, Copy)]
pub(super) struct Visit {
    pass: Moments,
    ko: Moments,
    pub(super) ply: usize,
}

impl History {
    pub(super) fn checkpoint(self) -> Visit {
        Visit {
            pass: self.pass,
            ko: self.ko,
            ply: self.ply,
        }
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
        let Value::Ko([pm, km, rho, pb, kb]) = value else {
            return value;
        };

        let convert = |prefix: Moments, mu: Rat, beta: Rat| {
            // Prepending a finite word changes the constant coefficient by its
            // net sum and the linear coefficient by its own coefficient minus
            // the word length times the suffix's constant coefficient.
            if prefix.n == 0 {
                return [mu, beta];
            }
            let direction = if restore { 1 } else { -1 };
            let shifted = Rat::new(mu.0 + direction * prefix.s * mu.1, mu.1);
            let suffix_mu = if restore { mu } else { shifted };
            let correction =
                (prefix.a - prefix.n * prefix.s) * suffix_mu.1 - prefix.n * suffix_mu.0;
            let shifted_beta = Rat::new(
                beta.0 * suffix_mu.1 + direction * correction * beta.1,
                beta.1 * suffix_mu.1,
            );
            [shifted, shifted_beta]
        };
        let [pm, pb] = convert(self.pass, pm, pb);
        let [km, kb] = convert(self.ko, km, kb);
        Value::Ko([pm, km, rho, pb, kb])
    }

    pub(super) fn value(self, before: Visit) -> Value {
        let ([pm, pb], [km, kb]) = (self.pass.close(before.pass), self.ko.close(before.ko));
        Value::Ko([pm, km, Rat::new(0, 1), pb, kb])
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
    // v2 allows paid recaptures throughout the main game. Auxiliary proofs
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

    /// Preserve the trained model's channel layout. Passes always count in v2.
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
    pub(super) fn revisit(self, before: Visit) -> Option<Ending> {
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
            return finish(h.value(before));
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
    fn a_finite_prefix_round_trips_a_ko_bound() {
        let history = History {
            ko: Moments::default().append(1).append(-1).append(1),
            pass: Moments::default().append(1),
            ..History::default()
        };
        // The infinite ko suffix is (+,-) repeated. The actual ko sequence
        // prepends (+,-,+), with one pass.
        let relative = Value::Ko([
            Rat::new(0, 1),
            Rat::new(1, 2),
            Rat::new(7, 2),
            Rat::new(0, 1),
            Rat::new(1, 4),
        ]);
        let absolute = Value::Ko([
            Rat::new(1, 1),
            Rat::new(3, 2),
            Rat::new(7, 2),
            Rat::new(0, 1),
            Rat::new(-9, 4),
        ]);
        assert_eq!(history.rebase(relative, true), absolute);
        assert_eq!(history.rebase(absolute, false), relative);
    }
}
