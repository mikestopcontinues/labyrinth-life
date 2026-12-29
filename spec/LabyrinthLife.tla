--------------------------- MODULE LabyrinthLife ---------------------------
(*
  Tight, executable formal TLA+ specification of the Labyrinth Life 14-phase turn
  lifecycle, action-labeled transitions, and exact per-power card conservation.

  Used for:
  1. Exhaustive small-deck model checking (`everystate -config spec/LabyrinthLifeSmall.cfg spec/LabyrinthLife.tla`)
  2. Large-deck random simulation (`everystate -simulate num=200 -depth 100 spec/LabyrinthLife.tla`)
  3. Direct action-labeled trace conformance checking (`everystate conform`)
     against live runs of @lablife/engine.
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
  "play-card",
  "choose-power",
  "resolve-power",
  "draft-market",
  "trim-hand",
  "draw-exhausted",
  "game-over"
}

TurnStartPhases == {"choose-turn-order", "move", "play-card"}

PostMovePhases == {
  "move",
  "choose-void-goal",
  "select-swapped-goal",
  "play-card",
  "choose-power",
  "resolve-power",
  "choose-turn-order",
  "draft-market",
  "trim-hand",
  "draw-exhausted",
  "game-over"
}

PostPowerPhases == {
  "move",
  "play-card",
  "choose-turn-order",
  "choose-power",
  "resolve-power",
  "draft-market",
  "select-swapped-goal",
  "trim-hand",
  "draw-exhausted",
  "game-over"
}

EndTurnPhases == {
  "choose-turn-order",
  "move",
  "play-card",
  "select-swapped-goal",
  "trim-hand",
  "draft-market",
  "game-over"
}

VARIABLES
  phase,            \* Exact 14-phase GamePhase kind
  activePlayer,     \* 1..NumPlayers
  deckCount,        \* 0..TotalCards (includes in-flight drawn goal candidates)
  boardCount,       \* 0..TotalCards
  discardCount,     \* 0..TotalCards
  faceUpSupplyCount,\* 0..3 face-up Crossroads or OpenMarket supply
  suddenDeath,      \* BOOLEAN (monotone)
  handCounts,       \* [Players -> 0..TotalCards]
  goalPresent,      \* [Players -> BOOLEAN]
  totalCards        \* Exact card total across all zones

vars == <<phase, activePlayer, deckCount, boardCount, discardCount, suddenDeath, handCounts, goalPresent, faceUpSupplyCount, totalCards>>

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

ZoneSum(d, b, dis, cr, h, g) ==
  d + b + dis + cr + SumMap(h) + CountGoals(g)

TypeOK ==
  /\ phase \in Phases
  /\ activePlayer \in Players
  /\ deckCount \in 0..TotalCards
  /\ boardCount \in 0..TotalCards
  /\ discardCount \in 0..TotalCards
  /\ faceUpSupplyCount \in 0..3
  /\ suddenDeath \in BOOLEAN
  /\ handCounts \in [Players -> 0..TotalCards]
  /\ goalPresent \in [Players -> BOOLEAN]
  /\ totalCards = TotalCards

CardConservation ==
  ZoneSum(deckCount, boardCount, discardCount, faceUpSupplyCount, handCounts, goalPresent) = TotalCards

Init ==
  /\ phase = "setup-goal"
  /\ activePlayer = 1
  /\ boardCount = 0
  /\ discardCount = 0
  /\ faceUpSupplyCount \in {0, 2, 3}
  /\ suddenDeath = FALSE
  /\ handCounts = [p \in Players |-> 5]
  /\ goalPresent = [p \in Players |-> FALSE]
  /\ deckCount = TotalCards - (5 * NumPlayers) - faceUpSupplyCount
  /\ totalCards = TotalCards

NextP == (activePlayer % NumPlayers) + 1

ExhaustOK(p, d, sd) == (p = "draw-exhausted") => (d = 0 /\ ~sd)

\* Shared end-turn draw / reshuffle-draw helper (zero board/supply/goal delta)
EndTurnDrawOrReshuffle(allowedPhases) ==
  \/ \* Direct draw 1 from deck
     /\ ~suddenDeath
     /\ deckCount >= 1
     /\ deckCount' = deckCount - 1
     /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
     /\ activePlayer' \in {activePlayer, NextP}
     /\ phase' \in allowedPhases
     /\ UNCHANGED <<boardCount, discardCount, suddenDeath, goalPresent, faceUpSupplyCount, totalCards>>
  \/ \* Reshuffle discard into deck and draw 1 (or chapter pivot / overdrive win)
     /\ ~suddenDeath
     /\ deckCount = 0
     /\ discardCount >= 1
     /\ deckCount' = discardCount - 1
     /\ discardCount' = 0
     /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
     /\ activePlayer' \in {activePlayer, NextP}
     /\ phase' \in allowedPhases
     /\ UNCHANGED <<boardCount, suddenDeath, goalPresent, faceUpSupplyCount, totalCards>>
  \/ \* Reshuffle discard for end-turn chapter pivot (deckCount < 2) + optional draw
     /\ ~suddenDeath
     /\ deckCount <= 1
     /\ discardCount >= 1
     /\ \/ /\ deckCount' = deckCount + discardCount
           /\ discardCount' = 0
           /\ UNCHANGED handCounts
           /\ activePlayer' = activePlayer
           /\ phase' \in {"select-swapped-goal", "game-over"}
        \/ /\ deckCount + discardCount >= 1
           /\ deckCount' = deckCount + discardCount - 1
           /\ discardCount' = 0
           /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
           /\ activePlayer' \in {activePlayer, NextP}
           /\ phase' \in allowedPhases
     /\ UNCHANGED <<boardCount, suddenDeath, goalPresent, faceUpSupplyCount, totalCards>>
  \/ \* Single-card chapter pivot swap at end of turn (no interactive choice when deck = 1)
     /\ deckCount >= 1
     /\ \E p \in Players : goalPresent[p]
     /\ \/ /\ deckCount' = deckCount - 1
           /\ discardCount' = discardCount + 1
           /\ UNCHANGED handCounts
        \/ /\ ~suddenDeath
           /\ deckCount >= 2
           /\ deckCount' = deckCount - 2
           /\ discardCount' = discardCount + 1
           /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
     /\ activePlayer' \in {activePlayer, NextP}
     /\ phase' \in allowedPhases
     /\ UNCHANGED <<boardCount, suddenDeath, goalPresent, faceUpSupplyCount, totalCards>>

