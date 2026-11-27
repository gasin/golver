import WaitBoard
import WaitRevisit

/-! Parse actual chronological records into maximal contiguous clean pass runs.
A match checks the board, side, ko bans, resource balance and move. A pass
clearing a ban therefore stays outside the clean block. -/
namespace Golver.GameModel.PlayNormalization

open WaitHistory
variable {B : Type} {n : Nat} [DecidableEq B]
local notation "E" => HistoryEntry B n
local notation "P" => Piece B n

private local instance : DecidableEq (HistoryEntry B n) := fun ⟨c,r,m⟩ ⟨d,s,p⟩ =>
  decidable_of_iff (c = d ∧ r = s ∧ m = p) (by simp)

private def start (e : E) : Block B n := ⟨e.core.board, e.core.turn, e.resources, 0, false⟩

private def nextEntry (b : Block B n) : E := if b.pending then b.reply else b.firstPass

private def extend (b : Block B n) : Block B n :=
  if b.pending then { b with extraPairs := b.extraPairs + 1, pending := false }
  else { b with pending := true }

/-- Most recent piece first during parsing. -/
private def push (ps : List P) (e : E) : List P :=
  match ps with
  | .ordinary prev :: rest =>
    let b := start prev
    if prev = b.firstPass ∧ e = b.reply then .wait b :: rest else .ordinary e :: ps
  | .wait b :: rest =>
    if e = nextEntry b then .wait (extend b) :: rest else .ordinary e :: ps
  | [] => [.ordinary e]

private def reversedPieces (xs : List E) := xs.foldl push []

def pieces (xs : List E) : List P := (reversedPieces xs).reverse

omit [DecidableEq B] in
private theorem clean_expected (b : Block B n) :
    (nextEntry b).move = .pass ∧ (nextEntry b).core.koBan = Vector.replicate n false := by
  cases h : b.pending <;> simp only [nextEntry, h, ↓reduceIte, Bool.false_eq_true] <;>
    exact ⟨rfl, rfl⟩

/-- Every placement (including a ko recapture) and every ban-clearing
pass is recorded verbatim and cannot extend an earlier waiting block. -/
theorem ordinary_outside_wait (xs : List E) (e : E)
    (ordinary : e.move ≠ .pass ∨ e.core.koBan ≠ Vector.replicate n false) :
    pieces (xs ++ [e]) = pieces xs ++ [.ordinary e] := by
  have mismatch (f : E) (pass : f.move = .pass) (clean : f.core.koBan = Vector.replicate n false) :
      e ≠ f := by
    intro eq
    subst e
    exact ordinary.elim (fun h => h pass) (fun h => h clean)
  have go (ps : List P) : push ps e = .ordinary e :: ps := by
    cases ps with
    | nil => rfl
    | cons x tail =>
      cases x with
      | ordinary prior =>
        simp [push, mismatch (start prior).reply rfl rfl]
      | wait b =>
        simp [push, mismatch _ (clean_expected b).1 (clean_expected b).2]
  simp [pieces, reversedPieces, List.foldl_append, go]

private theorem copies_append (pair tail ys : List α) (k : Nat) :
    copiesBefore pair tail k ++ ys = copiesBefore pair (tail ++ ys) k := by
  induction k with
  | zero => rfl
  | succ n ih => simpa only [copiesBefore, List.append_assoc] using congrArg (pair ++ ·) ih

private theorem copy_at_end (pair tail : List α) (k : Nat) :
    copiesBefore pair (pair ++ tail) k = copiesBefore pair tail (k+1) := by
  induction k with
  | zero => rfl
  | succ n ih => exact congrArg (pair ++ ·) ih

omit [DecidableEq B] in
private theorem extend_history (b : Block B n) :
    (extend b).history true = b.history true ++ [nextEntry b] := by
  rcases b with ⟨board, side, resources, extra, pending⟩
  cases pending with
  | false =>
    simp [extend, Block.history, Block.tailPass, nextEntry, copies_append, Block.pair,
      Block.firstPass, Block.reply]
  | true =>
    simp only [extend, ↓reduceIte, nextEntry, Block.history, Block.tailPass, Bool.false_eq_true,
      copies_append, List.singleton_append]
    exact (copy_at_end _ [] (extra+1)).symm

private theorem push_history (ps : List P) (e : E) :
    history true (push ps e).reverse = history true ps.reverse ++ [e] := by
  have append (a b : List P) :
      history true (a ++ b) = history true a ++ history true b := by
    simp [history]
  cases ps with
  | nil => rfl
  | cons prev rest => cases prev with
    | ordinary p =>
      simp only [push]
      split
      next h =>
        rcases h with ⟨hp, rfl⟩
        simp only [List.reverse_cons, append, List.append_assoc]
        change history true rest.reverse ++ [(start p).firstPass, (start p).reply] =
            history true rest.reverse ++ [p, (start p).reply]
        exact congrArg (fun a => history true rest.reverse ++ [a, (start p).reply]) hp.symm
      next _ => simp [List.reverse_cons, history]
    | wait b =>
      simp only [push]
      split
      next h =>
        subst e
        simpa [List.reverse_cons, append, history, List.append_assoc] using
          congrArg (history true rest.reverse ++ ·) (extend_history b)
      next _ => simp [List.reverse_cons, history]

