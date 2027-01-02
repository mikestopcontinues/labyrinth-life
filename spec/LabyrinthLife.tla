--------------------------- MODULE LabyrinthLife ---------------------------
(*
  Formal TLA+ specification of the Labyrinth Life v13 14-phase turn lifecycle,
  action-labeled transitions, and exact card conservation across all zones.

  1:1 Phase alignment with `crates/lablife-rules/src/types.rs::GamePhase`:
    setup-goal, setup-place, setup-explorer, choose-turn-order, move,
    choose-void-goal, select-swapped-goal, pick-goal-from-hand, play-card,
    choose-power, resolve-power, charm-swap, trim-hand, game-over.

  Baked v13 invariants:
  - Reshuffle-discard only (no Sudden Death, Armageddon, or Open Market).
  - Unchosen Draw-2-Pick-1 candidates (Void, Chapters, Philosophy) go to discard.
  - Void Goal Swap supports BlindTop, Draw2Pick1, Draw1PickHand, and KeepGoalHand.
  - Philosophy supports DiscardBlindTop, DiscardDraw2Pick1, DiscardDraw1Hand, and KeepGoalHand.
  - Charm supports FlipOnly, FlipAndPeek, and PeekAndSwap (`charm-swap` phase).
*)
EXTENDS Integers

CONSTANTS
  TotalCards,
  NumPlayers

Players == 1..NumPlayers

Phases == {
  "setup-goal",
  "setup-place",
  "setup-explorer",
  "choose-turn-order",
  "move",
  "choose-void-goal",
  "select-swapped-goal",
  "pick-goal-from-hand",
  "play-card",
  "choose-power",
  "resolve-power",
  "charm-swap",
  "trim-hand",
  "game-over"
}

PostMovePhases == {
  "move",
  "choose-void-goal",
  "select-swapped-goal",
  "play-card",
  "choose-power",
  "resolve-power",
  "choose-turn-order",
  "trim-hand",
  "game-over"
}

PostPowerPhases == {
  "move",
  "play-card",
  "choose-turn-order",
  "choose-power",
  "resolve-power",
  "select-swapped-goal",
  "trim-hand",
  "game-over"
}

EndTurnPhases == {
  "choose-turn-order",
  "move",
  "play-card",
  "select-swapped-goal",
  "trim-hand",
  "game-over"
}

VARIABLES
  phase,            \* Exact 14-phase v13 GamePhase kind
  activePlayer,     \* 1..NumPlayers
  deckCount,        \* 0..TotalCards (includes in-flight drawn goal candidates)
  boardCount,       \* 0..TotalCards
  discardCount,     \* 0..TotalCards
  handCounts,       \* [Players -> 0..TotalCards]
  goalPresent,      \* [Players -> BOOLEAN]
  totalCards        \* Exact card total across all zones

vars == <<phase, activePlayer, deckCount, boardCount, discardCount, handCounts, goalPresent, totalCards>>

SumMap(f) ==
  IF NumPlayers = 2 THEN f[1] + f[2]
  ELSE IF NumPlayers = 3 THEN f[1] + f[2] + f[3]
  ELSE IF NumPlayers = 4 THEN f[1] + f[2] + f[3] + f[4]
  ELSE IF NumPlayers = 5 THEN f[1] + f[2] + f[3] + f[4] + f[5]
  ELSE f[1] + f[2] + f[3] + f[4] + f[5] + f[6]

CountGoals(g) ==
  (IF g[1] THEN 1 ELSE 0) +
  (IF g[2] THEN 1 ELSE 0) +
  (IF NumPlayers >= 3 /\ g[3] THEN 1 ELSE 0) +
  (IF NumPlayers >= 4 /\ g[4] THEN 1 ELSE 0) +
  (IF NumPlayers >= 5 /\ g[5] THEN 1 ELSE 0) +
  (IF NumPlayers >= 6 /\ g[6] THEN 1 ELSE 0)

ZoneSum(d, b, dis, h, g) ==
  d + b + dis + SumMap(h) + CountGoals(g)

