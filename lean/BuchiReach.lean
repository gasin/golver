import GameModel
import OmegaFix

/-! Reachability, safety and recurring targets on a finitely branching arena
with an arbitrary, possibly infinite space of full histories. -/
namespace Golver.GameModel.BuchiReach



structure Arena (X : Type u) where
  owner : X → Side
  next : X → List X
  live : ∀ x, next x ≠ []

structure Policy (g : Arena X) where
  pick : Nat → X → X
  legal : ∀ i x, pick i x ∈ g.next x

def Follows (g : Arena X) (s : Side) (p : Policy g) (run : Nat → X) : Prop :=
  ∀ i, run (i+1) ∈ g.next (run i) ∧ (g.owner (run i) = s → run (i+1) = p.pick i (run i))

def Force (g : Arena X) (s : Side) (x : X) (P : X → Prop) : Prop :=
  if g.owner x = s then ∃ y ∈ g.next x, P y else ∀ y ∈ g.next x, P y

private theorem mono_force {g : Arena X} {s x} {P Q : X → Prop}
    (h : ∀ y, P y → Q y) (f : Force g s x P) : Force g s x Q := by
  unfold Force at *
  by_cases own : g.owner x = s <;> simp only [own,↓reduceIte] at f ⊢
  · obtain ⟨y,hy,good⟩ := f; exact ⟨y,hy,h _ good⟩
  · exact fun y hy => h y (f y hy)

/-- Explicit bounded witness to eventual arrival at a target. -/
def Within (g : Arena X) (s : Side) (T : X → Prop) : Nat → X → Prop
  | 0, x => T x
  | k+1, x => T x ∨ Force g s x (Within g s T k)

private theorem grow (g : Arena X) (s : Side) (T : X → Prop) {n m : Nat} (le : n ≤ m) :
    ∀ x, Within g s T n x → Within g s T m x := by
  have step (k : Nat) : ∀ x, Within g s T k x → Within g s T (k+1) x := by
    induction k with
    | zero => exact fun x hx => Or.inl hx
    | succ k ih =>
      rintro x (hx | f)
      · exact Or.inl hx
      · exact Or.inr (mono_force ih f)
  induction le with
  | refl => exact fun _ h => h
  | step _ ih => exact fun x h => step _ x (ih x h)

private theorem uniform (g : Arena X) (s : Side) (T : X → Prop) (xs : List X)
    (h : ∀ x ∈ xs, ∃ k, Within g s T k x) : ∃ k, ∀ x ∈ xs, Within g s T k x := by
  induction xs with
  | nil => exact ⟨0, by simp⟩
  | cons x xs ih =>
    obtain ⟨i,hi⟩ := h x (by simp)
    obtain ⟨j,hj⟩ := ih (fun y hy => h y (List.mem_cons_of_mem x hy))
    refine ⟨max i j, fun y hy => ?_⟩
    rcases List.mem_cons.mp hy with rfl | member
    · exact grow g s T (Nat.le_max_left _ _) _ hi
    · exact grow g s T (Nat.le_max_right _ _) _ (hj _ member)

/-- A forced local step is chosen uniformly on all positions and times. -/
theorem policy_step (g : Arena X) (s : Side) (pre : Nat → X → Prop)
    (post : Nat → X → X → Prop)
    (h : ∀ i x, pre i x → Force g s x (post i x)) :
    ∃ p : Policy g, ∀ run, Follows g s p run → ∀ i, pre i (run i) → post i (run i) (run (i+1)) := by
  classical
  have choose (i : Nat) (x : X) : ∃ y ∈ g.next x, pre i x → g.owner x = s → post i x y := by
    by_cases H : pre i x ∧ g.owner x = s
    · obtain ⟨y,hy,good⟩ : ∃ y ∈ g.next x, post i x y := by simpa [Force,H.2] using h i x H.1
      exact ⟨y,hy,fun _ _ => good⟩
    · obtain ⟨y,hy⟩ := List.exists_mem_of_ne_nil _ (g.live x)
      exact ⟨y,hy,fun f own => (H ⟨f,own⟩).elim⟩
  let p : Policy g := ⟨fun i x => (choose i x).choose, fun i x => (choose i x).choose_spec.1⟩
  refine ⟨p, fun run ok i f => ?_⟩
  by_cases own : g.owner (run i) = s
  · rw [(ok i).2 own]
    exact (choose i _).choose_spec.2 f own
  · exact (by simpa [Force,own] using h i _ f : ∀ y ∈ g.next (run i), post i (run i) y) _ (ok i).1

theorem policy (g : Arena X) (s : Side) (pre : Nat → X → Prop)
    (post : Nat → X → Prop)
    (h : ∀ i x, pre i x → Force g s x (post i)) :
    ∃ p : Policy g, ∀ run, Follows g s p run → ∀ i, pre i (run i) → post i (run (i+1)) :=
  policy_step g s pre (fun i _ => post i) h

theorem reach_within (g : Arena X) (s : Side) (T : X → Prop) (x : X)
    {k : Nat} (w : Within g s T k x) :
    ∃ p : Policy g, ∀ run, run 0 = x → Follows g s p run → ∃ i ≤ k, T (run i) := by
  let from_ := fun (i : Nat) (y : X) => i < k ∧ Within g s T (k-i) y ∧ ¬T y
  let post := fun (i : Nat) (y : X) => Within g s T (k-(i+1)) y
  have force_ (i y) (f : from_ i y) : Force g s y (post i) := by
    have e : k-i = (k-(i+1))+1 := by have := f.1; omega
    have wit := f.2.1
    rw [e] at wit
    exact wit.resolve_left f.2.2
  obtain ⟨p,hp⟩ := policy g s from_ post force_
  refine ⟨p, fun run at0 ok => ?_⟩
  apply Classical.byContradiction
  intro miss
  have never (i : Nat) (le : i ≤ k) : ¬T (run i) := fun t => miss ⟨i,le,t⟩
  have trace (i : Nat) : i ≤ k → Within g s T (k-i) (run i) := by
    induction i with
    | zero => simpa [at0] using fun (_ : 0 ≤ k) => w
    | succ i ih => intro le; exact hp run ok i ⟨le,ih (by omega),never i (by omega)⟩
  exact never k (by omega) (by simpa [Within] using trace k (Nat.le_refl k))

