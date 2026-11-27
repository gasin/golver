import WaitHistory

/-! Bridge between physical clean waits and the mixed-revisit scorer.
Interval offsets always refer to the canonical chronological history. -/
namespace Golver.GameModel.WaitRevisit
open WaitHistory InfinitePass

variable {B : Type} {n : Nat}
local notation "E" => HistoryEntry B n
local notation "P" => Piece B n

private def width (b : Block B n) := if b.pending then 3 else 2

private def starts (i : Nat) : List P → List Nat
  | [] => []
  | .ordinary _ :: ps => starts (i + 1) ps
  | .wait b :: ps => i :: starts (i + width b) ps

private theorem width_ge (b : Block B n) : 2 ≤ width b := by
  cases h : b.pending <;> simp [width, h]

private theorem starts_ge {i j : Nat} (ps : List P) (h : j ∈ starts i ps) : i ≤ j := by
  induction ps generalizing i with
  | nil => contradiction
  | cons p ps ih =>
    cases p with
    | ordinary e => exact Nat.le_trans (by omega) (ih (i := i+1) h)
    | wait b =>
      rcases List.mem_cons.mp h with h | h
      · omega
      · exact Nat.le_trans (by omega) (ih (i := i+width b) h)

/-- Newest interval first, as in the compiled state. -/
def markers (ps : List P) : List Interval :=
  (starts 0 ps).reverse.map (fun j => ⟨j, .two⟩)

private def emit (e : E) (acc : InfinitePass.TieBreak) : InfinitePass.TieBreak :=
  match e.move with
  | .pass => {acc with passes := .once e.core.turn :: acc.passes}
  | .play p => if e.core.koBan.get p then
        {acc with koThreats := e.core.turn :: acc.koThreats} else acc

private def step (marks : List Nat) (i : Nat) (e : E) (acc : InfinitePass.TieBreak) :=
  if i ∈ marks then {acc with passes := .infinite e.core.turn :: acc.passes}
  else if i ∈ marks.map (· + 1) then acc else emit e acc

private def indexed (marks : List Nat) (i : Nat) (xs : List E) : InfinitePass.TieBreak :=
  (xs.zipIdx i).foldr (fun (e,j) acc => step marks j e acc) ⟨[],[]⟩

private theorem indexed_cons (ms : List Nat) (i : Nat) (e : E) (xs : List E) :
    indexed ms i (e :: xs) = step ms i e (indexed ms (i+1) xs) := rfl

set_option backward.isDefEq.respectTransparency false in
private theorem make_indexed (ms : List Nat) (xs : List E) :
    makeTieBreak (ms.reverse.map (fun j => ⟨j,.two⟩)) xs = indexed ms 0 xs := by
  unfold makeTieBreak indexed
  congr 1
  funext ⟨e,k⟩ acc
  have arithmetic (x : Nat) : (x < k ∧ k < x+2) ↔ x+1 = k := by omega
  simp [step, emit, List.any_eq_true, PassSpan.length, arithmetic]
  split <;> rfl

private theorem absent {i k : Nat} (ps : List P) (h : k < i) :
    k ∉ starts i ps ∧ k ∉ (starts i ps).map (· + 1) := by
  constructor
  · intro hk; have := starts_ge ps hk; omega
  · intro hk; obtain ⟨j,hj,hk⟩ := List.mem_map.mp hk; have := starts_ge ps hj; omega

private def Agrees (ms rest : List Nat) (i : Nat) : Prop :=
  ∀ k, i ≤ k → ((k ∈ ms ↔ k ∈ rest) ∧ (k ∈ ms.map (·+1) ↔ k ∈ rest.map (·+1)))

private theorem indexed_consumption (ps : List P) (ms : List Nat) (i : Nat)
    (h : Agrees ms (starts i ps) i) :
    indexed ms i (history false ps) = consumption false ps := by
  induction ps generalizing i with
  | nil => rfl
  | cons p ps ih =>
    cases p with
    | ordinary e =>
      have hnow := h i (by omega)
      have ha := absent (i := i+1) ps (k := i) (by omega)
      change (_ ↔ _ ∈ starts (i+1) ps) ∧ _ at hnow
      have hn : i ∉ ms := fun h => ha.1 (hnow.1.mp h)
      have hc : i ∉ ms.map (· + 1) := fun h => ha.2 (hnow.2.mp h)
      have ht : Agrees ms (starts (i+1) ps) (i+1) := fun k hk => h k (by omega)
      change indexed ms i (e :: history false ps) = _
      rw [indexed_cons, ih (i+1) ht]
      cases hmove : e.move <;> simp [step, hn, hc, emit, consumption, hmove]
    | wait b =>
      let w := width b
      have hw : 2 ≤ w := width_ge _
      have hm : Agrees ms (i :: starts (i+w) ps) i := h
      have ht : Agrees ms (starts (i+w) ps) (i+w) := by
        intro k hk
        simpa [show k ≠ i by omega, show i ≠ k by omega, show k ≠ i+1 by omega,
          show i+1 ≠ k by omega] using hm k (by omega)
      have h0 : i ∈ ms := (hm i (by omega)).1.mpr (by simp)
      have ha1 := absent (i := i+w) ps (k := i+1) (by omega)
      have h1 : i+1 ∉ ms := by
        intro hk
        simpa [ha1.1] using (hm (i+1) (by omega)).1.mp hk
      have h1c : i+1 ∈ ms.map (·+1) := (hm (i+1) (by omega)).2.mpr (by simp)
      have tailDone := ih (i+w) ht
      cases hp : b.pending with
      | false =>
        have w2 : w = 2 := by simp [w, width, hp]
        simp only [w2] at tailDone
        change indexed ms i (b.history false ++ history false ps) = _
        simp [Block.history, copiesBefore, Block.pair, Block.tailPass, hp, indexed_cons,
          step, h0, h1, h1c, tailDone, consumption, blockTokens, show b.firstPass.core.turn = b.first by rfl]
      | true =>
        have w3 : w = 3 := by simp [w, width, hp]
        have ha2 := absent (i := i+w) ps (k := i+2) (by omega)
        have hn2 : i+2 ∉ ms := by
          intro hk
          simpa [ha2.1] using (hm (i+2) (by omega)).1.mp hk
        have hc2 : i+2 ∉ ms.map (·+1) := by
          intro hk
          simpa [ha2.2] using (hm (i+2) (by omega)).2.mp hk
        simp only [w3] at tailDone
        change indexed ms i (b.history false ++ history false ps) = _
        simp [Block.history, copiesBefore, Block.pair, Block.tailPass, hp, indexed_cons,
          step, h0, h1, h1c, hn2, hc2, tailDone, consumption, blockTokens,
          emit, show b.firstPass.move = Move.pass by rfl, show b.firstPass.core.turn = b.first by rfl]

