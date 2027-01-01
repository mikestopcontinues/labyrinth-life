import {
  coordKey,
  type CoordKey,
  type EdgeIdx,
  type Facing,
  type SoloPresetId,
  type TilePos,
} from '@lablife/engine';
import type {
  WireExplorerState,
  WireSoloAction,
  WireSoloActor,
  WireSoloState,
} from '@lablife/contract';
import type { DevianceRotationPair } from './stagingHelpers';
import { toEdgeIdx } from '../search';

const EDGE_COMPASS = ['N', 'NE', 'SE', 'S', 'SW', 'NW'] as const;

export const buildSoloSearchParams = (
  solo: SoloPresetId,
  seed?: string,
): { readonly mode: 'solo'; readonly solo: SoloPresetId; readonly seed?: string } =>
  seed !== undefined ? { mode: 'solo', solo, seed } : { mode: 'solo', solo };

export const formatSoloHintLabel = (act: WireSoloAction): string => {
  switch (act.type) {
    case 'choose-lead':
      return act.primary ? 'Hint: lead with Twin A' : 'Hint: lead with Twin B';
    case 'choose-turn-order':
      return act.playFirst ? 'Hint: play a card first' : 'Hint: move first';
    case 'play-card':
      return `Hint: play card #${String(act.cardId)} at (${String(act.coord.q)}, ${String(act.coord.r)}) rot ${EDGE_COMPASS[toEdgeIdx(act.rotation)] ?? String(act.rotation)}`;
    case 'pass-sealed-placement':
      return 'Hint: pass (board sealed)';
    case 'choose-power':
      return `Hint: use ${act.power}`;
    case 'decline-power':
      return 'Hint: skip power';
    case 'power-fizzle':
      return 'Hint: continue (power fizzles)';
    case 'step-move':
      return act.branch
        ? `Hint: take ${act.branch === 'cw' ? 'CW' : 'CCW'} branch`
        : 'Hint: step forward';
    case 'choose-swap-goal':
      return act.swap
        ? act.cardId !== undefined
          ? `Hint: swap goal to card #${String(act.cardId)}`
          : 'Hint: swap goal'
        : 'Hint: keep goal';
    case 'discard-luck-card':
      return `Hint: discard card #${String(act.cardId)}`;
    case 'power-curiosity':
      return `Hint: face ${act.facing}`;
    case 'power-charm-pawn':
      return `Hint: charm ${act.target.kind} (${act.facing})`;
    case 'power-charm-hunter-dir':
      return `Hint: turn #${String(act.hunterIdx + 1)} → ${EDGE_COMPASS[toEdgeIdx(act.edge)] ?? String(act.edge)}`;
    case 'power-charm-rival-bounce':
      return 'Hint: bounce Auditor';
    case 'power-gusto':
      return 'Hint: move +5';
    case 'power-command-pawn':
      return `Hint: command ${act.target.kind}`;
    case 'power-command-sprint':
      return 'Hint: sprint';
    case 'power-command-rival-place':
      return `Hint: place Auditor slot ${String(act.slot + 1)}${act.swapOthers ? ' (swap)' : ''}`;
    case 'power-stealth':
      return `Hint: stealth to (${act.dest.cardKey} e${String(act.dest.worldEdge)} ${act.dest.portal} ${act.facing})`;
    case 'power-logic':
      return `Hint: rotate (${String(act.coord.q)}, ${String(act.coord.r)}) → ${EDGE_COMPASS[toEdgeIdx(act.rotation)] ?? String(act.rotation)}`;
    case 'power-brawn':
      return `Hint: move (${String(act.from.q)}, ${String(act.from.r)}) → (${String(act.to.q)}, ${String(act.to.r)}) rot ${EDGE_COMPASS[toEdgeIdx(act.rotation)] ?? String(act.rotation)}`;
    case 'power-deviance':
      return `Hint: swap (${String(act.coordA.q)}, ${String(act.coordA.r)}) ↔ (${String(act.coordB.q)}, ${String(act.coordB.r)}) rot ${EDGE_COMPASS[toEdgeIdx(act.rotationA)] ?? String(act.rotationA)}/${EDGE_COMPASS[toEdgeIdx(act.rotationB)] ?? String(act.rotationB)}`;
    case 'power-creativity':
      return `Hint: exchange #${String(act.handCardId)} at (${String(act.target.q)}, ${String(act.target.r)}) rot ${EDGE_COMPASS[toEdgeIdx(act.rotation)] ?? String(act.rotation)}`;
    case 'power-know-how':
      return `Hint: remove (${String(act.coord.q)}, ${String(act.coord.r)})`;
    case 'power-sanctuary':
      return 'Hint: shield 1 turn (Know-How)';
    case 'power-luck':
      return 'Hint: draw Luck';
    case 'power-philosophy':
      return `Hint: swap slot ${String(act.slot + 1)} with #${String(act.handCardId)}`;
    case 'power-faith':
      return `Hint: faith → ${act.power}`;
    case 'power-wit':
      return `Hint: wit → ${act.power}`;
    case 'power-greed':
      return 'Hint: greed (draw & play)';
    case 'power-lust':
      return `Hint: lust → ${act.power} (#${String(act.handCardId)})`;
  }
  return act satisfies never;
};