TypeOK ==
  /\ phase \in Phases
  /\ activePlayer \in Players
  /\ deckCount \in 0..TotalCards
  /\ boardCount \in 0..TotalCards
  /\ discardCount \in 0..TotalCards
  /\ handCounts \in [Players -> 0..TotalCards]
  /\ goalPresent \in [Players -> BOOLEAN]
  /\ totalCards = TotalCards

CardConservation ==
  ZoneSum(deckCount, boardCount, discardCount, handCounts, goalPresent) = TotalCards

Init ==
  /\ phase = "setup-goal"
  /\ activePlayer = 1
  /\ boardCount = 0
  /\ discardCount = 0
  /\ handCounts = [p \in Players |-> 5]
  /\ goalPresent = [p \in Players |-> FALSE]
  /\ deckCount = TotalCards - (5 * NumPlayers)
  /\ totalCards = TotalCards

NextP == (activePlayer % NumPlayers) + 1

EndTurnDrawOrReshuffle(allowedPhases) ==
  \/ \* Direct draw 1
     /\ deckCount >= 1
     /\ deckCount' = deckCount - 1
     /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
     /\ activePlayer' \in {activePlayer, NextP}
     /\ phase' \in allowedPhases
     /\ UNCHANGED <<boardCount, discardCount, goalPresent, totalCards>>
  \/ \* Reshuffle discard into draw pile, then draw 1
     /\ deckCount = 0
     /\ discardCount >= 1
     /\ deckCount' = discardCount - 1
     /\ discardCount' = 0
     /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
     /\ activePlayer' \in {activePlayer, NextP}
     /\ phase' \in allowedPhases
     /\ UNCHANGED <<boardCount, goalPresent, totalCards>>
  \/ \* Reshuffle discard for chapter pivot (deckCount <= 1)
     /\ deckCount <= 1
     /\ discardCount >= 1
     /\ deckCount' = deckCount + discardCount
     /\ discardCount' = 0
     /\ activePlayer' = activePlayer
     /\ phase' = "select-swapped-goal"
     /\ UNCHANGED <<boardCount, handCounts, goalPresent, totalCards>>

\* --- SETUP ---

SetupGoal ==
  /\ phase = "setup-goal"
  /\ \E p \in Players :
       /\ ~goalPresent[p]
       /\ handCounts[p] > 0
       /\ goalPresent' = [goalPresent EXCEPT ![p] = TRUE]
       /\ handCounts' = [handCounts EXCEPT ![p] = @ - 1]
       /\ phase' = IF \A q \in Players : goalPresent'[q] THEN "setup-place" ELSE "setup-goal"
       /\ UNCHANGED <<activePlayer, deckCount, boardCount, discardCount, totalCards>>

SetupPlace ==
  /\ phase = "setup-place"
  /\ \A p \in Players : goalPresent[p]
  /\ \E p \in Players :
       /\ handCounts[p] > 3
       /\ handCounts' = [handCounts EXCEPT ![p] = @ - 1]
       /\ \/ /\ boardCount' = boardCount + 1
             /\ UNCHANGED discardCount
          \/ /\ discardCount' = discardCount + 1
             /\ UNCHANGED boardCount
       /\ phase' \in (IF \A q \in Players : handCounts'[q] = 3
                      THEN {"setup-explorer", "game-over"}
                      ELSE {"setup-place", "game-over"})
       /\ UNCHANGED <<activePlayer, deckCount, goalPresent, totalCards>>

SetupExplorer ==
  /\ phase = "setup-explorer"
  /\ \A p \in Players : goalPresent[p] /\ handCounts[p] = 3
  /\ phase' \in {"setup-explorer", "choose-turn-order", "move", "play-card"}
  /\ UNCHANGED <<activePlayer, deckCount, boardCount, discardCount, handCounts, goalPresent, totalCards>>

\* --- TURN ORDER ---

ChooseTurnOrder ==
  /\ phase = "choose-turn-order"
  /\ phase' \in {"move", "play-card"}
  /\ UNCHANGED <<activePlayer, deckCount, boardCount, discardCount, handCounts, goalPresent, totalCards>>

\* --- MOVEMENT (normal, Gusto, Command) ---

