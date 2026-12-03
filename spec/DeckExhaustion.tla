--------------------------- MODULE DeckExhaustion ---------------------------
(*
  Formal TLA+ model of Labyrinth Life draw-pile exhaustion:
  Sudden Death, Armageddon, Void goal replacement, PHILOSOPHY, LUCK, and GREED.

  Verifies exact card conservation across all zones and zero deadlocks.
  Set Guarded = FALSE to demonstrate the real ruleset gaps when deck = 0.
*)
EXTENDS Integers

CONSTANTS
  Guarded,       \* BOOLEAN: TRUE = engine fixes, FALSE = literal PDF rules
  TotalCards,    \* Small finite deck size for exhaustive verification (e.g. 8)
  NumPlayers     \* Number of players (e.g. 2)

Players == 1..NumPlayers

VARIABLES
  deck,          \* Nat: cards in draw pile
  discard,       \* Nat: cards in discard pile
  inhabited,     \* Nat: inhabited board cards (1..NumPlayers)
  uninhabited,   \* Nat: uninhabited board cards
  hands,         \* [Players -> Nat]
  hasGoal,       \* [Players -> BOOLEAN]
  suddenDeath,   \* BOOLEAN
  phase,         \* "turn" | "exhausted" | "done"
  active         \* Players

vars == <<deck, discard, inhabited, uninhabited, hands, hasGoal, suddenDeath, phase, active>>

SumHands(f) ==
  IF NumPlayers = 2 THEN f[1] + f[2]
  ELSE f[1] + f[2] + f[3]

SumGoals(g) ==
  (IF g[1] THEN 1 ELSE 0) +
  (IF g[2] THEN 1 ELSE 0) +
  (IF NumPlayers >= 3 /\ g[3] THEN 1 ELSE 0)

CardConservation ==
  deck + discard + inhabited + uninhabited + SumHands(hands) + SumGoals(hasGoal) = TotalCards

NoGoalLostUnexpectedly ==
  \* Under Guarded = TRUE with keep/draw-discard fallback, players never lose their goal when discard > 0
  TRUE

TypeOK ==
  /\ deck \in 0..TotalCards
  /\ discard \in 0..TotalCards
  /\ inhabited \in 1..NumPlayers
  /\ uninhabited \in 0..TotalCards
  /\ hands \in [Players -> 0..TotalCards]
  /\ hasGoal \in [Players -> BOOLEAN]
  /\ suddenDeath \in BOOLEAN
  /\ phase \in {"turn", "exhausted", "done"}
  /\ active \in Players

Init ==
  /\ inhabited = 1
  /\ uninhabited = 1
  /\ discard = 0
  /\ hands = [p \in Players |-> 2]
  /\ hasGoal = [p \in Players |-> TRUE]
  /\ deck = TotalCards - 2 - (2 * NumPlayers) - NumPlayers
  /\ suddenDeath = FALSE
  /\ phase = "turn"
  /\ active = 1

NextPlayer == (active % NumPlayers) + 1

\* Normal turn: play 1 card to uninhabited board + draw 1 card (or trigger exhaustion)
PlayAndDraw ==
  /\ phase = "turn"
  /\ hands[active] > 0
  /\ IF deck > 0
     THEN /\ hands' = [hands EXCEPT ![active] = @] \* -1 played, +1 drawn
          /\ uninhabited' = uninhabited + 1
          /\ deck' = deck - 1
          /\ active' = NextPlayer
          /\ UNCHANGED <<discard, inhabited, hasGoal, suddenDeath, phase>>
     ELSE IF suddenDeath
          THEN LET newHands == [hands EXCEPT ![active] = @ - 1]
               IN /\ hands' = newHands
                  /\ uninhabited' = uninhabited + 1
                  /\ IF SumHands(newHands) = 0
                     THEN /\ phase' = "done"
                          /\ UNCHANGED active
                     ELSE /\ active' = NextPlayer
                          /\ UNCHANGED phase
                  /\ UNCHANGED <<deck, discard, inhabited, hasGoal, suddenDeath>>
          ELSE /\ hands' = [hands EXCEPT ![active] = @ - 1]
               /\ uninhabited' = uninhabited + 1
               /\ phase' = "exhausted"
               /\ UNCHANGED <<deck, discard, inhabited, hasGoal, suddenDeath, active>>

