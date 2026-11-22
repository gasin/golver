---- MODULE ko_core ----
EXTENDS Sequences, TLC, Integers

\* A small transition-system model for the ko semantics in docs/KO_HANDLING.md.
\* This model intentionally omits initiative / start-right handling.

CONSTANTS CoreStates, Points

Players == {"Attacker", "Defender"}
None == "None"

MoveKinds == {"Pass", "Local", "KoTake", "KoRetake"}
Outcomes == {"Undecided", "Alive", "Dead", "Ko"}

HistKey(s) == << s.core, s.toPlay, s.koBan, s.resourceDelta >>
CoreKey(s) == << s.core, s.toPlay, s.koBan >>

InitState ==
  [ core |-> CHOOSE c \in CoreStates : TRUE,
    toPlay |-> "Attacker",
    koBan |-> None,
    resourceDelta |-> 0,
    lastMove |-> "Local",
    outcome |-> "Undecided" ]

VARIABLES state, history

vars == << state, history >>

Init ==
  /\ state = InitState
  /\ history = << InitState >>

PassAction ==
  LET s == state IN
  /\ state' =
      [ s EXCEPT
          !.toPlay = IF s.toPlay = "Attacker" THEN "Defender" ELSE "Attacker",
          !.koBan = None,
          !.lastMove = "Pass" ]
  /\ history' = Append(history, state')

LocalAction ==
  LET s == state IN
  /\ \E c \in CoreStates :
      state' =
        [ s EXCEPT
            !.core = c,
            !.toPlay = IF s.toPlay = "Attacker" THEN "Defender" ELSE "Attacker",
            !.koBan = None,
            !.lastMove = "Local" ]
  /\ history' = Append(history, state')

\* Abstract ko-take: creates a ko ban at some point and toggles the turn.
KoTakeAction ==
  LET s == state IN
  /\ \E c \in CoreStates, p \in Points :
      state' =
        [ s EXCEPT
            !.core = c,
            !.toPlay = IF s.toPlay = "Attacker" THEN "Defender" ELSE "Attacker",
            !.koBan = p,
            !.lastMove = "KoTake" ]
  /\ history' = Append(history, state')

\* Abstract ko-retake: only available when koBan is active.
KoRetakeAction ==
  LET s == state IN
  /\ s.koBan # None
  /\ \E c \in CoreStates :
      state' =
        [ s EXCEPT
            !.core = c,
            !.toPlay = IF s.toPlay = "Attacker" THEN "Defender" ELSE "Attacker",
            !.resourceDelta =
              IF s.toPlay = "Defender"
                THEN s.resourceDelta + 1
                ELSE s.resourceDelta - 1,
            !.lastMove = "KoRetake" ]
  /\ history' = Append(history, state')

HasEarlierHistKey ==
  \E i \in 1..(Len(history) - 1) : HistKey(history[i]) = HistKey(state)

CoreIndices ==
  { i \in 1..(Len(history) - 1) : CoreKey(history[i]) = CoreKey(state) }

PrevSameCoreIndex ==
  IF CoreIndices = {}
    THEN 0
    ELSE CHOOSE i \in CoreIndices : \A j \in CoreIndices : j <= i

PrevSameCoreDelta ==
  IF PrevSameCoreIndex = 0
    THEN state.resourceDelta
    ELSE history[PrevSameCoreIndex].resourceDelta

\* Classification rule from KO_HANDLING:
\* - exact history repetition after ko-retake -> Ko
\* - same core with larger delta after ko-retake -> Dead
\* - same core with smaller delta after ko-retake -> Alive
Classify ==
  LET s == state IN
  /\ s.lastMove = "KoRetake"
  /\ IF HasEarlierHistKey
        THEN state' = [ s EXCEPT !.outcome = "Ko" ]
     ELSE IF PrevSameCoreIndex # 0 /\ s.resourceDelta > PrevSameCoreDelta
        THEN state' = [ s EXCEPT !.outcome = "Dead" ]
     ELSE IF PrevSameCoreIndex # 0 /\ s.resourceDelta < PrevSameCoreDelta
        THEN state' = [ s EXCEPT !.outcome = "Alive" ]
     ELSE UNCHANGED state
  /\ UNCHANGED history

Step ==
  \/ PassAction
  \/ LocalAction
  \/ KoTakeAction
  \/ KoRetakeAction
  \/ Classify

Spec ==
  Init /\ [][Step]_vars

\* Safety properties mirroring the current prose spec.
PassClearsKoBan ==
  \A i \in 2..Len(history) :
    history[i].lastMove = "Pass" => history[i].koBan = None

OnlyKoRetakeChangesDelta ==
  \A i \in 2..Len(history) :
    history[i].resourceDelta # history[i - 1].resourceDelta
      => history[i].lastMove = "KoRetake"

DeltaChangeDirection ==
  \A i \in 2..Len(history) :
    history[i].lastMove = "KoRetake" =>
      IF history[i - 1].toPlay = "Defender"
        THEN history[i].resourceDelta = history[i - 1].resourceDelta + 1
        ELSE history[i].resourceDelta = history[i - 1].resourceDelta - 1

OnlyKoTakeSetsKoBan ==
  \A i \in 2..Len(history) :
    history[i].koBan # None /\ history[i].lastMove # "KoTake"
      => history[i - 1].koBan # None

\* No non-ko-retake move may directly classify the position.
ClassificationRequiresKoRetake ==
  state.outcome # "Undecided" => state.lastMove = "KoRetake"

====
