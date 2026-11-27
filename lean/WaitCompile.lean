import WaitCoreBound
import OutcomeScore
import WaitStrategies
import WaitAdjudication

/-!
Compile a finite board into a continuation tree. `compileWithAttackDuty` uses
the current permanent-wait rule. Each recursive call follows a board placement
to a fresh core and retains the normalized chronological history. Passes before
the first clean repeat are ordinary choices.
-/
namespace Golver.GameModel.WaitCompile

open WaitComposition WaitCoreBound
abbrev Position (B : Type) (n : Nat) := InfinitePass.State B n
abbrev Outcome := InfinitePass.Value
abbrev Continuation := Tree Outcome

variable {B : Type} {n : Nat} [DecidableEq B]

private theorem fresh_open {s : State B n} (fresh : s.revisit = none) : OpenHistory s := by
  have miss : s.history.findIdx? (fun e => decide (e.core = s.core)) = none := by
    rw [List.findIdx?_eq_none_iff]
    intro e he
    simpa using (List.find?_eq_none.mp fresh e he)
  intro i hit
  simp [miss] at hit

omit [DecidableEq B] in
private theorem pair_core {s : State B n} (clean : s.core.koBan = Vector.replicate n false) :
    (WaitBoard.passed (WaitBoard.passed s)).core = s.core := by
  have h := congrArg Prod.fst (WaitBoard.positive_even_frame s 0)
  change (WaitBoard.passed (WaitBoard.passed s)).core = Core.initial s.core.board s.core.turn n at h
  rw [h]
  cases s with
  | mk c r hist => cases c; simp_all [Core.initial]

private theorem clean_return {s : State B n} (clean : s.core.koBan = Vector.replicate n false)
    (fresh : s.revisit = none) :
    let r := WaitBoard.passed (WaitBoard.passed s)
    r.revisit = some ⟨s.core, s.resources, .pass⟩ ∧ OpenHistory r := by
  dsimp only
  have core := pair_core clean
  let e : HistoryEntry B n := ⟨s.core, s.resources, .pass⟩
  let f : HistoryEntry B n :=
    ⟨(WaitBoard.passed s).core, (WaitBoard.passed s).resources, .pass⟩
  have hist : (WaitBoard.passed (WaitBoard.passed s)).history = s.history ++ [e, f] := by
    change (s.history ++ [e]) ++ [f] = s.history ++ [e, f]
    simp [List.append_assoc]
  have miss : s.history.findIdx? (fun e => decide (e.core = s.core)) = none := by
    rw [List.findIdx?_eq_none_iff]
    intro e he
    simpa using (List.find?_eq_none.mp fresh e he)
  unfold State.revisit at fresh
  constructor
  · simp [State.revisit, core, hist, List.find?_append, e, fresh]
  · intro i found entry member
    simp [core, hist, List.findIdx?_append, List.findIdx?_cons, e, miss] at found
    subst i
    simp [hist] at member
    rcases member with rfl | rfl <;> rfl

/-- Both canonical wake-up phases have a *pure* earliest revisit. Any earlier
mixed repeat before either first phase instead terminates in the prefix. -/
theorem stable_phases {s : State B n} (clean : s.core.koBan = Vector.replicate n false)
    (fresh : s.revisit = none) (otherFresh : (WaitBoard.passed s).revisit = none) :
    let y := WaitBoard.passed s
    let z := WaitBoard.passed y
    (z.revisit = some ⟨s.core, s.resources, .pass⟩ ∧ OpenHistory z) ∧
    ((WaitBoard.passed z).revisit = some ⟨y.core, y.resources, .pass⟩ ∧
      OpenHistory (WaitBoard.passed z)) :=
  ⟨clean_return clean fresh, clean_return rfl otherFresh⟩

/-- Every entry to the compiler's recursive board subproblem is initial or
immediately follows a placement. -/
def BoardEntry (s : State B n) : Prop :=
  s.history = [] ∨ ∃ (pre : List (HistoryEntry B n)) (last : HistoryEntry B n), last.move ≠ .pass ∧ s.history = pre ++ [last]

omit [DecidableEq B] in
theorem initial_entry (root : Core B n) : BoardEntry (State.initial root) := Or.inl rfl

theorem play_entry {g : Game B n} {s t : State B n} {p : Fin n}
    (step : g.advanceContinuing s (.play p) = some (.next t)) : BoardEntry t := by
  cases board : g.boardAfter s.core (.play p) with
  | none => simp [Game.advanceContinuing, board] at step
  | some b =>
    cases term : g.terminal b <;> simp [Game.advanceContinuing, board, term] at step
    cases step
    exact Or.inr ⟨_, _, (fun h => by cases h), rfl⟩