StepMove ==
  /\ phase = "move"
  /\ \/ /\ phase' \in PostMovePhases
        /\ activePlayer' \in {activePlayer, NextP}
        /\ UNCHANGED <<deckCount, boardCount, discardCount, handCounts, goalPresent, totalCards>>
     \/ /\ deckCount <= 1
        /\ discardCount > 0
        /\ deckCount' = deckCount + discardCount
        /\ discardCount' = 0
        /\ phase' \in {"move", "choose-void-goal", "select-swapped-goal"}
        /\ UNCHANGED <<activePlayer, boardCount, handCounts, goalPresent, totalCards>>
     \/ EndTurnDrawOrReshuffle(EndTurnPhases)

\* --- VOID GOAL CHOICE ---

ChooseVoidGoal ==
  /\ phase = "choose-void-goal"
  /\ \/ \* Keep goal or enter select-swapped-goal (Draw2Pick1)
        /\ phase' \in PostMovePhases
        /\ activePlayer' \in {activePlayer, NextP}
        /\ UNCHANGED <<deckCount, boardCount, discardCount, handCounts, goalPresent, totalCards>>
     \/ EndTurnDrawOrReshuffle(EndTurnPhases)
     \/ \* BlindTop immediate swap (old goal -> discard, draw 1)
        /\ \E p \in Players : goalPresent[p]
        /\ \/ /\ deckCount >= 1
              /\ deckCount' = deckCount - 1
              /\ discardCount' = discardCount + 1
              /\ UNCHANGED handCounts
           \/ /\ deckCount = 0
              /\ discardCount >= 1
              /\ deckCount' = discardCount - 1
              /\ discardCount' = 1
              /\ UNCHANGED handCounts
        /\ activePlayer' \in {activePlayer, NextP}
        /\ phase' \in PostMovePhases
        /\ UNCHANGED <<boardCount, goalPresent, totalCards>>
     \/ \* Draw1PickHand: discard old goal, draw 1 into hand, enter pick-goal-from-hand
        /\ \E p \in Players :
             /\ goalPresent[p]
             /\ \/ /\ deckCount >= 1
                   /\ deckCount' = deckCount - 1
                   /\ discardCount' = discardCount + 1
                   /\ handCounts' = [handCounts EXCEPT ![p] = @ + 1]
                   /\ goalPresent' = [goalPresent EXCEPT ![p] = FALSE]
                \/ /\ deckCount = 0
                   /\ deckCount' = discardCount
                   /\ discardCount' = 0
                   /\ handCounts' = [handCounts EXCEPT ![p] = @ + 1]
                   /\ goalPresent' = [goalPresent EXCEPT ![p] = FALSE]
        /\ activePlayer' = activePlayer
        /\ phase' = "pick-goal-from-hand"
        /\ UNCHANGED <<boardCount, totalCards>>
     \/ \* KeepGoalHand: move old goal into hand, enter pick-goal-from-hand (needs >= 1 other card)
        /\ \E p \in Players :
             /\ goalPresent[p]
             /\ handCounts[p] >= 1
             /\ handCounts' = [handCounts EXCEPT ![p] = @ + 1]
             /\ goalPresent' = [goalPresent EXCEPT ![p] = FALSE]
        /\ activePlayer' = activePlayer
        /\ phase' = "pick-goal-from-hand"
        /\ UNCHANGED <<deckCount, boardCount, discardCount, totalCards>>

\* --- SELECT SWAPPED GOAL (all unchosen Draw-2-Pick-1 cards -> discard) ---

