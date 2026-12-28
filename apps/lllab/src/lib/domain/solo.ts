import { ownLookup } from './narrow';
import {
  isSoloOracleTier,
  SOLO_ARCHETYPE_LABELS,
  SOLO_TIER_LABELS,
  type SoloAblationEntry,
  type SoloAudienceModeOverlay,
  type SoloConfigEntry,
  type SoloTierEval,
} from './soloSchemas';

export * from './soloSchemas';

export function humanSoloArchetype(slug: string): string {
  return (
    ownLookup(SOLO_ARCHETYPE_LABELS, slug) ??
    slug
      .split('-')
      .map((w) => (w.length > 0 ? `${w[0]!.toUpperCase()}${w.slice(1)}` : w))
      .join(' ')
  );
}

export function humanSoloTier(tier: string): string {
  return ownLookup(SOLO_TIER_LABELS, tier)?.short ?? tier;
}

const SOLO_TIER_RANK: Readonly<Record<string, number>> = {
  rnd: 0,
  grd: 1,
  clb32: 2,
  exp128: 3,
  pol: 4,
  az: 5,
  orc128: 6,
  orc384: 7,
  az_orc: 8,
};

export function sortSoloTiers<T extends { readonly agentTier: string }>(
  tiers: readonly T[],
): readonly T[] {
  return tiers.toSorted(
    (a, b) =>
      (ownLookup(SOLO_TIER_RANK, a.agentTier) ?? 99) -
        (ownLookup(SOLO_TIER_RANK, b.agentTier) ?? 99) || a.agentTier.localeCompare(b.agentTier),
  );
}

/** Strips the leading `<archetype-prefix>/` from a solo config label for compact tables. */
export function formatSoloVariantLabel(label: string): string {
  const slash = label.indexOf('/');
  return slash >= 0 ? label.slice(slash + 1) : label;
}

/** Picks the highest-strength imperfect-info evaluation tier (`az` → `pol` → `exp128` → `clb32` → last non-oracle). */
export function getPrimaryEvalTier(tiers: readonly SoloTierEval[]): SoloTierEval | null {
  const imperfect = tiers.filter((t) => !isSoloOracleTier(t.agentTier));
  return (
    imperfect.find((t) => t.agentTier === 'az') ??
    imperfect.find((t) => t.agentTier === 'pol') ??
    imperfect.find((t) => t.agentTier === 'exp128') ??
    imperfect.find((t) => t.agentTier === 'clb32') ??
    imperfect[imperfect.length - 1] ??
    tiers[tiers.length - 1] ??
    null
  );
}

/** Picks the matched-budget (or legacy) omniscient Oracle evaluation tier (`az_orc` → `orc128` → `orc384`). */
export function getOracleEvalTier(tiers: readonly SoloTierEval[]): SoloTierEval | null {
  return (
    tiers.find((t) => t.agentTier === 'az_orc') ??
    tiers.find((t) => t.agentTier === 'orc128') ??
    tiers.find((t) => t.agentTier === 'orc384') ??
    null
  );
}

export interface SoloConfigAblationSummary {
  readonly primaryDelta: number;
  readonly primaryKind: string;
  readonly count: number;
  readonly tooltip: string;
}

/** Summarizes paired mechanism ablations per base config, emphasizing the largest |Δ Win%| shift. */
export function mapAblationSummariesByConfig(
  ablations: readonly SoloAblationEntry[],
): ReadonlyMap<string, SoloConfigAblationSummary> {
  const grouped = new Map<string, SoloAblationEntry[]>();
  for (const ab of ablations) {
    const list = grouped.get(ab.baseConfigId);
    if (list) list.push(ab);
    else grouped.set(ab.baseConfigId, [ab]);
  }
  const out = new Map<string, SoloConfigAblationSummary>();
  for (const [configId, entries] of grouped) {
    const sorted = entries.toSorted(
      (a, b) =>
        Math.abs(b.winRateDelta) - Math.abs(a.winRateDelta) ||
        b.policyJsd - a.policyJsd ||
        a.ablationKind.localeCompare(b.ablationKind),
    );
    const top = sorted[0]!;
    const tooltip = sorted
      .map((ab) => {
        const sign = ab.winRateDelta >= 0 ? '+' : '−';
        const deltaStr = `${sign}${Math.abs(ab.winRateDelta * 100).toFixed(1)}%`;
        return `${humanAblationKind(ab.ablationKind)}: ${deltaStr} (JSD ${ab.policyJsd.toFixed(4)})`;
      })
      .join(' · ');
    out.set(configId, {
      primaryDelta: top.winRateDelta,
      primaryKind: top.ablationKind,
      count: sorted.length,
      tooltip,
    });
  }
  return out;
}

