--------------------------- MODULE LabyrinthLife ---------------------------
(*
  Tight, executable formal TLA+ specification of the Labyrinth Life turn lifecycle
  and exact per-power card movement semantics.

  Used for BOTH:
  1. Exhaustive / simulated model checking (`everystate spec/LabyrinthLife.tla`)
  2. Direct trace conformance checking (`everystate conform -trace run.jsonl spec/LabyrinthLife.tla`)
     against live runs of @lablife/engine.
*)
EXTENDS Integers

CONSTANTS
  TotalCards,
  NumPlayers

Players == 1..NumPlayers

VARIABLES
  phase,          \* "setup" | "move" | "play" | "power" | "exhausted" | "done"
  activePlayer,   \* 1..NumPlayers
  deckCount,      \* 0..TotalCards
  boardCount,     \* 0..TotalCards
  discardCount,   \* 0..TotalCards
  faceUpSupplyCount,\* 0..3 face-up Crossroads or OpenMarket supply
  suddenDeath,    \* BOOLEAN
  handCounts,     \* [Players -> 0..TotalCards]
  goalPresent,    \* [Players -> BOOLEAN]
  totalCards      \* Exact card total across all zones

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
  /\ phase \in {"setup", "move", "play", "power", "exhausted", "done"}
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
  /\ phase = "setup"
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

\* --- SETUP ---

SetupGoal ==
  /\ phase = "setup"
  /\ \E p \in Players :
       /\ ~goalPresent[p]
       /\ handCounts[p] > 0
       /\ goalPresent' = [goalPresent EXCEPT ![p] = TRUE]
       /\ handCounts' = [handCounts EXCEPT ![p] = @ - 1]
       /\ UNCHANGED <<phase, activePlayer, deckCount, boardCount, discardCount, suddenDeath, faceUpSupplyCount, totalCards>>

SetupPlace ==
  /\ phase = "setup"
  /\ \A p \in Players : goalPresent[p]
  /\ \E p \in Players :
       /\ handCounts[p] > 3
       /\ handCounts' = [handCounts EXCEPT ![p] = @ - 1]
       /\ \/ /\ boardCount' = boardCount + 1
             /\ UNCHANGED discardCount
          \/ /\ discardCount' = discardCount + 1
             /\ UNCHANGED boardCount
       /\ phase' \in {"setup", "done"}
       /\ UNCHANGED <<activePlayer, deckCount, suddenDeath, goalPresent, faceUpSupplyCount, totalCards>>

SetupExplorer ==
  /\ phase = "setup"
  /\ \A p \in Players : goalPresent[p] /\ handCounts[p] = 3
  /\ phase' \in {"setup", "move", "play"}
  /\ UNCHANGED <<activePlayer, deckCount, boardCount, discardCount, suddenDeath, handCounts, goalPresent, faceUpSupplyCount, totalCards>>

\* --- MOVEMENT (regular turn, GUSTO, COMMAND) ---

MoveStep ==
  /\ phase = "move"
  /\ phase' \in {"move", "play", "power", "done"}
  /\ UNCHANGED <<activePlayer, deckCount, boardCount, discardCount, suddenDeath, handCounts, goalPresent, faceUpSupplyCount, totalCards>>

MoveVoidDraw ==
  /\ phase = "move"
  /\ deckCount > 0
  /\ \E p \in Players :
       /\ goalPresent[p]
       /\ deckCount' = deckCount - 1
       /\ discardCount' = discardCount + 1
       /\ activePlayer' \in {activePlayer, NextP}
       /\ phase' \in {"play", "move", "power", "done"}
       /\ UNCHANGED <<boardCount, suddenDeath, handCounts, goalPresent, faceUpSupplyCount, totalCards>>

MoveVoidDrawAndEndTurn ==
  /\ phase = "move"
  /\ deckCount >= 2
  /\ \E p \in Players :
       /\ goalPresent[p]
       /\ deckCount' = deckCount - 2
       /\ discardCount' = discardCount + 1
       /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
       /\ \/ /\ activePlayer' = NextP
             /\ phase' \in {"move", "play"}
          \/ /\ activePlayer' = activePlayer
             /\ phase' = "move"
       /\ UNCHANGED <<boardCount, suddenDeath, goalPresent, faceUpSupplyCount, totalCards>>

MoveVoidPrepReshuffle ==
  /\ phase = "move"
  /\ ~suddenDeath
  /\ deckCount <= 1
  /\ discardCount > 0
  /\ deckCount' = deckCount + discardCount
  /\ discardCount' = 0
  /\ phase' = "move"
  /\ UNCHANGED <<activePlayer, boardCount, suddenDeath, handCounts, goalPresent, faceUpSupplyCount, totalCards>>

