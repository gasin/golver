import InfinitePass

namespace Golver.GameModel.InfinitePass

/-! Comparison can identify different presentations of the same pass history.
We first establish transitivity on presentations, then order their quotient. -/

private abbrev History := List PassConsumption

private def headScore : History → Int
  | [] => 0
  | .once s :: _ | .infinite s :: _ => s.defenderSign

/-- Read a single pass; an ongoing infinite block changes phase. -/
private def tick : History → History
  | [] => []
  | .once _ :: xs => xs
  | .infinite s :: xs => .infinite s.opponent :: xs

private def omegaHead : History → Bool
  | .infinite _ :: _ => true
  | _ => false

private theorem head_zero {x : History} (h : headScore x = 0) : x = [] := by
  cases x with
  | nil => rfl
  | cons p ps => cases p with
    | once s | infinite s => cases s <;> simp [headScore, Side.defenderSign] at h

private theorem unequal_heads (x y : History) (h : headScore x ≠ headScore y) :
    comparePasses x y = compare (headScore x) (headScore y) := by
  cases x with
  | nil =>
    cases y with
    | nil => contradiction
    | cons q ys => cases q with
      | once s | infinite s => cases s <;> first | contradiction | simp [comparePasses]; rfl
  | cons p xs =>
    cases p with
    | once s | infinite s =>
      cases y with
      | nil => cases s <;> first | contradiction | simp [comparePasses]; rfl
      | cons q ys => cases q with
        | once t | infinite t =>
          cases s <;> cases t <;> first | contradiction | simp [comparePasses] <;> rfl

private theorem lead_lt (x y : History) (h : headScore x < headScore y) :
    comparePasses x y = .lt := by
  rw [unequal_heads x y (by omega)]
  exact Int.compare_eq_lt.mpr h

private theorem lead_gt (x y : History) (h : headScore x > headScore y) :
    comparePasses x y = .gt := by
  rw [unequal_heads x y (by omega)]
  exact Int.compare_eq_gt.mpr h

private theorem tick_cmp (x y : History) (h : headScore x = headScore y) :
    comparePasses x y = comparePasses (tick x) (tick y) := by
  cases x with
  | nil => have hy := head_zero h.symm; subst y; rfl
  | cons p xs =>
    cases y with
    | nil => have hx := head_zero h; contradiction
    | cons q ys =>
      cases p with
      | once s | infinite s =>
        cases q with
        | once t | infinite t =>
          cases s <;> cases t <;> first
          | contradiction
          | solve | simp only [tick, compare_infinite_suffix]
          | simp [tick, comparePasses] <;> rfl

private theorem skip_cmp {x y : History} (hx : omegaHead x) (hy : omegaHead y)
    (h : headScore x = headScore y) : comparePasses x y = comparePasses x.tail y.tail := by
  cases x with
  | nil => contradiction
  | cons p xs =>
    cases p with
    | once => contradiction
    | infinite s =>
      cases y with
      | nil => contradiction
      | cons q ys =>
        cases q with
        | once => contradiction
        | infinite t => cases s <;> cases t <;> first | contradiction | apply compare_infinite_suffix

private theorem length_tick (x : History) : (tick x).length ≤ x.length := by
  cases x with
  | nil => decide
  | cons p xs => cases p <;> simp [tick]

private theorem length_tick_lt {x : History} (hn : x ≠ []) (h : omegaHead x = false) :
    (tick x).length < x.length := by
  cases x with
  | nil => contradiction
  | cons p xs => cases p <;> first | contradiction | simp [tick]

private theorem length_tail_lt {x : History} (h : omegaHead x) : x.tail.length < x.length := by
  cases x <;> first | contradiction | simp

private theorem swap_passes (x y : History) :
    comparePasses x y = (comparePasses y x).swap := by
  if h₁ : headScore x < headScore y then
    rw [lead_lt _ _ h₁, lead_gt _ _ h₁]; rfl
  else if h₂ : headScore y < headScore x then
    rw [lead_gt _ _ h₂, lead_lt _ _ h₂]; rfl
  else
    have h : headScore x = headScore y := by omega
    by_cases hx : x = []
    · subst x; obtain rfl := head_zero h.symm; simp [comparePasses]
    have hy : y ≠ [] := by
      rintro rfl; exact hx (head_zero h)
    if hi : omegaHead x ∧ omegaHead y then
      rw [skip_cmp hi.1 hi.2 h, skip_cmp hi.2 hi.1 h.symm]
      exact swap_passes x.tail y.tail
    else
      rw [tick_cmp _ _ h, tick_cmp _ _ h.symm]
      exact swap_passes (tick x) (tick y)
termination_by x.length + y.length
decreasing_by
  · have := length_tail_lt hi.1; have := length_tail_lt hi.2; omega
  · have := length_tick x; have := length_tick y
    cases ax : omegaHead x <;> cases ay : omegaHead y <;>
      first | exact (hi ⟨ax, ay⟩).elim
            | have := length_tick_lt hx ax; omega
            | have := length_tick_lt hy ay; omega