/** Returns the top-scoring control (`isControl === true`) config per archetype, preferring baselines over `#` ablations. */
export function mapControlsByArchetype(
  configs: readonly SoloConfigEntry[],
): ReadonlyMap<string, SoloConfigEntry> {
  const out = new Map<string, SoloConfigEntry>();
  for (const cfg of configs) {
    if (!cfg.isControl) continue;
    const prev = out.get(cfg.archetype);
    if (!prev) {
      out.set(cfg.archetype, cfg);
      continue;
    }
    const prevIsAblation = prev.label.includes('#');
    const curIsAblation = cfg.label.includes('#');
    if (
      (prevIsAblation && !curIsAblation) ||
      (prevIsAblation === curIsAblation && cfg.score.total > prev.score.total)
    ) {
      out.set(cfg.archetype, cfg);
    }
  }
  return out;
}

/** Returns the top-scoring non-control config per archetype (falling back to control if none). */
export function pickArchetypeChampions(
  configs: readonly SoloConfigEntry[],
): readonly SoloConfigEntry[] {
  const bestByArchetype = new Map<string, SoloConfigEntry>();
  for (const cfg of configs) {
    const prev = bestByArchetype.get(cfg.archetype);
    if (!prev) {
      bestByArchetype.set(cfg.archetype, cfg);
      continue;
    }
    const prevBetterControl = !prev.isControl && cfg.isControl;
    const curBetterControl = prev.isControl && !cfg.isControl;
    if (curBetterControl || (!prevBetterControl && cfg.score.total > prev.score.total)) {
      bestByArchetype.set(cfg.archetype, cfg);
    }
  }
  return [...bestByArchetype.values()].toSorted(
    (a, b) => b.score.total - a.score.total || a.archetype.localeCompare(b.archetype),
  );
}

const BOARD_LABELS: Readonly<Record<string, string>> = {
  'open-table': 'Open table',
  'arena-r2': 'Arena R2 (19 hex)',
  'playmat-r3-pm9': 'Play Mat · 9 loops',
  'playmat-r3-pm18': 'Play Mat · 18 loops',
};

const CHARM_CMD_LABELS: Readonly<Record<string, string>> = {
  'verbatim-pawn': 'Charm/Cmd: Verbatim pawn',
  'mode-verb': 'Charm/Cmd: Mode verb',
  'cursed-self': 'Charm/Cmd: Cursed self',
  'strip-deck91': '91-card stripped deck',
};

const EROSION_LABELS: Readonly<Record<string, string>> = {
  none: 'No erosion',
  'wake-collapse': 'Wake collapse',
  'remove-goal-matching': 'Erode matching goal',
  'remove-any-uninhabited': 'Erode uninhabited',
};

const DEFENSE_LABELS: Readonly<Record<string, string>> = {
  sanctuary: 'Sanctuary',
  'know-how': 'Know-How',
};

const LUCK_LABELS: Readonly<Record<string, string>> = {
  'draw2-keep3-return-bottom': 'Luck: Draw 2, keep 3',
  'top-deck-power': 'Luck: Top-deck power',
  'discard-and-draw': 'Luck: Discard & draw',
};