\* --- SETUP ---

SetupGoal ==
  /\ phase = "setup-goal"
  /\ \E p \in Players :
       /\ ~goalPresent[p]
       /\ handCounts[p] > 0
       /\ goalPresent' = [goalPresent EXCEPT ![p] = TRUE]
       /\ handCounts' = [handCounts EXCEPT ![p] = @ - 1]
       /\ phase' = IF \A q \in Players : goalPresent'[q] THEN "setup-place" ELSE "setup-goal"
       /\ UNCHANGED <<activePlayer, deckCount, boardCount, discardCount, suddenDeath, faceUpSupplyCount, totalCards>>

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
       /\ UNCHANGED <<activePlayer, deckCount, suddenDeath, goalPresent, faceUpSupplyCount, totalCards>>

SetupExplorer ==
  /\ phase = "setup-explorer"
  /\ \A p \in Players : goalPresent[p] /\ handCounts[p] = 3
  /\ phase' \in {"setup-explorer", "choose-turn-order", "move", "play-card"}
  /\ UNCHANGED <<activePlayer, deckCount, boardCount, discardCount, suddenDeath, handCounts, goalPresent, faceUpSupplyCount, totalCards>>

\* --- TURN ORDER, AVATAR, MID-STRIDE ---

ChooseTurnOrder ==
  /\ phase = "choose-turn-order"
  /\ phase' \in {"move", "play-card"}
  /\ UNCHANGED <<activePlayer, deckCount, boardCount, discardCount, suddenDeath, handCounts, goalPresent, faceUpSupplyCount, totalCards>>

UseAvatarAbility ==
  /\ phase \in {"choose-turn-order", "move", "play-card"}
  /\ UNCHANGED vars

PauseMoveToPlay ==
  /\ phase = "move"
  /\ phase' = "play-card"
  /\ UNCHANGED <<activePlayer, deckCount, boardCount, discardCount, suddenDeath, handCounts, goalPresent, faceUpSupplyCount, totalCards>>

\* --- MOVEMENT (regular turn, GUSTO, COMMAND) ---

StepMove ==
  /\ phase = "move"
  /\ \/ \* Step without card delta (including dead-end, void-keep, optional-swap entry, exhaustion, or win)
        /\ phase' \in PostMovePhases
        /\ activePlayer' \in {activePlayer, NextP}
        /\ suddenDeath' \in (IF deckCount = 0 THEN {suddenDeath, TRUE} ELSE {suddenDeath})
        /\ (phase' = "draw-exhausted" => ~suddenDeath /\ deckCount = 0)
        /\ (phase' = "draft-market" => faceUpSupplyCount > 0 \/ (~suddenDeath' /\ deckCount > 0))
        /\ UNCHANGED <<deckCount, boardCount, discardCount, handCounts, goalPresent, faceUpSupplyCount, totalCards>>
     \/ \* Reshuffle discard into deck (before optional void swap or overdrive victory)
        /\ ~suddenDeath
        /\ deckCount <= 1
        /\ discardCount > 0
        /\ deckCount' = deckCount + discardCount
        /\ discardCount' = 0
        /\ phase' \in {"move", "choose-void-goal", "select-swapped-goal", "game-over"}
        /\ UNCHANGED <<activePlayer, boardCount, suddenDeath, handCounts, goalPresent, faceUpSupplyCount, totalCards>>
     \/ \* End of move draws 1 card (direct or reshuffle)
        EndTurnDrawOrReshuffle(EndTurnPhases)
     \/ \* Auto-replace Void goal (draw 1, discard old goal, optional end-turn draw or reshuffle)
        /\ \E p \in Players : goalPresent[p]
        /\ \/ /\ deckCount >= 1
              /\ deckCount' = deckCount - 1
              /\ discardCount' = discardCount + 1
              /\ UNCHANGED <<handCounts, suddenDeath>>
              /\ activePlayer' \in {activePlayer, NextP}
              /\ phase' \in PostMovePhases
              /\ ExhaustOK(phase', deckCount', suddenDeath)
           \/ /\ ~suddenDeath
              /\ deckCount >= 2
              /\ deckCount' = deckCount - 2
              /\ discardCount' = discardCount + 1
              /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
              /\ activePlayer' \in {activePlayer, NextP}
              /\ phase' \in EndTurnPhases
              /\ UNCHANGED suddenDeath
           \/ /\ ~suddenDeath
              /\ deckCount = 0
              /\ discardCount >= 1
              /\ \/ /\ deckCount' = discardCount - 1
                    /\ discardCount' = 1
                    /\ UNCHANGED handCounts
                    /\ activePlayer' = activePlayer
                    /\ phase' \in PostMovePhases
                    /\ ExhaustOK(phase', deckCount', suddenDeath)
                 \/ /\ discardCount >= 2
                    /\ deckCount' = discardCount - 2
                    /\ discardCount' = 1
                    /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
                    /\ activePlayer' \in {activePlayer, NextP}
                    /\ phase' \in EndTurnPhases
                 \/ /\ discardCount = 1
                    /\ deckCount' = 0
                    /\ discardCount' = 0
                    /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
                    /\ activePlayer' \in {activePlayer, NextP}
                    /\ phase' \in EndTurnPhases
              /\ UNCHANGED suddenDeath
        /\ UNCHANGED <<boardCount, goalPresent, faceUpSupplyCount, totalCards>>
     \/ \* Sudden Death auto-replace Void drops goal when deck is empty
        /\ deckCount = 0
        /\ suddenDeath
        /\ \E p \in Players :
             /\ goalPresent[p]
             /\ goalPresent' = [goalPresent EXCEPT ![p] = FALSE]
             /\ discardCount' = discardCount + 1
             /\ activePlayer' \in {activePlayer, NextP}
             /\ phase' \in {"move", "play-card", "choose-power", "resolve-power", "choose-turn-order", "game-over"}
             /\ UNCHANGED <<deckCount, boardCount, suddenDeath, handCounts, faceUpSupplyCount, totalCards>>
     \/ \* Crossroads refill before entering select-swapped-goal on ReplaceGoal void
        /\ faceUpSupplyCount < 3
        /\ LET need == 3 - faceUpSupplyCount
           IN \/ /\ deckCount >= need
                 /\ deckCount' = deckCount - need
                 /\ faceUpSupplyCount' = 3
                 /\ UNCHANGED discardCount
              \/ /\ deckCount < need
                 /\ deckCount > 0
                 /\ deckCount' = 0
                 /\ faceUpSupplyCount' = faceUpSupplyCount + deckCount
                 /\ UNCHANGED discardCount
              \/ /\ deckCount < need
                 /\ ~suddenDeath
                 /\ discardCount > 0
                 /\ LET tot == deckCount + discardCount
                        take == IF tot >= need THEN need ELSE tot
                    IN /\ deckCount' = tot - take
                       /\ discardCount' = 0
                       /\ faceUpSupplyCount' = faceUpSupplyCount + take
        /\ phase' \in {"select-swapped-goal", "move", "draw-exhausted", "game-over"}
        /\ UNCHANGED <<activePlayer, boardCount, suddenDeath, handCounts, goalPresent, totalCards>>