MoveVoidDraw2Pick1 ==
  /\ phase = "move"
  /\ deckCount >= 2
  /\ \E p \in Players :
       /\ goalPresent[p]
       /\ \/ /\ deckCount' = deckCount - 2
             /\ discardCount' = discardCount + 2
             /\ activePlayer' \in {activePlayer, NextP}
             /\ phase' \in {"play", "move", "power", "done"}
             /\ suddenDeath' \in {suddenDeath, TRUE}
             /\ UNCHANGED handCounts
          \/ /\ deckCount >= 3
             /\ ~suddenDeath
             /\ deckCount' = deckCount - 3
             /\ discardCount' = discardCount + 2
             /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
             /\ \/ /\ activePlayer' = NextP
                   /\ phase' \in {"move", "play"}
                \/ /\ activePlayer' = activePlayer
                   /\ phase' = "move"
             /\ UNCHANGED suddenDeath
          \/ /\ deckCount = 2
             /\ ~suddenDeath
             /\ deckCount' = discardCount + 1
             /\ discardCount' = 0
             /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
             /\ \/ /\ activePlayer' = NextP
                   /\ phase' \in {"move", "play"}
                \/ /\ activePlayer' = activePlayer
                   /\ phase' = "move"
             /\ UNCHANGED suddenDeath
          \/ /\ deckCount = 2
             /\ ~suddenDeath
             /\ deckCount' = 0
             /\ discardCount' = discardCount + 2
             /\ phase' = "exhausted"
             /\ UNCHANGED <<activePlayer, handCounts, suddenDeath>>
       /\ UNCHANGED <<boardCount, goalPresent, faceUpSupplyCount, totalCards>>

MoveVoidCrossroadsRefill ==
  /\ phase = "move"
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
  /\ phase' = "move"
  /\ UNCHANGED <<activePlayer, boardCount, suddenDeath, handCounts, goalPresent, totalCards>>