export const rollFreshSoloSeed = (): string =>
  `solo-${Math.floor(100_000 + Math.random() * 900_000)}`;

export const resolveSoloActorExplorer = (
  state: WireSoloState,
  actor: WireSoloActor,
): WireExplorerState | null => {
  switch (actor.kind) {
    case 'primary':
      return state.explorer;
    case 'partner':
      return state.mode.archetype === 'the-other-you' ? state.mode.partner : null;
    case 'hunter':
      return state.mode.archetype === 'shadow-hunt'
        ? (state.mode.hunters[actor.index]?.pos ?? null)
        : null;
    case 'rival':
      return state.mode.archetype === 'usurpers-wake' ? (state.mode.rivalPawn ?? null) : null;
    case 'patron':
      return state.mode.archetype === 'patron-tour' ? state.mode.patron : null;
    default: {
      const exhaustive: never = actor;
      return exhaustive;
    }
  }
};

export const findSoloDevianceMatch = (
  legal: readonly WireSoloAction[],
  k1: CoordKey,
  k2: CoordKey,
): Extract<WireSoloAction, { type: 'power-deviance' }> | undefined =>
  legal.find((a): a is Extract<WireSoloAction, { type: 'power-deviance' }> => {
    if (a.type !== 'power-deviance') return false;
    const ka = coordKey(a.coordA);
    const kb = coordKey(a.coordB);
    return (ka === k1 && kb === k2) || (ka === k2 && kb === k1);
  });

export const computeSoloDeviancePairs = (
  legal: readonly WireSoloAction[],
  k1: CoordKey | null,
  k2: CoordKey | null,
): readonly DevianceRotationPair[] => {
  if (!k1 || !k2) return [];
  const pairs: DevianceRotationPair[] = [];
  for (const a of legal) {
    if (a.type !== 'power-deviance') continue;
    const ka = coordKey(a.coordA);
    const kb = coordKey(a.coordB);
    if (ka === k1 && kb === k2) {
      pairs.push({ rotA: toEdgeIdx(a.rotationA), rotB: toEdgeIdx(a.rotationB) });
    } else if (ka === k2 && kb === k1) {
      pairs.push({ rotA: toEdgeIdx(a.rotationB), rotB: toEdgeIdx(a.rotationA) });
    }
  }
  return pairs;
};

/**
 * Returns the exact canonical `power-deviance` action matching `(k1, k2, rot1, rot2)`
 * so reversed click order still satisfies `SoloSession::apply` exact membership checks.
 */
export const buildCanonicalSoloDevianceAction = (
  legal: readonly WireSoloAction[],
  k1: CoordKey,
  k2: CoordKey,
  rot1: EdgeIdx,
  rot2: EdgeIdx,
): Extract<WireSoloAction, { type: 'power-deviance' }> | null => {
  for (const a of legal) {
    if (a.type !== 'power-deviance') continue;
    const ka = coordKey(a.coordA);
    const kb = coordKey(a.coordB);
    if (
      ka === k1 &&
      kb === k2 &&
      toEdgeIdx(a.rotationA) === rot1 &&
      toEdgeIdx(a.rotationB) === rot2
    ) {
      return a;
    }
    if (
      ka === k2 &&
      kb === k1 &&
      toEdgeIdx(a.rotationA) === rot2 &&
      toEdgeIdx(a.rotationB) === rot1
    ) {
      return a;
    }
  }
  return findSoloDevianceMatch(legal, k1, k2) ?? null;
};