const TURN_ORDER_LABELS: Readonly<Record<string, string>> = {
  Choice: 'Choice',
  MoveFirst: 'Move → Play → Power',
  PlayThenMove: 'Play → Power → Move',
  choice: 'Choice',
  'move-first': 'Move → Play → Power',
  'play-then-move': 'Play → Power → Move',
};

function isPlainRecord(val: unknown): val is Record<string, unknown> {
  return typeof val === 'object' && val !== null && !Array.isArray(val);
}

/** Extracts concise human-readable common solo axis chips from a parsed `config_json`. */
export function extractCommonSoloChips(rawConfig: unknown): readonly string[] {
  if (!isPlainRecord(rawConfig)) return [];
  const common = rawConfig.common;
  if (!isPlainRecord(common)) return [];
  const chips: string[] = [];

  if (typeof common.board === 'string') {
    chips.push(ownLookup(BOARD_LABELS, common.board) ?? common.board);
  }
  if (typeof common.turn_order === 'string') {
    chips.push(ownLookup(TURN_ORDER_LABELS, common.turn_order) ?? common.turn_order);
  }
  if (isPlainRecord(common.clock)) {
    const deckClock = common.clock['deck-as-clock'];
    const sepClock = common.clock['separate-clock'];
    if (isPlainRecord(deckClock) && typeof deckClock.deck_size === 'number') {
      chips.push(`${deckClock.deck_size}-card deck clock`);
    } else if (isPlainRecord(sepClock) && typeof sepClock.clock_turns === 'number') {
      chips.push(`${sepClock.clock_turns}-turn clock`);
    }
  }
  if (typeof common.defense_slot === 'string') {
    chips.push(ownLookup(DEFENSE_LABELS, common.defense_slot) ?? common.defense_slot);
  }
  if (typeof common.erosion === 'string' && common.erosion !== 'none') {
    chips.push(ownLookup(EROSION_LABELS, common.erosion) ?? common.erosion);
  }
  if (typeof common.charm_command === 'string') {
    chips.push(ownLookup(CHARM_CMD_LABELS, common.charm_command) ?? common.charm_command);
  }
  if (typeof common.luck_mode === 'string') {
    chips.push(ownLookup(LUCK_LABELS, common.luck_mode) ?? common.luck_mode);
  }
  if (common.restless_labyrinth === true) {
    chips.push('Restless Labyrinth');
  }
  return chips;
}

export function humanDefeatReason(reason: string): string {
  return reason
    .replace(/([a-z])([A-Z])/g, '$1 $2')
    .replaceAll('_', ' ')
    .trim();
}

const MODE_METRIC_LABELS: Readonly<Record<string, string>> = {
  identity_policy_jsd: 'Identity Policy JSD',
  victory_lap_frac: 'Victory Lap',
  live_finish_rate: 'Live Finish',
  late_reversal_rate: 'Late Reversal',
  close_defeat_rate: 'Close Defeat',
  worst3_power_pick_rate: 'Worst-3 Power Pick',
  avg_q_consequence: 'Avg Q-Consequence',
  ended_by_coup: 'Ended by Coup',
  dares_scored: 'Dares Scored',
  gaze_strikes: 'Gaze Strikes',
  blood_scent_strikes: 'Blood Scent Strikes',
  synergy_triggers: 'Synergy Triggers',
  goal_swaps: 'Goal Swaps',
};

export function humanModeMetricKey(key: string): string {
  return (
    ownLookup(MODE_METRIC_LABELS, key) ??
    key
      .split('_')
      .map((w) => (w.length > 0 ? `${w[0]!.toUpperCase()}${w.slice(1)}` : w))
      .join(' ')
  );
}

/** Formats mode-specific telemetry values cleanly (percentages for rates/fractions, 4dp for JSD, 3dp for Q). */
export function formatSoloModeMetric(key: string, value: number): string {
  if (key.endsWith('_jsd')) return value.toFixed(4);
  if (key.includes('_q_') || key.endsWith('_q')) return value.toFixed(3);
  if (
    key.endsWith('_rate') ||
    key.endsWith('_frac') ||
    (key === 'ended_by_coup' && value >= 0 && value <= 1)
  ) {
    return `${(value * 100).toFixed(1)}%`;
  }
  return value.toFixed(2);
}

