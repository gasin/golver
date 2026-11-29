//! Permanent waiting uses the attacker's board openings in the current wait.

use super::{
    Bounds, Comparison, Evaluation, Game, History, Mode, Position, Resources, Search, Side,
    SolveError, Strategy, TraceEnd, TurnAlternative, Value,
};

impl<G: Game> Search<'_, G> {
    pub(super) fn attack_duty(
        &self,
        position: &Position<G::Board>,
        resources: Resources,
        history: &mut History<G::Board>,
        mode: Mode<'_>,
    ) -> Result<Evaluation, SolveError> {
        if position.turn == Side::Attack {
            return self.score_attack_opening(position, resources, history, self.strategy(mode));
        }
        // The last move was the extra pass. Read the attacker's board moves
        // from the preceding phase, so these lines have exactly its history.
        let (previous, balance, pass) = history.take_last_pass(self.game.point_count());
        let result = self.score_attack_opening(&previous, balance, history, self.strategy(mode));
        history.restore_last_pass(pass);
        let mut line = result?;
        if let Some(proof) = &mut line.proof {
            if balance
                .sub(resources)
                .ok()
                .and_then(|shift| proof.rebase(shift))
                .is_none()
            {
                line.proof = None;
            }
        }
        Ok(line)
    }

    fn score_attack_opening(
        &self,
        attack: &Position<G::Board>,
        resources: Resources,
        history: &mut History<G::Board>,
        strategy: &Strategy,
    ) -> Result<Evaluation, SolveError> {
        let mut opening = |strategy| {
            self.best_choice(
                attack,
                resources,
                history,
                Mode::Opening(strategy),
                Bounds::default(),
                TurnAlternative::BoardOnly,
            )
            .map(|line| {
                line.unwrap_or_else(|| {
                    self.known_line(
                        Value::Alive,
                        TraceEnd::PassAdjudication,
                        Mode::Opening(strategy),
                    )
                })
            })
        };
        let comparison = match strategy {
            Strategy::Compare(test) => Some(test),
            _ => None,
        };
        let mut line = opening(if comparison.is_some() {
            strategy
        } else {
            &Strategy::Refine
        })?;
        // The shortcut can only lower a Ko to Dead, so it cannot affect an
        // Alive test. In this case the opening's bound is already sufficient.
        if !matches!(line.value, Value::Ko { .. })
            || matches!(comparison, Some(Comparison::AtLeast(Value::Alive)))
            || self.after_pass_revisit(&attack.board)? != Value::Dead
        {
            line.end = TraceEnd::PassAdjudication;
            if let Some(proof) = &mut line.proof {
                proof.maximum = 0;
            }
            return Ok(line);
        }
        // A Ko lower bound admits Alive as the true opening value. Check
        // that possibility before applying the shortcut to the bound.
        if comparison.is_some_and(|test| test.holds(&line.value)) {
            line = opening(&Strategy::Compare(Comparison::AtLeast(Value::Alive)))?;
            if line.value == Value::Alive {
                line.end = TraceEnd::PassAdjudication;
                if let Some(proof) = &mut line.proof {
                    proof.maximum = 0;
                }
                return Ok(line);
            }
        }
        line.value = Value::Dead;
        line.end = TraceEnd::PassAdjudication;
        line.proof = line
            .proof
            .filter(|proof| matches!(proof.claim, super::Claim::Dead | super::Claim::NotAlive));
        if let Some(proof) = &mut line.proof {
            proof.claim = super::Claim::Dead;
            proof.maximum = 0;
        }
        Ok(line)
    }
}