private theorem outside_tail {s t : State B n} (entry : BoardEntry s)
    (tail : List (HistoryEntry B n)) (h : t.history = s.history ++ tail)
    (outside : ∀ e ∈ tail, e.core ≠ t.core) :
    t.revisit = none ∨ ¬ OpenHistory t := by
  let test := fun e : HistoryEntry B n => decide (e.core = t.core)
  have tailMiss : tail.find? test = none := List.find?_eq_none.mpr
    (fun e he => by simpa [test] using outside e he)
  rcases entry with empty | ⟨pre, last, boardMove, hist⟩
  · left
    simpa [State.revisit, h, empty, test] using tailMiss
  · let init := pre ++ [last]
    have allHist : t.history = init ++ tail := by rw [h, hist]
    cases found : init.findIdx? test with
    | none =>
      left
      have before : init.find? test = none :=
        List.find?_eq_none.mpr (fun e he => by simp [List.findIdx?_eq_none_iff.mp found e he])
      change t.history.find? test = none
      rw [allHist, List.find?_append, before, tailMiss]
      rfl
    | some i =>
      right
      intro openHist
      have first : t.history.findIdx? test = some i := by
        simp [allHist, List.findIdx?_append, found]
      have lt := (List.findIdx?_eq_some_iff_findIdx_eq.mp found).1
      have le : i ≤ pre.length := by
        simp [init] at lt
        omega
      have mem : last ∈ t.history.drop i := by
        rw [allHist, show init ++ tail = pre ++ last :: tail by simp [init, List.append_assoc],
          List.drop_append_of_le_length le]
        simp
      exact boardMove (openHist i first last mem)

omit [DecidableEq B] in
private theorem other_turn (s : Side) : s ≠ s.opponent := by cases s <;> decide

/-- Any revisit caused by a transient pass closes a mixed cycle, including
when a ko ban clears first and the second pass hits an older clean core. -/
theorem transient_guards {s : State B n} (entry : BoardEntry s) :
    ((WaitBoard.passed s).revisit = none ∨ ¬ OpenHistory (WaitBoard.passed s)) ∧
    (s.core.koBan ≠ Vector.replicate n false →
      let t := WaitBoard.passed (WaitBoard.passed s)
      t.revisit = none ∨ ¬ OpenHistory t) := by
  let y := WaitBoard.passed s
  let e : HistoryEntry B n := ⟨s.core, s.resources, .pass⟩
  let f : HistoryEntry B n := ⟨y.core, y.resources, .pass⟩
  constructor
  · apply outside_tail entry [e] rfl
    intro z hz he
    simp only [List.mem_singleton] at hz
    subst z
    exact other_turn s.core.turn (congrArg Core.turn he)
  · intro dirty
    apply outside_tail entry [e, f] (by
      change (s.history ++ [e]) ++ [f] = s.history ++ [e, f]
      simp [List.append_assoc])
    intro z hz he
    simp at hz
    rcases hz with rfl | rfl
    · exact dirty (congrArg Core.koBan he)
    · exact other_turn y.core.turn (congrArg Core.turn he)

private def pass (s : Position B n) : Position B n :=
  {s with finite := WaitBoard.passed s.finite}

private abbrev Extends (s t : Position B n) : Prop :=
  ∀ c ∈ seenCores s.finite, c ∈ seenCores t.finite

private theorem extends_pass {s t : Position B n} (h : Extends s t) : Extends s (pass t) := by
  intro c hc
  have mem := h c hc
  simp only [seenCores, List.mem_eraseDups, List.mem_cons] at mem ⊢
  right
  change c ∈ (t.finite.history ++ [(⟨t.finite.core, t.finite.resources, .pass⟩ : HistoryEntry B n)]).map HistoryEntry.core
  rcases mem with rfl | old
  · simp
  · exact List.map_append .. ▸ List.mem_append_left _ old

/-- Fixed terminal or mixed-cycle payoffs are independent of the permanent-wait
policy. A stable node retains its canonical marked position for that policy. -/
private abbrev Label (B : Type) (n : Nat) := Sum Outcome (Position B n)
private abbrev Template (B : Type) (n : Nat) := Tree (Label B n)

private abbrev Recovery (g : Game B n) (parent : Position B n) :=
  (s : Position B n) → BoardEntry s.finite → s.finite.revisit = none →
    Subproblem g s.finite parent.finite → Template B n

/-- A point contributes a choice precisely when the physical placement is legal.
Board terminals are immediate. A revisiting placement has a mixed suffix because
its final record is this placement. -/
private def playExit (g : Game B n) (e : Resources) {parent phase : Position B n}
    (prior : Extends parent phase) (rec : Recovery g parent) (p : Fin n) : Option (Template B n) :=
  match step : g.advanceContinuing phase.finite (.play p) with
  | none => none
  | some (.done r) => some (.leaf (.inl (.ofBoardResult r)))
  | some (.next t) =>
    let next : Position B n := ⟨t, phase.intervals⟩
    match h : t.revisit with
    | some earlier => some (.leaf (.inl (InfinitePass.repeatAt e next earlier)))
    | none => some (rec next (play_entry step) h (.boardExit prior step (fresh_open h)))

private def exits (g : Game B n) (e : Resources) {parent phase : Position B n}
    (prior : Extends parent phase) (rec : Recovery g parent) : List (Template B n) :=
  (List.finRange n).filterMap (playExit g e prior rec)