\* --- VOID GOAL CHOICE ---

ChooseVoidGoal ==
  /\ phase = "choose-void-goal"
  /\ \/ \* Keep goal OR enter select-swapped-goal (candidates counted in deckCount) OR exhaust
        /\ phase' \in PostMovePhases
        /\ activePlayer' \in {activePlayer, NextP}
        /\ suddenDeath' \in (IF deckCount = 0 THEN {suddenDeath, TRUE} ELSE {suddenDeath})
        /\ (phase' = "draw-exhausted" => ~suddenDeath /\ deckCount = 0)
        /\ (phase' = "draft-market" => faceUpSupplyCount > 0 \/ (~suddenDeath' /\ deckCount > 0))
        /\ UNCHANGED <<deckCount, boardCount, discardCount, handCounts, goalPresent, faceUpSupplyCount, totalCards>>
     \/ \* Keep goal on last move step -> end-turn draw
        EndTurnDrawOrReshuffle(EndTurnPhases)
     \/ \* Reshuffle discard before drawing 2 candidates / refilling Crossroads
        /\ ~suddenDeath
        /\ deckCount <= 1
        /\ discardCount > 0
        /\ deckCount' = deckCount + discardCount
        /\ discardCount' = 0
        /\ phase' \in {"select-swapped-goal", "move", "game-over"}
        /\ UNCHANGED <<activePlayer, boardCount, suddenDeath, handCounts, goalPresent, faceUpSupplyCount, totalCards>>
     \/ \* Crossroads refill on entering select-swapped-goal
        /\ faceUpSupplyCount < 3
        /\ LET need == 3 - faceUpSupplyCount
           IN \/ /\ deckCount >= need
                 /\ deckCount' = deckCount - need
                 /\ faceUpSupplyCount' = 3
                 /\ UNCHANGED discardCount
              \/ /\ deckCount < need
                 /\ deckCount > 0
                 /\ deckCount' = 0
                 /\ faceUpSupplyCount' = faceUpSupplyCount + deckCount
                 /\ UNCHANGED discardCount
              \/ /\ deckCount < need
                 /\ ~suddenDeath
                 /\ discardCount > 0
                 /\ LET tot == deckCount + discardCount
                        take == IF tot >= need THEN need ELSE tot
                    IN /\ deckCount' = tot - take
                       /\ discardCount' = 0
                       /\ faceUpSupplyCount' = faceUpSupplyCount + take
        /\ phase' \in {"select-swapped-goal", "move", "draw-exhausted", "game-over"}
        /\ UNCHANGED <<activePlayer, boardCount, suddenDeath, handCounts, goalPresent, totalCards>>
     \/ \* Single-card immediate goal swap (+ optional end-turn draw or reshuffle)
        /\ \E p \in Players : goalPresent[p]
        /\ \/ /\ deckCount >= 1
              /\ deckCount' = deckCount - 1
              /\ discardCount' = discardCount + 1
              /\ UNCHANGED <<handCounts, suddenDeath>>
              /\ activePlayer' \in {activePlayer, NextP}
              /\ phase' \in PostMovePhases
              /\ ExhaustOK(phase', deckCount', suddenDeath)
           \/ /\ ~suddenDeath
              /\ deckCount >= 2
              /\ deckCount' = deckCount - 2
              /\ discardCount' = discardCount + 1
              /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
              /\ activePlayer' \in {activePlayer, NextP}
              /\ phase' \in EndTurnPhases
              /\ UNCHANGED suddenDeath
           \/ /\ ~suddenDeath
              /\ deckCount = 0
              /\ discardCount >= 1
              /\ \/ /\ deckCount' = discardCount - 1
                    /\ discardCount' = 1
                    /\ UNCHANGED handCounts
                    /\ activePlayer' = activePlayer
                    /\ phase' \in PostMovePhases
                    /\ ExhaustOK(phase', deckCount', suddenDeath)
                 \/ /\ discardCount >= 2
                    /\ deckCount' = discardCount - 2
                    /\ discardCount' = 1
                    /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
                    /\ activePlayer' \in {activePlayer, NextP}
                    /\ phase' \in EndTurnPhases
                 \/ /\ discardCount = 1
                    /\ deckCount' = 0
                    /\ discardCount' = 0
                    /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
                    /\ activePlayer' \in {activePlayer, NextP}
                    /\ phase' \in EndTurnPhases
              /\ UNCHANGED suddenDeath
        /\ UNCHANGED <<boardCount, goalPresent, faceUpSupplyCount, totalCards>>
     \/ \* Sudden Death discard goal when deck is empty
        /\ deckCount = 0
        /\ suddenDeath
        /\ \E p \in Players :
             /\ goalPresent[p]
             /\ goalPresent' = [goalPresent EXCEPT ![p] = FALSE]
             /\ discardCount' = discardCount + 1
             /\ activePlayer' \in {activePlayer, NextP}
             /\ phase' \in {"move", "play-card", "choose-power", "resolve-power", "choose-turn-order", "game-over"}
             /\ UNCHANGED <<deckCount, boardCount, suddenDeath, handCounts, faceUpSupplyCount, totalCards>>

