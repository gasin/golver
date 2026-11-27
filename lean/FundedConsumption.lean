import FundedArena

/-! Finite observation of the complete chronological word of paid events.
The joint word retains both per-resource orders without preferring either
interleaving. Its enumeration is a proof of finite representability. -/
namespace Golver.GameModel.FundedConsumption

open ResourceBudget PlayableMoves

inductive Event where
  | pass (turn : Side)
  | threat (turn : Side)
  deriving Repr, DecidableEq

/-- Only an actual payment emits an event. The pre-move stock is available
to the funded monitor even when the successor is a terminal. -/
def event (b : Stock) (turn : Side) (action : Action n) : Option Event :=
  match action, turn with
  | .ordinary _, _ => none
  | .pass, .attack => if b.attackPass = 0 then none else some (.pass .attack)
  | .pass, .defense => if b.defensePass = 0 then none else some (.pass .defense)
  | .withThreat _, .attack => if b.attackThreat = 0 then none else some (.threat .attack)
  | .withThreat _, .defense => if b.defenseThreat = 0 then none else some (.threat .defense)

private theorem event_accounting {b r : Stock} {s : Side} {a : Action n}
    (h : b.charge s a = some r) : (event b s a).toList.length + r.total = b.total := by
  cases a <;> cases s <;> simp only [Stock.charge] at h
  all_goals (try split at h) <;> cases h <;> simp_all [event, Stock.total]
  all_goals (try split) <;> (try simp_all) <;> omega

private def alphabet : List Event := [.pass .defense, .pass .attack, .threat .defense, .threat .attack]

private theorem mem_alphabet (e : Event) : e ∈ alphabet := by
  cases e with
  | pass s | threat s => cases s <;> decide

def words : Nat → List (List Event)
  | 0 => [[]]
  | k+1 => [] :: alphabet.flatMap fun e => (words k).map (e :: ·)

theorem mem_words (w : List Event) (k : Nat) : w ∈ words k ↔ w.length ≤ k := by
  induction k generalizing w with
  | zero => cases w <;> simp [words]
  | succ k ih =>
    cases w with
    | nil => simp [words]
    | cons e w =>
      simp only [words, List.mem_cons, List.cons_ne_nil, List.mem_flatMap, List.mem_map,
        false_or, List.cons.injEq, List.length_cons, Nat.add_le_add_iff_right]
      constructor
      · rintro ⟨_, _, _, hw, rfl, rfl⟩
        exact (ih _).1 hw
      · intro hw
        exact ⟨e, mem_alphabet e, w, (ih _).2 hw, rfl, rfl⟩

abbrev Memory (cap : Stock) := Fin (words cap.total).length

def decode (cap : Stock) (mem : Memory cap) : List Event := (words cap.total)[mem]

def encode (cap : Stock) (w : List Event) (h : w.length ≤ cap.total) : Memory cap :=
  ⟨_, List.idxOf_lt_length_iff.mpr ((mem_words ..).2 h)⟩

@[simp] theorem round_trip (cap : Stock) (w : List Event) (h : w.length ≤ cap.total) :
    decode cap (encode cap w h) = w := List.getElem_idxOf ..

def initial (cap : Stock) : Memory cap := encode cap [] (Nat.zero_le _)

def monitor (cap : Stock) : FundedArena.Monitor B n (words cap.total).length :=
  fun mem b c a =>
    match event b c.turn a with
    | none => mem
    | some e =>
      let w := decode cap mem ++ [e]
      if bound : w.length ≤ cap.total then encode cap w bound else mem

/-- The actual paid word for the first t live moves from the observation root. -/
def history (cores : Nat → Core B n) (actions : Nat → Action n) (balance : Nat → Stock) :
    Nat → List Event
  | 0 => []
  | t+1 => history cores actions balance t ++ (event (balance t) (cores t).turn (actions t)).toList

def memoryAt (cap : Stock) (cores : Nat → Core B n) (actions : Nat → Action n)
    (balance : Nat → Stock) : Nat → Memory cap
  | 0 => initial cap
  | t+1 => monitor cap (memoryAt cap cores actions balance t) (balance t) (cores t) (actions t)

/-- At every funded prefix, decoding the finite memory recovers exactly the
full paid word and the recorded length accounts for the decrease in stock. -/
theorem history_exact (cap : Stock) (cores : Nat → Core B n) (actions : Nat → Action n)
    (balance : Nat → Stock) (root : balance 0 = cap) (t : Nat)
    (funded : ∀ i < t, (balance i).charge (cores i).turn (actions i) = some (balance (i+1))) :
    decode cap (memoryAt cap cores actions balance t) = history cores actions balance t ∧
    (history cores actions balance t).length + (balance t).total = cap.total := by
  induction t with
  | zero => simp [memoryAt, history, initial, root]
  | succ t ih =>
    obtain ⟨saved, previous⟩ := ih (fun i hi => funded i (by omega))
    have accounting := event_accounting (funded t (by omega))
    have len : (history cores actions balance (t+1)).length + (balance (t+1)).total =
        cap.total := by
      simp only [history, List.length_append]
      omega
    refine ⟨?_, len⟩
    have bound : (history cores actions balance (t+1)).length ≤ cap.total := by omega
    simp only [history] at bound ⊢
    cases he : event (balance t) (cores t).turn (actions t) with
    | none => simpa [memoryAt, monitor, he] using saved
    | some e =>
      simp [he] at bound
      simp [memoryAt, monitor, he, saved, bound]

/-- Project the finite memory to the two chronological consumption orders
used by the existing ko tie-break. -/
def orders (word : List Event) : TieBreak :=
  ⟨word.filterMap (fun | .pass s => some s | .threat _ => none),
   word.filterMap (fun | .threat s => some s | .pass _ => none)⟩

end Golver.GameModel.FundedConsumption