/-- Normalizing never loses a single original move or its resource balance. -/
theorem reconstruct (xs : List E) : history true (pieces xs) = xs := by
  have go (raw : List E) (acc : List P) :
      history true (raw.foldl push acc).reverse = history true acc.reverse ++ raw := by
    induction raw generalizing acc with
    | nil => simp
    | cons e raw ih => rw [List.foldl_cons, ih, push_history]; simp [List.append_assoc]
  exact go xs []

/-- Canonical compact state at either phase before applying a mixed-cycle score. -/
def canonical (s : State B n) : InfinitePass.State B n :=
  let ps := pieces s.history
  ⟨{s with history := history false ps}, WaitRevisit.markers ps⟩

theorem observes (s : State B n) (test : E → Bool) :
    observe test s.history = observe test (canonical s).finite.history := by
  simpa only [canonical, reconstruct] using observe_compression (pieces s.history) test

/-- The compact mixed scorer uses the same earliest entry and full consumption
order as independent scoring of the raw chronological trace. The balance
assumption is precisely the resource bookkeeping invariant for the trace. -/
theorem mixed_score (s : State B n) (initial external : Resources) (first : E)
    (balance : s.resources = total s.history initial)
    (hit : (observe (fun e => decide (e.core = s.core)) s.history).first = some (first, true)) :
    (canonical s).finite.revisit = some first ∧
    WaitRevisit.physicalMixed (pieces s.history) s.core initial external =
      some (InfinitePass.repeatAt external (canonical s) first) := by
  have eq : WaitRevisit.canonical (pieces s.history) s.core initial = canonical s := by
    simp only [WaitRevisit.canonical, canonical]
    rw [← balance_compression, reconstruct, ← balance]
  simpa only [eq] using WaitRevisit.mixed_revisit (pieces s.history) s.core initial external first
    (by simpa only [reconstruct] using hit)

/-- At a permanent tail use the first completed pair in the last clean block.
The history and marker of that pair, including earlier blocks, are retained. -/
private def anchor (b : Block B n) (prior : List P) : InfinitePass.State B n :=
  let head := {b with extraPairs := 0, pending := false}
  let ps := prior.reverse ++ [.wait head]
  ⟨⟨Core.initial b.board b.first n, b.entry, history false ps⟩, WaitRevisit.markers ps⟩

def permanent (s : State B n) : InfinitePass.State B n :=
  match reversedPieces s.history with
  | .wait b :: prior => anchor b prior
  | _ => canonical s

private def passRecord (s : State B n) : E := ⟨s.core, s.resources, .pass⟩

private def replyTo (e : E) : E :=
  ⟨Core.initial e.core.board e.core.turn.opponent n,
   e.resources.add (e.core.resourceChange .pass), .pass⟩

omit [DecidableEq B] in
private theorem reply_reply (b : Block B n) : replyTo b.reply = b.firstPass := by
  rcases b with ⟨b,t,⟨p,k⟩,r,o⟩
  cases t with
  | attack =>
    change (⟨Core.initial b .attack n, ⟨p + -1 + 1, k+0+0⟩, .pass⟩ : E) =
      ⟨Core.initial b .attack n, ⟨p,k⟩, .pass⟩
    simp; omega
  | defense =>
    change (⟨Core.initial b .defense n, ⟨p + 1 + -1, k+0+0⟩, .pass⟩ : E) =
      ⟨Core.initial b .defense n, ⟨p,k⟩, .pass⟩
    simp; omega

omit [DecidableEq B] in
private theorem extend_next (b : Block B n) : nextEntry (extend b) = replyTo (nextEntry b) := by
  cases h : b.pending with
  | false => simp [nextEntry, extend, h]; rfl
  | true => simp [nextEntry, extend, h, reply_reply]; rfl

omit [DecidableEq B] in
private theorem anchor_extend (b : Block B n) (prior : List P) :
    anchor (extend b) prior = anchor b prior := by
  cases h : b.pending <;> simp [extend, h, anchor]

