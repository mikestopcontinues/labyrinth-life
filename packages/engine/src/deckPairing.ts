import { CANONICAL_ROLES } from './canonicalRoles';
import { POWER_NAMES, type CardDef, type PowerName, type TileLoop, type TileType } from './types';

export type DeckGenerationConfig = {
  /** Max allowed spread between highest- and lowest-valued power across all 120 cards (canonical: 1). */
  readonly maxDelta: number;
  /** Maximum restart attempts if a pass finishes above maxDelta (canonical: 10). */
  readonly maxTries: number;
  /** Valuation weight for each internal span segment (`path_se`, `path_sw`). Default: 1. */
  readonly spanValue: number;
  /** Valuation weight for an outer exit segment (`path_nn`). Default: 1.5. */
  readonly exitValue: number;
};

export const DEFAULT_DECK_CONFIG: DeckGenerationConfig = {
  maxDelta: 1,
  maxTries: 10,
  spanValue: 1,
  exitValue: 1.5,
};

export type GeneratedDeck = {
  readonly seed: string;
  readonly config: DeckGenerationConfig;
  readonly cards: readonly CardDef[];
  /** Observed `max(powerValue) - min(powerValue)` across all 16 powers. */
  readonly powerValueDelta: number;
  /** Whether the deck was recalled from a persistent store or freshly generated. */
  readonly source: 'generated' | 'store';
};

export type DeckStore = {
  readonly findBySeed: (seed: string, config: DeckGenerationConfig) => GeneratedDeck | null;
  readonly save: (deck: GeneratedDeck) => void;
};

export type AsyncDeckStore = {
  readonly findBySeed: (
    seed: string,
    config: DeckGenerationConfig,
  ) => Promise<GeneratedDeck | null>;
  readonly save: (deck: GeneratedDeck) => Promise<void>;
};

export type DeckGenerator = {
  readonly getOrCreateDeck: (seed: string, config?: Partial<DeckGenerationConfig>) => GeneratedDeck;
};

export const resolveDeckConfig = (
  overrides?: Partial<DeckGenerationConfig>,
): DeckGenerationConfig => ({
  maxDelta: overrides?.maxDelta ?? DEFAULT_DECK_CONFIG.maxDelta,
  maxTries: overrides?.maxTries ?? DEFAULT_DECK_CONFIG.maxTries,
  spanValue: overrides?.spanValue ?? DEFAULT_DECK_CONFIG.spanValue,
  exitValue: overrides?.exitValue ?? DEFAULT_DECK_CONFIG.exitValue,
});

export const getTileTypeValue = (tile: TileType, config: DeckGenerationConfig): number => {
  switch (tile) {
    case 'wall':
      return 0;
    case 'loop':
      return 2 * config.spanValue;
    case 'east':
    case 'west':
      return config.exitValue + config.spanValue;
    case 'fork':
      return config.exitValue + 2 * config.spanValue;
    default: {
      const exhaustive: never = tile;
      return exhaustive;
    }
  }
};

export const getTileLoopValue = (
  loop: TileLoop,
  config: DeckGenerationConfig = DEFAULT_DECK_CONFIG,
): number => {
  let sum = 0;
  for (const t of loop) {
    sum += getTileTypeValue(t, config);
  }
  return sum;
};

export const computePowerValueTotals = (
  cards: readonly CardDef[],
  config: DeckGenerationConfig = DEFAULT_DECK_CONFIG,
): Readonly<Record<PowerName, number>> => {
  const totals: Record<string, number> = {};
  for (const p of POWER_NAMES) {
    totals[p] = 0;
  }
  for (const card of cards) {
    const val = getTileLoopValue(card.tiles, config);
    totals[card.powers[0]] = (totals[card.powers[0]] ?? 0) + val;
    totals[card.powers[1]] = (totals[card.powers[1]] ?? 0) + val;
  }
  return totals as Record<PowerName, number>;
};

export const computePowerValueDelta = (
  cards: readonly CardDef[],
  config: DeckGenerationConfig = DEFAULT_DECK_CONFIG,
): number => {
  const totals = Object.values(computePowerValueTotals(cards, config));
  return Math.max(...totals) - Math.min(...totals);
};

// Local deterministic PRNG cursor
type RngCursor = {
  state: number;
  next: () => number;
};

const createRngCursor = (seed: string): RngCursor => {
  let h = 2166136261;
  for (let i = 0; i < seed.length; i++) {
    h ^= seed.charCodeAt(i);
    h = Math.imul(h, 16777619);
  }
  const cursor: RngCursor = {
    state: h >>> 0,
    next() {
      const next = (cursor.state + 0x6d2b79f5) | 0;
      cursor.state = next >>> 0;
      let t = Math.imul(next ^ (next >>> 15), 1 | next);
      t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
      return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
    },
  };
  return cursor;
};

const shuffleInPlace = <T>(arr: T[], rng: RngCursor): T[] => {
  for (let i = arr.length - 1; i > 0; i--) {
    const j = Math.floor(rng.next() * (i + 1));
    const tmp = arr[i]!;
    arr[i] = arr[j]!;
    arr[j] = tmp;
  }
  return arr;
};

