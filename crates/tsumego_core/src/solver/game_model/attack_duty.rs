//! Permanent waiting uses the attacker's board openings in the current wait.

use super::{
    Bounds, Comparison, Game, HistoryEntry, Mode, Position, Resources, Search, Side, SolveError,
    Strategy, TurnAlternative, Value,
};

impl<G: Game> Search<'_, G> {
    pub(super) fn attack_duty(
        &self,
        position: &Position<G::Board>,
        resources: Resources,
        history: &mut Vec<HistoryEntry<G::Board>>,
        mode: Mode<'_>,
    ) -> Result<Value, SolveError> {
        if position.turn == Side::Attack {
            return self.score_attack_opening(position, resources, history, self.strategy(mode));
        }
        // The last move was the extra pass. Read the attacker's board moves
        // from the preceding phase, so these lines have exactly its history.
        let previous = history.pop().expect("settlement follows the extra pass");
        let result = self.score_attack_opening(
            &previous.position,
            previous.resources,
            history,
            self.strategy(mode),
        );
        history.push(previous);
        result
    }

    fn score_attack_opening(
        &self,
        attack: &Position<G::Board>,
        resources: Resources,
        history: &mut Vec<HistoryEntry<G::Board>>,
        strategy: &Strategy,
    ) -> Result<Value, SolveError> {
        let mut opening = |strategy| {
            self.best_choice(
                attack,
                resources,
                history,
                Mode::Opening(strategy),
                Bounds::default(),
                TurnAlternative::BoardOnly,
            )
            .map(|line| line.map_or(Value::Alive, |line| line.value))
        };
        let comparison = match strategy {
            Strategy::Compare(test) => Some(test),
            _ => None,
        };
        let value = opening(if comparison.is_some() {
            strategy
        } else {
            &Strategy::Refine
        })?;
        // The shortcut can only lower a Ko to Dead, so it cannot affect an
        // Alive test. In this case the opening's bound is already sufficient.
        if !matches!(value, Value::Ko { .. })
            || matches!(comparison, Some(Comparison::AtLeast(Value::Alive)))
            || self.after_pass_revisit(&attack.board)? != Value::Dead
        {
            return Ok(value);
        }
        // A Ko lower bound admits Alive as the true opening value. Check
        // that possibility before applying the shortcut to the bound.
        if comparison.is_some_and(|test| test.holds(&value))
            && opening(&Strategy::Compare(Comparison::AtLeast(Value::Alive)))? == Value::Alive
        {
            return Ok(Value::Alive);
        }
        Ok(Value::Dead)
    }
}