SelectSwappedGoal ==
  /\ phase = "select-swapped-goal"
  /\ \/ \* Draw-2-Pick-1 (Void, ChapterPivot, or Philosophy): deck - 2, discard + 2
        /\ deckCount >= 2
        /\ \E p \in Players : goalPresent[p]
        /\ \/ /\ deckCount' = deckCount - 2
              /\ discardCount' = discardCount + 2
              /\ UNCHANGED handCounts
              /\ activePlayer' \in {activePlayer, NextP}
              /\ phase' \in PostMovePhases
           \/ /\ deckCount >= 3
              /\ deckCount' = deckCount - 3
              /\ discardCount' = discardCount + 2
              /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
              /\ activePlayer' \in {activePlayer, NextP}
              /\ phase' \in EndTurnPhases
           \/ /\ deckCount = 2
              /\ deckCount' = discardCount + 1
              /\ discardCount' = 0
              /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
              /\ activePlayer' \in {activePlayer, NextP}
              /\ phase' \in EndTurnPhases
        /\ UNCHANGED <<boardCount, goalPresent, totalCards>>
     \/ \* 1-candidate fallback
        /\ deckCount = 1
        /\ \E p \in Players : goalPresent[p]
        /\ deckCount' = 0
        /\ discardCount' = discardCount + 1
        /\ UNCHANGED <<handCounts, boardCount, goalPresent, totalCards>>
        /\ activePlayer' \in {activePlayer, NextP}
        /\ phase' \in PostMovePhases
     \/ \* Empty-pool safety exit
        /\ deckCount = 0
        /\ phase' \in {"move", "play-card", "choose-turn-order", "game-over"}
        /\ UNCHANGED <<activePlayer, deckCount, boardCount, discardCount, handCounts, goalPresent, totalCards>>

\* --- PICK GOAL FROM HAND (Void Draw1PickHand / KeepGoalHand, Phil DiscardDraw1Hand / KeepGoalHand) ---

PickGoalFromHand ==
  /\ phase = "pick-goal-from-hand"
  /\ \E p \in Players :
       /\ ~goalPresent[p]
       /\ handCounts[p] >= 1
       /\ goalPresent' = [goalPresent EXCEPT ![p] = TRUE]
       /\ \/ \* No end-turn draw (VoidMove, PlayFirst -> Move, SideHustle, or empty deck+discard)
             /\ handCounts' = [handCounts EXCEPT ![p] = @ - 1]
             /\ UNCHANGED <<deckCount, discardCount>>
             /\ activePlayer' \in {activePlayer, NextP}
             /\ phase' \in PostPowerPhases
          \/ \* Philosophy EndTurn draw (deck >= 1): hand - 1 + 1 = unchanged
             /\ p = activePlayer
             /\ deckCount >= 1
             /\ deckCount' = deckCount - 1
             /\ UNCHANGED <<discardCount, handCounts>>
             /\ activePlayer' \in {activePlayer, NextP}
             /\ phase' \in EndTurnPhases
          \/ \* Philosophy EndTurn reshuffle + draw (deck = 0, discard >= 1)
             /\ p = activePlayer
             /\ deckCount = 0
             /\ discardCount >= 1
             /\ deckCount' = discardCount - 1
             /\ discardCount' = 0
             /\ UNCHANGED handCounts
             /\ activePlayer' \in {activePlayer, NextP}
             /\ phase' \in EndTurnPhases
       /\ UNCHANGED <<boardCount, totalCards>>

\* --- PLAY CARD ---

PlayCard ==
  /\ phase = "play-card"
  /\ \/ /\ handCounts[activePlayer] > 0
        /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ - 1]
        /\ \/ /\ boardCount' = boardCount + 1
              /\ UNCHANGED discardCount
           \/ /\ discardCount' = discardCount + 1
              /\ UNCHANGED boardCount
        /\ phase' \in {"choose-power", "move", "play-card", "choose-turn-order", "game-over"}
        /\ activePlayer' \in (IF phase' = "choose-power" THEN {activePlayer} ELSE {activePlayer, NextP})
        /\ UNCHANGED <<deckCount, goalPresent, totalCards>>
     \/ /\ handCounts[activePlayer] = 0
        /\ activePlayer' \in {activePlayer, NextP}
        /\ phase' \in {"move", "choose-turn-order", "game-over"}
        /\ UNCHANGED <<deckCount, boardCount, discardCount, handCounts, goalPresent, totalCards>>

GreedReinventGoal ==
  /\ phase = "play-card"
  /\ handCounts[activePlayer] > 0
  /\ LET hadGoal == IF goalPresent[activePlayer] THEN 1 ELSE 0
     IN /\ goalPresent' = [goalPresent EXCEPT ![activePlayer] = TRUE]
        /\ \/ /\ discardCount' = discardCount + hadGoal
              /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ - 1]
              /\ activePlayer' \in {activePlayer, NextP}
              /\ phase' \in PostPowerPhases
              /\ UNCHANGED deckCount
           \/ /\ deckCount >= 1
              /\ deckCount' = deckCount - 1
              /\ discardCount' = discardCount + hadGoal
              /\ handCounts' = handCounts
              /\ activePlayer' \in {activePlayer, NextP}
              /\ phase' \in EndTurnPhases
           \/ /\ deckCount = 0
              /\ discardCount + hadGoal >= 1
              /\ deckCount' = discardCount + hadGoal - 1
              /\ discardCount' = 0
              /\ handCounts' = handCounts
              /\ activePlayer' \in {activePlayer, NextP}
              /\ phase' \in EndTurnPhases
        /\ UNCHANGED <<boardCount, totalCards>>

