---------------------------- MODULE PowerChains ----------------------------
(*
  Formal TLA+ model of Labyrinth Life power chaining (FAITH, WIT, LUST, GREED).
  Set Guarded = FALSE to reproduce the infinite-chain gap in the naive 3-page PDF rules.
  Set Guarded = TRUE  to verify that our `no-repeat-source` + `GreedLimit` guard guarantees
  bounded, deadlock-free resolution across all reachable states.
*)
EXTENDS Integers, FiniteSets

CONSTANTS
  Guarded,        \* BOOLEAN: TRUE = engine safety guard, FALSE = literal PDF rules
  MaxDepth,       \* Nat: maximum allowable chain length for BoundedChain invariant
  GreedLimit      \* Nat: maximum GREED bonus plays per turn

Sources == {"played", "goal", "maze", "hand1", "hand2"}
ChainPowers == {"faith", "wit", "lust"}
AllPowers == {"faith", "wit", "lust", "greed", "terminal"}

VARIABLES
  phase,          \* "play" | "resolve" | "done"
  currentPower,   \* AllPowers \cup {"none"}
  usedSources,    \* SUBSET Sources
  chainDepth,     \* Nat
  greedCount      \* Nat

vars == <<phase, currentPower, usedSources, chainDepth, greedCount>>

TypeOK ==
  /\ phase \in {"play", "resolve", "done"}
  /\ currentPower \in AllPowers \cup {"none"}
  /\ usedSources \subseteq Sources
  /\ chainDepth \in Nat
  /\ greedCount \in Nat

Init ==
  /\ phase = "play"
  /\ currentPower = "none"
  /\ usedSources = {}
  /\ chainDepth = 0
  /\ greedCount = 0

PlayCard ==
  /\ phase = "play"
  /\ \E p \in AllPowers :
       /\ phase' = "resolve"
       /\ currentPower' = p
       /\ usedSources' = {"played"}
       /\ chainDepth' = 1
       /\ UNCHANGED greedCount

ChainFrom(src, nextP) ==
  /\ (~Guarded \/ src \notin usedSources)
  /\ currentPower' = nextP
  /\ usedSources' = usedSources \cup {src}
  /\ chainDepth' = chainDepth + 1
  /\ UNCHANGED <<phase, greedCount>>

ResolveFaith ==
  /\ phase = "resolve"
  /\ currentPower = "faith"
  /\ IF Guarded /\ "goal" \in usedSources
     THEN /\ phase' = "done"
          /\ currentPower' = "none"
          /\ UNCHANGED <<usedSources, chainDepth, greedCount>>
     ELSE \E nextP \in AllPowers : ChainFrom("goal", nextP)

ResolveWit ==
  /\ phase = "resolve"
  /\ currentPower = "wit"
  /\ IF Guarded /\ "maze" \in usedSources
     THEN /\ phase' = "done"
          /\ currentPower' = "none"
          /\ UNCHANGED <<usedSources, chainDepth, greedCount>>
     ELSE \E nextP \in AllPowers : ChainFrom("maze", nextP)

ResolveLust ==
  /\ phase = "resolve"
  /\ currentPower = "lust"
  /\ IF Guarded /\ {"hand1", "hand2"} \subseteq usedSources
     THEN /\ phase' = "done"
          /\ currentPower' = "none"
          /\ UNCHANGED <<usedSources, chainDepth, greedCount>>
     ELSE \E src \in {"hand1", "hand2"}, nextP \in AllPowers : ChainFrom(src, nextP)

ResolveGreed ==
  /\ phase = "resolve"
  /\ currentPower = "greed"
  /\ IF Guarded /\ greedCount >= GreedLimit
     THEN /\ phase' = "done"
          /\ currentPower' = "none"
          /\ UNCHANGED <<usedSources, chainDepth, greedCount>>
     ELSE /\ phase' = "play"
          /\ currentPower' = "none"
          /\ usedSources' = {}
          /\ chainDepth' = 0
          /\ greedCount' = greedCount + 1

ResolveTerminal ==
  /\ phase = "resolve"
  /\ currentPower = "terminal"
  /\ phase' = "done"
  /\ currentPower' = "none"
  /\ UNCHANGED <<usedSources, chainDepth, greedCount>>

DoneStutter ==
  /\ phase = "done"
  /\ UNCHANGED vars

Next ==
  \/ PlayCard
  \/ ResolveFaith
  \/ ResolveWit
  \/ ResolveLust
  \/ ResolveGreed
  \/ ResolveTerminal
  \/ DoneStutter

BoundedChain ==
  /\ chainDepth <= MaxDepth
  /\ greedCount <= GreedLimit

Spec == Init /\ [][Next]_vars
=============================================================================