private theorem push_shape (ps : List P) (e : E) :
    (∃ prior, push ps e = .ordinary e :: prior) ∨
    (∃ b prior, push ps e = .wait b :: prior ∧ nextEntry b = replyTo e) := by
  cases ps with
  | nil => exact Or.inl ⟨[], rfl⟩
  | cons x xs =>
    cases x with
    | ordinary prev =>
      simp only [push]
      split
      next h =>
        obtain ⟨_, rfl⟩ := h
        exact Or.inr ⟨_, _, rfl, (reply_reply _).symm⟩
      next _ => exact Or.inl ⟨_, rfl⟩
    | wait b =>
      simp only [push]
      split
      next h =>
        subst e
        exact Or.inr ⟨_, _, rfl, extend_next b⟩
      next _ => exact Or.inl ⟨_, rfl⟩

omit [DecidableEq B] in
private theorem record_clean {s : State B n} (clean : s.core.koBan = Vector.replicate n false) :
    (start (passRecord s)).firstPass = passRecord s := by
  rcases s with ⟨⟨board, side, bans⟩,r,h⟩
  cases clean
  rfl

private theorem parser_pass (s : State B n) :
    reversedPieces (WaitBoard.passed s).history = push (reversedPieces s.history) (passRecord s) := by
  simp [reversedPieces, WaitBoard.passed, passRecord]

/-- In the current raw history a stable pass block is open. Its original
phase and the next actual pass are both determined by the records. -/
def Active (s : State B n) : Prop :=
  ∃ b prior, reversedPieces s.history = .wait b :: prior ∧ nextEntry b = passRecord s

/-- Every clean pair opens a block, including when an arbitrary amount of the
same pass run already belongs to the input history. -/
theorem active_after_pair {s : State B n} (clean : s.core.koBan = Vector.replicate n false) :
    Active (WaitBoard.passed (WaitBoard.passed s)) := by
  have first := record_clean clean
  have reply : (start (passRecord s)).reply = passRecord (WaitBoard.passed s) := by
    change replyTo (start (passRecord s)).firstPass = _
    rw [first]
    rfl
  unfold Active
  rw [parser_pass, parser_pass]
  rcases push_shape (reversedPieces s.history) (passRecord s) with ⟨prior, h⟩ | ⟨b, prior, h, ne⟩
  · rw [h]
    refine ⟨start (passRecord s), prior, ?_, ?_⟩
    · simp [push, first, reply]
    · change (start (passRecord s)).firstPass = replyTo (passRecord (WaitBoard.passed s))
      rw [← reply, reply_reply]
  · change nextEntry b = passRecord (WaitBoard.passed s) at ne
    rw [h]
    refine ⟨extend b, prior, ?_, ?_⟩
    · simp [push, ne]
    · rw [extend_next, ne]; rfl

/-- Adjudication always receives both retained passes, with the offset
of their first record and the preexisting list of previous wait markers. -/
theorem permanent_marked {s : State B n} (active : Active s) :
    ∃ (b : Block B n) (before : List P),
      (permanent s).finite.core = Core.initial b.board b.first n ∧
      (permanent s).finite.resources = b.entry ∧
      (permanent s).finite.history = history false before ++ b.pair ∧
      (permanent s).intervals =
        ⟨(history false before).length, .two⟩ :: WaitRevisit.markers before := by
  obtain ⟨b, prior, parsed, _⟩ := active
  have hist : history false (prior.reverse ++
      [.wait {b with extraPairs := 0, pending := false}]) = history false prior.reverse ++ b.pair := by
    simp [history, Block.history, copiesBefore, Block.tailPass, Block.pair, Block.firstPass, Block.reply]
  exact ⟨b, prior.reverse, by simp [permanent, parsed, anchor],
    by simp [permanent, parsed, anchor], by simpa only [permanent, parsed, anchor] using hist,
    by simp only [permanent, parsed, anchor, WaitRevisit.markers_wait]⟩

theorem active_pass {s : State B n} (active : Active s) :
    Active (WaitBoard.passed s) ∧ permanent (WaitBoard.passed s) = permanent s := by
  obtain ⟨b, prior, h, ne⟩ := active
  have parsed : reversedPieces (WaitBoard.passed s).history = .wait (extend b) :: prior := by
    rw [parser_pass, h]
    simp [push, ne]
  constructor
  · refine ⟨_, _, parsed, ?_⟩
    rw [extend_next, ne]; rfl
  · simpa [permanent, h, parsed] using anchor_extend b prior

/-- The canonical adjudication sees exactly the same marked position at every
later sampling of the final infinite tail, including samples on opposite turns. -/
theorem permanent_after_passes {s : State B n} (h : Active s) (nPasses : Nat) :
    Active (WaitBoard.followPasses s nPasses) ∧
      permanent (WaitBoard.followPasses s nPasses) = permanent s := by
  induction nPasses with
  | zero => exact ⟨h, rfl⟩
  | succ n ih =>
    obtain ⟨active, eq⟩ := active_pass ih.1
    exact ⟨active, eq.trans ih.2⟩

end Golver.GameModel.PlayNormalization