private theorem playExit_none_iff (g : Game B n) (e : Resources) {parent phase : Position B n}
    (prior : Extends parent phase) (rec : Recovery g parent) (p : Fin n) :
    playExit g e prior rec p = none ↔ g.place phase.finite.core.board phase.finite.core.turn p = none := by
  unfold playExit
  have legal : g.advanceContinuing phase.finite (.play p) = none ↔
      g.place phase.finite.core.board phase.finite.core.turn p = none := by
    unfold Game.advanceContinuing
    simp only [Game.boardAfter]
    cases board : g.place phase.finite.core.board phase.finite.core.turn p with
    | none => simp
    | some b => cases terminal : g.terminal b <;> simp [terminal]
  rw [← legal]
  split
  · rename_i step
    simp [step]
  · rename_i _ step
    simp [step]
  · rename_i next step
    split <;> simp [step]

private theorem exits_eq_nil_iff (g : Game B n) (e : Resources) {parent phase : Position B n}
    (prior : Extends parent phase) (rec : Recovery g parent) :
    exits g e prior rec = [] ↔ ∀ p, g.place phase.finite.core.board phase.finite.core.turn p = none := by
  simp only [exits, List.filterMap_eq_nil_iff, List.mem_finRange, true_implies, playExit_none_iff]

private def choices (side : Side) (trees : List (Tree α)) (last : Tree α) : Tree α :=
  trees.foldr (Tree.node (.board side)) last

private def chooseExits (side : Side) : List (Tree α) → Option (Tree α)
  | [] => none
  | t :: ts => some (choices side ts t)

@[simp] private theorem chooseExits_eq_none_iff (side : Side) (trees : List (Tree α)) :
    chooseExits side trees = none ↔ trees = [] := by
  cases trees <;> simp [chooseExits]

private def waitFromExits (marked : Position B n) (a d : Option (Template B n)) : Template B n :=
  let turn := marked.finite.core.turn
  let f : Label B n := .inr marked
  match a, d with
  | some l, some r => .node (.wait turn f) l r
  | some l, none => .node (.onlyExit turn .attack f) l (.leaf f)
  | none, some r => .node (.onlyExit turn .defense f) (.leaf f) r
  | none, none => .node (.noExit f) (.leaf f) (.leaf f)

/-- Children of a bilateral wait belong, in order, to the attacker and defender.
A missing exit gives no move to that side. A permanently waiting pair receives f. -/
private def waitNode (marked : Position B n)
    (_phases : OpenHistory marked.finite ∧ OpenHistory (pass marked).finite)
    (first other : List (Template B n)) : Template B n :=
  let turn := marked.finite.core.turn
  let a := chooseExits .attack (if turn = .attack then first else other)
  let d := chooseExits .defense (if turn = .defense then first else other)
  waitFromExits marked a d

private def repeatLeaf (e : Resources) (s : Position B n) (earlier : HistoryEntry B n)
    (_closed : ¬ OpenHistory s.finite) :
    Template B n := .leaf (.inl (InfinitePass.repeatAt e s earlier))

private theorem closed_on_hit {s : State B n} {earlier : HistoryEntry B n}
    (guard : s.revisit = none ∨ ¬ OpenHistory s) (h : s.revisit = some earlier) :
    ¬ OpenHistory s := guard.resolve_left (by simp [h])

private def withPass (g : Game B n) (phase : Position B n)
    (_physical : g.advanceContinuing phase.finite .pass = some (.next (pass phase).finite))
    (board : List (Template B n)) (passed : Template B n) : Template B n :=
  choices phase.finite.core.turn board passed

private def markPair (x : Position B n) : Position B n :=
  {pass (pass x) with intervals := ⟨x.finite.history.length, .two⟩ :: x.intervals}

private def stableExitLists (g : Game B n) (e : Resources) {parent : Position B n}
    (x : Position B n) (prior : Extends parent x) (rec : Recovery g parent) :
    List (Template B n) × List (Template B n) :=
  let marked := markPair x
  let other := pass marked
  ⟨exits g e (phase := marked) (extends_pass (extends_pass prior)) rec,
   exits g e (phase := other) (extends_pass (t := marked) (extends_pass (extends_pass prior))) rec⟩

/-- Start at a fresh ko-free core. If the other phase already occurred earlier,
score the earliest mixed revisit. Otherwise mark the first clean pair, and
represent each side's board exits using its own phase of that same wait. -/
private def afterCleanPass (g : Game B n) (changes : ∀ b, WaitBoard.PlacingChanges g b) (e : Resources)
    {parent x : Position B n} (openBoard : g.terminal x.finite.core.board = none)
    (koFree : x.finite.core.koBan = Vector.replicate n false) (fresh : x.finite.revisit = none)
    (guard : (pass x).finite.revisit = none ∨ ¬ OpenHistory (pass x).finite)
    (prior : Extends parent x) (rec : Recovery g parent) :
    Template B n :=
  let y := pass x
  match hy : y.finite.revisit with
    | some earlier => repeatLeaf e y earlier (closed_on_hit guard hy)
    | none =>
      let marked := markPair x
      let phases := stable_phases koFree fresh hy
      let options := stableExitLists g e x prior rec
      let wait := waitNode marked ⟨phases.1.2, phases.2.2⟩
        options.1 options.2
      withPass g y (WaitBoard.advance_pass openBoard (changes _))
        (exits g e (extends_pass prior) rec) wait