MoveVoidCrossroads ==
  /\ phase = "move"
  /\ faceUpSupplyCount >= 1
  /\ \E p \in Players : goalPresent[p]
  /\ LET c1 == faceUpSupplyCount - 1
         dis1 == discardCount + 1
         need == 3 - c1
     IN \/ \* Refill directly from draw pile (no reshuffle)
           LET take == IF deckCount >= need THEN need ELSE deckCount
               d2 == deckCount - take
               c2 == c1 + take
           IN /\ \/ /\ deckCount' = d2
                    /\ discardCount' = dis1
                    /\ faceUpSupplyCount' = c2
                    /\ activePlayer' \in {activePlayer, NextP}
                    /\ phase' \in {"move", "play", "power", "exhausted", "done"}
                    /\ (phase' = "exhausted" => d2 = 0 /\ ~suddenDeath)
                    /\ suddenDeath' \in {suddenDeath, TRUE}
                    /\ UNCHANGED handCounts
                 \/ /\ ~suddenDeath
                    /\ d2 > 0
                    /\ deckCount' = d2 - 1
                    /\ discardCount' = dis1
                    /\ faceUpSupplyCount' = c2
                    /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
                    /\ activePlayer' \in {activePlayer, NextP}
                    /\ phase' \in {"move", "play"}
                    /\ UNCHANGED suddenDeath
                 \/ /\ ~suddenDeath
                    /\ d2 = 0
                    /\ deckCount' = dis1 - 1
                    /\ discardCount' = 0
                    /\ faceUpSupplyCount' = c2
                    /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
                    /\ activePlayer' \in {activePlayer, NextP}
                    /\ phase' \in {"move", "play"}
                    /\ UNCHANGED suddenDeath
        \/ \* Refill after reshuffling discard into draw pile
           /\ deckCount < need
           /\ ~suddenDeath
           /\ LET tot == deckCount + dis1
                  take == IF tot >= need THEN need ELSE tot
                  d2 == tot - take
                  c2 == c1 + take
              IN /\ \/ /\ deckCount' = d2
                       /\ discardCount' = 0
                       /\ faceUpSupplyCount' = c2
                       /\ activePlayer' \in {activePlayer, NextP}
                       /\ phase' \in {"move", "play", "power", "exhausted", "done"}
                       /\ (phase' = "exhausted" => d2 = 0 /\ ~suddenDeath)
                       /\ suddenDeath' \in {suddenDeath, TRUE}
                       /\ UNCHANGED handCounts
                    \/ /\ d2 > 0
                       /\ deckCount' = d2 - 1
                       /\ discardCount' = 0
                       /\ faceUpSupplyCount' = c2
                       /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
                       /\ activePlayer' \in {activePlayer, NextP}
                       /\ phase' \in {"move", "play"}
                       /\ UNCHANGED suddenDeath
  /\ UNCHANGED <<boardCount, goalPresent, totalCards>>

MoveVoidDrawToExhaust ==
  /\ phase = "move"
  /\ deckCount = 1
  /\ ~suddenDeath
  /\ \E p \in Players :
       /\ goalPresent[p]
       /\ deckCount' = 0
       /\ discardCount' = discardCount + 1
       /\ phase' = "exhausted"
       /\ UNCHANGED <<activePlayer, boardCount, suddenDeath, handCounts, goalPresent, faceUpSupplyCount, totalCards>>

MoveVoidDrawSuddenDeath ==
  /\ phase = "move"
  /\ deckCount = 0
  /\ suddenDeath
  /\ activePlayer' \in {activePlayer, NextP}
  /\ phase' \in {"play", "move", "power", "done"}
  /\ UNCHANGED <<deckCount, boardCount, discardCount, suddenDeath, handCounts, goalPresent, faceUpSupplyCount, totalCards>>

MoveVoidNoGoalSuddenDeath ==
  /\ phase = "move"
  /\ deckCount = 0
  /\ suddenDeath
  /\ \E p \in Players :
       /\ goalPresent[p]
       /\ goalPresent' = [goalPresent EXCEPT ![p] = FALSE]
       /\ discardCount' = discardCount + 1
       /\ activePlayer' \in {activePlayer, NextP}
       /\ phase' \in {"play", "move", "power", "done"}
       /\ UNCHANGED <<deckCount, boardCount, suddenDeath, handCounts, faceUpSupplyCount, totalCards>>

MoveVoidExhaust ==
  /\ phase = "move"
  /\ deckCount = 0
  /\ ~suddenDeath
  /\ phase' = "exhausted"
  /\ UNCHANGED <<activePlayer, deckCount, boardCount, discardCount, suddenDeath, handCounts, goalPresent, faceUpSupplyCount, totalCards>>

MoveFinishEndTurnDraw ==
  /\ phase = "move"
  /\ deckCount > 0
  /\ ~suddenDeath
  /\ deckCount' = deckCount - 1
  /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
  /\ \/ /\ activePlayer' = NextP
        /\ phase' \in {"move", "play"}
     \/ /\ activePlayer' = activePlayer
        /\ phase' = "move"
  /\ UNCHANGED <<boardCount, discardCount, suddenDeath, goalPresent, faceUpSupplyCount, totalCards>>

MoveFinishEndTurnNoDraw ==
  /\ phase = "move"
  /\ \/ /\ activePlayer' = NextP
        /\ phase' \in {"move", "play"}
     \/ /\ activePlayer' = activePlayer
        /\ phase' = "done"
  /\ UNCHANGED <<deckCount, boardCount, discardCount, suddenDeath, handCounts, goalPresent, faceUpSupplyCount, totalCards>>

MoveFinishExhaust ==
  /\ phase = "move"
  /\ deckCount = 0
  /\ ~suddenDeath
  /\ phase' = "exhausted"
  /\ UNCHANGED <<activePlayer, deckCount, boardCount, discardCount, suddenDeath, handCounts, goalPresent, faceUpSupplyCount, totalCards>>

MoveVoidReshuffleDraw ==
  /\ phase = "move"
  /\ deckCount = 0
  /\ discardCount > 0
  /\ ~suddenDeath
  /\ \E p \in Players :
       /\ goalPresent[p]
       /\ \/ /\ deckCount' = discardCount - 1
             /\ discardCount' = 1
             /\ phase' \in {"play", "move", "power", "done"}
             /\ UNCHANGED <<activePlayer, handCounts>>
          \/ /\ discardCount >= 2
             /\ deckCount' = discardCount - 2
             /\ discardCount' = 1
             /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
             /\ activePlayer' = NextP
             /\ phase' \in {"move", "play"}
          \/ /\ discardCount = 1
             /\ deckCount' = 0
             /\ discardCount' = 0
             /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
             /\ activePlayer' = NextP
             /\ phase' \in {"move", "play"}
       /\ UNCHANGED <<boardCount, suddenDeath, goalPresent, faceUpSupplyCount, totalCards>>

MoveVoidEmptyKeepGoal ==
  /\ phase = "move"
  /\ deckCount = 0
  /\ discardCount = 0
  /\ activePlayer' \in {activePlayer, NextP}
  /\ phase' \in {"play", "move", "power", "done"}
  /\ suddenDeath' \in {suddenDeath, TRUE}
  /\ UNCHANGED <<deckCount, boardCount, discardCount, handCounts, goalPresent, faceUpSupplyCount, totalCards>>

MoveFinishReshuffleEndTurnDraw ==
  /\ phase = "move"
  /\ deckCount = 0
  /\ discardCount > 0
  /\ ~suddenDeath
  /\ deckCount' = discardCount - 1
  /\ discardCount' = 0
  /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
  /\ \/ /\ activePlayer' = NextP
        /\ phase' \in {"move", "play"}
     \/ /\ activePlayer' = activePlayer
        /\ phase' = "move"
  /\ UNCHANGED <<boardCount, suddenDeath, goalPresent, faceUpSupplyCount, totalCards>>

\* --- PLAY CARD ---

PlayCard ==
  /\ phase = "play"
  /\ handCounts[activePlayer] > 0
  /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ - 1]
  /\ \/ /\ boardCount' = boardCount + 1
        /\ UNCHANGED discardCount
     \/ /\ discardCount' = discardCount + 1
        /\ UNCHANGED boardCount
  /\ phase' \in {"power", "move"}
  /\ UNCHANGED <<activePlayer, deckCount, suddenDeath, goalPresent, faceUpSupplyCount, totalCards>>

PlaySkipEmptyHand ==
  /\ phase = "play"
  /\ handCounts[activePlayer] = 0
  /\ activePlayer' \in {activePlayer, NextP}
  /\ phase' \in {"move", "done"}
  /\ UNCHANGED <<deckCount, boardCount, discardCount, suddenDeath, handCounts, goalPresent, faceUpSupplyCount, totalCards>>

\* --- POWER RESOLUTION ---

\* Choose power, chain (FAITH/WIT/LUST), start GUSTO/COMMAND, or win via STEALTH
PowerStepNoCardDelta ==
  /\ phase = "power"
  /\ phase' \in {"power", "move", "done"}
  /\ UNCHANGED <<activePlayer, deckCount, boardCount, discardCount, suddenDeath, handCounts, goalPresent, faceUpSupplyCount, totalCards>>

\* Resolve non-card-count-changing power (CURIOSITY, CHARM, STEALTH, LOGIC, BRAWN, DEVIANCE, CREATIVITY, fizzle, decline) + draw
PowerResolveEndTurnDraw ==
  /\ phase = "power"
  /\ deckCount > 0
  /\ ~suddenDeath
  /\ deckCount' = deckCount - 1
  /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
  /\ \/ /\ activePlayer' = NextP
        /\ phase' \in {"move", "play"}
     \/ /\ activePlayer' = activePlayer
        /\ phase' = "move"
  /\ UNCHANGED <<boardCount, discardCount, suddenDeath, goalPresent, faceUpSupplyCount, totalCards>>

PowerResolveEndTurnNoDraw ==
  /\ phase = "power"
  /\ \/ /\ activePlayer' = NextP
        /\ phase' \in {"move", "play"}
     \/ /\ activePlayer' = activePlayer
        /\ phase' \in {"move", "done"}
  /\ suddenDeath' \in {suddenDeath, TRUE}
  /\ UNCHANGED <<deckCount, boardCount, discardCount, handCounts, goalPresent, faceUpSupplyCount, totalCards>>

PowerResolveReshuffleEndTurnDraw ==
  /\ phase = "power"
  /\ deckCount = 0
  /\ discardCount > 0
  /\ ~suddenDeath
  /\ deckCount' = discardCount - 1
  /\ discardCount' = 0
  /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
  /\ \/ /\ activePlayer' = NextP
        /\ phase' \in {"move", "play"}
     \/ /\ activePlayer' = activePlayer
        /\ phase' = "move"
  /\ UNCHANGED <<boardCount, suddenDeath, goalPresent, faceUpSupplyCount, totalCards>>

\* LUCK (TopDeckPower): flip top deck card to discard and either enter ChoosePower on flipped card or finish power if dead flip
PowerLuckTopDeck ==
  /\ phase = "power"
  /\ \/ /\ deckCount > 0
        /\ deckCount' = deckCount - 1
        /\ discardCount' = discardCount + 1
        /\ activePlayer' = activePlayer
        /\ phase' = "power"
        /\ UNCHANGED <<handCounts, suddenDeath>>
     \/ /\ deckCount = 0
        /\ discardCount > 0
        /\ ~suddenDeath
        /\ deckCount' = discardCount - 1
        /\ discardCount' = 1
        /\ activePlayer' = activePlayer
        /\ phase' = "power"
        /\ UNCHANGED <<handCounts, suddenDeath>>
     \/ /\ deckCount >= 2
        /\ ~suddenDeath
        /\ deckCount' = deckCount - 2
        /\ discardCount' = discardCount + 1
        /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
        /\ \/ /\ activePlayer' = NextP
              /\ phase' \in {"move", "play"}
           \/ /\ activePlayer' = activePlayer
              /\ phase' = "move"
        /\ UNCHANGED suddenDeath
     \/ /\ deckCount = 1
        /\ ~suddenDeath
        /\ \/ /\ deckCount' = discardCount
              /\ discardCount' = 0
              /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
              /\ \/ /\ activePlayer' = NextP
                    /\ phase' \in {"move", "play"}
                 \/ /\ activePlayer' = activePlayer
                    /\ phase' = "move"
              /\ UNCHANGED suddenDeath
           \/ /\ deckCount' = 0
              /\ discardCount' = discardCount + 1
              /\ activePlayer' = activePlayer
              /\ phase' = "exhausted"
              /\ UNCHANGED <<handCounts, suddenDeath>>
     \/ /\ deckCount > 0
        /\ deckCount' = deckCount - 1
        /\ discardCount' = discardCount + 1
        /\ activePlayer' \in {activePlayer, NextP}
        /\ phase' \in {"move", "play", "done"}
        /\ suddenDeath' \in {suddenDeath, TRUE}
        /\ UNCHANGED handCounts
  /\ UNCHANGED <<boardCount, goalPresent, faceUpSupplyCount, totalCards>>

\* Discard 1 excess hand card during TrimHand (mapped to "power")
TrimHandDiscard ==
  /\ phase = "power"
  /\ handCounts[activePlayer] > 0
  /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ - 1]
  /\ discardCount' = discardCount + 1
  /\ activePlayer' \in {activePlayer, NextP}
  /\ phase' \in {"power", "move", "play", "done"}
  /\ UNCHANGED <<deckCount, boardCount, suddenDeath, goalPresent, faceUpSupplyCount, totalCards>>

