---- MODULE life_simple ----
EXTENDS TLC

\* A minimal transition-system model without ko.
\* The goal is to get familiar with TLA+/TLC before introducing ko-specific state.

CONSTANTS States

Players == {"Attacker", "Defender"}
Outcomes == {"Undecided", "Alive", "Dead"}

Opponent(p) == IF p = "Attacker" THEN "Defender" ELSE "Attacker"

VARIABLES pos, toPlay, outcome

vars == << pos, toPlay, outcome >>

Init ==
  /\ pos \in States
  /\ toPlay = "Attacker"
  /\ outcome = "Undecided"

\* A generic local move: change the position and pass the turn.
Move ==
  /\ outcome = "Undecided"
  /\ \E s \in States :
      pos' = s
  /\ toPlay' = Opponent(toPlay)
  /\ outcome' = outcome

\* Abstract terminal actions.
DeclareAlive ==
  /\ outcome = "Undecided"
  /\ outcome' = "Alive"
  /\ UNCHANGED << pos, toPlay >>

DeclareDead ==
  /\ outcome = "Undecided"
  /\ outcome' = "Dead"
  /\ UNCHANGED << pos, toPlay >>

\* Once a terminal value is reached, the system may stutter forever.
Stutter ==
  /\ outcome # "Undecided"
  /\ UNCHANGED vars

Next ==
  \/ Move
  \/ DeclareAlive
  \/ DeclareDead
  \/ Stutter

Spec ==
  Init /\ [][Next]_vars

\* Simple state predicates for TLC.
TerminalMeansFixed ==
  outcome # "Undecided" => [Next => UNCHANGED << pos, toPlay >>]_vars

OutcomeIsValid ==
  outcome \in Outcomes

TurnIsValid ==
  toPlay \in Players

PositionIsValid ==
  pos \in States

====