private def afterFirstPass (g : Game B n) (changes : ∀ b, WaitBoard.PlacingChanges g b) (e : Resources)
    (parent : Position B n) (entry : BoardEntry parent.finite)
    (fresh : parent.finite.revisit = none) (openBoard : g.terminal parent.finite.core.board = none)
    (rec : Recovery g parent) : Template B n :=
  let guards := transient_guards entry
  if free : parent.finite.core.koBan = Vector.replicate n false then
    afterCleanPass g changes e openBoard free fresh guards.1 (fun _ h => h) rec
  else
    let x := pass parent
    match hx : x.finite.revisit with
    | some earlier => repeatLeaf e x earlier (closed_on_hit guards.1 hx)
    | none =>
      withPass g x (WaitBoard.advance_pass openBoard (changes _))
        (exits g e (phase := x) (extends_pass (fun _ h => h)) rec)
        (afterCleanPass g changes e (x := x) openBoard rfl hx (guards.2 free)
          (extends_pass (fun _ h => h)) rec)

/-- The only transient before a clean pair is a pass that clears a ko ban.
If this pass already reaches an older core, the first matching entry wins. -/
private def unfoldPosition (g : Game B n) (changes : ∀ b, WaitBoard.PlacingChanges g b) (e : Resources)
    (parent : Position B n) (entry : BoardEntry parent.finite) (fresh : parent.finite.revisit = none)
    (rec : Recovery g parent) : Template B n :=
  match openBoard : g.terminal parent.finite.core.board with
  | some r => .leaf (.inl (.ofBoardResult r))
  | none =>
    withPass g parent (WaitBoard.advance_pass openBoard (changes _))
      (exits g e (phase := parent) (fun _ h => h) rec)
      (afterFirstPass g changes e parent entry fresh openBoard rec)

/-- Called only at the root or immediately after a fresh board placement. -/
private def build (g : Game B n) (changes : ∀ b, WaitBoard.PlacingChanges g b) (e : Resources)
    (parent : Position B n) (entry : BoardEntry parent.finite)
    (fresh : parent.finite.revisit = none) :
    Template B n :=
  unfoldPosition g changes e parent entry fresh
    (fun s starts new _ => build g changes e s starts new)
termination_by callRank g parent.finite
decreasing_by apply subproblem_decreases; assumption

private def realizeLabel (f : Position B n → Outcome) : Label B n → Outcome
  | .inl fixed => fixed
  | .inr marked => f marked

private def realizeStage (f : Position B n → Outcome) : Stage (Label B n) → Stage Outcome
  | .board side => .board side
  | .wait side v => .wait side (realizeLabel f v)
  | .onlyExit first side v => .onlyExit first side (realizeLabel f v)
  | .noExit v => .noExit (realizeLabel f v)

private def realize (f : Position B n → Outcome) : Template B n → Continuation
  | .leaf v => .leaf (realizeLabel f v)
  | .node s l r => .node (realizeStage f s) (realize f l) (realize f r)

/-- Physical boards must change on every legal placement. Under this hypothesis
the computed pass is the real pass transition, including when a ko ban clears. -/
def compile (g : Game B n) (changes : ∀ b, WaitBoard.PlacingChanges g b)
    (e : Resources) (forever : Position B n → Outcome) (root : Core B n) : Continuation :=
  realize forever (build g changes e (.initial root) (initial_entry root) rfl)

/-- For each fixed permanent-payoff policy the game compiled from the initial
board has opposing guarantees for one comparison class, even with nested waits. -/
theorem saddle (g : Game B n) (changes : ∀ b, WaitBoard.PlacingChanges g b)
    (e : Resources) (forever : Position B n → Outcome) (root : Core B n) :
    let tree := compile g changes e forever root
    (∃ a : tree.Plan .attack, ∀ d, (tree.play a d).pay ≤ tree.value) ∧
    (∃ d : tree.Plan .defense, ∀ a, tree.value ≤ (tree.play a d).pay) :=
  (compile g changes e forever root).saddle

omit [DecidableEq B] in
private theorem label_mono {f h : Position B n → Outcome} (le : ∀ s, f s ≤ h s)
    (v : Label B n) : realizeLabel f v ≤ realizeLabel h v := by
  cases v with
  | inl value => exact Std.le_refl value
  | inr marked => exact le marked

omit [DecidableEq B] in
private theorem realize_mono {f h : Position B n → Outcome} (le : ∀ s, f s ≤ h s)
    (tree : Template B n) : (realize f tree).value ≤ (realize h tree).value := by
  induction tree with
  | leaf v => exact label_mono le v
  | node stage left right hl hr =>
    cases stage with
    | board turn =>
      cases turn with
      | attack => exact lower_mono hl hr
      | defense => exact upper_mono hl hr
    | wait turn v =>
      cases turn with
      | attack => exact lower_mono hl (upper_mono hr (label_mono le v))
      | defense => exact upper_mono hr (lower_mono hl (label_mono le v))
    | onlyExit _ side v =>
      cases side with
      | attack => exact lower_mono hl (label_mono le v)
      | defense => exact upper_mono hr (label_mono le v)
    | noExit v => exact label_mono le v

/-- Pointwise more favorable adjudications for the defender can never worsen
the root score, through arbitrary nested and unilateral waits on a physical board. -/
theorem monotone (g : Game B n) (changes : ∀ b, WaitBoard.PlacingChanges g b)
    (e : Resources) (root : Core B n) {f h : Position B n → Outcome}
    (le : ∀ s, f s ≤ h s) :
    (compile g changes e f root).value ≤ (compile g changes e h root).value :=
  realize_mono le _