\* Draw 1-3 cards into hand during Luck (Draw2/Draw3 Keep 3) or Know-How (Remove+Draw) entering TrimHand ("power")
PowerDrawToTrim ==
  /\ phase = "power"
  /\ ~suddenDeath
  /\ \E boardDelta \in {0, -1}, drawn \in 1..3 :
       /\ boardCount + boardDelta >= 0
       /\ deckCount >= drawn
       /\ deckCount' = deckCount - drawn
       /\ boardCount' = boardCount + boardDelta
       /\ discardCount' = discardCount - boardDelta
       /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + drawn]
       /\ phase' = "power"
       /\ UNCHANGED <<activePlayer, suddenDeath, goalPresent, faceUpSupplyCount, totalCards>>

\* Reshuffle-discard resolution for powers that add cards to discard (KNOW-HOW, PHILOSOPHY, LUCK) or draw 1-2 (GREED)
PowerReshuffleAndDraw ==
  /\ phase = "power"
  /\ ~suddenDeath
  /\ deckCount <= 3
  /\ \E boardDelta \in {0, -1}, addDiscard \in 0..4, drawn \in 0..4 :
       /\ boardCount + boardDelta >= 0
       /\ LET totalPool == deckCount + discardCount + addDiscard
              newBoard == boardCount + boardDelta
          IN /\ drawn <= totalPool
             /\ \E remDiscard \in {0, 1} :
                  /\ remDiscard <= totalPool - drawn
                  /\ LET newDeck == totalPool - drawn - remDiscard
                         netHand == drawn - addDiscard - boardDelta
                     IN /\ handCounts[activePlayer] + netHand >= 0
                        /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + netHand]
                        /\ boardCount' = newBoard
                        /\ deckCount' = newDeck
                        /\ discardCount' = remDiscard
                        /\ goalPresent' = goalPresent
                        /\ ZoneSum(newDeck, newBoard, remDiscard, faceUpSupplyCount, handCounts', goalPresent') = TotalCards
                        /\ phase' \in {"play", "move", "power", "done"}
                        /\ activePlayer' \in {activePlayer, NextP}
                        /\ suddenDeath' \in {suddenDeath, TRUE}
                        /\ UNCHANGED <<faceUpSupplyCount, totalCards>>

