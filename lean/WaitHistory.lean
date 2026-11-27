import InfinitePass

/-! Physical representatives for the proposed two-phase wait. Each completed block
has at least one pair. Extra pairs may only be removed *within that block*. -/
namespace Golver.GameModel.WaitHistory

structure Block (Board : Type) (points : Nat) where
  board : Board
  first : Side
  entry : Resources
  extraPairs : Nat
  pending : Bool

variable {Board : Type} {points : Nat}
local notation "Entry" => HistoryEntry Board points

private def passEntry (b : Board) (t : Side) (r : Resources) : Entry :=
  ⟨Core.initial b t points, r, .pass⟩

def Block.firstPass (b : Block Board points) : Entry := passEntry b.board b.first b.entry

def Block.reply (b : Block Board points) : Entry :=
  passEntry b.board b.first.opponent (b.entry.add (b.firstPass.core.resourceChange .pass))

def Block.pair (b : Block Board points) : List Entry :=
  [b.firstPass, b.reply]

def Block.tailPass (b : Block Board points) : List Entry :=
  if b.pending then [b.firstPass] else []

def copiesBefore (xs : List α) (tail : List α) : Nat → List α
  | 0 => tail
  | n + 1 => xs ++ copiesBefore xs tail n

def Block.history (b : Block Board points) (keepExtra : Bool) :=
  copiesBefore b.pair b.tailPass ((if keepExtra then b.extraPairs else 0) + 1)

/-- An ordinary history entry or a grouped interval of clean passes. The phase at
departure remains part of the block. Consecutive blocks in the theorem need not
arise in legal play; the preservation result applies to any finite such list. -/
inductive Piece (Board : Type) (points : Nat) where
  | ordinary (e : HistoryEntry Board points)
  | wait (b : Block Board points)

def history (keepExtra : Bool) (pieces : List (Piece Board points)) : List (HistoryEntry Board points) :=
  pieces.flatMap (fun | .ordinary e => [e] | .wait b => b.history keepExtra)

/-- Information needed by ordinary repetition: the earliest matching entry
(including its resource balance), and whether its suffix contains a board play. -/
structure Seen (Board : Type) (points : Nat) where
  hasPlay : Bool
  first : Option (HistoryEntry Board points × Bool)

private def scan (test : Entry → Bool) (e : Entry)
    (rest : Seen Board points) : Seen Board points :=
  let hasPlay := match e.move with | .pass => rest.hasPlay | .play _ => true
  ⟨hasPlay, if test e then some (e, hasPlay) else rest.first⟩

def observe (test : Entry → Bool) (xs : List Entry) :=
  xs.foldr (scan test) ⟨false, none⟩

private def isBoardPlay (e : Entry) : Bool :=
  match e.move with | .pass => false | .play _ => true

private theorem observe_hasPlay (t : Entry → Bool) (xs : List Entry) :
    (observe t xs).hasPlay = xs.any isBoardPlay := by
  induction xs with
  | nil => rfl
  | cons e xs ih =>
    change (scan t e (observe t xs)).hasPlay = _
    cases h : e.move <;> simp [scan, isBoardPlay, h, ih]

/-- The summary uses exactly the earliest match and the mixed-period test on
the suffix starting at that index (including the move made there). -/
theorem observe_first (t : Entry → Bool) (xs : List Entry) :
    (observe t xs).first = (xs.findIdx? t).bind (fun i =>
      xs[i]?.map (fun e => (e, (xs.drop i).any isBoardPlay))) := by
  induction xs with
  | nil => rfl
  | cons e xs ih =>
    change (scan t e (observe t xs)).first = _
    cases h : t e with
    | true =>
      cases hm : e.move <;> simp [scan, h, hm, List.findIdx?_cons, isBoardPlay, observe_hasPlay]
    | false =>
      simp only [scan, h, Bool.false_eq_true, ↓reduceIte, ih, List.findIdx?_cons]
      cases hidx : xs.findIdx? t <;> simp

private theorem fold_copies {f : α → β → β} (xs tail : List α) (z : β) (n : Nat)
    (idem : ∀ v, xs.foldr f (xs.foldr f v) = xs.foldr f v) :
    (copiesBefore xs tail (n+1)).foldr f z = (xs ++ tail).foldr f z := by
  induction n with
  | zero => rfl
  | succ n ih => simp only [copiesBefore, List.foldr_append] at ih ⊢; rw [ih, idem]

private theorem block_scan (b : Block Board points) (t : Entry → Bool) (z : Seen Board points) :
    (b.history true).foldr (scan t) z = (b.history false).foldr (scan t) z := by
  change (copiesBefore b.pair b.tailPass (b.extraPairs + 1)).foldr _ z = _
  apply fold_copies
  intro v
  cases a : t b.firstPass <;> cases c : t b.reply <;>
    simp [Block.pair, scan, Block.firstPass, Block.reply, passEntry] at a c ⊢ <;> simp [a,c]