private theorem endpoints (v : Outcome) : (.dead : Outcome) ≤ v ∧ v ≤ (.alive : Outcome) := by
  cases v <;> constructor <;> rfl

/-- Solving this same game twice with the extreme permanent-wait conventions
bounds the result of every normalized-history-dependent convention. -/
theorem extremes (g : Game B n) (changes : ∀ b, WaitBoard.PlacingChanges g b)
    (e : Resources) (root : Core B n) (f : Position B n → Outcome) :
    (compile g changes e (fun _ => .dead) root).value ≤ (compile g changes e f root).value ∧
    (compile g changes e f root).value ≤ (compile g changes e (fun _ => .alive) root).value :=
  ⟨monotone g changes e root (fun p => (endpoints (f p)).1),
   monotone g changes e root (fun p => (endpoints (f p)).2)⟩

/-- Equality of the two extreme runs is a necessary and sufficient test of
whether the root's comparison class is independent of permanent adjudication. -/
theorem independent_iff_extremes_tie (g : Game B n) (changes : ∀ b, WaitBoard.PlacingChanges g b)
    (e : Resources) (root : Core B n) :
    let score := fun f => (compile g changes e f root).value.score
    (∀ f, score f = score (fun _ => .dead)) ↔
      score (fun _ => .dead) = score (fun _ => .alive) := by
  dsimp only
  constructor
  · exact fun h => (h (fun _ => .alive)).symm
  · intro tie f
    obtain ⟨lo, hi⟩ := extremes g changes e root f
    have lo' := (InfinitePass.Value.score_le_iff _ _).mpr lo
    have hi' := (InfinitePass.Value.score_le_iff _ _).mpr hi
    rw [← tie] at hi'
    exact Std.le_antisymm hi' lo'

/-- Both exit values and the result are on the half-pass scale. The caller
supplies the adjudication at waits outside the scope of the mean proposal. -/
def bilateralAdjudication (external : Resources) (fallback : Position B n → Outcome)
    (marked : Position B n) : Option Outcome → Option Outcome → Outcome
  | some a, some d => match a, d with
    | .ko .., .ko .. => OutcomeScore.meanWait external marked
    | _, _ => fallback marked
  | _, _ => fallback marked

omit [DecidableEq B] in
theorem bilateralAdjudication_ko (external : Resources) (fallback : Position B n → Outcome)
    (marked : Position B n) (a d : Resources) (ah dh : InfinitePass.TieBreak) :
    bilateralAdjudication external fallback marked (some (.ko a ah)) (some (.ko d dh)) =
      OutcomeScore.meanWait external marked := rfl

private def scoredLabel (embed : Outcome → Outcome)
    (settle : Position B n → Option Outcome → Option Outcome → Outcome)
    (label : Label B n) (a d : Option Outcome) : Outcome :=
  match label with
  | .inl fixed => embed fixed
  | .inr marked => settle marked a d

/-- Solve both exit subgames before scoring a permanent wait at their parent.
Only available exits are passed to its adjudicator. -/
private def realizeExits (embed : Outcome → Outcome)
    (settle : Position B n → Option Outcome → Option Outcome → Outcome) :
    Template B n → Continuation
  | .leaf label => .leaf (scoredLabel embed settle label none none)
  | .node stage l r =>
    let left := realizeExits embed settle l
    let right := realizeExits embed settle r
    let pay := scoredLabel embed settle
    let scoredStage := match stage with
      | .board turn => .board turn
      | .wait turn label => .wait turn (pay label (some left.value) (some right.value))
      | .onlyExit first .attack label => .onlyExit first .attack (pay label (some left.value) none)
      | .onlyExit first .defense label => .onlyExit first .defense (pay label none (some right.value))
      | .noExit label => .noExit (pay label none none)
    .node scoredStage left right

private def realizeMean (external : Resources) (fallback : Position B n → Outcome) :
    Template B n → Continuation :=
  realizeExits OutcomeScore.embed (bilateralAdjudication external fallback)

/-- The half-pass mean proposal on a finite board with a total scoring
convention on remaining waits. Structural recursion solves the same-rule
exit subgames before assigning a payoff at their parent. `fallback` returns
half-pass units; use `OutcomeScore.embed` for a convention in whole units. -/
def compileWithBilateralMean (g : Game B n) (changes : ∀ b, WaitBoard.PlacingChanges g b)
    (external : Resources) (fallback : Position B n → Outcome) (root : Core B n) : Continuation :=
  realizeMean external fallback (build g changes external (.initial root) (initial_entry root) rfl)

/-- Score a permanent ending directly from its canonical marked position.
Every legal point at both phases is considered, also when the placing player
uses a ko threat. The exit subgames use the identical bottom-up rule. -/
def bilateralAt (g : Game B n) (changes : ∀ b, WaitBoard.PlacingChanges g b)
    (external : Resources) (fallback : Position B n → Outcome) (marked : Position B n) : Outcome :=
  let continueAt : Recovery g marked := fun s entry fresh _ => build g changes external s entry fresh
  let self : Extends marked marked := fun _ h => h
  let first := exits g external (phase := marked) self continueAt
  let other := exits g external (phase := pass marked) (extends_pass self) continueAt
  let turn := marked.finite.core.turn
  let best (side : Side) := (chooseExits side (if turn = side then first else other)).map
    (fun t => (realizeMean external fallback t).value)
  bilateralAdjudication external fallback marked (best .attack) (best .defense)