\* --- SELECT SWAPPED GOAL (draw2-pick1, Crossroads3, Chapters pivot) ---

SelectSwappedGoal ==
  /\ phase = "select-swapped-goal"
  /\ \/ \* Draw2-pick1 void swap (deck - 2, discard + 2; optional end-turn draw or reshuffle)
        /\ deckCount >= 2
        /\ \E p \in Players : goalPresent[p]
        /\ \/ /\ deckCount' = deckCount - 2
              /\ discardCount' = discardCount + 2
              /\ activePlayer' \in {activePlayer, NextP}
              /\ phase' \in PostMovePhases
              /\ suddenDeath' \in {suddenDeath, TRUE}
              /\ UNCHANGED handCounts
           \/ /\ ~suddenDeath
              /\ deckCount >= 3
              /\ deckCount' = deckCount - 3
              /\ discardCount' = discardCount + 2
              /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
              /\ activePlayer' \in {activePlayer, NextP}
              /\ phase' \in EndTurnPhases
              /\ UNCHANGED suddenDeath
           \/ /\ ~suddenDeath
              /\ deckCount = 2
              /\ deckCount' = discardCount + 1
              /\ discardCount' = 0
              /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
              /\ activePlayer' \in {activePlayer, NextP}
              /\ phase' \in EndTurnPhases
              /\ UNCHANGED suddenDeath
        /\ UNCHANGED <<boardCount, goalPresent, faceUpSupplyCount, totalCards>>
     \/ \* Chapter pivot (unchosen card returns to bottom of deck -> net deck - 1, discard + 1)
        \* or 1-candidate drawn goal swap (plus optional chained chapter reshuffle or end-turn draw)
        /\ deckCount >= 1
        /\ \E p \in Players : goalPresent[p]
        /\ \/ /\ deckCount' = deckCount - 1
              /\ discardCount' = discardCount + 1
              /\ UNCHANGED <<handCounts, suddenDeath>>
              /\ activePlayer' \in {activePlayer, NextP}
              /\ phase' \in PostMovePhases
           \/ /\ ~suddenDeath
              /\ deckCount >= 2
              /\ deckCount' = deckCount - 2
              /\ discardCount' = discardCount + 1
              /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
              /\ activePlayer' \in {activePlayer, NextP}
              /\ phase' \in EndTurnPhases
              /\ UNCHANGED suddenDeath
           \/ /\ ~suddenDeath
              /\ deckCount <= 2
              /\ deckCount' = deckCount + discardCount
              /\ discardCount' = 0
              /\ UNCHANGED <<handCounts, suddenDeath>>
              /\ activePlayer' \in {activePlayer, NextP}
              /\ phase' \in {"select-swapped-goal", "game-over"}
        /\ UNCHANGED <<boardCount, goalPresent, faceUpSupplyCount, totalCards>>
     \/ \* Crossroads3 pick (remove 1 from supply, discard old goal, refill supply up to 3)
        /\ faceUpSupplyCount >= 1
        /\ \E p \in Players : goalPresent[p]
        /\ LET c1 == faceUpSupplyCount - 1
               dis1 == discardCount + 1
               need == 3 - c1
           IN \/ LET take == IF deckCount >= need THEN need ELSE deckCount
                     d2 == deckCount - take
                     c2 == c1 + take
                 IN /\ \/ /\ deckCount' = d2
                          /\ discardCount' = dis1
                          /\ faceUpSupplyCount' = c2
                          /\ activePlayer' \in {activePlayer, NextP}
                          /\ phase' \in PostMovePhases
                          /\ suddenDeath' \in {suddenDeath, TRUE}
                          /\ UNCHANGED handCounts
                       \/ /\ ~suddenDeath
                          /\ d2 > 0
                          /\ deckCount' = d2 - 1
                          /\ discardCount' = dis1
                          /\ faceUpSupplyCount' = c2
                          /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
                          /\ activePlayer' \in {activePlayer, NextP}
                          /\ phase' \in EndTurnPhases
                          /\ UNCHANGED suddenDeath
                       \/ /\ ~suddenDeath
                          /\ d2 = 0
                          /\ deckCount' = dis1 - 1
                          /\ discardCount' = 0
                          /\ faceUpSupplyCount' = c2
                          /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
                          /\ activePlayer' \in {activePlayer, NextP}
                          /\ phase' \in EndTurnPhases
                          /\ UNCHANGED suddenDeath
              \/ /\ deckCount < need
                 /\ ~suddenDeath
                 /\ LET tot == deckCount + dis1
                        take == IF tot >= need THEN need ELSE tot
                        d2 == tot - take
                        c2 == c1 + take
                    IN /\ \/ /\ deckCount' = d2
                             /\ discardCount' = 0
                             /\ faceUpSupplyCount' = c2
                             /\ activePlayer' \in {activePlayer, NextP}
                             /\ phase' \in PostMovePhases
                             /\ suddenDeath' \in {suddenDeath, TRUE}
                             /\ UNCHANGED handCounts
                          \/ /\ d2 > 0
                             /\ deckCount' = d2 - 1
                             /\ discardCount' = 0
                             /\ faceUpSupplyCount' = c2
                             /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
                             /\ activePlayer' \in {activePlayer, NextP}
                             /\ phase' \in EndTurnPhases
                             /\ UNCHANGED suddenDeath
        /\ UNCHANGED <<boardCount, goalPresent, totalCards>>
     \/ \* Empty-pool / no-goal safety exit (prevents deadlock in exhaustive small-deck exploration)
        /\ ((deckCount = 0 /\ faceUpSupplyCount = 0) \/ (\A p \in Players : ~goalPresent[p]))
        /\ phase' \in {"move", "play-card", "choose-turn-order", "draw-exhausted", "game-over"}
        /\ ExhaustOK(phase', deckCount, suddenDeath)
        /\ UNCHANGED <<activePlayer, deckCount, boardCount, discardCount, suddenDeath, handCounts, goalPresent, faceUpSupplyCount, totalCards>>

\* --- PLAY CARD ---

PlayCard ==
  /\ phase = "play-card"
  /\ \/ /\ handCounts[activePlayer] > 0
        /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ - 1]
        /\ \/ /\ boardCount' = boardCount + 1
              /\ UNCHANGED discardCount
           \/ /\ discardCount' = discardCount + 1
              /\ UNCHANGED boardCount
        /\ phase' \in {"choose-power", "move", "play-card", "choose-turn-order", "draft-market", "select-swapped-goal", "draw-exhausted", "game-over"}
        /\ activePlayer' \in (IF phase' = "choose-power" THEN {activePlayer} ELSE {activePlayer, NextP})
        /\ UNCHANGED <<deckCount, suddenDeath, goalPresent, faceUpSupplyCount, totalCards>>
     \/ \* Empty-hand skip (prevents deadlock when hand is empty in play-card)
        /\ handCounts[activePlayer] = 0
        /\ activePlayer' \in {activePlayer, NextP}
        /\ phase' \in {"move", "choose-turn-order", "game-over"}
        /\ UNCHANGED <<deckCount, boardCount, discardCount, suddenDeath, handCounts, goalPresent, faceUpSupplyCount, totalCards>>