theorem observe_compression (ps : List (Piece Board points)) (t : Entry → Bool) :
    observe t (history true ps) = observe t (history false ps) := by
  suffices ∀ z, (history true ps).foldr (scan t) z = (history false ps).foldr (scan t) z from this _
  induction ps with
  | nil => intro z; rfl
  | cons p rest ih =>
    intro z
    cases p with
    | ordinary e =>
      change scan t e ((history true rest).foldr (scan t) z) = _
      rw [ih]; rfl
    | wait b =>
      change ((b.history true) ++ history true rest).foldr (scan t) z =
          ((b.history false) ++ history false rest).foldr (scan t) z
      simp only [List.foldr_append, ih, block_scan]

def total (xs : List Entry) (r : Resources) :=
  xs.foldr (fun e v => (e.core.resourceChange e.move).add v) r

private theorem pair_balance (b : Block Board points) (r : Resources) : total b.pair r = r := by
  cases turn : b.first <;>
    simp [total, Block.pair, Block.firstPass, Block.reply, passEntry, Core.initial,
      Core.resourceChange, Resources.add, Side.opponent, turn, ← Int.add_assoc]

theorem balance_compression (ps : List (Piece Board points)) (r : Resources) :
    total (history true ps) r = total (history false ps) r := by
  induction ps with
  | nil => rfl
  | cons p rest ih =>
    cases p with
    | ordinary e =>
      change (e.core.resourceChange e.move).add (total (history true rest) r) = _
      rw [ih]; rfl
    | wait b =>
      change total (b.history true ++ history true rest) r = total (b.history false ++ history false rest) r
      have append (x y : List Entry) :
          total (x ++ y) r = total x (total y r) := List.foldr_append
      rw [append, append, ih]
      apply fold_copies
      intro v
      exact (pair_balance b (total b.pair v))

private theorem add_left_move (xs : List Entry) (r off : Resources) :
    total xs (off.add r) = off.add (total xs r) := by
  induction xs with
  | nil => rfl
  | cons e xs ih =>
    change (e.core.resourceChange e.move).add (total xs (off.add r)) = _
    rw [ih]
    change _ = off.add ((e.core.resourceChange e.move).add (total xs r))
    simp [Resources.add, Int.add_left_comm]

/-- Agreement with the chronological updates used by the transition function. -/
theorem total_eq_updates (xs : List Entry) (r : Resources) :
    xs.foldl (fun v e => v.add (e.core.resourceChange e.move)) r = total xs r := by
  induction xs generalizing r with
  | nil => rfl
  | cons e xs ih =>
    simp only [List.foldl_cons, ih]
    have commute (v w : Resources) : v.add w = w.add v := by simp [Resources.add, Int.add_comm]
    rw [commute r _, add_left_move]
    rfl

private theorem copies_length (xs tail : List α) (n : Nat) :
    (copiesBefore xs tail n).length = n * xs.length + tail.length := by
  induction n with
  | zero => simp [copiesBefore]
  | succ n ih => simp [copiesBefore, ih, Nat.succ_mul]; omega

/-- The observable pass tokens for a block of at least one clean pair, computed
from the physical length of the entire contiguous run. -/
def blockTokens (first : Side) (passCount : Nat) : List InfinitePass.PassConsumption :=
  .infinite first :: (if passCount % 2 = 1 then [.once first] else [])

theorem block_tokens_phase (b : Block Board points) (keepExtra : Bool) :
    blockTokens b.first (b.history keepExtra).length =
      .infinite b.first :: (if b.pending then [.once b.first] else []) := by
  cases h : b.pending <;>
    simp [blockTokens, Block.history, copies_length, Block.pair, Block.tailPass, h,
      Nat.add_mod]

def consumption (keepExtra : Bool) : List (Piece Board points) → InfinitePass.TieBreak
  | [] => ⟨[], []⟩
  | piece :: tail =>
    let later := consumption keepExtra tail
    match piece with
    | .wait b =>
      { later with passes := blockTokens b.first (b.history keepExtra).length ++ later.passes }
    | .ordinary e => match e.move with
      | .pass => { later with passes := .once e.core.turn :: later.passes }
      | .play p => if e.core.koBan.get p then
          { later with koThreats := e.core.turn :: later.koThreats } else later

/-- The ordered pass and threat lists agree for every finite sequence of
completed intervals, including the finite tail left by each exit phase. -/
theorem consumption_compression (ps : List (Piece Board points)) :
    consumption true ps = consumption false ps := by
  induction ps with
  | nil => rfl
  | cons p rest ih =>
    cases p with
    | ordinary e => simp [consumption, ih]
    | wait b => simp [consumption, ih, block_tokens_phase]

end Golver.GameModel.WaitHistory
