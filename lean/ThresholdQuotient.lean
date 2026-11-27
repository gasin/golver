import InfiniteBuchi
import OmegaGame

/-! A separate finite quotient may be certified for each threshold even when
the full scores admit no finite table. Both legal directions are required. -/
namespace Golver.GameModel.ThresholdQuotient

open Golver BuchiReach
variable {X : Type u}

structure Summary (g : Arena X) (seeker : Side) (target : X → Prop) (n : Nat) where
  arena : OmegaGame.Arena n
  label : Fin n → Bool
  key : X → Fin n
  owner : ∀ x, arena.defender (key x) = decide (g.owner x = seeker)
  observes : ∀ x, target x ↔ label (key x) = true
  forward : ∀ x y, y ∈ g.next x → key y ∈ arena.next (key x)
  back : ∀ x v, v ∈ arena.next (key x) → ∃ y ∈ g.next x, key y = v

def decideTarget {g : Arena X} {target : X → Prop} (q : Summary g seeker target n) (x : X) :=
  OmegaGame.solveBuchi q.arena q.label (q.key x)

/-- Lift either finite policy at any full history, even after arbitrary
previous moves. Every unrestricted opponent move projects to a legal reply. -/
private theorem lift_policy {g : Arena X} {target} (q : Summary g seeker target n)
    (s : Side) (p : OmegaGame.Policy q.arena) :
    ∃ policy : Policy g, ∀ run, Follows g s policy run →
      OmegaGame.Follows q.arena (decide (s = seeker)) p (q.key ∘ run) := by
  have choose (x : X) := q.back x _ (p.legal (q.key x))
  let policy : Policy g := ⟨fun _ x => (choose x).choose, fun _ x => (choose x).choose_spec.1⟩
  refine ⟨policy, fun run ok i => ⟨q.forward _ _ (ok i).1, fun turn => ?_⟩⟩
  have own : g.owner (run i) = s := by
    simp only [Function.comp_apply,q.owner] at turn
    cases h : g.owner (run i) <;> cases s <;> cases seeker <;> simp_all
  change q.key (run (i+1)) = p.move (q.key (run i))
  rw [(ok i).2 own]
  exact (choose _).choose_spec.2

/-- Whichever side the finite calculation chooses has a genuine policy on
the original arena against all replies. -/
theorem correct {g : Arena X} {target} (q : Summary g seeker target n) (x : X) :
    (if decideTarget q x then
       ∃ p : Policy g, ∀ run, run 0 = x → Follows g seeker p run → Often target run
     else
       ∃ p : Policy g, ∀ run, run 0 = x → Follows g seeker.opponent p run → InfiniteBuchi.EventuallyAvoids target run) := by
  cases win : decideTarget q x with
  | true =>
    simp only [↓reduceIte]
    obtain ⟨p,hp⟩ := OmegaGame.defender_guarantee q.arena q.label (q.key x) win
    obtain ⟨d,hd⟩ := lift_policy q seeker p
    refine ⟨d, fun run at0 obey k => ?_⟩
    obtain ⟨j,late,hit⟩ := hp _ (congrArg q.key at0) (by simpa using hd run obey) k
    exact ⟨j,late,(q.observes _).mpr hit⟩
  | false =>
    simp only [Bool.false_eq_true,↓reduceIte]
    obtain ⟨p,hp⟩ := OmegaGame.attacker_guarantee q.arena q.label (q.key x) win
    obtain ⟨a,ha⟩ := lift_policy q seeker.opponent p
    refine ⟨a, fun run at0 obey => ?_⟩
    have different : seeker.opponent ≠ seeker := by cases seeker <;> decide
    obtain ⟨k,never⟩ := hp _ (congrArg q.key at0) (by simpa [different] using ha run obey)
    exact ⟨k,fun j late hit => never j late ((q.observes _).mp hit)⟩

/-- Exactness against unrestricted private-memory policies on the original
history graph. No finite partition is required to work at another threshold. -/
theorem decideTarget_iff {g : Arena X} {target} (q : Summary g seeker target n) (x : X) :
    decideTarget q x = true ↔ InfiniteBuchi.Wins g seeker x (Often target) := by
  have cert := correct q x
  cases h : decideTarget q x with
  | true =>
    simp only [h, ↓reduceIte] at cert
    obtain ⟨p,hp⟩ := cert
    exact ⟨fun _ => ⟨InfiniteBuchi.liftPolicy p,fun run at0 ok =>
      hp run at0 (InfiniteBuchi.follows_lift p _ run ok)⟩,fun _ => rfl⟩
  | false =>
    simp only [h, Bool.false_eq_true, ↓reduceIte] at cert
    obtain ⟨a,ha⟩ := cert
    refine ⟨fun impossible => Bool.noConfusion impossible, ?_⟩
    intro win
    have loses : InfiniteBuchi.Wins g seeker.opponent x (InfiniteBuchi.EventuallyAvoids target) :=
      ⟨InfiniteBuchi.liftPolicy a,fun run at0 ok => ha run at0 (InfiniteBuchi.follows_lift a _ run ok)⟩
    exact ((InfiniteBuchi.refutes_for g seeker target x).mp loses win).elim

end Golver.GameModel.ThresholdQuotient