\* --- CHOOSE / DECLINE POWER ---

ChoosePower ==
  /\ phase = "choose-power"
  /\ \/ /\ phase' = "resolve-power"
        /\ UNCHANGED <<activePlayer, deckCount, boardCount, discardCount, handCounts, goalPresent, totalCards>>
     \/ /\ discardCount > 0
        /\ deckCount' = deckCount + discardCount
        /\ discardCount' = 0
        /\ phase' = "resolve-power"
        /\ UNCHANGED <<activePlayer, boardCount, handCounts, goalPresent, totalCards>>

DeclinePower ==
  /\ phase = "choose-power"
  /\ \/ /\ phase' \in PostPowerPhases
        /\ activePlayer' \in {activePlayer, NextP}
        /\ UNCHANGED <<deckCount, boardCount, discardCount, handCounts, goalPresent, totalCards>>
     \/ EndTurnDrawOrReshuffle(EndTurnPhases)

\* --- POWER RESOLUTION ---

PowerFizzle ==
  /\ phase = "resolve-power"
  /\ \/ /\ phase' \in PostPowerPhases
        /\ activePlayer' \in {activePlayer, NextP}
        /\ UNCHANGED <<deckCount, boardCount, discardCount, handCounts, goalPresent, totalCards>>
     \/ EndTurnDrawOrReshuffle(EndTurnPhases)

\* Curiosity, Charm (FlipOnly / FlipAndPeek), Gusto, Command,
\* Stealth (all 4 modes), Logic, Brawn, Deviance, Creativity, Sanctuary (self/perim/card),
\* Faith, Wit, Lust.
PowerNoCardDelta ==
  /\ phase = "resolve-power"
  /\ \/ /\ phase' \in PostPowerPhases
        /\ activePlayer' \in {activePlayer, NextP}
        /\ UNCHANGED <<deckCount, boardCount, discardCount, handCounts, goalPresent, totalCards>>
     \/ EndTurnDrawOrReshuffle(EndTurnPhases)

\* Charm PeekAndSwap enters `charm-swap` with zero card delta.
PowerCharmPeekSwap ==
  /\ phase = "resolve-power"
  /\ phase' = "charm-swap"
  /\ UNCHANGED <<activePlayer, deckCount, boardCount, discardCount, handCounts, goalPresent, totalCards>>

\* KNOW-HOW: remove-only (board -> discard), then optional end-turn draw/reshuffle
PowerKnowHow ==
  /\ phase = "resolve-power"
  /\ boardCount > 0
  /\ boardCount' = boardCount - 1
  /\ \/ /\ discardCount' = discardCount + 1
        /\ \/ /\ activePlayer' \in {activePlayer, NextP}
              /\ phase' \in PostPowerPhases
              /\ UNCHANGED <<deckCount, handCounts>>
           \/ /\ deckCount >= 1
              /\ deckCount' = deckCount - 1
              /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
              /\ activePlayer' \in {activePlayer, NextP}
              /\ phase' \in PostPowerPhases
     \/ /\ deckCount = 0
        /\ deckCount' = discardCount
        /\ discardCount' = 0
        /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
        /\ activePlayer' \in {activePlayer, NextP}
        /\ phase' \in PostPowerPhases
  /\ UNCHANGED <<goalPresent, totalCards>>