private theorem monotone_head {x y : History} (h : (comparePasses x y).isLE) :
    headScore x ≤ headScore y := by
  by_cases hi : headScore x > headScore y
  · rw [lead_gt _ _ hi] at h; contradiction
  · omega

private theorem trans_passes (x y z : History)
    (xy : (comparePasses x y).isLE) (yz : (comparePasses y z).isLE) :
    (comparePasses x z).isLE := by
  have hxy := monotone_head xy
  have hyz := monotone_head yz
  if less : headScore x < headScore z then
    rw [lead_lt _ _ less]; decide
  else
    have xx : headScore x = headScore y := by omega
    have yy : headScore y = headScore z := by omega
    by_cases hx : x = []
    · subst x; obtain rfl := head_zero xx.symm; obtain rfl := head_zero yy.symm; simp [comparePasses]
    have hy : y ≠ [] := by rintro rfl; exact hx (head_zero xx)
    have hz : z ≠ [] := by rintro rfl; exact hy (head_zero yy)
    if hi : omegaHead x ∧ omegaHead y ∧ omegaHead z then
      rw [skip_cmp hi.1 hi.2.1 xx] at xy
      rw [skip_cmp hi.2.1 hi.2.2 yy] at yz
      rw [skip_cmp hi.1 hi.2.2 (xx.trans yy)]
      exact trans_passes x.tail y.tail z.tail xy yz
    else
      rw [tick_cmp _ _ xx] at xy
      rw [tick_cmp _ _ yy] at yz
      rw [tick_cmp _ _ (xx.trans yy)]
      exact trans_passes (tick x) (tick y) (tick z) xy yz
termination_by x.length + y.length + z.length
decreasing_by
  · have := length_tail_lt hi.1; have := length_tail_lt hi.2.1; have := length_tail_lt hi.2.2; omega
  · have := length_tick x; have := length_tick y; have := length_tick z
    cases ax : omegaHead x <;> cases ay : omegaHead y <;> cases az : omegaHead z <;>
      first | exact (hi ⟨ax, ay, az⟩).elim
            | have := length_tick_lt hx ax; omega
            | have := length_tick_lt hy ay; omega
            | have := length_tick_lt hz az; omega

/-- The order laws hold for any finite number of infinite blocks. -/
instance : Std.TransCmp comparePasses where
  eq_swap := swap_passes _ _
  isLE_trans := trans_passes _ _ _

private theorem transCmpOn {α β : Type} (f : α → β) (cmp : β → β → Ordering)
    [Std.TransCmp cmp] : Std.TransCmp (fun a b => cmp (f a) (f b)) where
  eq_swap := Std.OrientedCmp.eq_swap (cmp := cmp)
  isLE_trans := Std.TransCmp.isLE_trans (cmp := cmp)

private def compareHistory (a b : TieBreak) : Ordering :=
  compareLex (fun l r : TieBreak => comparePasses l.passes r.passes)
    (fun l r : TieBreak => GameModel.TieBreak.compare ⟨[], l.koThreats⟩ ⟨[], r.koThreats⟩) a b

private instance : Std.TransCmp compareHistory := by
  letI := transCmpOn TieBreak.passes comparePasses
  letI := transCmpOn (fun t : TieBreak => GameModel.TieBreak.mk [] t.koThreats)
    GameModel.TieBreak.compare
  unfold compareHistory
  infer_instance

private def compareKoOutcome : Resources × TieBreak → Resources × TieBreak → Ordering :=
  compareLex (fun a b => Resources.compare a.1 b.1) (fun a b => compareHistory a.2 b.2)

private instance : Std.TransCmp compareKoOutcome := by
  letI := transCmpOn (Prod.fst : Resources × TieBreak → Resources) Resources.compare
  letI := transCmpOn (Prod.snd : Resources × TieBreak → TieBreak) compareHistory
  unfold compareKoOutcome
  infer_instance

private theorem ko_cmp (a b : Resources) (x y : TieBreak) :
    (Value.ko a x).compare (.ko b y) = compareKoOutcome (a,x) (b,y) := rfl

/-- The complete resource and consumption order used by the existing infinite-pass model. -/
instance : Std.TransCmp Value.compare where
  eq_swap := by
    intro a b
    cases a <;> cases b <;> first | rfl | simp only [ko_cmp]; exact Std.OrientedCmp.eq_swap
  isLE_trans := by
    intro a b c ab bc
    cases a <;> cases b <;> cases c <;> first
    | solve | simp only [ko_cmp] at *; exact Std.TransCmp.isLE_trans (cmp := compareKoOutcome) ab bc
    | simp [Value.compare] at *

instance : LE Value where
  le a b := (a.compare b).isLE

