import Std

/-! A monotone operator on subsets of a finite vertex set reaches its least
and greatest fixed points after at most one strict change per vertex. -/
namespace Golver.OmegaFix

abbrev Region (n : Nat) := Fin n → Bool

def Sub (a b : Region n) := ∀ x, a x = true → b x = true

def Mono (f : Region n → Region n) := ∀ ⦃a b⦄, Sub a b → Sub (f a) (f b)

def bot : Region n := fun _ => false
def top : Region n := fun _ => true

def iterate (f : Region n → Region n) (a : Region n) : Nat → Region n
  | 0 => a
  | k+1 => f (iterate f a k)

/-- Compiled iteration materializes each finite region once. Without this a
function-valued layer would re-evaluate its entire predecessor on every lookup. -/
private def iterateTable (f : Region n → Region n) (a : Region n) : Nat → Region n
  | 0 => a
  | k+1 =>
    let layer := Vector.ofFn (f (iterateTable f a k))
    fun v => layer.get v

@[csimp] private theorem iterate_eq_table : @iterate = @iterateTable := by
  funext n f a k
  induction k with
  | zero => rfl
  | succ k ih =>
    funext i
    simp [iterate, iterateTable, ih, Vector.get]
    rfl

def lfp (f : Region n → Region n) : Region n := iterate f bot n
def gfp (f : Region n → Region n) : Region n := iterate f top n

theorem sub_refl (a : Region n) : Sub a a := fun _ h => h

theorem sub_trans {a b c : Region n} (ab : Sub a b) (bc : Sub b c) : Sub a c :=
  fun x h => bc x (ab x h)

theorem sub_antisymm {a b : Region n} (ab : Sub a b) (ba : Sub b a) : a = b := by
  funext x
  have h := ab x
  have j := ba x
  cases ha : a x <;> cases hb : b x <;> simp_all

theorem bot_sub (a : Region n) : Sub bot a := fun _ h => by contradiction
theorem sub_top (a : Region n) : Sub a top := fun _ _ => rfl

theorem iterate_mono {f : Region n → Region n} (h : Mono f) {a b : Region n}
    (ab : Sub a b) (k : Nat) : Sub (iterate f a k) (iterate f b k) := by
  induction k with
  | zero => exact ab
  | succ k ih => exact h ih

theorem up_step {f : Region n → Region n} (h : Mono f) (k : Nat) :
    Sub (iterate f bot k) (iterate f bot (k+1)) := by
  induction k with
  | zero => exact bot_sub _
  | succ k ih => exact h ih

theorem down_step {f : Region n → Region n} (h : Mono f) (k : Nat) :
    Sub (iterate f top (k+1)) (iterate f top k) := by
  induction k with
  | zero => exact sub_top _
  | succ k ih => exact h ih

theorem up_nest {f : Region n → Region n} (h : Mono f) {i j : Nat} (ij : i ≤ j) :
    Sub (iterate f bot i) (iterate f bot j) := by
  induction ij with
  | refl => exact sub_refl _
  | step ij ih => exact sub_trans ih (up_step h _)

theorem down_nest {f : Region n → Region n} (h : Mono f) {i j : Nat} (ij : i ≤ j) :
    Sub (iterate f top j) (iterate f top i) := by
  induction ij with
  | refl => exact sub_refl _
  | step ij ih => exact sub_trans (down_step h _) ih

private def size (a : Region n) := ((List.finRange n).filter a).length

private theorem size_le (a : Region n) : size a ≤ n := by
  simpa [size] using List.length_filter_le a (List.finRange n)

private theorem size_lt {a b : Region n} (ab : Sub a b) (ne : a ≠ b) : size a < size b := by
  have eq : ((List.finRange n).filter b).filter a = (List.finRange n).filter a := by
    rw [List.filter_filter]
    congr 1
    funext x
    cases h : a x
    · rfl
    · simp [ab x h]
  unfold size
  rw [←eq]
  apply List.length_filter_lt_length_iff_exists.mpr
  apply Classical.byContradiction
  intro neg
  apply ne
  apply sub_antisymm ab
  intro x hx
  cases ha : a x with
  | true => rfl
  | false => exact False.elim (neg ⟨x, by simp [hx], by simp [ha]⟩)

private theorem fixed_later {f : Region n → Region n} {a : Region n} {i j : Nat}
    (h : iterate f a (i+1) = iterate f a i) (ij : i ≤ j) :
    iterate f a (j+1) = iterate f a j := by
  induction ij with
  | refl => exact h
  | step _ ih => exact congrArg f ih