/-- A waiting node has an adjudication even if one or both exits are absent. -/
def permanentPay? : Continuation → Option Outcome
  | .node (.wait _ f) _ _ | .node (.onlyExit _ _ f) _ _ | .node (.noExit f) _ _ => some f
  | _ => none

omit [DecidableEq B] in
private theorem waitFromExits_pay (embed : Outcome → Outcome)
    (settle : Position B n → Option Outcome → Option Outcome → Outcome)
    (marked : Position B n) (a d : Option (Template B n)) :
    permanentPay? (realizeExits embed settle (waitFromExits marked a d)) =
      some (settle marked
        (a.map fun t => (realizeExits embed settle t).value)
        (d.map fun t => (realizeExits embed settle t).value)) := by
  cases a <;> cases d <;> rfl

/-- Reconstruct a compiled wait at its marked phase. The parent may precede
the first clean pass by an arbitrary prefix. Its only role is to certify
well-founded calls made by the actual board compiler. -/
def compileMarkedWait (g : Game B n) (changes : ∀ b, WaitBoard.PlacingChanges g b)
    (external : Resources) (fallback : Position B n → Outcome) (parent marked : Position B n)
    (history : ∀ c ∈ seenCores parent.finite, c ∈ seenCores marked.finite)
    (phases : OpenHistory marked.finite ∧ OpenHistory (WaitBoard.passed marked.finite)) :
    Continuation :=
  let continueAt : Recovery g parent := fun s entry fresh _ => build g changes external s entry fresh
  realizeMean external fallback (waitNode marked phases
    (exits g external (phase := marked) history continueAt)
    (exits g external (phase := pass marked) (extends_pass history) continueAt))

private theorem exits_parent_irrelevant (g : Game B n) (changes : ∀ b, WaitBoard.PlacingChanges g b)
    (external : Resources) {p q phase : Position B n} (hp : Extends p phase) (hq : Extends q phase) :
    exits g external hp (fun s e h _ => build g changes external s e h) =
    exits g external hq (fun s e h _ => build g changes external s e h) := by
  unfold exits
  congr 1

/-- The full waiting node and the direct scorer used by a physical infinite
play assign exactly the same payoff, including for one or zero legal exits. -/
theorem compileMarkedWait_pay (g : Game B n) (changes : ∀ b, WaitBoard.PlacingChanges g b)
    (external : Resources) (fallback : Position B n → Outcome) (parent marked : Position B n)
    (history : ∀ c ∈ seenCores parent.finite, c ∈ seenCores marked.finite)
    (phases : OpenHistory marked.finite ∧ OpenHistory (WaitBoard.passed marked.finite)) :
    permanentPay? (compileMarkedWait g changes external fallback parent marked history phases) =
      some (bilateralAt g changes external fallback marked) := by
  unfold compileMarkedWait bilateralAt
  dsimp only
  rw [exits_parent_irrelevant g changes external (p := parent) (q := marked) (phase := marked)
        history (fun _ h => h),
      exits_parent_irrelevant g changes external (p := parent) (q := marked) (phase := pass marked)
        (extends_pass history) (extends_pass (fun _ h => h))]
  apply waitFromExits_pay

/-- Every pair of individual-turn strategies, including indefinitely many
passes and suboptimal placements, determines exactly one comparison class. -/
theorem bilateral_play_score_unique (g : Game B n) (changes : ∀ b, WaitBoard.PlacingChanges g b)
    (external : Resources) (fallback : Position B n → Outcome) (root : Core B n) :
    let tree := compileWithBilateralMean g changes external fallback root
    ∀ (a : WaitStrategies.Policy tree .attack) (d : WaitStrategies.Policy tree .defense),
      ∃ q : InfinitePass.Score, (∃ z, WaitStrategies.Plays tree a d z ∧ z.pay.score = q) ∧
        ∀ z, WaitStrategies.Plays tree a d z → z.pay.score = q := by
  intro tree a d
  obtain ⟨z, hz, unique⟩ := WaitStrategies.result_exists_unique tree a d
  exact ⟨z.pay.score, ⟨z, hz, rfl⟩, fun z' hz' => (unique z' hz') ▸ rfl⟩

/-- Apply the permanent-wait adjudication on the marked board. -/
abbrev attackDuty (g : Game B n) (marked : Position B n) : Option Outcome → Outcome :=
  WaitAdjudication.attackDuty g marked.finite.core.board

private def realizeAttackDuty (g : Game B n) : Template B n → Continuation :=
  realizeExits id (fun marked attack _ => attackDuty g marked attack)

/-- The current waiting rule. The board compiler decreases `callRank` on
recursive calls; scoring the resulting finite tree is structural. -/
def compileWithAttackDuty (g : Game B n) (changes : ∀ b, WaitBoard.PlacingChanges g b)
    (external : Resources) (root : Core B n) : Continuation :=
  realizeAttackDuty g (build g changes external (.initial root) (initial_entry root) rfl)

