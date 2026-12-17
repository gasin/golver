//! State shared by direct board checks, graph expansion and finite proofs.
//! No path, search window or move-ordering state belongs here.
use super::{Bits, Board, Grid, Result, Side};
use std::{cell::Cell, collections::HashMap};

#[derive(Default)]
pub(in crate::solver) struct Metrics {
    pub rule_states: u64,
    pub attack_states: u64,
    pub board_states: u64,
    pub generated_moves: Cell<u64>,
    pub board_layouts: u64,
}

impl Metrics {
    pub fn evaluations(&self) -> u64 {
        self.rule_states + self.attack_states + self.board_states
    }
}

pub(super) struct BoardContext {
    pub grid: Grid,
    pub full_trace: bool,
    pub metrics: Metrics,
    pub remaining: u64,
    // Only the life check uses a possibly cropped board key.
    pub life_cache: HashMap<(Board, Bits), Option<Side>>,
}

impl BoardContext {
    pub(super) fn new(grid: Grid, remaining: u64) -> Self {
        Self {
            grid,
            remaining,
            full_trace: false,
            metrics: Metrics::default(),
            life_cache: HashMap::new(),
        }
    }

    fn charge(&mut self) -> Result<()> {
        #[cfg(target_arch = "wasm32")]
        {
            let stop = super::MEMORY_STOP_PAGES.get();
            if stop != 0 && core::arch::wasm32::memory_size::<0>() >= stop {
                return Err("work limit reached");
            }
        }
        self.remaining = self.remaining.checked_sub(1).ok_or("work limit reached")?;
        Ok(())
    }

    pub(super) fn charge_rule(&mut self) -> Result<()> {
        self.charge()?;
        self.metrics.rule_states += 1;
        Ok(())
    }

    pub(super) fn charge_attack(&mut self) -> Result<()> {
        self.charge()?;
        self.metrics.attack_states += 1;
        Ok(())
    }

    pub(super) fn charge_expansion(&mut self) -> Result<()> {
        self.charge()?;
        self.metrics.board_states += 1;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_checks_share_one_budget_and_failures_are_not_counted() {
        let mut ctx = BoardContext::new(Grid::new(2, 2, 15).unwrap(), 3);
        ctx.charge_rule().unwrap();
        ctx.charge_expansion().unwrap();
        ctx.charge_attack().unwrap();
        assert_eq!(ctx.charge_rule(), Err("work limit reached"));
        assert_eq!(ctx.charge_expansion(), Err("work limit reached"));
        assert_eq!(ctx.charge_attack(), Err("work limit reached"));
        assert_eq!(ctx.metrics.evaluations(), 3);
        assert_eq!(ctx.metrics.rule_states, 1);
        assert_eq!(ctx.metrics.board_states, 1);
        assert_eq!(ctx.metrics.attack_states, 1);
    }
}