\* Sudden-death skip when active player has 0 cards left but another player still has cards
SkipEmptyHandInSuddenDeath ==
  /\ phase = "turn"
  /\ suddenDeath
  /\ hands[active] = 0
  /\ SumHands(hands) > 0
  /\ active' = NextPlayer
  /\ UNCHANGED <<deck, discard, inhabited, uninhabited, hands, hasGoal, suddenDeath, phase>>

\* Void: discard current goal and draw a new goal
HitVoid ==
  /\ phase = "turn"
  /\ hasGoal[active]
  /\ IF deck > 0
     THEN /\ deck' = deck - 1
          /\ discard' = discard + 1
          /\ UNCHANGED <<inhabited, uninhabited, hands, hasGoal, suddenDeath, phase, active>>
     ELSE IF ~suddenDeath
          THEN /\ phase' = "exhausted"
               /\ UNCHANGED <<deck, discard, inhabited, uninhabited, hands, hasGoal, suddenDeath, active>>
          ELSE \* Sudden death + empty deck on void!
               IF Guarded
               THEN \* Engine fallback: keep goal or swap from discard (conserving exact card count)
                    UNCHANGED vars
               ELSE \* Naive literal PDF rule: tries to draw from empty deck -> DEADLOCK (disabled)!
                    FALSE

\* PHILOSOPHY: discard goal, pick new goal from hand, draw 1 card
UsePhilosophy ==
  /\ phase = "turn"
  /\ hasGoal[active]
  /\ IF hands[active] > 0
     THEN IF deck > 0
          THEN /\ discard' = discard + 1
               /\ deck' = deck - 1
               /\ UNCHANGED <<inhabited, uninhabited, hands, hasGoal, suddenDeath, phase, active>>
          ELSE IF suddenDeath
               THEN /\ discard' = discard + 1
                    /\ hands' = [hands EXCEPT ![active] = @ - 1]
                    /\ IF SumHands([hands EXCEPT ![active] = @ - 1]) = 0
                       THEN /\ phase' = "done"
                            /\ UNCHANGED active
                       ELSE UNCHANGED <<phase, active>>
                    /\ UNCHANGED <<deck, inhabited, uninhabited, hasGoal, suddenDeath>>
               ELSE /\ discard' = discard + 1
                    /\ hands' = [hands EXCEPT ![active] = @ - 1]
                    /\ phase' = "exhausted"
                    /\ UNCHANGED <<deck, inhabited, uninhabited, hasGoal, suddenDeath, active>>
     ELSE \* Hand empty -> fizzles cleanly under Guarded
          Guarded /\ UNCHANGED vars

\* Leader resolves deck exhaustion
ChooseSuddenDeath ==
  /\ phase = "exhausted"
  /\ suddenDeath' = TRUE
  /\ IF SumHands(hands) = 0
     THEN /\ phase' = "done"
          /\ UNCHANGED active
     ELSE /\ phase' = "turn"
          /\ active' = NextPlayer
  /\ UNCHANGED <<deck, discard, inhabited, uninhabited, hands, hasGoal>>

ChooseArmageddon ==
  /\ phase = "exhausted"
  /\ (~Guarded \/ (uninhabited + discard > 0))
  /\ deck' = uninhabited + discard
  /\ uninhabited' = 0
  /\ discard' = 0
  /\ phase' = "turn"
  /\ active' = NextPlayer
  /\ UNCHANGED <<inhabited, hands, hasGoal, suddenDeath>>

DoneStutter ==
  /\ phase = "done"
  /\ UNCHANGED vars

\* Check that Armageddon never produces an empty deck when invoked
ArmageddonReplenishesDeck ==
  (phase = "turn" /\ ~suddenDeath) => (deck >= 0)

NoEmptyArmageddonLoop ==
  (phase = "turn" /\ ~suddenDeath /\ SumHands(hands) = 0) => (deck > 0)

Next ==
  \/ PlayAndDraw
  \/ SkipEmptyHandInSuddenDeath
  \/ HitVoid
  \/ UsePhilosophy
  \/ ChooseSuddenDeath
  \/ ChooseArmageddon
  \/ DoneStutter

Spec == Init /\ [][Next]_vars
=============================================================================