GreedReinventGoal ==
  /\ phase = "play-card"
  /\ handCounts[activePlayer] > 0
  /\ LET hadGoal == IF goalPresent[activePlayer] THEN 1 ELSE 0
     IN /\ goalPresent' = [goalPresent EXCEPT ![activePlayer] = TRUE]
        /\ \/ /\ discardCount' = discardCount + hadGoal
              /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ - 1]
              /\ activePlayer' \in {activePlayer, NextP}
              /\ phase' \in PostPowerPhases
              /\ UNCHANGED <<deckCount, suddenDeath>>
           \/ /\ ~suddenDeath
              /\ deckCount >= 1
              /\ deckCount' = deckCount - 1
              /\ discardCount' = discardCount + hadGoal
              /\ handCounts' = handCounts
              /\ activePlayer' \in {activePlayer, NextP}
              /\ phase' \in EndTurnPhases
              /\ UNCHANGED suddenDeath
           \/ /\ ~suddenDeath
              /\ deckCount = 0
              /\ discardCount + hadGoal >= 1
              /\ deckCount' = discardCount + hadGoal - 1
              /\ discardCount' = 0
              /\ handCounts' = handCounts
              /\ activePlayer' \in {activePlayer, NextP}
              /\ phase' \in EndTurnPhases
              /\ UNCHANGED suddenDeath
        /\ UNCHANGED <<boardCount, faceUpSupplyCount, totalCards>>

\* --- CHOOSE / DECLINE POWER ---

ChoosePower ==
  /\ phase = "choose-power"
  /\ \/ /\ phase' = "resolve-power"
        /\ UNCHANGED <<activePlayer, deckCount, boardCount, discardCount, suddenDeath, handCounts, goalPresent, faceUpSupplyCount, totalCards>>
     \/ \* Choosing Luck may reshuffle discard into deck first (ensure_draw_pile_for_luck)
        /\ ~suddenDeath
        /\ discardCount > 0
        /\ deckCount' = deckCount + discardCount
        /\ discardCount' = 0
        /\ phase' \in {"resolve-power", "choose-power", "game-over"}
        /\ UNCHANGED <<activePlayer, boardCount, suddenDeath, handCounts, goalPresent, faceUpSupplyCount, totalCards>>

DeclinePower ==
  /\ phase = "choose-power"
  /\ \/ /\ phase' \in PostPowerPhases
        /\ activePlayer' \in {activePlayer, NextP}
        /\ suddenDeath' \in {suddenDeath, TRUE}
        /\ UNCHANGED <<deckCount, boardCount, discardCount, handCounts, goalPresent, faceUpSupplyCount, totalCards>>
     \/ EndTurnDrawOrReshuffle(EndTurnPhases)

\* --- POWER RESOLUTION ---

PowerFizzle ==
  /\ phase = "resolve-power"
  /\ \/ /\ phase' \in PostPowerPhases
        /\ activePlayer' \in {activePlayer, NextP}
        /\ suddenDeath' \in {suddenDeath, TRUE}
        /\ UNCHANGED <<deckCount, boardCount, discardCount, handCounts, goalPresent, faceUpSupplyCount, totalCards>>
     \/ EndTurnDrawOrReshuffle(EndTurnPhases)

\* Non-card-count-changing powers (Curiosity, Charm, Gusto, Command, Stealth, Logic, Brawn,
\* Deviance, Creativity, CreativityMarket, Sanctuary, Faith, Wit, Lust)
PowerNoCardDelta ==
  /\ phase = "resolve-power"
  /\ \/ /\ phase' \in PostPowerPhases
        /\ activePlayer' \in {activePlayer, NextP}
        /\ suddenDeath' \in {suddenDeath, TRUE}
        /\ UNCHANGED <<deckCount, boardCount, discardCount, handCounts, goalPresent, faceUpSupplyCount, totalCards>>
     \/ EndTurnDrawOrReshuffle(EndTurnPhases)

