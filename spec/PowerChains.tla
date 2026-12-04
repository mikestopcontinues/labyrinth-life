---------------------------- MODULE PowerChains ----------------------------
(*
  Formal TLA+ model of Labyrinth Life power chaining (FAITH, WIT, LUST, GREED).

  Canonical rule (Guarded = TRUE):
  - Repeats in a chain vanish: once FAITH, WIT, or LUST has been used in a chain,
    it is no longer available later in that chain (no arbitrary MaxDepth needed).
  - GREED has NO artificial GreedLimit: each GREED consumes a card from a finite
    hand/deck/board supply and starts a fresh play-card step cleanly.

  Set Guarded = FALSE to reproduce the infinite-chain gap when repeat powers are
  not removed from the chain.
*)
EXTENDS Integers, FiniteSets

CONSTANTS
  Guarded,        \* BOOLEAN: TRUE = canonical "repeats vanish" rule, FALSE = naive PDF rules
  MaxDepth,       \* Nat: theorem bound (4 = |{faith, wit, lust}| + 1 terminal)
  MaxCards        \* Nat: finite card supply bounding GREED bonus plays naturally

ChainPowers == {"faith", "wit", "lust"}
AllPowers == {"faith", "wit", "lust", "greed", "terminal"}

VARIABLES
  phase,          \* "play" | "resolve" | "done"
  currentPower,   \* AllPowers \cup {"none"}
  usedPowers,     \* SUBSET AllPowers
  chainDepth,     \* Nat
  cardsRemaining  \* 0..MaxCards: remaining playable cards for GREED bonus plays

vars == <<phase, currentPower, usedPowers, chainDepth, cardsRemaining>>

TypeOK ==
  /\ phase \in {"play", "resolve", "done"}
  /\ currentPower \in AllPowers \cup {"none"}
  /\ usedPowers \subseteq AllPowers
  /\ chainDepth \in Nat
  /\ cardsRemaining \in 0..MaxCards

Init ==
  /\ phase = "play"
  /\ currentPower = "none"
  /\ usedPowers = {}
  /\ chainDepth = 0
  /\ cardsRemaining = MaxCards

PlayCard ==
  /\ phase = "play"
  /\ cardsRemaining > 0
  /\ \E p \in AllPowers :
       /\ phase' = "resolve"
       /\ currentPower' = p
       /\ usedPowers' = {p}
       /\ chainDepth' = 1
       /\ cardsRemaining' = cardsRemaining - 1

ChainTo(nextP) ==
  /\ (~Guarded \/ nextP \notin usedPowers)
  /\ currentPower' = nextP
  /\ usedPowers' = usedPowers \cup {nextP}
  /\ chainDepth' = chainDepth + 1
  /\ UNCHANGED <<phase, cardsRemaining>>

ResolveChainPower ==
  /\ phase = "resolve"
  /\ currentPower \in ChainPowers
  /\ \/ \E nextP \in AllPowers : ChainTo(nextP)
     \/ \* All target powers already used in this chain -> power fizzles cleanly
        /\ Guarded
        /\ phase' = "done"
        /\ currentPower' = "none"
        /\ UNCHANGED <<usedPowers, chainDepth, cardsRemaining>>

ResolveGreed ==
  /\ phase = "resolve"
  /\ currentPower = "greed"
  /\ IF cardsRemaining = 0
     THEN /\ phase' = "done"
          /\ currentPower' = "none"
          /\ UNCHANGED <<usedPowers, chainDepth, cardsRemaining>>
     ELSE /\ phase' = "play"
          /\ currentPower' = "none"
          /\ usedPowers' = {}
          /\ chainDepth' = 0
          /\ UNCHANGED cardsRemaining

ResolveTerminal ==
  /\ phase = "resolve"
  /\ currentPower = "terminal"
  /\ phase' = "done"
  /\ currentPower' = "none"
  /\ UNCHANGED <<usedPowers, chainDepth, cardsRemaining>>

DoneStutter ==
  /\ phase = "done"
  /\ UNCHANGED vars

Next ==
  \/ PlayCard
  \/ ResolveChainPower
  \/ ResolveGreed
  \/ ResolveTerminal
  \/ DoneStutter

\* Under canonical "repeats vanish", chainDepth <= 4 is a mathematical theorem with NO MaxDepth cap!
BoundedChain ==
  chainDepth <= MaxDepth

Spec == Init /\ [][Next]_vars
=============================================================================