PowerResolveExhaust ==
  /\ phase = "power"
  /\ deckCount = 0
  /\ ~suddenDeath
  /\ phase' = "exhausted"
  /\ UNCHANGED <<activePlayer, deckCount, boardCount, discardCount, suddenDeath, handCounts, goalPresent, faceUpSupplyCount, totalCards>>

\* KNOW-HOW: discard 1 board card, then draw 1 (normal) or refill open market (reshuffle) or no draw (greed/sudden-death) or exhaust
PowerKnowHow ==
  /\ phase = "power"
  /\ boardCount > 0
  /\ boardCount' = boardCount - 1
  /\ \/ /\ discardCount' = discardCount + 1
        /\ \/ /\ deckCount > 0
              /\ ~suddenDeath
              /\ deckCount' = deckCount - 1
              /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
              /\ \/ /\ activePlayer' = NextP
                    /\ phase' \in {"move", "play"}
                 \/ /\ activePlayer' = activePlayer
                    /\ phase' = "move"
           \/ /\ \/ /\ activePlayer' = NextP
                    /\ phase' \in {"move", "play"}
                 \/ /\ activePlayer' = activePlayer
                    /\ phase' \in {"move", "power", "done"}
              /\ UNCHANGED <<deckCount, handCounts>>
           \/ /\ deckCount = 0
              /\ ~suddenDeath
              /\ phase' = "exhausted"
              /\ UNCHANGED <<activePlayer, deckCount, handCounts>>
        /\ UNCHANGED faceUpSupplyCount
     \/ \* Open-Market refill after KnowHow discards a board card: may draw straight from deck
        \* (discardCount' = discardCount + 1) or reshuffle discard into deck (remDiscard \in {0, 1}).
        /\ ~suddenDeath
        /\ faceUpSupplyCount < 3
        /\ \E refill \in 1..3 :
             /\ faceUpSupplyCount + refill <= 3
             /\ LET totalPool == deckCount + discardCount + 1
                IN /\ refill <= totalPool
                   /\ \E remDiscard \in {0, 1, discardCount + 1} :
                        /\ remDiscard + refill <= totalPool
                        /\ LET newDeck == totalPool - refill - remDiscard
                           IN /\ deckCount' = newDeck
                              /\ discardCount' = remDiscard
                              /\ faceUpSupplyCount' = faceUpSupplyCount + refill
                              /\ UNCHANGED <<activePlayer, handCounts>>
                              /\ \/ phase' \in {"power", "done"}
                                 \/ /\ newDeck = 0
                                    /\ phase' = "exhausted"
  /\ UNCHANGED <<suddenDeath, goalPresent, totalCards>>

\* PHILOSOPHY: discard old goal (if present), move 1 hand card to goal, draw 1 (+ optional end-turn draw)
PowerPhilosophy ==
  /\ phase = "power"
  /\ handCounts[activePlayer] > 0
  /\ LET hadGoal == IF goalPresent[activePlayer] THEN 1 ELSE 0
     IN /\ goalPresent' = [goalPresent EXCEPT ![activePlayer] = TRUE]
        /\ discardCount' = discardCount + hadGoal
        /\ \/ /\ deckCount >= 2
              /\ ~suddenDeath
              /\ deckCount' = deckCount - 2
              /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1] \* -1 goal + 1 phil + 1 end-turn
              /\ \/ /\ activePlayer' = NextP
                    /\ phase' \in {"move", "play"}
                 \/ /\ activePlayer' = activePlayer
                    /\ phase' = "move"
           \/ /\ deckCount >= 1
              /\ ~suddenDeath
              /\ deckCount' = deckCount - 1
              /\ handCounts' = handCounts \* -1 goal + 1 phil (greed bonus, draft-market, or exhaust on end-turn)
              /\ \/ /\ activePlayer' = NextP
                    /\ phase' \in {"move", "play"}
                 \/ /\ activePlayer' = activePlayer
                    /\ phase' \in {"move", "power", "done"}
                 \/ /\ deckCount = 1
                    /\ phase' = "exhausted"
                    /\ UNCHANGED activePlayer
           \/ /\ deckCount = 0
              /\ ~suddenDeath
              /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ - 1]
              /\ phase' = "exhausted"
              /\ UNCHANGED <<deckCount, activePlayer>>
           \/ /\ suddenDeath
              /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ - 1]
              /\ \/ /\ activePlayer' = NextP
                    /\ phase' \in {"move", "play"}
                 \/ /\ activePlayer' = activePlayer
                    /\ phase' \in {"move", "done"}
              /\ UNCHANGED deckCount
  /\ UNCHANGED <<boardCount, suddenDeath, faceUpSupplyCount, totalCards>>