\* PHILOSOPHY: DiscardBlindTop, DiscardDraw2Pick1, DiscardDraw1Hand, or KeepGoalHand
PowerPhilosophy ==
  /\ phase = "resolve-power"
  /\ \/ \* DiscardBlindTop (and 1-card DiscardDraw2Pick1 fallback):
        \* discard old goal, draw 1 new goal (with optional reshuffle), then optional end-turn draw/reshuffle
        /\ goalPresent[activePlayer]
        /\ \/ \* deck >= 1, no end-turn draw
              /\ deckCount >= 1
              /\ deckCount' = deckCount - 1
              /\ discardCount' = discardCount + 1
              /\ UNCHANGED handCounts
           \/ \* deck >= 2, draw goal + end-turn draw
              /\ deckCount >= 2
              /\ deckCount' = deckCount - 2
              /\ discardCount' = discardCount + 1
              /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
           \/ \* deck = 1, draw goal then reshuffle discard+oldGoal and end-turn draw
              /\ deckCount = 1
              /\ deckCount' = discardCount
              /\ discardCount' = 0
              /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
           \/ \* deck = 0, discard >= 1, reshuffle + draw goal, no end-turn draw
              /\ deckCount = 0
              /\ discardCount >= 1
              /\ deckCount' = discardCount - 1
              /\ discardCount' = 1
              /\ UNCHANGED handCounts
           \/ \* deck = 0, discard >= 2, reshuffle + draw goal + end-turn draw
              /\ deckCount = 0
              /\ discardCount >= 2
              /\ deckCount' = discardCount - 2
              /\ discardCount' = 1
              /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
           \/ \* deck = 0, discard = 1, reshuffle + draw goal, then reshuffle oldGoal + end-turn draw
              /\ deckCount = 0
              /\ discardCount = 1
              /\ deckCount' = 0
              /\ discardCount' = 0
              /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
        /\ UNCHANGED <<boardCount, goalPresent, totalCards>>
        /\ activePlayer' \in {activePlayer, NextP}
        /\ phase' \in PostPowerPhases
     \/ \* DiscardDraw2Pick1: enter select-swapped-goal (with optional reshuffle)
        /\ goalPresent[activePlayer]
        /\ \/ /\ deckCount >= 2
              /\ UNCHANGED <<deckCount, discardCount>>
           \/ /\ deckCount < 2
              /\ discardCount > 0
              /\ deckCount' = deckCount + discardCount
              /\ discardCount' = 0
        /\ UNCHANGED <<boardCount, handCounts, goalPresent, totalCards>>
        /\ activePlayer' = activePlayer
        /\ phase' = "select-swapped-goal"
     \/ \* DiscardDraw1Hand: discard old goal, draw 1 into hand, enter pick-goal-from-hand
        /\ goalPresent[activePlayer]
        /\ \/ /\ deckCount >= 1
              /\ deckCount' = deckCount - 1
              /\ discardCount' = discardCount + 1
           \/ /\ deckCount = 0
              /\ deckCount' = discardCount
              /\ discardCount' = 0
        /\ goalPresent' = [goalPresent EXCEPT ![activePlayer] = FALSE]
        /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
        /\ activePlayer' = activePlayer
        /\ phase' = "pick-goal-from-hand"
        /\ UNCHANGED <<boardCount, totalCards>>
     \/ \* KeepGoalHand: move old goal into hand, enter pick-goal-from-hand (needs >= 1 other card)
        /\ goalPresent[activePlayer]
        /\ handCounts[activePlayer] >= 1
        /\ goalPresent' = [goalPresent EXCEPT ![activePlayer] = FALSE]
        /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
        /\ activePlayer' = activePlayer
        /\ phase' = "pick-goal-from-hand"
        /\ UNCHANGED <<deckCount, boardCount, discardCount, totalCards>>

