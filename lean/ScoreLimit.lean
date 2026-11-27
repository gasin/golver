import WaitOrder

/-! Extend the ordinary Ko order by the thresholds a play satisfies. The two
tests at each score distinguish attaining it, approaching from below, and
approaching from above. Every finite score embeds with its original order. -/
namespace Golver.GameModel.ScoreLimit

open InfinitePass (Score)

structure Test where
  score : Score
  strict : Bool

def Test.passes (t : Test) (v : Score) : Prop :=
  if t.strict then ¬v ≤ t.score else t.score ≤ v

theorem Test.upward (t : Test) {x y : Score} (xy : x ≤ y) :
    t.passes x → t.passes y := by
  unfold Test.passes
  split
  · exact fun no h => no (Std.le_trans xy h)
  · exact fun h => Std.le_trans h xy

def Easier (l h : Test) : Prop := ∀ v, h.passes v → l.passes v

theorem easier_total (a b : Test) : Easier a b ∨ Easier b a := by
  classical
  by_cases h : Easier a b
  · exact Or.inl h
  right
  obtain ⟨w, bad⟩ := Classical.not_forall.mp h
  obtain ⟨bw, aw⟩ := Classical.not_imp.mp bad
  intro v av
  rcases Std.le_total (a := w) (b := v) with wv | vw
  · exact b.upward wv bw
  · exact (aw (a.upward vw av)).elim

structure Rank where
  meets : Test → Prop
  down : ∀ a b, Easier a b → meets b → meets a

instance : LE Rank where le x y := ∀ t, x.meets t → y.meets t

@[ext] theorem Rank.ext {x y : Rank} (h : ∀ t, x.meets t ↔ y.meets t) : x = y := by
  cases x; cases y
  congr 1
  exact funext (fun t => propext (h t))

instance : Std.IsLinearOrder Rank where
  le_refl _ _ h := h
  le_trans _ _ _ ab bc t h := bc t (ab t h)
  le_antisymm _ _ xy yx := Rank.ext (fun t => ⟨xy t, yx t⟩)
  le_total x y := by
    classical
    by_cases le : x ≤ y
    · exact Or.inl le
    obtain ⟨u, missed⟩ := Classical.not_forall.mp le
    obtain ⟨xu, yu⟩ := Classical.not_imp.mp missed
    right
    intro t yt
    rcases easier_total t u with smaller | larger
    · exact x.down t u smaller xu
    · exact (yu (y.down u t larger yt)).elim

def point (s : Score) : Rank := ⟨fun t => t.passes s, fun _ _ easy yes => easy _ yes⟩

theorem point_le_iff (x y : Score) : point x ≤ point y ↔ x ≤ y :=
  ⟨fun h => h ⟨x,false⟩ (show x ≤ x from Std.le_refl _), fun h t => t.upward h⟩

def Often (p : Nat → Prop) : Prop := ∀ k, ∃ j, k ≤ j ∧ p j
def Eventually (p : Nat → Prop) : Prop := ∃ k, ∀ j, k ≤ j → p j

theorem eventual_often {p : Nat → Prop} : Eventually p → Often p := by
  rintro ⟨k,h⟩ n
  exact ⟨max n k, Nat.le_max_left .., h _ (Nat.le_max_right ..)⟩

/-- A claim stronger than the baseline must persist. A claim already met
at baseline survives if the play restores it arbitrarily late. -/
def Accepts (base : Score) (u : Nat → Score) (t : Test) : Prop := by
  classical
  exact if t.passes base then Often (fun i => t.passes (u i))
    else Eventually (fun i => t.passes (u i))

theorem accepts_down (base : Score) (u : Nat → Score) (a b : Test) (easy : Easier a b) :
    Accepts base u b → Accepts base u a := by
  classical
  simp only [Accepts]
  by_cases hb : b.passes base
  · rw [ite_eq_left hb, ite_eq_left (easy _ hb)]
    rintro h n
    obtain ⟨j,hj,yes⟩ := h n
    exact ⟨j,hj,easy _ yes⟩
  · rw [ite_eq_right hb]
    rintro ⟨k,hk⟩
    have stable : Eventually (fun i => a.passes (u i)) :=
      ⟨k,fun j hj => easy _ (hk j hj)⟩
    split
    · exact eventual_often stable
    · exact stable

def play (base : Score) (u : Nat → Score) : Rank :=
  ⟨Accepts base u, accepts_down base u⟩

/-- A finite observation prefix does not change the limit. Physical history
is still available to the observer when producing all later observations. -/
theorem eventual_congr (base : Score) {u v : Nat → Score}
    (same : Eventually (fun i => u i = v i)) : play base u = play base v := by
  classical
  obtain ⟨k,h⟩ := same
  have transfer (a b : Nat → Score) (eq : ∀ i, k ≤ i → a i = b i) (t : Test) :
      Accepts base a t → Accepts base b t := by
    simp only [Accepts]
    split
    · intro often j
      obtain ⟨i,late,hit⟩ := often (max k j)
      refine ⟨i,by omega,?_⟩
      change t.passes (b i)
      rwa [← eq i (by omega)]
    · rintro ⟨j,ev⟩
      exact ⟨max k j, fun i late => by change t.passes (b i); rw [← eq i (by omega)]; exact ev i (by omega)⟩
  exact Rank.ext (fun t => ⟨transfer u v h t, transfer v u (fun i hi => (h i hi).symm) t⟩)