\* LUCK: discard entire hand and draw up to 3 (respecting universal 3-card hand cap; no extra end-turn draw)
PowerLuck ==
  /\ phase = "power"
  /\ LET h == handCounts[activePlayer]
     IN /\ discardCount' = discardCount + h
        /\ \/ /\ deckCount >= 3
              /\ ~suddenDeath
              /\ deckCount' = deckCount - 3
              /\ handCounts' = [handCounts EXCEPT ![activePlayer] = 3]
              /\ \/ /\ activePlayer' = NextP
                    /\ phase' \in {"move", "play"}
                 \/ /\ activePlayer' = activePlayer
                    /\ phase' \in {"move", "power", "done"}
           \/ /\ deckCount < 3
              /\ ~suddenDeath
              /\ handCounts' = [handCounts EXCEPT ![activePlayer] = deckCount]
              /\ deckCount' = 0
              /\ phase' = "exhausted"
              /\ UNCHANGED activePlayer
           \/ /\ suddenDeath
              /\ handCounts' = [handCounts EXCEPT ![activePlayer] = 0]
              /\ \/ /\ activePlayer' = NextP
                    /\ phase' \in {"move", "play"}
                 \/ /\ activePlayer' = activePlayer
                    /\ phase' \in {"move", "done"}
              /\ UNCHANGED deckCount
  /\ UNCHANGED <<boardCount, suddenDeath, goalPresent, faceUpSupplyCount, totalCards>>