set_option backward.isDefEq.respectTransparency false in
/-- A physical board terminal determines the value immediately. -/
theorem compileWithAttackDuty_terminal (g : Game B n) (changes : ∀ b, WaitBoard.PlacingChanges g b)
    (external : Resources) (root : Core B n) (result : BoardResult)
    (terminal : g.terminal root.board = some result) :
    (compileWithAttackDuty g changes external root).value = InfinitePass.Value.ofBoardResult result := by
  unfold compileWithAttackDuty
  rw [build.eq_1]
  unfold unfoldPosition
  split
  · rename_i r h
    have same : r = result := Option.some.inj (h.symm.trans terminal)
    subst r
    rfl
  · rename_i h
    cases (terminal.symm.trans h)

/-- Every root choice has its own continuation, including the ordinary pass. -/
structure FirstChoices (n : Nat) where
  plays : List (Fin n × Continuation)
  pass : Continuation

def FirstChoices.moves (cs : FirstChoices n) : List (Move n × Continuation) :=
  cs.plays.map (fun (p, t) => (.play p, t)) ++ [(.pass, cs.pass)]

def FirstChoices.tree (cs : FirstChoices n) (turn : Side) : Continuation :=
  (cs.plays.map Prod.snd).foldr (Tree.node (.board turn)) cs.pass

/-- Preserve the move labels of the same branches the compiler searches. -/
def compileFirstChoices (g : Game B n) (changes : ∀ b, WaitBoard.PlacingChanges g b)
    (external : Resources) (root : Core B n) (openBoard : g.terminal root.board = none) : FirstChoices n :=
  let initial : Position B n := .initial root
  let continueAt : Recovery g initial := fun s entry fresh _ =>
    build g changes external s entry fresh
  let plays := (List.finRange n).filterMap fun p =>
    (playExit g external (fun _ h => h) continueAt p).map fun t => (p, realizeAttackDuty g t)
  let passed := afterFirstPass g changes external initial (initial_entry root) rfl openBoard continueAt
  ⟨plays, realizeAttackDuty g passed⟩

private theorem realizeAttackDuty_choices (g : Game B n) (turn : Side)
    (plays : List (Template B n)) (passed : Template B n) :
    realizeAttackDuty g (choices turn plays passed) =
      choices turn (plays.map (realizeAttackDuty g)) (realizeAttackDuty g passed) := by
  induction plays with
  | nil => rfl
  | cons head tail ih =>
    change Tree.node (.board turn) (realizeAttackDuty g head) (realizeAttackDuty g (choices turn tail passed)) =
      Tree.node (.board turn) (realizeAttackDuty g head)
        (choices turn (tail.map (realizeAttackDuty g)) (realizeAttackDuty g passed))
    rw [ih]

set_option backward.isDefEq.respectTransparency false in
theorem compileFirstChoices_tree (g : Game B n) (changes : ∀ b, WaitBoard.PlacingChanges g b)
    (external : Resources) (root : Core B n) (openBoard : g.terminal root.board = none) :
    (compileFirstChoices g changes external root openBoard).tree root.turn =
      compileWithAttackDuty g changes external root := by
  unfold compileWithAttackDuty
  rw [build.eq_1]
  unfold unfoldPosition
  split
  · rename_i r h
    cases (openBoard.symm.trans h)
  · change _ = realizeAttackDuty g (choices root.turn _ _)
    rw [realizeAttackDuty_choices]
    simp [FirstChoices.tree, compileFirstChoices, choices, exits, List.map_filterMap, Option.map_map,
      Function.comp_def]

set_option backward.isDefEq.respectTransparency false in
/-- The labelled choices contain every legal root move, with no illegal entries. -/
theorem compileFirstChoices_legal (g : Game B n) (changes : ∀ b, WaitBoard.PlacingChanges g b)
    (external : Resources) (root : Core B n) (openBoard : g.terminal root.board = none) (m : Move n) :
    (∃ tree, (m, tree) ∈ (compileFirstChoices g changes external root openBoard).moves) ↔
      m ∈ g.legalMoves root := by
  cases m with
  | pass => simp [FirstChoices.moves, Game.legalMoves]
  | play p =>
    let initial : Position B n := .initial root
    let continueAt : Recovery g initial := fun s entry fresh _ =>
      build g changes external s entry fresh
    let play := playExit g external (phase := initial) (fun _ h => h) continueAt
    have legal : play p = none ↔ g.place root.board root.turn p = none :=
      playExit_none_iff g external (fun _ h => h) continueAt p
    cases h : play p with
    | none =>
      have illegal := legal.mp h
      simp [FirstChoices.moves, compileFirstChoices, Game.legalMoves, Game.boardAfter, List.mem_filterMap,
        List.mem_finRange, illegal]
      intro candidate point t placed same
      subst point
      change play p = some t at placed
      rw [h] at placed
      cases placed
    | some tree =>
      have existsBoard : (g.place root.board root.turn p).isSome = true := by
        cases hb : g.place root.board root.turn p
        · have fail := legal.mpr hb
          rw [h] at fail
          cases fail
        · rfl
      simp [FirstChoices.moves, compileFirstChoices, Game.legalMoves, Game.boardAfter, List.mem_filterMap,
        List.mem_finRange, existsBoard]
      exact ⟨realizeAttackDuty g tree, p, tree, h, rfl, rfl⟩