theorem stable (base : Score) (u : Nat → Score) (s : Score)
    (constant : Eventually (fun i => u i = s)) : play base u = point s := by
  classical
  obtain ⟨k,h⟩ := constant
  apply Rank.ext
  intro t
  have make (yes : t.passes s) : Eventually (fun i => t.passes (u i)) :=
    ⟨k, fun i hi => by simpa only [h i hi] using yes⟩
  have recover (often : Often (fun i => t.passes (u i))) : t.passes s := by
    obtain ⟨i,hi,yes⟩ := often k
    rwa [h i hi] at yes
  change (if t.passes base then _ else _) ↔ t.passes s
  split
  · exact ⟨recover, fun yes => eventual_often (make yes)⟩
  · exact ⟨fun ev => recover (eventual_often ev), make⟩

theorem play_mono (base : Score) {u v : Nat → Score} (le : ∀ i, u i ≤ v i) :
    play base u ≤ play base v := by
  classical
  intro t
  change (if t.passes base then _ else _) → (if t.passes base then _ else _)
  split
  · intro often k
    obtain ⟨j,late,h⟩ := often k
    exact ⟨j,late,t.upward (le j) h⟩
  · rintro ⟨k,h⟩
    exact ⟨k,fun j late => t.upward (le j) (h j late)⟩

theorem play_bounds (base : Score) (u : Nat → Score) :
    point InfinitePass.Value.dead.score ≤ play base u ∧ play base u ≤ point InfinitePass.Value.alive.score := by
  have bounds (s : Score) : InfinitePass.Value.dead.score ≤ s ∧ s ≤ InfinitePass.Value.alive.score := by
    induction s using Quotient.inductionOn with
    | _ v => cases v <;> exact ⟨rfl,rfl⟩
  have const (s : Score) : play base (fun _ => s) = point s :=
    stable base _ s ⟨0,fun _ _ => rfl⟩
  exact ⟨const _ ▸ play_mono base (fun i => (bounds (u i)).1),
         const _ ▸ play_mono base (fun i => (bounds (u i)).2)⟩

/-- A steadily improving sequence meets exactly the union of the tests of
its finite observations, including when no finite observation is greatest. -/
theorem increasing (base : Score) (u : Nat → Score) (mono : ∀ i j, i ≤ j → u i ≤ u j)
    (t : Test) : (play base u).meets t ↔ ∃ i, t.passes (u i) := by
  classical
  have make : (∃ i, t.passes (u i)) → Eventually (fun i => t.passes (u i)) := by
    rintro ⟨i,yes⟩
    exact ⟨i,fun j ij => t.upward (mono i j ij) yes⟩
  have recover : Often (fun i => t.passes (u i)) → ∃ i, t.passes (u i) := by
    rintro h
    obtain ⟨i,_,hi⟩ := h 0
    exact ⟨i,hi⟩
  change (if t.passes base then _ else _) ↔ _
  split
  · exact ⟨recover, fun h => eventual_often (make h)⟩
  · exact ⟨fun ev => recover (eventual_often ev), make⟩

theorem not_often_iff {p : Nat → Prop} : ¬ Often p ↔ Eventually (fun i => ¬p i) := by
  classical
  constructor
  · intro no
    obtain ⟨k,h⟩ := Classical.not_forall.mp no
    exact ⟨k,fun i hi yes => h ⟨i,hi,yes⟩⟩
  · rintro ⟨k,h⟩ often
    obtain ⟨i,hi,yes⟩ := often k
    exact h i hi yes


/-- Role reversal exchanges the weak and strict tests at the reflected score. -/
def Test.mirror (reverse : Score → Score) (t : Test) : Test :=
  ⟨reverse t.score, !t.strict⟩

theorem Test.mirror_passes (reverse : Score → Score)
    (order : ∀ x y, reverse x ≤ reverse y ↔ y ≤ x) (t : Test) (v : Score) :
    (t.mirror reverse).passes (reverse v) ↔ ¬ t.passes v := by
  classical
  cases t with
  | mk q strict => cases strict <;> simp [Test.mirror, Test.passes, order]

/-- The rule is symmetric whenever the baseline and every observation are
reflected together. This includes limits that approach a test from one side. -/
theorem mirror_accepts (reverse : Score → Score)
    (order : ∀ x y, reverse x ≤ reverse y ↔ y ≤ x)
    (base : Score) (u : Nat → Score) (t : Test) :
    Accepts (reverse base) (reverse ∘ u) (t.mirror reverse) ↔ ¬ Accepts base u t := by
  classical
  simp only [Accepts, Function.comp_apply, Test.mirror_passes reverse order]
  by_cases atBase : t.passes base
  · simp only [atBase, not_true, ite_false, ite_true]
    exact not_often_iff.symm
  · simp only [atBase, not_false_eq_true, ite_true, ite_false]
    have dual := not_often_iff (p := fun i => ¬t.passes (u i))
    simp only [Classical.not_not] at dual
    exact ⟨fun often ev => dual.mpr ev often, fun h => Classical.byContradiction (fun no => h (dual.mp no))⟩

/-- Visiting both sides of the baseline arbitrarily late gives the baseline's
exact rank. The observations may include intermediate values or be nonperiodic. -/
theorem oscillates (base : Score) (u : Nat → Score)
    (low : Often (fun i => u i ≤ base)) (high : Often (fun i => base ≤ u i)) :
    play base u = point base := by
  classical
  apply Rank.ext
  intro t
  change (if t.passes base then _ else _) ↔ t.passes base
  by_cases hit : t.passes base
  · rw [ite_eq_left hit]
    exact ⟨fun _ => hit, fun yes k => by
      obtain ⟨j,hj,above⟩ := high k
      exact ⟨j,hj,t.upward above yes⟩⟩
  · rw [ite_eq_right hit]
    refine ⟨?_,fun yes => (hit yes).elim⟩
    rintro ⟨k,all⟩
    obtain ⟨j,hj,below⟩ := low k
    exact t.upward below (all j hj)

end Golver.GameModel.ScoreLimit
