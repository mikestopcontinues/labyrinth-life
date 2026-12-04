--------------------------- MODULE DeckExhaustion ---------------------------
(*
  Formal TLA+ model of Labyrinth Life draw-pile exhaustion across BOTH modes:
  1. Canonical (`ReshuffleMode = TRUE`):
     - When draw pile is empty and discard > 0, reshuffle discard into draw pile.
     - When draw pile = 0, discard = 0, and all hands = 0, game ends cleanly in a draw.
     - Void with deck = 0 and discard = 0 keeps current goal (zero deadlock).
  2. PDF Classic (`ReshuffleMode = FALSE`):
     - Sudden Death vs Armageddon choice; Guarded = FALSE reproduces the naive PDF
       empty-Armageddon loop bug (`NoEmptyArmageddonLoop`).
*)
EXTENDS Integers

CONSTANTS
  ReshuffleMode, \* BOOLEAN: TRUE = canonical reshuffle-discard, FALSE = PDF Sudden Death / Armageddon
  Guarded,       \* BOOLEAN: TRUE = guarded PDF mode, FALSE = naive literal PDF rules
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

\* Normal turn: play 1 card to uninhabited board (or replace uninhabited -> discard) + draw 1 card
PlayAndDraw ==
  /\ phase = "turn"
  /\ hands[active] > 0
  /\ IF deck > 0
     THEN /\ hands' = [hands EXCEPT ![active] = @] \* -1 played, +1 drawn
          /\ uninhabited' = uninhabited + 1
          /\ deck' = deck - 1
          /\ active' = NextPlayer
          /\ UNCHANGED <<discard, inhabited, hasGoal, suddenDeath, phase>>
     ELSE IF ReshuffleMode
          THEN IF discard > 0
               THEN \* Reshuffle discard into draw pile, then draw 1
                    /\ hands' = [hands EXCEPT ![active] = @]
                    /\ uninhabited' = uninhabited + 1
                    /\ deck' = discard - 1
                    /\ discard' = 0
                    /\ active' = NextPlayer
                    /\ UNCHANGED <<inhabited, hasGoal, suddenDeath, phase>>
               ELSE \* Both deck and discard are empty: no draw; draw game if all hands now empty
                    LET newHands == [hands EXCEPT ![active] = @ - 1]
                    IN /\ hands' = newHands
                       /\ uninhabited' = uninhabited + 1
                       /\ IF SumHands(newHands) = 0
                          THEN /\ phase' = "done"
                               /\ UNCHANGED active
                          ELSE /\ active' = NextPlayer
                               /\ UNCHANGED phase
                       /\ UNCHANGED <<deck, discard, inhabited, hasGoal, suddenDeath>>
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

\* Replacement overflow (Infinite Play Mat / bounded table): replace uninhabited card -> discard + draw
PlayReplaceAndDraw ==
  /\ ReshuffleMode
  /\ phase = "turn"
  /\ hands[active] > 0
  /\ uninhabited > 0
  /\ IF deck > 0
     THEN /\ hands' = [hands EXCEPT ![active] = @]
          /\ deck' = deck - 1
          /\ discard' = discard + 1
          /\ active' = NextPlayer
          /\ UNCHANGED <<inhabited, uninhabited, hasGoal, suddenDeath, phase>>
     ELSE \* Replaced card enters discard -> reshuffle discard (now >= 1) and draw 1!
          /\ hands' = [hands EXCEPT ![active] = @]
          /\ deck' = discard
          /\ discard' = 0
          /\ active' = NextPlayer
          /\ UNCHANGED <<inhabited, uninhabited, hasGoal, suddenDeath, phase>>

\* Skip empty hand when another player still has cards
SkipEmptyHand ==
  /\ phase = "turn"
  /\ (suddenDeath \/ (ReshuffleMode /\ deck = 0 /\ discard = 0))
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
     ELSE IF ReshuffleMode
          THEN IF discard > 0
               THEN \* Reshuffle discard -> draw new goal -> old goal goes to discard
                    /\ deck' = discard - 1
                    /\ discard' = 1
                    /\ UNCHANGED <<inhabited, uninhabited, hands, hasGoal, suddenDeath, phase, active>>
               ELSE \* Both deck and discard empty -> keep current goal cleanly
                    UNCHANGED vars
          ELSE IF ~suddenDeath
               THEN /\ phase' = "exhausted"
                    /\ UNCHANGED <<deck, discard, inhabited, uninhabited, hands, hasGoal, suddenDeath, active>>
               ELSE IF Guarded
                    THEN UNCHANGED vars
                    ELSE FALSE

\* PHILOSOPHY: discard goal, pick new goal from hand, draw 1 card
UsePhilosophy ==
  /\ phase = "turn"
  /\ hasGoal[active]
  /\ IF hands[active] > 0
     THEN IF deck > 0
          THEN /\ discard' = discard + 1
               /\ deck' = deck - 1
               /\ UNCHANGED <<inhabited, uninhabited, hands, hasGoal, suddenDeath, phase, active>>
          ELSE IF ReshuffleMode
               THEN \* Old goal enters discard, so discard + 1 >= 1 -> reshuffle and draw 1!
                    /\ deck' = discard
                    /\ discard' = 0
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
     ELSE (ReshuffleMode \/ Guarded) /\ UNCHANGED vars

\* Leader resolves deck exhaustion (PDF Classic mode only)
ChooseSuddenDeath ==
  /\ ~ReshuffleMode
  /\ phase = "exhausted"
  /\ suddenDeath' = TRUE
  /\ IF SumHands(hands) = 0
     THEN /\ phase' = "done"
          /\ UNCHANGED active
     ELSE /\ phase' = "turn"
          /\ active' = NextPlayer
  /\ UNCHANGED <<deck, discard, inhabited, uninhabited, hands, hasGoal>>

ChooseArmageddon ==
  /\ ~ReshuffleMode
  /\ phase = "exhausted"
  /\ (~Guarded \/ (uninhabited + discard > 0))
  /\ LET pool == uninhabited + discard
     IN IF Guarded /\ pool > 0
        THEN /\ deck' = pool - 1
             /\ hands' = [hands EXCEPT ![active] = @ + 1]
             /\ uninhabited' = 0
             /\ discard' = 0
             /\ phase' = "turn"
             /\ active' = NextPlayer
             /\ UNCHANGED <<inhabited, hasGoal, suddenDeath>>
        ELSE /\ deck' = pool
             /\ uninhabited' = 0
             /\ discard' = 0
             /\ phase' = "turn"
             /\ active' = NextPlayer
             /\ UNCHANGED <<inhabited, hands, hasGoal, suddenDeath>>

DoneStutter ==
  /\ phase = "done"
  /\ UNCHANGED vars

NoEmptyArmageddonLoop ==
  (phase = "turn" /\ ~suddenDeath /\ SumHands(hands) = 0) => (deck > 0 \/ (ReshuffleMode /\ discard > 0))

CanonicalNeverStallsExhausted ==
  ReshuffleMode => (phase /= "exhausted" /\ ~suddenDeath)

Next ==
  \/ PlayAndDraw
  \/ PlayReplaceAndDraw
  \/ SkipEmptyHand
  \/ HitVoid
  \/ UsePhilosophy
  \/ ChooseSuddenDeath
  \/ ChooseArmageddon
  \/ DoneStutter

Spec == Init /\ [][Next]_vars
=============================================================================
