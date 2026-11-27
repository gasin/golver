import BuchiReach

/-! Büchi determinacy on arbitrary finitely branching arenas, including
unbounded spaces of actual move histories. A controller may retain arbitrary
memory; after a subgame is entered it can run the policy for that subgame. -/
namespace Golver.GameModel.InfiniteBuchi

open BuchiReach

universe u
variable {X : Type u}

/-- The transition reads the actual response, including moves made by the
opponent. The initial memory is reset only when starting this policy. -/
structure Machine (g : Arena X) where
  Mem : Type u
  start : Mem
  pick : Mem → X → X
  legal : ∀ m x, pick m x ∈ g.next x
  update : Mem → X → X → Mem

def memory {g : Arena X} (p : Machine g) (run : Nat → X) : Nat → p.Mem
  | 0 => p.start
  | i+1 => p.update (memory p run i) (run i) (run (i+1))

/-- In particular a policy can remember every previous position (most
recent first) and make its choice from the full finite prefix. -/
def fromHistory (g : Arena X) (choose : List X → X → X)
    (legal : ∀ history x, choose history x ∈ g.next x) : Machine g where
  Mem := List X
  start := []
  pick := choose
  legal := legal
  update history x _ := x :: history

def past (run : Nat → X) : Nat → List X
  | 0 => []
  | i+1 => run i :: past run i

@[simp] theorem memory_fromHistory (g : Arena X) (choose : List X → X → X)
    (legal : ∀ h x, choose h x ∈ g.next x) (run : Nat → X) (i : Nat) :
    memory (fromHistory g choose legal) run i = past run i := by
  induction i with
  | zero => rfl
  | succ i ih => exact congrArg (run i :: ·) ih

def Obeys (g : Arena X) (s : Side) (p : Machine g) (run : Nat → X) : Prop :=
  ∀ i, run (i+1) ∈ g.next (run i) ∧
    (g.owner (run i) = s → run (i+1) = p.pick (memory p run i) (run i))

def Wins (g : Arena X) (s : Side) (x : X) (P : (Nat → X) → Prop) : Prop :=
  ∃ p : Machine g, ∀ run, run 0 = x → Obeys g s p run → P run

def EventuallyAvoids (T : X → Prop) (run : Nat → X) : Prop :=
  ∃ k, ∀ j, k ≤ j → ¬T (run j)

def liftPolicy {g : Arena X} (p : Policy g) : Machine g where
  Mem := ULift.{u} Nat
  start := ⟨0⟩
  pick m := p.pick m.down
  legal m := p.legal m.down
  update m _ _ := ⟨m.down+1⟩

theorem follows_lift {g : Arena X} (p : Policy g) (s : Side) (run : Nat → X)
    (ok : Obeys g s (liftPolicy p) run) : Follows g s p run := by
  have mem (i : Nat) : (memory (liftPolicy p) run i).down = i := by
    induction i with
    | zero => rfl
    | succ i ih => simpa only [memory,liftPolicy] using congrArg Nat.succ ih
  intro i
  refine ⟨(ok i).1,fun owner => ?_⟩
  have eq := (ok i).2 owner
  change run (i+1) = p.pick (memory (liftPolicy p) run i).down (run i) at eq
  rwa [mem] at eq