\* KNOW-HOW: discard 1 board card, then optional draw / remove+draw / reshuffle / market refill
PowerKnowHow ==
  /\ phase = "resolve-power"
  /\ boardCount > 0
  /\ boardCount' = boardCount - 1
  /\ \/ /\ discardCount' = discardCount + 1
        /\ \/ \* No draw (play-then-move, greed bonus, draft-market, sudden death, or exhaust)
              /\ activePlayer' \in {activePlayer, NextP}
              /\ phase' \in PostPowerPhases
              /\ suddenDeath' \in {suddenDeath, TRUE}
              /\ UNCHANGED <<deckCount, handCounts>>
           \/ \* Draw 1 (end-turn draw OR remove-and-draw into trim-hand/post-power)
              /\ ~suddenDeath
              /\ deckCount >= 1
              /\ deckCount' = deckCount - 1
              /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
              /\ activePlayer' \in {activePlayer, NextP}
              /\ phase' \in PostPowerPhases
              /\ UNCHANGED suddenDeath
           \/ \* Remove-and-draw + end-turn draw (2 draws)
              /\ ~suddenDeath
              /\ deckCount >= 2
              /\ deckCount' = deckCount - 2
              /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 2]
              /\ activePlayer' \in {activePlayer, NextP}
              /\ phase' \in EndTurnPhases
              /\ UNCHANGED suddenDeath
        /\ UNCHANGED faceUpSupplyCount
     \/ \* Reshuffle discard (including removed board card) + draw 0..2
        /\ ~suddenDeath
        /\ deckCount <= 1
        /\ \E drawn \in 0..2 :
             /\ drawn <= deckCount + discardCount + 1
             /\ deckCount' = deckCount + discardCount + 1 - drawn
             /\ discardCount' = 0
             /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + drawn]
             /\ activePlayer' \in {activePlayer, NextP}
             /\ phase' \in PostPowerPhases
             /\ UNCHANGED <<suddenDeath, faceUpSupplyCount>>
     \/ \* Open-Market refill after KnowHow discards a board card
        /\ ~suddenDeath
        /\ faceUpSupplyCount < 3
        /\ \E refill \in 1..(3 - faceUpSupplyCount) :
             LET totalPool == deckCount + discardCount + 1
             IN /\ refill <= totalPool
                /\ \/ /\ deckCount >= refill
                      /\ deckCount' = deckCount - refill
                      /\ discardCount' = discardCount + 1
                   \/ /\ deckCount < refill
                      /\ deckCount' = totalPool - refill
                      /\ discardCount' = 0
                /\ faceUpSupplyCount' = faceUpSupplyCount + refill
                /\ activePlayer' = activePlayer
                /\ phase' \in {"draft-market", "draw-exhausted", "game-over"}
                /\ UNCHANGED <<handCounts, suddenDeath>>
  /\ UNCHANGED <<goalPresent, totalCards>>

\* PHILOSOPHY: move 1 hand card to goal (discarding old goal if present), draw 1 (+ optional end-turn draw)
PowerPhilosophy ==
  /\ phase = "resolve-power"
  /\ handCounts[activePlayer] > 0
  /\ LET hadGoal == IF goalPresent[activePlayer] THEN 1 ELSE 0
     IN /\ goalPresent' = [goalPresent EXCEPT ![activePlayer] = TRUE]
        /\ \/ \* Draw 2 (philosophy draw + end-turn draw)
              /\ ~suddenDeath
              /\ deckCount >= 2
              /\ deckCount' = deckCount - 2
              /\ discardCount' = discardCount + hadGoal
              /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
              /\ activePlayer' \in {activePlayer, NextP}
              /\ phase' \in EndTurnPhases
              /\ UNCHANGED suddenDeath
           \/ \* Draw 1 (philosophy draw only; net hand 0)
              /\ ~suddenDeath
              /\ deckCount >= 1
              /\ deckCount' = deckCount - 1
              /\ discardCount' = discardCount + hadGoal
              /\ handCounts' = handCounts
              /\ activePlayer' \in {activePlayer, NextP}
              /\ phase' \in PostPowerPhases
              /\ UNCHANGED suddenDeath
           \/ \* No draw (exhausted or sudden death; net hand -1)
              /\ deckCount = 0
              /\ discardCount' = discardCount + hadGoal
              /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ - 1]
              /\ activePlayer' \in {activePlayer, NextP}
              /\ phase' \in PostPowerPhases
              /\ suddenDeath' \in {suddenDeath, TRUE}
              /\ UNCHANGED deckCount
           \/ \* Reshuffle discard (+ old goal) + draw 1..2
              /\ ~suddenDeath
              /\ deckCount <= 1
              /\ \E drawn \in 1..2 :
                   /\ drawn <= deckCount + discardCount + hadGoal
                   /\ deckCount' = deckCount + discardCount + hadGoal - drawn
                   /\ discardCount' = 0
                   /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ - 1 + drawn]
                   /\ activePlayer' \in {activePlayer, NextP}
                   /\ phase' \in PostPowerPhases
                   /\ UNCHANGED suddenDeath
  /\ UNCHANGED <<boardCount, faceUpSupplyCount, totalCards>>