theorem canonical_order (ps : List P) :
    makeTieBreak (markers ps) (history false ps) = consumption false ps := by
  rw [markers, make_indexed]
  apply indexed_consumption
  intro k hk
  exact ⟨Iff.rfl, Iff.rfl⟩

private theorem starts_append (a b : List P) (i : Nat) :
    starts i (a ++ b) = starts i a ++ starts (i + (history false a).length) b := by
  induction a generalizing i with
  | nil => simp [starts, history]
  | cons p a ih =>
    cases p with
    | ordinary e =>
      simp [starts, history, ih, Nat.add_assoc, Nat.add_comm]
    | wait w =>
      have hw : (w.history false).length = width w := by
        cases hp : w.pending <;> simp [Block.history, Block.pair, Block.tailPass,
          copiesBefore, width, hp]
      change i :: starts (i+width w) (a ++ b) =
          (i :: starts (i+width w) a) ++ starts (i + (w.history false ++ history false a).length) b
      simp [ih, hw, Nat.add_assoc]

/-- Ordinary events (including a ban-clearing pass) preserve existing offsets. -/
theorem markers_ordinary (ps : List P) (e : E) :
    markers (ps ++ [.ordinary e]) = markers ps := by
  simp [markers, starts_append, starts]

/-- On either departure phase the newly recorded marker is exactly the history
length at entry, prepended to prior markers as in the board compiler. -/
theorem markers_wait (ps : List P) (b : Block B n) :
    markers (ps ++ [.wait b]) = ⟨(history false ps).length, .two⟩ :: markers ps := by
  simp [markers, starts_append, starts]

private theorem first_entry (test : E → Bool) (xs : List E) :
    ((observe test xs).first.map Prod.fst) = xs.find? test := by
  rw [observe_first, List.find?_eq_bind_findIdx?_getElem?]
  cases xs.findIdx? test with
  | none => rfl
  | some i => simp; cases xs[i]? <;> rfl

/-- Evaluate directly on the physical history. A result is produced only when
the earliest match has at least one placement in its suffix. Its entry balance
is the balance stored in the matching physical move; drift uses all chronological
updates. A zero drift uses the declared normalization of the entire trace. -/
def physicalMixed [DecidableEq B] (ps : List P) (core : Core B n) (initial external : Resources) :
    Option InfinitePass.Value := do
  let (first, mixed) ← (observe (fun e => decide (e.core = core)) (history true ps)).first
  if !mixed then none else
    let closing := (history true ps).foldl (fun r e => r.add (e.core.resourceChange e.move)) initial
    match (closing.sub first.resources).compare Resources.zero with
    | .lt => pure .dead
    | .gt => pure .alive
    | .eq => pure (.ko (external.add first.resources) (consumption true ps))

/-- Records directly consumed by the actual compact scorer. -/
def canonical (ps : List P) (core : Core B n) (initial : Resources) : InfinitePass.State B n :=
  ⟨⟨core, total (history false ps) initial, history false ps⟩, markers ps⟩

/-- The physical mixed revisit gives precisely the earlier entry selected by
the compact state and the score used for the compiler's revisit leaf. -/
theorem mixed_revisit [DecidableEq B] (ps : List P) (core : Core B n) (initial external : Resources)
    (first : E) (mixed : (observe (fun e => decide (e.core = core)) (history true ps)).first =
      some (first, true)) :
    (canonical ps core initial).finite.revisit = some first ∧
      physicalMixed ps core initial external = some (repeatAt external (canonical ps core initial) first) := by
  constructor
  · change (history false ps).find? (fun e => decide (e.core = core)) = _
    rw [← first_entry, ← observe_compression, mixed]
    rfl
  · simp [physicalMixed, mixed, total_eq_updates, balance_compression, consumption_compression]
    unfold repeatAt canonical
    rw [canonical_order]
    cases (total (history false ps) initial |>.sub first.resources).compare Resources.zero <;> rfl

end Golver.GameModel.WaitRevisit