/-- Switch at the first successor in L; the active policy and its private
memory are kept forever after that. -/
private noncomputable def switcher {g : Arena X} (L : X → Prop)
    (base : (x : X) → {y // y ∈ g.next x}) (after : {x // L x} → Machine g) : Machine g := by
  classical
  exact {
    Mem := Option ((z : {x // L x}) × (after z).Mem)
    start := none
    pick := fun m x => match m with
      | none => (base x).1
      | some ⟨z,m'⟩ => (after z).pick m' x
    legal := by
      intro m x
      cases m with
      | none => exact (base x).2
      | some w => exact (after w.1).legal w.2 x
    update := fun m x y => match m with
      | none => if h : L y then some ⟨⟨y,h⟩, (after ⟨y,h⟩).start⟩ else none
      | some ⟨z,m'⟩ => some ⟨z,(after z).update m' x y⟩
    }

private theorem activated {g : Arena X} {L : X → Prop}
    (base : (x : X) → {y // y ∈ g.next x}) (after : {x // L x} → Machine g)
    (z : {x // L x}) (run : Nat → X) (j : Nat)
    (ok : Obeys g .attack (switcher L base after) run)
    (hit : memory (switcher L base after) run j = some ⟨z,(after z).start⟩) :
    Obeys g .attack (after z) (fun t => run (j+t)) := by
  have mem (t : Nat) : memory (switcher L base after) run (j+t) =
      some ⟨z,memory (after z) (fun i => run (j+i)) t⟩ := by
    induction t with
    | zero => exact hit
    | succ t ih =>
      change (switcher L base after).update (memory (switcher L base after) run (j+t))
        (run (j+t)) (run (j+t+1)) = _
      rw [ih]
      rfl
  intro t
  refine ⟨(ok (j+t)).1,fun own => ?_⟩
  have eq := (ok (j+t)).2 own
  rw [mem] at eq
  exact eq

private theorem chooseBase (g : Arena X) (post : X → X → Prop)
    (step : ∀ x, Force g .attack x (post x)) :
    ∃ base : (x : X) → {y // y ∈ g.next x},
      ∀ x y, y ∈ g.next x → (g.owner x = .attack → y = base x) → post x y := by
  classical
  have pick (x : X) : ∃ y ∈ g.next x, g.owner x = .attack → post x y := by
    by_cases own : g.owner x = .attack
    · obtain ⟨y,hy,yes⟩ : ∃ y ∈ g.next x, post x y := by simpa [Force,own] using step x
      exact ⟨y,hy,fun _ => yes⟩
    · obtain ⟨y,hy⟩ := List.exists_mem_of_ne_nil _ (g.live x)
      exact ⟨y,hy,fun h => (own h).elim⟩
  let base (x : X) : {y // y ∈ g.next x} := ⟨(pick x).choose,(pick x).choose_spec.1⟩
  refine ⟨base,fun x y legal respects => ?_⟩
  by_cases own : g.owner x = .attack
  · rw [respects own]
    exact (pick x).choose_spec.2 own
  · exact (by simpa [Force,own] using step x : ∀ z ∈ g.next x, post x z) y legal

private theorem force_mono' {g : Arena X} {s x} {P Q : X → Prop}
    (map : ∀ y, P y → Q y) (f : Force g s x P) : Force g s x Q := by
  unfold Force at *
  by_cases own : g.owner x = s <;> simp only [own,↓reduceIte] at f ⊢
  · obtain ⟨y,h,h'⟩ := f; exact ⟨y,h,map y h'⟩
  · exact fun y h => map y (f y h)

/-- Outside the defender's reach region for a fresh target with a nonlosing
successor, the attacker can choose a safe prefix then commit to the winning
continuation at the first losing successor. -/
theorem outside_loses (g : Arena X) (T : X → Prop) (x : X) :
    let L := fun z => Wins g .attack z (EventuallyAvoids T)
    ¬Reach g (Stage g T (fun z => ¬L z)) x → L x := by
  intro L
  classical
  let target := Stage g T (fun z => ¬L z)
  let safe := fun z => ¬Reach g target z
  intro outside
  let after (z : {y // L y}) : Machine g := z.property.choose
  let post := fun y z => safe y → if T y then L z else safe z
  have step (y) : Force g .attack y (post y) := by
    by_cases sy : safe y
    · by_cases hit : T y
      · have notPre : ¬Force g .defense y (fun z => ¬L z) :=
          fun pre => sy ⟨0,show target y from ⟨hit,pre⟩⟩
        have force := (not_force g .defense y (fun z => ¬L z)).mp notPre
        apply force_mono' (g := g) (s := .attack) (x := y) (P := fun z => ¬¬L z) _ force
        intro z good _
        simpa [hit] using Classical.byContradiction good
      · have force := outside_force g .defense target y sy
        exact force_mono' (fun z good _ => by rw [ite_eq_right hit]; exact good) force
    · have full : Force g .attack y (fun _ => True) := by
        simp only [Force]
        split <;> simp [List.exists_mem_of_ne_nil _ (g.live y)]
      exact force_mono' (fun _ _ h => (sy h).elim) full
  obtain ⟨base,uses⟩ := chooseBase g post step
  let p := switcher L base after
  refine ⟨p,fun run root ok => ?_⟩
  by_cases ever : ∃ j, (memory p run j).isSome
  · have least {P : Nat → Prop} (n : Nat) : P n → ∃ j, P j ∧ ∀ i, i < j → ¬P i := by
      induction n using Nat.strongRecOn with
      | ind n ih =>
        intro yes
        by_cases earlier : ∃ i, i < n ∧ P i
        · obtain ⟨i, lt, hi⟩ := earlier
          exact ih i lt hi
        · exact ⟨n, yes, fun i lt hi => earlier ⟨i,lt,hi⟩⟩
    obtain ⟨w,hw⟩ := ever
    obtain ⟨j,starts,first⟩ := least (P := fun i => (memory p run i).isSome) w hw
    cases hj : j with
    | zero => simp [hj,p,memory,switcher] at starts
    | succ i =>
      have before : memory p run i = none := by
        cases h : memory p run i with
        | none => rfl
        | some state =>
          have earlier : (memory p run i).isSome := by simp [h]
          exact (first i (by omega) earlier).elim
      have val : L (run (i+1)) := by
        apply Classical.byContradiction
        intro no
        rw [hj,memory,before] at starts
        simp [p,switcher,no] at starts
      let z : {y // L y} := ⟨run (i+1),val⟩
      have active : memory p run (i+1) = some ⟨z,(after z).start⟩ := by
        rw [memory,before]
        simp [p,switcher,val,z]
      have tail := activated base after z run (i+1) ok active
      obtain ⟨k,miss⟩ := z.property.choose_spec _ rfl tail
      exact ⟨i+1+k,fun t ht ht' => by
        have h := miss (t-(i+1)) (by omega)
        exact h (by simpa only [show i+1+(t-(i+1)) = t by omega] using ht')⟩
  · have empty (i : Nat) : memory p run i = none := by
      cases h : memory p run i with
      | none => rfl
      | some st => exact (ever ⟨i,by simp [h]⟩).elim
    have noLose (i : Nat) : ¬L (run (i+1)) := by
      intro yes
      have next := empty (i+1)
      rw [memory,empty i] at next
      simp [p,switcher,yes] at next
    have followBase (i : Nat) : post (run i) (run (i+1)) := by
      apply uses _ _ (ok i).1
      intro owner
      have hm := (ok i).2 owner
      rw [empty] at hm
      exact hm
    have stays (i : Nat) : safe (run i) := by
      induction i with
      | zero => simpa [root] using outside
      | succ i ih =>
        have h := followBase i ih
        by_cases t : T (run i)
        · exact (noLose i (by simpa [t] using h)).elim
        · simpa [t] using h
    exact ⟨0,fun i _ t => noLose i (by simpa [t] using followBase i (stays i))⟩

/-- Every start is determined for the objective of hitting T arbitrarily
late. There is no bound here on the number of states or on the length of play. -/
theorem determined (g : Arena X) (T : X → Prop) (x : X) :
    Wins g .defense x (Often T) ∨ Wins g .attack x (EventuallyAvoids T) := by
  classical
  let L := fun z => Wins g .attack z (EventuallyAvoids T)
  by_cases loss : L x
  · exact Or.inr loss
  · have reach (z) (safe : ¬L z) : Reach g (Stage g T (fun w => ¬L w)) z :=
      Classical.byContradiction (fun no => safe (outside_loses g T z no))
    obtain ⟨p,hp⟩ := repeat_reach g T (fun z => ¬L z) reach loss
    exact Or.inl ⟨liftPolicy p, fun run root ok => hp run root (follows_lift p _ run ok)⟩

private def matchState {g : Arena X} (d a : Machine g) (start : X) :
    Nat → X × d.Mem × a.Mem
  | 0 => (start,d.start,a.start)
  | i+1 =>
    let (x,ds,as_) := matchState d a start i
    let y := if g.owner x = .defense then d.pick ds x else a.pick as_ x
    (y,d.update ds x y,a.update as_ x y)

/-- Opposing controllers produce a legal common run. -/
theorem matched (g : Arena X) (d a : Machine g) (x : X) :
    ∃ run, run 0 = x ∧ Obeys g .defense d run ∧ Obeys g .attack a run := by
  let m := matchState d a x
  let run := fun i => (m i).1
  have dm (i : Nat) : memory d run i = (m i).2.1 := by
    induction i with
    | zero => rfl
    | succ i ih => rw [memory,ih]; rfl
  have am (i : Nat) : memory a run i = (m i).2.2 := by
    induction i with
    | zero => rfl
    | succ i ih => rw [memory,ih]; rfl
  have step (i) : run (i+1) = if g.owner (run i) = .defense then
      d.pick (m i).2.1 (run i) else a.pick (m i).2.2 (run i) := rfl
  have legal (i) : run (i+1) ∈ g.next (run i) := by
    rw [step]; split <;> first | apply d.legal | apply a.legal
  refine ⟨run,rfl,fun i => ⟨legal i,fun own => ?_⟩,fun i => ⟨legal i,fun own => ?_⟩⟩
  · simp only [step i,own,ite_true,dm]
  · simp [step i,own,am]

theorem refutes_iff (g : Arena X) (T : X → Prop) (x : X) :
    Wins g .attack x (EventuallyAvoids T) ↔ ¬Wins g .defense x (Often T) := by
  constructor
  · rintro ⟨a,ha⟩ ⟨d,hd⟩
    obtain ⟨run,root,ud,ua⟩ := matched g d a x
    obtain ⟨k,miss⟩ := ha run root ua
    obtain ⟨j,late,seen⟩ := hd run root ud k
    exact miss j late seen
  · intro notWin
    exact (determined g T x).resolve_left notWin

/-- Relabeling the players preserves moves and all memories. -/
private def swap (g : Arena X) : Arena X where
  owner x := (g.owner x).opponent
  next := g.next
  live := g.live

private def unswap {g : Arena X} (p : Machine (swap g)) : Machine g where
  Mem := p.Mem
  start := p.start
  pick := p.pick
  legal := p.legal
  update := p.update

private theorem unflip_win {g : Arena X} (s : Side) (x : X) (P : (Nat → X) → Prop)
    (win : Wins (swap g) s x P) : Wins g s.opponent x P := by
  obtain ⟨p,hp⟩ := win
  refine ⟨unswap p,fun run root ok => hp run root ?_⟩
  have mem (i : Nat) : memory (unswap p) run i = memory p run i := by
    induction i with
    | zero => rfl
    | succ i ih => change p.update (memory (unswap p) run i) _ _ = p.update (memory p run i) _ _; rw [ih]
  intro i
  refine ⟨(ok i).1,fun own => ?_⟩
  have whose : g.owner (run i) = s.opponent := by
    change (g.owner (run i)).opponent = s at own
    cases h : g.owner (run i) <;> cases s <;> simp_all [Side.opponent]
  have hm := (ok i).2 whose
  change run (i+1) = p.pick (memory (unswap p) run i) _ at hm
  rwa [mem] at hm

/-- Arbitrarily late targets can be assigned to either role. -/
theorem determined_for (g : Arena X) (s : Side) (T : X → Prop) (x : X) :
    Wins g s x (Often T) ∨ Wins g s.opponent x (EventuallyAvoids T) := by
  cases s with
  | defense => exact determined g T x
  | attack =>
    rcases determined (swap g) T x with h | h
    · exact Or.inl (unflip_win .defense x _ h)
    · exact Or.inr (unflip_win .attack x _ h)

theorem refutes_for (g : Arena X) (s : Side) (T : X → Prop) (x : X) :
    Wins g s.opponent x (EventuallyAvoids T) ↔ ¬Wins g s x (Often T) := by
  constructor
  · rintro ⟨a,ha⟩ ⟨d,hd⟩
    have both : ∃ run, run 0 = x ∧ Obeys g s d run ∧ Obeys g s.opponent a run := by
      cases s with
      | defense => exact matched g d a x
      | attack =>
        obtain ⟨run,start,oa,od⟩ := matched g a d x
        exact ⟨run,start,od,oa⟩
    obtain ⟨run,start,od,oa⟩ := both
    obtain ⟨k,miss⟩ := ha run start oa
    obtain ⟨j,late,seen⟩ := hd run start od k
    exact miss j late seen
  · exact fun no => (determined_for g s T x).resolve_left no

end Golver.GameModel.InfiniteBuchi