\* LUCK: TopDeckPower, Draw2Keep3/Draw3Keep3 -> trim-hand, or DiscardAndDraw
PowerLuck ==
  /\ phase = "resolve-power"
  /\ \/ \* TopDeckPower: flip 1 card from deck (or reshuffle first) to discard
        \/ /\ deckCount >= 1
           /\ deckCount' = deckCount - 1
           /\ discardCount' = discardCount + 1
           /\ UNCHANGED handCounts
           /\ activePlayer' \in {activePlayer, NextP}
           /\ phase' \in PostPowerPhases
           /\ suddenDeath' \in {suddenDeath, TRUE}
        \/ /\ ~suddenDeath
           /\ deckCount >= 2
           /\ deckCount' = deckCount - 2
           /\ discardCount' = discardCount + 1
           /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
           /\ activePlayer' \in {activePlayer, NextP}
           /\ phase' \in EndTurnPhases
           /\ UNCHANGED suddenDeath
        \/ /\ ~suddenDeath
           /\ deckCount = 0
           /\ discardCount >= 1
           /\ deckCount' = discardCount - 1
           /\ discardCount' = 1
           /\ UNCHANGED <<handCounts, suddenDeath>>
           /\ activePlayer' = activePlayer
           /\ phase' \in {"choose-power", "resolve-power", "move", "play-card", "choose-turn-order", "game-over"}
        \/ /\ ~suddenDeath
           /\ deckCount = 1
           /\ deckCount' = discardCount
           /\ discardCount' = 0
           /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
           /\ activePlayer' \in {activePlayer, NextP}
           /\ phase' \in EndTurnPhases
           /\ UNCHANGED suddenDeath
     \/ \* Draw2Keep3 / Draw3Keep3: draw 1..3 into hand (direct or after reshuffle)
        /\ ~suddenDeath
        /\ \/ \E drawn \in 1..3 :
                /\ deckCount >= drawn
                /\ deckCount' = deckCount - drawn
                /\ UNCHANGED discardCount
                /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + drawn]
                /\ activePlayer' \in {activePlayer, NextP}
                /\ phase' \in PostPowerPhases
                /\ UNCHANGED suddenDeath
           \/ /\ deckCount < 3
              /\ discardCount > 0
              /\ \E drawn \in 1..3 :
                   /\ drawn <= deckCount + discardCount
                   /\ deckCount' = deckCount + discardCount - drawn
                   /\ discardCount' = 0
                   /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + drawn]
                   /\ activePlayer' \in {activePlayer, NextP}
                   /\ phase' \in PostPowerPhases
                   /\ UNCHANGED suddenDeath
     \/ \* DiscardAndDraw: discard entire hand, draw up to 3 (or reshuffle / exhaust / sudden death)
        LET h == handCounts[activePlayer]
        IN \/ /\ ~suddenDeath
              /\ deckCount >= 3
              /\ deckCount' = deckCount - 3
              /\ discardCount' = discardCount + h
              /\ handCounts' = [handCounts EXCEPT ![activePlayer] = 3]
              /\ activePlayer' \in {activePlayer, NextP}
              /\ phase' \in PostPowerPhases
              /\ UNCHANGED suddenDeath
           \/ /\ ~suddenDeath
              /\ deckCount < 3
              /\ deckCount' = 0
              /\ discardCount' = discardCount + h
              /\ handCounts' = [handCounts EXCEPT ![activePlayer] = deckCount]
              /\ activePlayer' = activePlayer
              /\ phase' = "draw-exhausted"
              /\ UNCHANGED suddenDeath
           \/ /\ ~suddenDeath
              /\ deckCount < 3
              /\ \E drawn \in 1..3 :
                   /\ drawn <= deckCount + discardCount + h
                   /\ deckCount' = deckCount + discardCount + h - drawn
                   /\ discardCount' = 0
                   /\ handCounts' = [handCounts EXCEPT ![activePlayer] = drawn]
                   /\ activePlayer' \in {activePlayer, NextP}
                   /\ phase' \in PostPowerPhases
                   /\ UNCHANGED suddenDeath
           \/ /\ suddenDeath
              /\ discardCount' = discardCount + h
              /\ handCounts' = [handCounts EXCEPT ![activePlayer] = 0]
              /\ activePlayer' \in {activePlayer, NextP}
              /\ phase' \in PostPowerPhases
              /\ UNCHANGED <<deckCount, suddenDeath>>
  /\ UNCHANGED <<boardCount, goalPresent, faceUpSupplyCount, totalCards>>

\* GREED: draw 1..2 cards (or enter draft-market in OpenMarket, or reshuffle/exhaust/sudden death)
PowerGreed ==
  /\ phase = "resolve-power"
  /\ \/ \* Open-Market Greed enters draft-market before drawing
        /\ ~suddenDeath
        /\ (faceUpSupplyCount > 0 \/ deckCount > 0)
        /\ phase' = "draft-market"
        /\ UNCHANGED <<activePlayer, deckCount, discardCount, handCounts, suddenDeath>>
     \/ /\ ~suddenDeath
        /\ \E drawn \in 1..2 :
             /\ deckCount >= drawn
             /\ deckCount' = deckCount - drawn
             /\ UNCHANGED discardCount
             /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + drawn]
             /\ activePlayer' \in {activePlayer, NextP}
             /\ phase' \in PostPowerPhases
             /\ UNCHANGED suddenDeath
     \/ /\ ~suddenDeath
        /\ deckCount <= 1
        /\ discardCount > 0
        /\ \E drawn \in 1..2 :
             /\ drawn <= deckCount + discardCount
             /\ deckCount' = deckCount + discardCount - drawn
             /\ discardCount' = 0
             /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + drawn]
             /\ activePlayer' \in {activePlayer, NextP}
             /\ phase' \in PostPowerPhases
             /\ UNCHANGED suddenDeath
     \/ /\ deckCount = 0
        /\ activePlayer' \in {activePlayer, NextP}
        /\ phase' \in PostPowerPhases
        /\ suddenDeath' \in {suddenDeath, TRUE}
        /\ UNCHANGED <<deckCount, discardCount, handCounts>>
  /\ UNCHANGED <<boardCount, goalPresent, faceUpSupplyCount, totalCards>>

\* --- OPEN MARKET DRAFT & BLIND CONVEYOR ---

