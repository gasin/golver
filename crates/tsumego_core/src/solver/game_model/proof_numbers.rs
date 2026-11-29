//! Proof and disproof costs, with the shared depth-first reply selection.

#[derive(Clone, Copy, Debug)]
pub(super) struct Numbers {
    pub(super) proof: u32,
    pub(super) disproof: u32,
}

impl Numbers {
    pub(super) const OPEN: Self = Self {
        proof: 1,
        disproof: 1,
    };
    pub(super) const PROVEN: Self = Self {
        proof: 0,
        disproof: u32::MAX,
    };
    pub(super) const DISPROVEN: Self = Self {
        proof: u32::MAX,
        disproof: 0,
    };
    pub(super) const UNLIMITED: Self = Self {
        proof: u32::MAX,
        disproof: u32::MAX,
    };

    pub(super) fn reaches(self, limit: Self) -> bool {
        self.proof == 0
            || self.disproof == 0
            || self.proof >= limit.proof
            || self.disproof >= limit.disproof
    }

    pub(super) fn relative(self, proving_side_moves: bool) -> Self {
        if proving_side_moves {
            self
        } else {
            Self {
                proof: self.disproof,
                disproof: self.proof,
            }
        }
    }
}

/// At the side to move, one fitting reply suffices; disproving it takes every reply.
pub(super) struct ReplyChoice {
    pub(super) index: usize,
    pub(super) numbers: Numbers,
    second: u32,
    selected_disproof: u32,
}

impl ReplyChoice {
    pub(super) fn new(replies: impl IntoIterator<Item = (usize, Numbers)>) -> Self {
        let mut best = Self {
            index: 0,
            numbers: Numbers {
                proof: u32::MAX,
                disproof: 0,
            },
            second: u32::MAX,
            selected_disproof: 0,
        };
        for (index, reply) in replies {
            best.numbers.disproof = best.numbers.disproof.saturating_add(reply.disproof);
            if reply.proof < best.numbers.proof {
                best.second = best.numbers.proof;
                best.numbers.proof = reply.proof;
                best.index = index;
                best.selected_disproof = reply.disproof;
            } else {
                best.second = best.second.min(reply.proof);
            }
        }
        best
    }

    /// Called while the parent's costs are still strictly below its limits.
    pub(super) fn next_limits(&self, limit: Numbers) -> Numbers {
        Numbers {
            proof: limit.proof.min(self.second.saturating_add(1)),
            disproof: limit.disproof - self.numbers.disproof + self.selected_disproof,
        }
    }
}