theorem outside_force (g : Arena X) (s : Side) (T : X → Prop) (y : X)
    (hy : ¬∃ k, Within g s T k y) : Force g s.opponent y (fun z => ¬∃ k, Within g s T k z) := by
  classical
  by_cases own : g.owner y = s
  · have other : g.owner y ≠ s.opponent := by rw [own]; cases s <;> decide
    simp only [Force,other,↓reduceIte]
    rintro z member ⟨k,win⟩
    exact hy ⟨k+1, Or.inr (by simpa [Force,own] using (show ∃ w ∈ g.next y, Within g s T k w from ⟨z,member,win⟩))⟩
  · have other : g.owner y = s.opponent := by cases a : g.owner y <;> cases s <;> simp_all [Side.opponent]
    simp only [Force,other,↓reduceIte]
    apply Classical.byContradiction
    intro no
    have allwin : ∀ z ∈ g.next y, ∃ k, Within g s T k z := by
      intro z hz
      exact Classical.byContradiction (fun safez => no ⟨z,hz,safez⟩)
    obtain ⟨k,all⟩ := uniform g s T _ allwin
    exact hy ⟨k+1, Or.inr (by simpa [Force,own] using all)⟩

theorem avoid_forever (g : Arena X) (s : Side) (T : X → Prop) (x : X)
    (outside : ¬∃ k, Within g s T k x) :
    ∃ p : Policy g, ∀ run, run 0 = x → Follows g s.opponent p run → ∀ i, ¬T (run i) := by
  classical
  let safe := fun x => ¬∃ k, Within g s T k x
  obtain ⟨p,hp⟩ := policy g s.opponent (fun _ => safe) (fun _ => safe) (fun _ => outside_force g s T)
  refine ⟨p, fun run at0 ok => ?_⟩
  have inv (i : Nat) : safe (run i) := by
    induction i with
    | zero => rw [at0]; exact outside
    | succ i ih => exact hp run ok i ih
  exact fun i good => inv i ⟨0,good⟩

theorem not_force (g : Arena X) (s : Side) (x : X) (P : X → Prop) :
    ¬ Force g s x P ↔ Force g s.opponent x (fun y => ¬ P y) := by
  classical
  cases h : g.owner x <;> cases s <;> simp [Force,h,Side.opponent]

def Reach (g : Arena X) (T : X → Prop) (x : X) := ∃ k, Within g .defense T k x
def Stage (g : Arena X) (T W : X → Prop) (x : X) := T x ∧ Force g .defense x W
def Often (T : X → Prop) (run : Nat → X) := ∀ k, ∃ j, k ≤ j ∧ T (run j)

/-- Repeated attraction to a target with a forced successor back in W.
No global bound on the number of steps between target visits is needed. -/
theorem repeat_reach (g : Arena X) (T W : X → Prop)
    (can : ∀ x, W x → Reach g (Stage g T W) x) {x} (w : W x) :
    ∃ p : Policy g, ∀ run, run 0 = x → Follows g .defense p run → Often T run := by
  classical
  let goal := Stage g T W
  let zone := Reach g goal
  have least (y) (h : zone y) := OmegaFix.least_level h
  let rank := fun y => if h : zone y then (least y h).choose else 0
  have spec (y) (h : zone y) : Within g .defense goal (rank y) y ∧
      ∀ j, Within g .defense goal j y → rank y ≤ j := by
    simpa only [rank,dite_eq_left h] using (least y h).choose_spec
  let post := fun y z => zone z ∧ (¬goal y → rank z < rank y)
  have forceStep (y) (inZ : zone y) : Force g .defense y (post y) := by
    by_cases hit : goal y
    · exact mono_force (fun z wz => ⟨can z wz, fun no => (no hit).elim⟩) hit.2
    · have atRank := (spec y inZ).1
      cases r : rank y with
      | zero => rw [r] at atRank; exact (hit atRank).elim
      | succ k =>
        rw [r] at atRank
        apply mono_force _ (atRank.resolve_left hit)
        intro z hz
        have rz : zone z := ⟨k,hz⟩
        exact ⟨rz,fun _ => by have := (spec z rz).2 k hz; omega⟩
  obtain ⟨p,hp⟩ := policy_step g .defense (fun _ => zone) (fun _ => post) (fun _ => forceStep)
  refine ⟨p, fun run start ok k => ?_⟩
  have inZ (i : Nat) : zone (run i) := by
    induction i with
    | zero => rw [start]; exact can _ w
    | succ i ih => exact (hp run ok i ih).1
  apply Classical.byContradiction
  intro never
  have drop (i : Nat) (ki : k ≤ i) : rank (run (i+1)) < rank (run i) :=
    (hp run ok i (inZ i)).2 (fun hit => never ⟨i,ki,hit.1⟩)
  have decreasing (n : Nat) : rank (run (k+n)) + n ≤ rank (run k) := by
    induction n with
    | zero => simp
    | succ n ih =>
      have := drop (k+n) (Nat.le_add_right ..)
      change rank (run ((k+n)+1)) + (n+1) ≤ rank (run k)
      omega
  have := decreasing (rank (run k) + 1)
  omega

end Golver.GameModel.BuchiReach