theorem lfp_fixed {f : Region n → Region n} (h : Mono f) : f (lfp f) = lfp f := by
  change iterate f bot (n+1) = iterate f bot n
  apply Classical.byContradiction
  intro ne
  have count (k : Nat) (bound : k ≤ n+1) : k ≤ size (iterate f bot k) := by
    induction k with
    | zero => omega
    | succ k ih =>
      have strict := size_lt (up_step h k) (fun e => ne (fixed_later e.symm (by omega)))
      have prior := ih (by omega)
      omega
  have := count (n+1) (Nat.le_refl _)
  have := size_le (iterate f bot (n+1))
  omega

theorem gfp_fixed {f : Region n → Region n} (h : Mono f) : f (gfp f) = gfp f := by
  change iterate f top (n+1) = iterate f top n
  apply Classical.byContradiction
  intro ne
  have count (k : Nat) (bound : k ≤ n+1) : k + size (iterate f top k) ≤ n := by
    induction k with
    | zero => simpa using size_le (iterate f top 0)
    | succ k ih =>
      have strict := size_lt (down_step h k) (fun e => ne (fixed_later e (by omega)))
      have prior := ih (by omega)
      omega
  have := count (n+1) (Nat.le_refl _)
  omega

theorem lfp_least {f : Region n → Region n} (h : Mono f) {a : Region n} (hf : Sub (f a) a) :
    Sub (lfp f) a := by
  suffices ∀ k, Sub (iterate f bot k) a from this n
  intro k
  induction k with
  | zero => exact bot_sub _
  | succ k ih => exact sub_trans (h ih) hf

theorem gfp_greatest {f : Region n → Region n} (h : Mono f) {a : Region n} (hf : Sub a (f a)) :
    Sub a (gfp f) := by
  suffices ∀ k, Sub a (iterate f top k) from this n
  intro k
  induction k with
  | zero => exact sub_top _
  | succ k ih => exact sub_trans hf (h ih)

/-- Earliest index up to and including the supplied bound that passes the
test, or the bound itself if no index passes. -/
def firstHit (p : Nat → Bool) : Nat → Nat
  | 0 => 0
  | k+1 =>
    let j := firstHit p k
    if p j then j else k+1

theorem firstHit_le (p : Nat → Bool) (n : Nat) : firstHit p n ≤ n := by
  induction n with
  | zero => exact Nat.le_refl 0
  | succ k ih => simp only [firstHit]; split <;> omega

private theorem firstHit_of_mem {p : Nat → Bool} {n j : Nat} (bound : j ≤ n)
    (hit : p j = true) : p (firstHit p n) = true ∧ firstHit p n ≤ j := by
  induction n with
  | zero =>
    have : j = 0 := by omega
    subst j
    exact ⟨hit, Nat.le_refl _⟩
  | succ k ih =>
    simp only [firstHit]
    split
    next yes =>
      refine ⟨yes, ?_⟩
      by_cases before : j ≤ k
      · exact (ih before).2
      · have := firstHit_le p k; omega
    next no =>
      have : j = k+1 := by
        apply Classical.byContradiction
        intro h
        exact no (ih (by omega)).1
      subst j
      exact ⟨hit, Nat.le_refl _⟩

theorem firstHit_mem {p : Nat → Bool} {n : Nat} (h : p n = true) :
    p (firstHit p n) = true := (firstHit_of_mem (Nat.le_refl n) h).1

theorem firstHit_le_of_mem {p : Nat → Bool} {n j : Nat} (bound : j ≤ n) (hit : p j = true) :
    firstHit p n ≤ j := (firstHit_of_mem bound hit).2

/-- The least successful iteration is available also for arbitrary propositions. -/
theorem least_level {p : Nat → Prop} (h : ∃ k, p k) : ∃ k, p k ∧ ∀ j, p j → k ≤ j := by
  obtain ⟨k, hk⟩ := h
  induction k using Nat.strongRecOn with
  | ind n ih =>
    by_cases prior : ∃ j, j < n ∧ p j
    · obtain ⟨j, lt, yes⟩ := prior
      exact ih j lt yes
    · exact ⟨n, hk, fun j yes => Nat.le_of_not_gt (fun lt => prior ⟨j, lt, yes⟩)⟩

theorem lfp_fun_mono {f g : Region n → Region n} (mf : Mono f) (mg : Mono g)
    (fg : ∀ s, Sub (f s) (g s)) : Sub (lfp f) (lfp g) := by
  apply lfp_least mf
  have bound := fg (lfp g)
  rwa [lfp_fixed mg] at bound

theorem gfp_fun_mono {f g : Region n → Region n} (mf : Mono f) (mg : Mono g)
    (fg : ∀ s, Sub (f s) (g s)) : Sub (gfp f) (gfp g) := by
  apply gfp_greatest mg
  have bound := fg (gfp f)
  rwa [gfp_fixed mf] at bound

end Golver.OmegaFix