const ABLATION_LABELS: Readonly<Record<string, string>> = {
  'dead-charm-command-120': 'Dead Charm/Cmd (120-card)',
  'no-wake-collapse': 'No Wake Collapse',
  'no-tether-sync': 'No Tether Sync',
  'no-restless-labyrinth': 'No Restless Labyrinth',
};

export interface SoloParetoPoint {
  readonly configId: string;
  readonly label: string;
  readonly shortLabel: string;
  readonly x: number;
  readonly y: number;
  readonly isControl: boolean;
  readonly isPareto: boolean;
  readonly isFinalist: boolean;
}

export interface SoloParetoFrontierResult {
  readonly yMode: 'bgg' | 'winRate';
  readonly yLabel: string;
  readonly points: readonly SoloParetoPoint[];
  readonly frontierLine: readonly SoloParetoPoint[];
}

/**
 * Computes the 2D Pareto frontier across variants of one solo archetype.
 * Uses `SoloCQR v2 BGG` on the Y-axis when per-variant audience scores exist; otherwise falls back to primary Win%.
 */
export function computeSoloParetoFrontier(
  archetypeConfigs: readonly SoloConfigEntry[],
  audienceByVariant: Readonly<Record<string, SoloAudienceModeOverlay>>,
  audienceStudyLabel?: string | null,
): SoloParetoFrontierResult {
  const bggValues = archetypeConfigs
    .map((c) => ownLookup(audienceByVariant, c.label)?.unifiedSoloBgg ?? null)
    .filter((val): val is number => val !== null);
  const distinctBgg = new Set(bggValues.map((val) => val.toFixed(3)));
  const useBgg = bggValues.length >= 2 && distinctBgg.size >= 2;

  const rawPoints: {
    configId: string;
    label: string;
    shortLabel: string;
    x: number;
    y: number;
    isControl: boolean;
    isFinalist: boolean;
  }[] = [];

  for (const cfg of archetypeConfigs) {
    const aud = ownLookup(audienceByVariant, cfg.label);
    const pTier = getPrimaryEvalTier(cfg.tiers);
    const y = useBgg
      ? (aud?.unifiedSoloBgg ?? null)
      : pTier
        ? Number((pTier.winRate * 100).toFixed(1))
        : null;
    if (y === null) continue;
    rawPoints.push({
      configId: cfg.configId,
      label: cfg.label,
      shortLabel: formatSoloVariantLabel(cfg.label),
      x: Number(cfg.score.total.toFixed(2)),
      y: useBgg ? Number(y.toFixed(3)) : y,
      isControl: cfg.isControl,
      isFinalist: aud?.isFinalistUnified === true,
    });
  }

  const nonControls = rawPoints.filter((p) => !p.isControl);
  const paretoIds = new Set<string>();
  for (const cand of nonControls) {
    const dominated = nonControls.some(
      (other) =>
        other.configId !== cand.configId &&
        other.x >= cand.x &&
        other.y >= cand.y &&
        (other.x > cand.x || other.y > cand.y),
    );
    if (!dominated) paretoIds.add(cand.configId);
  }

  const points: SoloParetoPoint[] = rawPoints.map((p) => ({
    ...p,
    isPareto: paretoIds.has(p.configId),
  }));
  const frontierLine = points.filter((p) => p.isPareto).toSorted((a, b) => a.x - b.x || b.y - a.y);

  return {
    yMode: useBgg ? 'bgg' : 'winRate',
    yLabel: useBgg ? `${audienceStudyLabel ?? 'SoloCQR v2'} BGG` : 'Primary Win%',
    points,
    frontierLine,
  };
}

export function humanAblationKind(kind: string): string {
  return (
    ownLookup(ABLATION_LABELS, kind) ??
    kind
      .split('-')
      .map((w) => (w.length > 0 ? `${w[0]!.toUpperCase()}${w.slice(1)}` : w))
      .join(' ')
  );
}