type IndexedLoop = {
  readonly id: number;
  readonly tiles: TileLoop;
  readonly value: number;
};

type RoleEntry = {
  readonly idx: number;
  readonly name: string;
  readonly power1: PowerName;
  readonly power2: PowerName;
};

type PairedEntry = {
  readonly role: RoleEntry;
  loop: IndexedLoop;
};

const pickExtraLoopsGaussian = (
  loops: readonly IndexedLoop[],
  count: number,
  rng: RngCursor,
): IndexedLoop[] => {
  const values = loops.map((l) => l.value);
  const mu = values.reduce((a, b) => a + b, 0) / values.length;
  const variance = values.reduce((a, b) => a + (b - mu) ** 2, 0) / values.length;
  const sigma = Math.sqrt(Math.max(variance, 1e-9));

  const remaining = loops.map((loop) => ({
    loop,
    weight: Math.exp(-0.5 * ((loop.value - mu) / sigma) ** 2) / (sigma * Math.sqrt(2 * Math.PI)),
  }));

  const picked: IndexedLoop[] = [];
  while (picked.length < count && remaining.length > 0) {
    let total = 0;
    for (const item of remaining) total += item.weight;
    let target = rng.next() * total;
    let chosenIdx = remaining.length - 1;
    for (let i = 0; i < remaining.length; i++) {
      target -= remaining[i]!.weight;
      if (target <= 0) {
        chosenIdx = i;
        break;
      }
    }
    picked.push(remaining[chosenIdx]!.loop);
    remaining.splice(chosenIdx, 1);
  }
  return picked;
};

const tryBalancedPass = (
  baseLoops: readonly IndexedLoop[],
  roles: readonly RoleEntry[],
  rng: RngCursor,
): { readonly pairs: PairedEntry[]; readonly delta: number } => {
  // 58 * 2 + 4 Gaussian-weighted extras = 120 loops, sorted descending by value
  const shuffled = shuffleInPlace([...baseLoops], rng);
  const packLoops = shuffled
    .flatMap((l) => [l, l])
    .concat(pickExtraLoopsGaussian(baseLoops, 4, rng))
    .toSorted((a, b) => b.value - a.value);

  // First pass: assign loops from highest to lowest value to lowest-value compatible role
  let pairs: PairedEntry[] = [];
  const powerLoops = new Map<PowerName, Set<number>>();
  const powerValue = new Map<PowerName, number>();

  const resetMaps = () => {
    powerLoops.clear();
    powerValue.clear();
    for (const p of POWER_NAMES) {
      powerLoops.set(p, new Set());
      powerValue.set(p, 0);
    }
  };

  for (let attempt = 0; attempt < 25 && pairs.length === 0; attempt++) {
    resetMaps();
    const unassigned = shuffleInPlace([...roles], rng);
    const candidatePairs: PairedEntry[] = [];
    let ok = true;

    for (const loop of packLoops) {
      // Pick unassigned role with minimum combined power value (random tie-break via shuffled order)
      let bestIdx = -1;
      let bestVal = Infinity;
      for (let i = 0; i < unassigned.length; i++) {
        const r = unassigned[i]!;
        if (powerLoops.get(r.power1)!.has(loop.id) || powerLoops.get(r.power2)!.has(loop.id)) {
          continue;
        }
        const val = powerValue.get(r.power1)! + powerValue.get(r.power2)!;
        if (val < bestVal) {
          bestVal = val;
          bestIdx = i;
        }
      }
      if (bestIdx === -1) {
        ok = false;
        break;
      }
      const chosenRole = unassigned.splice(bestIdx, 1)[0]!;
      powerLoops.get(chosenRole.power1)!.add(loop.id);
      powerLoops.get(chosenRole.power2)!.add(loop.id);
      powerValue.set(chosenRole.power1, powerValue.get(chosenRole.power1)! + loop.value);
      powerValue.set(chosenRole.power2, powerValue.get(chosenRole.power2)! + loop.value);
      candidatePairs.push({ role: chosenRole, loop });
    }

    if (ok) {
      pairs = candidatePairs;
    }
  }

  // Fallback if unique-combo first pass ever hits a wall (vanishingly rare): allow relaxed match
  if (pairs.length === 0) {
    resetMaps();
    const unassigned = shuffleInPlace([...roles], rng);
    for (const loop of packLoops) {
      let bestIdx = 0;
      let bestVal = Infinity;
      for (let i = 0; i < unassigned.length; i++) {
        const r = unassigned[i]!;
        const val = powerValue.get(r.power1)! + powerValue.get(r.power2)!;
        if (val < bestVal) {
          bestVal = val;
          bestIdx = i;
        }
      }
      const chosenRole = unassigned.splice(bestIdx, 1)[0]!;
      powerLoops.get(chosenRole.power1)!.add(loop.id);
      powerLoops.get(chosenRole.power2)!.add(loop.id);
      powerValue.set(chosenRole.power1, powerValue.get(chosenRole.power1)! + loop.value);
      powerValue.set(chosenRole.power2, powerValue.get(chosenRole.power2)! + loop.value);
      pairs.push({ role: chosenRole, loop });
    }
  }

  // Index cards by power for O(1) 2-opt shared-power loop swaps
  const cardsByPower = new Map<PowerName, PairedEntry[]>();
  for (const p of POWER_NAMES) cardsByPower.set(p, []);
  for (const entry of pairs) {
    cardsByPower.get(entry.role.power1)!.push(entry);
    cardsByPower.get(entry.role.power2)!.push(entry);
  }

  const getSortedPowers = () =>
    [...POWER_NAMES].toSorted((a, b) => powerValue.get(a)! - powerValue.get(b)!);

  let sorted = getSortedPowers();
  let delta = powerValue.get(sorted.at(-1)!)! - powerValue.get(sorted[0]!)!;
  let lastKey = '';

  while (delta > 0) {
    const lowPower = sorted[0]!;
    const highPower = sorted.at(-1)!;
    const key = `${lowPower}:${highPower}:${delta}`;
    if (key === lastKey) break;
    lastKey = key;

    const highByOther = new Map<PowerName, PairedEntry>();
    for (const hc of cardsByPower.get(highPower)!) {
      const other = hc.role.power1 === highPower ? hc.role.power2 : hc.role.power1;
      highByOther.set(other, hc);
    }

    let swapped = false;
    for (const lc of cardsByPower.get(lowPower)!) {
      const other = lc.role.power1 === lowPower ? lc.role.power2 : lc.role.power1;
      const hc = highByOther.get(other);
      if (!hc) continue;

      const lowLoop = lc.loop;
      const highLoop = hc.loop;

      // Preserve exact (power, loop) uniqueness invariant
      if (
        powerLoops.get(lowPower)!.has(highLoop.id) ||
        powerLoops.get(highPower)!.has(lowLoop.id)
      ) {
        continue;
      }

      const gain = highLoop.value - lowLoop.value;
      if (gain <= 0 || gain >= delta) continue;

      lc.loop = highLoop;
      hc.loop = lowLoop;

      powerValue.set(lowPower, powerValue.get(lowPower)! + gain);
      powerValue.set(highPower, powerValue.get(highPower)! - gain);

      powerLoops.get(lowPower)!.delete(lowLoop.id);
      powerLoops.get(lowPower)!.add(highLoop.id);
      powerLoops.get(highPower)!.delete(highLoop.id);
      powerLoops.get(highPower)!.add(lowLoop.id);

      swapped = true;
      break;
    }

    if (!swapped) break;
    sorted = getSortedPowers();
    delta = powerValue.get(sorted.at(-1)!)! - powerValue.get(sorted[0]!)!;
  }

  return { pairs, delta };
};