DraftMarketCard ==
  /\ phase = "draft-market"
  /\ \/ \* Draft 1 face-up market card (optional flush + refill from deck)
        /\ faceUpSupplyCount >= 1
        /\ \E flush \in 0..1 :
             /\ faceUpSupplyCount - 1 - flush >= 0
             /\ \E refill \in 0..(3 - (faceUpSupplyCount - 1 - flush)) :
                  /\ deckCount >= refill
                  /\ deckCount' = deckCount - refill
                  /\ discardCount' = discardCount + flush
                  /\ faceUpSupplyCount' = faceUpSupplyCount - 1 - flush + refill
                  /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
                  /\ activePlayer' \in {activePlayer, NextP}
                  /\ phase' \in PostPowerPhases
                  /\ UNCHANGED suddenDeath
     \/ \* Blind draw 1 from deck (optional conveyor flush + refill from deck)
        /\ ~suddenDeath
        /\ deckCount >= 1
        /\ \E flush \in 0..1 :
             /\ faceUpSupplyCount - flush >= 0
             /\ \E refill \in 0..(3 - (faceUpSupplyCount - flush)) :
                  /\ deckCount >= 1 + refill
                  /\ deckCount' = deckCount - 1 - refill
                  /\ discardCount' = discardCount + flush
                  /\ faceUpSupplyCount' = faceUpSupplyCount - flush + refill
                  /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
                  /\ activePlayer' \in {activePlayer, NextP}
                  /\ phase' \in PostPowerPhases
                  /\ UNCHANGED suddenDeath
     \/ \* Market draft or blind draw with discard reshuffle
        /\ ~suddenDeath
        /\ deckCount <= 3
        /\ discardCount > 0
        /\ \E taken \in 0..1, flush \in 0..1 :
             LET blindDraw == 1 - taken
             IN /\ faceUpSupplyCount >= taken + flush
                /\ \E refill \in 0..(3 - (faceUpSupplyCount - taken - flush)) :
                     LET totalPool == deckCount + discardCount + flush
                         drawTotal == refill + blindDraw
                     IN /\ drawTotal <= totalPool
                        /\ \/ /\ deckCount' = totalPool - drawTotal
                              /\ discardCount' = 0
                           \/ /\ flush = 1
                              /\ drawTotal <= totalPool - 1
                              /\ deckCount' = totalPool - drawTotal - 1
                              /\ discardCount' = 1
                        /\ faceUpSupplyCount' = faceUpSupplyCount - taken - flush + refill
                        /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
                        /\ activePlayer' \in {activePlayer, NextP}
                        /\ phase' \in PostPowerPhases
                        /\ suddenDeath' \in {suddenDeath, TRUE}
     \/ \* Empty-pool fallback (deadlock-free on small decks)
        /\ faceUpSupplyCount = 0
        /\ (deckCount = 0 \/ suddenDeath)
        /\ activePlayer' \in {activePlayer, NextP}
        /\ phase' \in PostPowerPhases
        /\ UNCHANGED <<deckCount, discardCount, faceUpSupplyCount, handCounts, suddenDeath>>
  /\ UNCHANGED <<boardCount, goalPresent, totalCards>>

\* --- HAND TRIM ---

DiscardHandCard ==
  /\ phase = "trim-hand"
  /\ \/ /\ handCounts[activePlayer] > 0
        /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ - 1]
        /\ discardCount' = discardCount + 1
        /\ activePlayer' \in {activePlayer, NextP}
        /\ phase' \in PostPowerPhases
        /\ UNCHANGED <<deckCount, boardCount, suddenDeath, goalPresent, faceUpSupplyCount, totalCards>>
     \/ \* Safety fallback if hand already empty
        /\ handCounts[activePlayer] = 0
        /\ activePlayer' \in {activePlayer, NextP}
        /\ phase' \in {"choose-turn-order", "move", "play-card", "game-over"}
        /\ UNCHANGED <<deckCount, boardCount, discardCount, suddenDeath, handCounts, goalPresent, faceUpSupplyCount, totalCards>>

\* --- DECK EXHAUSTION CHOICE ---

ChooseExhaustion ==
  /\ phase = "draw-exhausted"
  /\ \/ \* Sudden Death
        /\ suddenDeath' = TRUE
        /\ phase' \in PostPowerPhases
        /\ activePlayer' \in {activePlayer, NextP}
        /\ UNCHANGED <<deckCount, boardCount, discardCount, handCounts, goalPresent, faceUpSupplyCount, totalCards>>
     \/ \* Armageddon (reclaim uninhabited board cards + discard into deck and draw 0..4)
        /\ ~suddenDeath
        /\ \E reclaimedBoard \in 0..boardCount, drawNow \in 0..4 :
             LET newPool == deckCount + reclaimedBoard + discardCount
             IN /\ newPool > 0
                /\ drawNow <= newPool
                /\ boardCount' = boardCount - reclaimedBoard
                /\ discardCount' = 0
                /\ deckCount' = newPool - drawNow
                /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + drawNow]
                /\ phase' \in PostPowerPhases
                /\ ExhaustOK(phase', deckCount', suddenDeath)
                /\ activePlayer' \in {activePlayer, NextP}
                /\ UNCHANGED <<suddenDeath, goalPresent, faceUpSupplyCount, totalCards>>

DoneStutter ==
  /\ phase = "game-over"
  /\ UNCHANGED vars

Next ==
  \/ SetupGoal
  \/ SetupPlace
  \/ SetupExplorer
  \/ ChooseTurnOrder
  \/ UseAvatarAbility
  \/ PauseMoveToPlay
  \/ StepMove
  \/ ChooseVoidGoal
  \/ SelectSwappedGoal
  \/ PlayCard
  \/ GreedReinventGoal
  \/ ChoosePower
  \/ DeclinePower
  \/ PowerFizzle
  \/ PowerNoCardDelta
  \/ PowerKnowHow
  \/ PowerPhilosophy
  \/ PowerLuck
  \/ PowerGreed
  \/ DraftMarketCard
  \/ DiscardHandCard
  \/ ChooseExhaustion
  \/ DoneStutter

Spec == Init /\ [][Next]_vars
=============================================================================