\* GREED: draw 1 or 2 cards and enter play-card (or exhaust / end turn if no playable hand)
PowerGreed ==
  /\ phase = "power"
  /\ \/ /\ deckCount >= 2
        /\ ~suddenDeath
        /\ deckCount' = deckCount - 2
        /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 2]
        /\ phase' = "play"
        /\ UNCHANGED activePlayer
     \/ /\ deckCount >= 1
        /\ ~suddenDeath
        /\ deckCount' = deckCount - 1
        /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
        /\ \/ /\ phase' \in {"play", "power"}
              /\ UNCHANGED activePlayer
           \/ /\ deckCount = 1
              /\ phase' = "exhausted"
              /\ UNCHANGED activePlayer
     \/ /\ deckCount = 0
        /\ ~suddenDeath
        /\ phase' = "exhausted"
        /\ UNCHANGED <<deckCount, handCounts, activePlayer>>
     \/ /\ suddenDeath
        /\ phase' \in {"play", "move", "done"}
        /\ activePlayer' \in {activePlayer, NextP}
        /\ UNCHANGED <<deckCount, handCounts>>
  /\ UNCHANGED <<boardCount, discardCount, suddenDeath, goalPresent, faceUpSupplyCount, totalCards>>

\* --- EXHAUSTION CHOICE ---

ChooseSuddenDeath ==
  /\ phase = "exhausted"
  /\ suddenDeath' = TRUE
  /\ phase' \in {"move", "play", "done"}
  /\ activePlayer' \in {activePlayer, NextP}
  /\ UNCHANGED <<deckCount, boardCount, discardCount, handCounts, goalPresent, faceUpSupplyCount, totalCards>>

ChooseArmageddon ==
  /\ phase = "exhausted"
  /\ ~suddenDeath
  /\ \E reclaimedBoard \in 0..boardCount, drawNow \in 0..4 :
       LET newPool == reclaimedBoard + discardCount
       IN /\ newPool > 0
          /\ drawNow <= newPool
          /\ boardCount' = boardCount - reclaimedBoard
          /\ discardCount' = 0
          /\ deckCount' = newPool - drawNow
          /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + drawNow]
          /\ phase' \in {"move", "play", "exhausted"}
          /\ activePlayer' \in {activePlayer, NextP}
          /\ UNCHANGED <<suddenDeath, goalPresent, faceUpSupplyCount, totalCards>>


\* --- OPEN MARKET DRAFT & ZERO-CLICK CONVEYOR (mapped to "power") ---

PlayGreedReinventGoal ==
  /\ phase = "play"
  /\ handCounts[activePlayer] > 0
  /\ LET hadGoal == IF goalPresent[activePlayer] THEN 1 ELSE 0
     IN /\ goalPresent' = [goalPresent EXCEPT ![activePlayer] = TRUE]
        /\ discardCount' = discardCount + hadGoal
        /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ - 1]
        /\ activePlayer' \in {activePlayer, NextP}
        /\ phase' \in {"move", "play", "power", "done"}
        /\ UNCHANGED <<deckCount, boardCount, suddenDeath, faceUpSupplyCount, totalCards>>