\* LUCK: Draw2Keep3 / Draw3Keep3 / ReplaceHand
PowerLuck ==
  /\ phase = "resolve-power"
  /\ \/ \E drawn \in 1..3 :
          /\ deckCount >= drawn
          /\ deckCount' = deckCount - drawn
          /\ UNCHANGED discardCount
          /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + drawn]
          /\ activePlayer' \in {activePlayer, NextP}
          /\ phase' \in PostPowerPhases
     \/ /\ deckCount < 3
        /\ discardCount > 0
        /\ \E drawn \in 1..3 :
             /\ drawn <= deckCount + discardCount
             /\ deckCount' = deckCount + discardCount - drawn
             /\ discardCount' = 0
             /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + drawn]
             /\ activePlayer' \in {activePlayer, NextP}
             /\ phase' \in PostPowerPhases
     \/ \* ReplaceHand: discard entire hand, draw up to 3 (or reshuffle)
        LET h == handCounts[activePlayer]
        IN /\ \E drawn \in 0..3 :
                /\ drawn <= deckCount + discardCount + h
                /\ \/ /\ deckCount >= drawn
                      /\ deckCount' = deckCount - drawn
                      /\ discardCount' = discardCount + h
                   \/ /\ deckCount < drawn
                      /\ deckCount' = deckCount + discardCount + h - drawn
                      /\ discardCount' = 0
                /\ handCounts' = [handCounts EXCEPT ![activePlayer] = drawn]
           /\ activePlayer' \in {activePlayer, NextP}
           /\ phase' \in PostPowerPhases
  /\ UNCHANGED <<boardCount, goalPresent, totalCards>>

\* GREED: draw 1..2 cards (direct or reshuffle)
PowerGreed ==
  /\ phase = "resolve-power"
  /\ \/ \E drawn \in 1..2 :
          /\ deckCount >= drawn
          /\ deckCount' = deckCount - drawn
          /\ UNCHANGED discardCount
          /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + drawn]
          /\ activePlayer' \in {activePlayer, NextP}
          /\ phase' \in PostPowerPhases
     \/ /\ deckCount <= 1
        /\ discardCount > 0
        /\ \E drawn \in 1..2 :
             /\ drawn <= deckCount + discardCount
             /\ deckCount' = deckCount + discardCount - drawn
             /\ discardCount' = 0
             /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + drawn]
             /\ activePlayer' \in {activePlayer, NextP}
             /\ phase' \in PostPowerPhases
     \/ /\ deckCount = 0
        /\ discardCount = 0
        /\ activePlayer' \in {activePlayer, NextP}
        /\ phase' \in PostPowerPhases
        /\ UNCHANGED <<deckCount, discardCount, handCounts>>
  /\ UNCHANGED <<boardCount, goalPresent, totalCards>>

\* --- CHARM SWAP (equal-count 1-for-1 trade or skip; exact card conservation) ---

CharmSwap ==
  /\ phase = "charm-swap"
  /\ \/ \* Skip or 1-for-1 swap (zero card count delta across all zones)
        /\ phase' \in PostPowerPhases
        /\ activePlayer' \in {activePlayer, NextP}
        /\ UNCHANGED <<deckCount, boardCount, discardCount, handCounts, goalPresent, totalCards>>
     \/ EndTurnDrawOrReshuffle(EndTurnPhases)

\* --- HAND TRIM ---

DiscardHandCard ==
  /\ phase = "trim-hand"
  /\ \/ /\ handCounts[activePlayer] > 0
        /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ - 1]
        /\ discardCount' = discardCount + 1
        /\ activePlayer' \in {activePlayer, NextP}
        /\ phase' \in PostPowerPhases
        /\ UNCHANGED <<deckCount, boardCount, goalPresent, totalCards>>
     \/ /\ handCounts[activePlayer] = 0
        /\ activePlayer' \in {activePlayer, NextP}
        /\ phase' \in {"choose-turn-order", "move", "play-card", "game-over"}
        /\ UNCHANGED <<deckCount, boardCount, discardCount, handCounts, goalPresent, totalCards>>

DoneStutter ==
  /\ phase = "game-over"
  /\ UNCHANGED vars

Next ==
  \/ SetupGoal
  \/ SetupPlace
  \/ SetupExplorer
  \/ ChooseTurnOrder
  \/ StepMove
  \/ ChooseVoidGoal
  \/ SelectSwappedGoal
  \/ PickGoalFromHand
  \/ PlayCard
  \/ GreedReinventGoal
  \/ ChoosePower
  \/ DeclinePower
  \/ PowerFizzle
  \/ PowerNoCardDelta
  \/ PowerCharmPeekSwap
  \/ PowerKnowHow
  \/ PowerPhilosophy
  \/ PowerLuck
  \/ PowerGreed
  \/ CharmSwap
  \/ DiscardHandCard
  \/ DoneStutter

Spec == Init /\ [][Next]_vars
=============================================================================