omit [DecidableEq B] in
/-- The clean pair carries the infinite marker. To reach the other phase,
record one ordinary pass with its usual resource cost. -/
theorem wait_other_phase_counts_pass (x : Position B n) :
    let marked := markPair x
    let other := pass marked
    other.intervals = marked.intervals ∧
      other.finite.resources = marked.finite.resources.add (marked.finite.core.resourceChange .pass) ∧
      other.finite.history =
        marked.finite.history ++ [⟨marked.finite.core, marked.finite.resources, .pass⟩] :=
  ⟨rfl, rfl, rfl⟩

example :
    InfinitePass.comparePasses [.infinite .defense] [.infinite .defense, .once .defense] = .lt := by
  decide +kernel

private def dutyExits (g : Game B n) (changes : ∀ b, WaitBoard.PlacingChanges g b)
    (external : Resources) (x : Position B n) : List (Template B n) × List (Template B n) :=
  stableExitLists g external x (fun _ h => h)
    (fun s entry fresh _ => build g changes external s entry fresh)

/-- The attacker's best board opening in the stable interval reached by two
passes from `x`, with the original history and the passes needed to reach the attack phase. -/
def attackDutyOpening (g : Game B n) (changes : ∀ b, WaitBoard.PlacingChanges g b)
    (external : Resources) (x : Position B n) : Option Outcome :=
  let options := dutyExits g changes external x
  let allowed := if (markPair x).finite.core.turn = .attack then options.1 else options.2
  (chooseExits .attack allowed).map (fun t => (realizeAttackDuty g t).value)

set_option backward.isDefEq.respectTransparency false in
/-- `none` comes exactly from having no legal board placement for the attacker. -/
theorem attackDutyOpening_none_iff (g : Game B n) (changes : ∀ b, WaitBoard.PlacingChanges g b)
    (external : Resources) (x : Position B n) :
    attackDutyOpening g changes external x = none ↔
      ∀ p, g.place x.finite.core.board .attack p = none := by
  have turn : (markPair x).finite.core.turn = x.finite.core.turn := by
    change x.finite.core.turn.opponent.opponent = x.finite.core.turn
    cases x.finite.core.turn <;> rfl
  have otherTurn : (pass (markPair x)).finite.core.turn =
      x.finite.core.turn.opponent := by
    change (markPair x).finite.core.turn.opponent = x.finite.core.turn.opponent
    rw [turn]
  unfold attackDutyOpening
  rw [Option.map_eq_none_iff, chooseExits_eq_none_iff, turn]
  split
  · rename_i h
    dsimp only [dutyExits, stableExitLists]
    rw [exits_eq_nil_iff, turn, h]
    rfl
  · rename_i h
    have defense : x.finite.core.turn = .defense := by
      cases kind : x.finite.core.turn with
      | attack => exact (h kind).elim
      | defense => rfl
    dsimp only [dutyExits, stableExitLists]
    rw [exits_eq_nil_iff, otherTurn, defense]
    rfl

/-- Score a stable interval from its start, before the first of its two passes. -/
def compileAttackDutyWait (g : Game B n) (changes : ∀ b, WaitBoard.PlacingChanges g b)
    (external : Resources) (x : Position B n)
    (clean : x.finite.core.koBan = Vector.replicate n false)
    (fresh : x.finite.revisit = none) (otherFresh : (WaitBoard.passed x.finite).revisit = none) : Continuation :=
  let phases := stable_phases clean fresh otherFresh
  let options := dutyExits g changes external x
  realizeAttackDuty g (waitNode (markPair x) ⟨phases.1.2, phases.2.2⟩ options.1 options.2)

/-- Permanent waiting uses the actual attack options, even when both exits lead to Ko. -/
theorem compileAttackDutyWait_pay (g : Game B n) (changes : ∀ b, WaitBoard.PlacingChanges g b)
    (external : Resources) (x : Position B n)
    (clean : x.finite.core.koBan = Vector.replicate n false)
    (fresh : x.finite.revisit = none) (otherFresh : (WaitBoard.passed x.finite).revisit = none) :
    permanentPay? (compileAttackDutyWait g changes external x clean fresh otherFresh) =
      some (attackDuty g (markPair x) (attackDutyOpening g changes external x)) := by
  unfold compileAttackDutyWait waitNode attackDutyOpening realizeAttackDuty
  dsimp only
  apply waitFromExits_pay

theorem compileAttackDutyWait_no_opening (g : Game B n) (changes : ∀ b, WaitBoard.PlacingChanges g b)
    (external : Resources) (x : Position B n)
    (clean : x.finite.core.koBan = Vector.replicate n false)
    (fresh : x.finite.revisit = none) (otherFresh : (WaitBoard.passed x.finite).revisit = none)
    (noAttack : ∀ p, g.place x.finite.core.board .attack p = none) :
    permanentPay? (compileAttackDutyWait g changes external x clean fresh otherFresh) = some .alive := by
  rw [compileAttackDutyWait_pay, (attackDutyOpening_none_iff g changes external x).mpr noAttack]
  rfl

end Golver.GameModel.WaitCompile