export interface StealthDestOption {
  readonly pos: TilePos;
  readonly facings: readonly Facing[];
}

export const collectUniqueStealthDests = (
  legal: readonly WireSoloAction[],
  parseCoordKey: (raw: string) => CoordKey,
): readonly StealthDestOption[] => {
  const byKey = new Map<string, { readonly pos: TilePos; readonly facings: Facing[] }>();
  for (const a of legal) {
    if (a.type !== 'power-stealth') continue;
    const key = `${a.dest.cardKey}:${String(a.dest.worldEdge)}:${a.dest.portal}`;
    const existing = byKey.get(key);
    if (existing) {
      if (!existing.facings.includes(a.facing)) existing.facings.push(a.facing);
    } else {
      byKey.set(key, {
        pos: {
          cardKey: parseCoordKey(a.dest.cardKey),
          worldEdge: toEdgeIdx(a.dest.worldEdge),
          portal: a.dest.portal,
        },
        facings: [a.facing],
      });
    }
  }
  return Array.from(byKey.values());
};

export const getLegalStealthFacings = (
  legal: readonly WireSoloAction[],
  pos: TilePos,
): readonly Facing[] => {
  const facings: Facing[] = [];
  for (const a of legal) {
    if (a.type !== 'power-stealth') continue;
    if (
      a.dest.cardKey === pos.cardKey &&
      toEdgeIdx(a.dest.worldEdge) === pos.worldEdge &&
      a.dest.portal === pos.portal &&
      !facings.includes(a.facing)
    ) {
      facings.push(a.facing);
    }
  }
  return facings;
};

export const getSoloPhilosophySlots = (legal: readonly WireSoloAction[]): readonly number[] => {
  const set = new Set<number>();
  for (const a of legal) {
    if (a.type === 'power-philosophy') set.add(a.slot);
  }
  return Array.from(set).toSorted((a, b) => a - b);
};

export const formatSoloPhilosophySlotLabel = (state: WireSoloState, slot: number): string => {
  const m = state.mode;
  if (m.archetype === 'shadow-hunt') return `Goal ${String(slot + 1)}`;
  if (m.archetype === 'usurpers-wake') return `Market ${String(slot + 1)}`;
  if (m.archetype === 'patron-tour') return `Commission ${String(slot + 1)}`;
  return m.leadIsA ? 'Twin A Goal' : 'Twin B Goal';
};

export const formatSoloCharmHunterDirLabel = (
  state: WireSoloState,
  hunterIdx: number,
  edge: number,
): string => {
  const dir = EDGE_COMPASS[toEdgeIdx(edge)] ?? `E${String(edge)}`;
  if (state.mode.archetype === 'patron-tour') return `Turn Patron → ${dir}`;
  if (state.mode.archetype === 'usurpers-wake') return `Turn Auditor → ${dir}`;
  return `Turn Hunter ${String(hunterIdx + 1)} → ${dir}`;
};

export const formatSoloCommandRivalPlaceLabel = (slot: number, swapOthers: boolean): string =>
  swapOthers ? `Auditor → Slot ${String(slot + 1)} (swap)` : `Auditor → Slot ${String(slot + 1)}`;

export const formatSoloTargetActorName = (state: WireSoloState, actor: WireSoloActor): string => {
  switch (actor.kind) {
    case 'primary':
      return state.mode.archetype === 'the-other-you' ? 'Twin A' : 'You';
    case 'partner':
      return 'Twin B';
    case 'hunter':
      return `Hunter ${String(actor.index + 1)}`;
    case 'rival':
      return 'Auditor';
    case 'patron':
      return 'Patron';
    default: {
      const exhaustive: never = actor;
      return exhaustive;
    }
  }
};