const spinTileLoop = (loop: TileLoop, spin: number): TileLoop => [
  loop[(0 + spin) % 6]!,
  loop[(1 + spin) % 6]!,
  loop[(2 + spin) % 6]!,
  loop[(3 + spin) % 6]!,
  loop[(4 + spin) % 6]!,
  loop[(5 + spin) % 6]!,
];

/**
 * Generates a full value-balanced 120-card Labyrinth Life deck matching the canonical
 * `pairGameCardRoles` algorithm (`maxDelta: 1` by default, `(power, loop)` unique).
 */
export const buildBalancedCanonicalDeck = (
  seed: string,
  allowedLoops: readonly TileLoop[],
  configOverrides?: Partial<DeckGenerationConfig>,
): GeneratedDeck => {
  const config = resolveDeckConfig(configOverrides);
  const rng = createRngCursor(`deck:${seed}`);

  const baseLoops: IndexedLoop[] = allowedLoops.map((tiles, id) => ({
    id,
    tiles,
    value: getTileLoopValue(tiles, config),
  }));

  const roles: RoleEntry[] = CANONICAL_ROLES.map((r, idx) => ({
    idx,
    name: r.name,
    power1: r.power1,
    power2: r.power2,
  }));

  let best = tryBalancedPass(baseLoops, roles, rng);
  for (let t = 0; t < config.maxTries && best.delta > config.maxDelta; t++) {
    const next = tryBalancedPass(baseLoops, roles, rng);
    if (next.delta < best.delta) {
      best = next;
    }
  }

  // Order deterministically by canonical role index so card IDs 1..120 map cleanly to roles
  const ordered = [...best.pairs].toSorted((a, b) => a.role.idx - b.role.idx);

  // Assign balanced card spins (20 of each 0..5 across 120 cards, matching createPackCards)
  let spinBag: number[] = [];
  const cards: CardDef[] = ordered.map(({ role, loop }) => {
    if (spinBag.length === 0) {
      spinBag = shuffleInPlace([0, 1, 2, 3, 4, 5], rng);
    }
    const spin = spinBag.pop()!;
    return {
      id: role.idx + 1,
      roleName: role.name,
      powers: [role.power1, role.power2],
      tiles: spinTileLoop(loop.tiles, spin),
      roleSpin: role.idx % 2 === 0 ? 0 : 1,
    };
  });

  return {
    seed,
    config,
    cards,
    powerValueDelta: best.delta,
    source: 'generated',
  };
};