PowerDraftMarket ==
  /\ phase = "power"
  /\ faceUpSupplyCount > 0
  /\ \E taken \in {1}, flush \in {0, 1}, refill \in 0..3 :
       /\ faceUpSupplyCount - taken - flush >= 0
       /\ faceUpSupplyCount - taken - flush + refill <= 3
       /\ deckCount >= refill
       /\ deckCount' = deckCount - refill
       /\ discardCount' = discardCount + flush
       /\ faceUpSupplyCount' = faceUpSupplyCount - taken - flush + refill
       /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + taken]
       /\ activePlayer' \in {activePlayer, NextP}
       /\ phase' \in {"power", "move", "play", "done"}
       /\ UNCHANGED <<boardCount, suddenDeath, goalPresent, totalCards>>

PowerDraftMarketReshuffle ==
  /\ phase = "power"
  /\ ~suddenDeath
  /\ faceUpSupplyCount > 0
  /\ deckCount <= 3
  /\ \E taken \in {0, 1}, flush \in {0, 1}, refill \in 0..3, blindDraw \in {0, 1} :
       /\ taken + blindDraw = 1
       /\ faceUpSupplyCount - taken - flush >= 0
       /\ faceUpSupplyCount - taken - flush + refill <= 3
       /\ LET totalPool == deckCount + discardCount + flush
              drawTotal == refill + blindDraw
          IN /\ drawTotal <= totalPool
             /\ \E remDiscard \in {0, 1} :
                  /\ remDiscard <= totalPool - drawTotal
                  /\ LET newDeck == totalPool - drawTotal - remDiscard
                         newSupply == faceUpSupplyCount - taken - flush + refill
                     IN /\ deckCount' = newDeck
                        /\ discardCount' = remDiscard
                        /\ faceUpSupplyCount' = newSupply
                        /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
                        /\ ZoneSum(newDeck, boardCount, remDiscard, newSupply, handCounts', goalPresent) = TotalCards
                        /\ activePlayer' \in {activePlayer, NextP}
                        /\ phase' \in {"power", "move", "play", "exhausted", "done"}
                        /\ suddenDeath' \in {suddenDeath, TRUE}
                        /\ UNCHANGED <<boardCount, goalPresent, totalCards>>

PowerMarketBlindConveyor ==
  /\ phase = "power"
  /\ ~suddenDeath
  /\ deckCount >= 1
  /\ \E flush \in {0, 1}, refill \in 0..3 :
       /\ faceUpSupplyCount - flush >= 0
       /\ faceUpSupplyCount - flush + refill <= 3
       /\ deckCount >= 1 + refill
       /\ deckCount' = deckCount - 1 - refill
       /\ discardCount' = discardCount + flush
       /\ faceUpSupplyCount' = faceUpSupplyCount - flush + refill
       /\ handCounts' = [handCounts EXCEPT ![activePlayer] = @ + 1]
       /\ activePlayer' \in {activePlayer, NextP}
       /\ phase' \in {"power", "move", "play", "done"}
       /\ UNCHANGED <<boardCount, suddenDeath, goalPresent, totalCards>>

DoneStutter ==
  /\ phase = "done"
  /\ UNCHANGED vars

Next ==
  \/ SetupGoal
  \/ SetupPlace
  \/ SetupExplorer
  \/ MoveStep
  \/ MoveVoidDraw
  \/ MoveVoidDrawAndEndTurn
  \/ MoveVoidPrepReshuffle
  \/ MoveVoidDraw2Pick1
  \/ MoveVoidCrossroadsRefill
  \/ MoveVoidCrossroads
  \/ MoveVoidDrawToExhaust
  \/ MoveVoidDrawSuddenDeath
  \/ MoveVoidNoGoalSuddenDeath
  \/ MoveVoidExhaust
  \/ MoveVoidReshuffleDraw
  \/ MoveVoidEmptyKeepGoal
  \/ MoveFinishEndTurnDraw
  \/ MoveFinishReshuffleEndTurnDraw
  \/ MoveFinishEndTurnNoDraw
  \/ MoveFinishExhaust
  \/ PlayCard
  \/ PlaySkipEmptyHand
  \/ PlayGreedReinventGoal
  \/ PowerStepNoCardDelta
  \/ PowerResolveEndTurnDraw
  \/ PowerResolveReshuffleEndTurnDraw
  \/ PowerResolveEndTurnNoDraw
  \/ PowerLuckTopDeck
  \/ TrimHandDiscard
  \/ PowerDrawToTrim
  \/ PowerReshuffleAndDraw
  \/ PowerResolveExhaust
  \/ PowerKnowHow
  \/ PowerPhilosophy
  \/ PowerLuck
  \/ PowerGreed
  \/ ChooseSuddenDeath
  \/ ChooseArmageddon
  \/ PowerDraftMarket
  \/ PowerDraftMarketReshuffle
  \/ PowerMarketBlindConveyor
  \/ DoneStutter

Spec == Init /\ [][Next]_vars
=============================================================================