instance : DecidableRel (α := Value) (· ≤ ·) := fun a b =>
  inferInstanceAs (Decidable ((a.compare b).isLE = true))

instance : Std.IsLinearPreorder Value where
  le_refl a := by
    change (a.compare a).isLE
    rw [Std.ReflCmp.compare_self (cmp := Value.compare)]; rfl
  le_trans _ _ _ := Std.TransCmp.isLE_trans (cmp := Value.compare)
  le_total a b := by
    change (a.compare b).isLE ∨ (b.compare a).isLE
    rw [Std.OrientedCmp.eq_swap (cmp := Value.compare) (a := b) (b := a)]
    cases (a.compare b) <;> decide

/-- A common prefix can contain both finite passes and previously exited wait blocks. -/
theorem comparePasses_common_prefix (common left right : List PassConsumption) :
    comparePasses (common ++ left) (common ++ right) = comparePasses left right := by
  induction common with
  | nil => rfl
  | cons head rest ih =>
    cases head with
    | once side =>
      change comparePasses (.once side :: (rest ++ left)) (.once side :: (rest ++ right)) = _
      rw [tick_cmp (.once side :: (rest ++ left)) (.once side :: (rest ++ right)) rfl]
      exact ih
    | infinite side =>
      change comparePasses (.infinite side :: (rest ++ left)) (.infinite side :: (rest ++ right)) = _
      rw [compare_infinite_suffix, ih]

/-- Equal scores are precisely mutual guarantees in the raw preorder. -/
theorem Value.tie_iff_le_both (left right : Value) :
    left.compare right = .eq ↔ left ≤ right ∧ right ≤ left := by
  change left.compare right = .eq ↔ (left.compare right).isLE ∧ (right.compare left).isLE
  rw [Std.OrientedCmp.eq_swap (cmp := Value.compare) (a := right) (b := left)]
  cases (left.compare right) <;> decide

/-- An infinite block and a one-pass-shifted presentation can be equivalent. -/
theorem shifted_wait_ties (side : Side) (tail : List PassConsumption) :
    comparePasses (.infinite side :: tail) (.once side :: .infinite side.opponent :: tail) = .eq := by
  rw [tick_cmp (.infinite side :: tail) (.once side :: .infinite side.opponent :: tail) rfl]
  exact Std.ReflCmp.compare_self (cmp := comparePasses)

/-- A finite pair *after* a completed block affects the old comparator; the new
    waiting rule's omission of extra full pairs is a transition convention. -/
theorem pair_after_closed_attack_block :
    comparePasses [.infinite .attack] [.infinite .attack, .once .attack, .once .defense] = .gt := by
  rw [compare_infinite_suffix]
  simp [comparePasses]; rfl

/-- Semantic equality identifies exactly the presentations tied by the comparator. -/
def scoreEquiv : Setoid Value where
  r a b := a.compare b = .eq
  iseqv := {
    refl := fun a => Std.ReflCmp.compare_self (cmp := Value.compare) (a := a)
    symm := Std.OrientedCmp.eq_symm (cmp := Value.compare)
    trans := Std.TransCmp.eq_trans (cmp := Value.compare)
  }

abbrev Score := Quotient scoreEquiv

/-- Project a model result to its score, retaining every distinction used for play. -/
def Value.score (v : Value) : Score := Quotient.mk scoreEquiv v

private def Score.compare (x y : Score) : Ordering :=
  Quotient.liftOn₂ x y Value.compare (fun _ _ _ _ hx hy =>
    (Std.TransCmp.congr_left (cmp := Value.compare) hx).trans
      (Std.TransCmp.congr_right (cmp := Value.compare) hy))

instance : LE Score where le x y := (Score.compare x y).isLE
instance : DecidableRel (α := Score) (· ≤ ·) := fun x y =>
  inferInstanceAs (Decidable ((Score.compare x y).isLE = true))

instance : Std.IsLinearOrder Score where
  le_refl x := Quotient.inductionOn x (fun a => Std.IsPreorder.le_refl a)
  le_trans x y z := Quotient.inductionOn₃ x y z fun a b c => Std.IsPreorder.le_trans a b c
  le_antisymm x y := Quotient.inductionOn₂ x y fun a b hab hba =>
    Quotient.sound ((Value.tie_iff_le_both a b).mpr ⟨hab, hba⟩)
  le_total x y := Quotient.inductionOn₂ x y fun a b => Std.IsLinearPreorder.le_total a b

theorem Value.score_eq_iff (a b : Value) :
    a.score = b.score ↔ a.compare b = .eq := by
  change Quotient.mk scoreEquiv a = Quotient.mk scoreEquiv b ↔ scoreEquiv.r a b
  exact ⟨Quotient.exact, Quotient.sound⟩

theorem Value.score_le_iff (a b : Value) : a.score ≤ b.score ↔ a ≤ b := Iff.rfl

end Golver.GameModel.InfinitePass
