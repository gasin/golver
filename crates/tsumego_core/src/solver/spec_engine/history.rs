//! Resource accounting, revisit adjudication, and the exact ordering of values.
use std::fmt;

use super::{Child, Config, Move};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rat(i128, i128);

impl Rat {
    fn new(num: i128, den: i128) -> Self {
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Value {
    Dead,
    Ko([Rat; 4]),
    Alive,
}

impl Value {
    pub(super) fn fails_low(self, alpha: Self) -> bool {
        self < alpha || (self == alpha && alpha != Self::Alive)
    }

    pub(super) fn fails_high(self, beta: Self) -> bool {
        self > beta || (self == beta && beta != Self::Dead)
    }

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
            Self::Ko([p, k, bp, bk]) => write!(f, "Ko({p},{k},{bp},{bk})"),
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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct Resources {
    pub(super) pass: bool,
    pub(super) ko: bool,
}

impl Resources {
    pub(super) fn index(self) -> usize {
        usize::from(self.pass) + 2 * usize::from(self.ko)
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct History {
    pass: Moments,
    ko: Moments,
    frozen_pass: Option<[Rat; 2]>,
    frozen_ko: Option<[Rat; 2]>,
    pass_count: u64,
    pub(super) ply: usize,
}

#[derive(Clone, Copy)]
pub(super) struct Visit {
    pass: Moments,
    ko: Moments,
    pass_count: u64,
    pub(super) ply: usize,
}

impl History {
    pub(super) fn checkpoint(self) -> Visit {
        Visit {
            pass: self.pass,
            ko: self.ko,
            pass_count: self.pass_count,
            ply: self.ply,
        }
    }

    fn step(mut self, state: Config, m: Move, fuel: Resources) -> Self {
        self.ply += 1;
        match m {
            Move::Pass => {
                self.pass_count += 1;
                if fuel.pass {
                    self.pass = self.pass.append(state.turn.sign());
                }
            }
            Move::Play(p) if state.ban == Some(p as u8) => {
                assert!(fuel.ko);
                self.ko = self.ko.append(-state.turn.sign());
            }
            Move::Play(_) => {}
        }
        self
    }

    pub(super) fn rebase(self, value: Value, resources: Resources, restore: bool) -> Value {
        let Value::Ko([pm, km, pb, kb]) = value else {
            return value;
        };
        let convert =
            |active: bool, prefix: Moments, frozen: Option<[Rat; 2]>, mu: Rat, beta: Rat| {
                if !active {
                    return if restore {
                        frozen.expect("inactive resource has a fixed evaluation")
                    } else {
                        [Rat::new(0, 1); 2]
                    };
                }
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
        let [pm, pb] = convert(resources.pass, self.pass, self.frozen_pass, pm, pb);
        let [km, kb] = convert(resources.ko, self.ko, self.frozen_ko, km, kb);
        Value::Ko([pm, km, pb, kb])
    }

    fn value(self, before: Visit) -> Value {
        let [pm, pb] = self
            .frozen_pass
            .unwrap_or_else(|| self.pass.close(before.pass));
        let [km, kb] = self.frozen_ko.unwrap_or_else(|| self.ko.close(before.ko));
        Value::Ko([pm, km, pb, kb])
    }
}

#[derive(Clone, Copy)]
pub(super) struct Position {
    pub(super) config: Config,
    // Present when configurations and transitions come from the prepared graph.
    pub(super) node: Option<u32>,
    pub(super) resources: Resources,
    pub(super) history: History,
}

impl Position {
    pub(super) fn root(config: Config) -> Self {
        Self {
            config,
            node: None,
            resources: Resources {
                pass: true,
                ko: true,
            },
            history: History::default(),
        }
    }

    pub(super) fn child(self, successor: &Child) -> Self {
        Self {
            config: successor.config,
            node: successor.node,
            history: self
                .history
                .step(self.config, successor.movement, self.resources),
            ..self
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
        let history = self.history.step(self.config, movement, self.resources);
        match (Self { history, ..previous }).revisit(before) {
            Inspection::Finish(end) => Some((movement, end.value())),
            _ => None,
        }
    }

    pub(super) fn revisit(self, before: Visit) -> Inspection {
        let h = self.history;
        let diff = [h.pass.s - before.pass.s, h.ko.s - before.ko.s];
        let finish = |v| Inspection::Finish(Ending::Cycle(v, before.ply, diff));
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
        if h.pass_count == before.pass_count {
            return finish(Value::Alive);
        }
        let mut next = self;
        if self.resources.pass {
            next.resources.pass = false;
            next.history.frozen_pass = Some(h.pass.close(before.pass));
        } else if self.resources.ko {
            next.resources.ko = false;
            next.history.frozen_ko = Some(h.ko.close(before.ko));
        } else {
            return finish(Value::Alive);
        }
        Inspection::Retire(next)
    }
}

#[derive(Clone, Copy)]
pub(in crate::solver) enum Ending {
    Board(Value),
    Cycle(Value, usize, [i128; 2]),
}

impl Ending {
    pub(super) fn value(self) -> Value {
        match self {
            Self::Board(v) | Self::Cycle(v, _, _) => v,
        }
    }
}

pub(super) enum Inspection {
    Finish(Ending),
    Retire(Position),
    Choose,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_finite_prefix_and_frozen_pass_round_trip_a_ko_bound() {
        let history = History {
            ko: Moments::default().append(1).append(-1).append(1),
            frozen_pass: Some([Rat::new(13, 2), Rat::new(-3, 4)]),
            ..History::default()
        };
        let resources = Resources {
            pass: false,
            ko: true,
        };
        // The infinite ko suffix is (+,-) repeated. The actual ko sequence
        // prepends (+,-,+), while the earlier pass value is kept as recorded.
        let relative = Value::Ko([
            Rat::new(0, 1),
            Rat::new(1, 2),
            Rat::new(0, 1),
            Rat::new(1, 4),
        ]);
        let absolute = Value::Ko([
            Rat::new(13, 2),
            Rat::new(3, 2),
            Rat::new(-3, 4),
            Rat::new(-9, 4),
        ]);
        assert_eq!(history.rebase(relative, resources, true), absolute);
        assert_eq!(history.rebase(absolute, resources, false), relative);
    }
}
