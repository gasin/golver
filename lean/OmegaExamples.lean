import OmegaRank

namespace Golver.OmegaExamples

open OmegaGame OmegaRank

/-- The same hub recurs every two turns. At every visit its owner may choose
either excursion; neither excursion ends the game. -/
private def arena (owner : Bool) : Arena 3 where
  defender v := if v = 0 then owner else !owner
  next v := if v = 0 then [1,2] else [0]
  live v := by split <;> decide

/-- Only the recurring grades matter. Which loops the chooser can take, and
who owns that choice, have distinct, computable minimax consequences. -/
theorem both_loops_available :
    solve (arena true) (m := 2) id 0 = 2 ∧
    solve (arena false) (m := 2) id 0 = 1 := by
  decide +kernel

end Golver.OmegaExamples
