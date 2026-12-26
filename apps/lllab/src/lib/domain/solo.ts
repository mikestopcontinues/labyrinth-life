import * as v from 'valibot';

export const SoloDatasetKeySchema = v.picklist([
  'v7',
  'wave55',
  'wave5',
  'wave45',
  'wave4',
  'v6',
  'wave35',
  'wave3',
  'phase2',
  'wave25',
  'wave2',
  'phase15',
  'phase1',
  'phase0',
]);
export type SoloDatasetKey = v.InferOutput<typeof SoloDatasetKeySchema>;

export const SOLO_DATASET_KEYS: readonly SoloDatasetKey[] = [
  'v7',
  'wave55',
  'wave5',
  'wave45',
  'wave4',
  'v6',
  'wave35',
  'wave3',
  'phase2',
  'wave25',
  'wave2',
  'phase15',
  'phase1',
  'phase0',
];

export const SOLO_DATASET_META: Readonly<
  Record<SoloDatasetKey, { readonly filename: string; readonly label: string }>
> = {
  v7: { filename: 'solo-v7-final.sqlite', label: 'Wave 5 Final · solo-v7 AZ' },
  wave55: { filename: 'solo-wave55.sqlite', label: 'Wave 5.5 · Centering' },
  wave5: { filename: 'solo-wave5.sqlite', label: 'Wave 5 · 8.00+' },
  wave45: { filename: 'solo-wave45.sqlite', label: 'Wave 4.5 · Stacked' },
  wave4: { filename: 'solo-wave4.sqlite', label: 'Wave 4 · Breakthroughs' },
  v6: { filename: 'solo-v6-final.sqlite', label: 'Wave 3.5 Final · solo-v6 AZ' },
  wave35: { filename: 'solo-wave35.sqlite', label: 'Wave 3.5 · Zero-BFS' },
  wave3: { filename: 'solo-wave3.sqlite', label: 'Wave 3 · Unified' },
  phase2: { filename: 'solo-phase2.sqlite', label: 'Phase 2 · AlphaZero' },
  wave25: { filename: 'solo-wave25.sqlite', label: 'Wave 2.5 · Refined' },
  wave2: { filename: 'solo-wave2.sqlite', label: 'Wave 2 · Enhanced' },
  phase15: { filename: 'solo-phase15.sqlite', label: 'Phase 1.5 · Ablated' },
  phase1: { filename: 'solo-phase1.sqlite', label: 'Phase 1 · Calibrated' },
  phase0: { filename: 'solo-sweep.sqlite', label: 'Sweep · solo-sweep.sqlite' },
};

/** Chronological wave progression for per-game Convergence charts. */
export const SOLO_CONVERGENCE_WAVES: readonly {
  readonly key: SoloDatasetKey;
  readonly shortLabel: string;
}[] = [
  { key: 'phase1', shortLabel: 'P1' },
  { key: 'phase15', shortLabel: 'P1.5' },
  { key: 'wave2', shortLabel: 'W2' },
  { key: 'wave25', shortLabel: 'W2.5' },
  { key: 'phase2', shortLabel: 'v5 AZ' },
  { key: 'wave3', shortLabel: 'W3' },
  { key: 'wave35', shortLabel: 'W3.5' },
  { key: 'v6', shortLabel: 'v6 AZ' },
  { key: 'wave4', shortLabel: 'W4' },
  { key: 'wave45', shortLabel: 'W4.5' },
  { key: 'wave5', shortLabel: 'W5' },
  { key: 'wave55', shortLabel: 'W5.5' },
  { key: 'v7', shortLabel: 'v7 AZ' },
];

export const SOLO_ORACLE_TIERS = ['az_orc', 'orc128', 'orc384'] as const;

export function isSoloOracleTier(tier: string): boolean {
  return tier === 'az_orc' || tier === 'orc128' || tier === 'orc384';
}

export const SOLO_TIER_ORDER = [
  'rnd',
  'grd',
  'clb32',
  'exp128',
  'pol',
  'az',
  'orc128',
  'orc384',
  'az_orc',
] as const;
export type SoloTierKey = (typeof SOLO_TIER_ORDER)[number];

export const SOLO_TIER_LABELS: Readonly<
  Record<string, { readonly short: string; readonly full: string }>
> = {
  rnd: { short: 'Rnd', full: 'Random' },
  grd: { short: 'Grd', full: 'Greedy' },
  clb32: { short: 'Clb32', full: 'Club (32)' },
  exp128: { short: 'Exp128', full: 'Expert (128)' },
  pol: { short: 'Pol', full: 'Neural Policy' },
  az: { short: 'AZ', full: 'AlphaZero' },
  orc128: { short: 'Orc128', full: 'Oracle (128)' },
  orc384: { short: 'Orc384', full: 'Oracle (384)' },
  az_orc: { short: 'AZ-Orc', full: 'AlphaZero Oracle' },
};

/** Exact Rust `Power::ALL` 16-power index order from `crates/labyrinth-rules/src/types.rs`. */
export const SOLO_POWER_ORDER = [
  'deviance',
  'charm',
  'philosophy',
  'brawn',
  'logic',
  'creativity',
  'wit',
  'greed',
  'luck',
  'gusto',
  'know-how',
  'command',
  'stealth',
  'faith',
  'curiosity',
  'lust',
] as const;

export const SOLO_COHORT_ORDER = [
  { key: 'S1_brisk_spatial_solitaire_addicts', label: 'Brisk Solitaire' },
  { key: 'S2_tactical_combo_threat_battlers', label: 'Tactical Battlers' },
  { key: 'S3_euro_contract_deduction_optimizers', label: 'Euro Optimizers' },
  { key: 'S4_push_your_luck_emergent_delvers', label: 'Push-Your-Luck' },
  { key: 'S5_multiplayer_box_solo_skeptics', label: 'Solo Skeptics' },
] as const;

/** Labyrinth Life C1..C6 shared-box buyer cohorts ordered by effective solo rater share. */
export const SOLO_SHARED_BOX_COHORTS = [
  { key: 'C6_CozySpatial', label: 'Cozy Spatial', sharePct: 31.8 },
  { key: 'C5_EuroPurist', label: 'Euro Purists', sharePct: 21.9 },
  { key: 'C3_ThemeComboist', label: 'Theme Comboists', sharePct: 21.8 },
  { key: 'C4_AbstractStrategist', label: 'Abstract Strategists', sharePct: 10.9 },
  { key: 'C2_SpatialMischief', label: 'Spatial Mischief', sharePct: 7.9 },
  { key: 'C1_PowerTactician', label: 'Power Tacticians', sharePct: 5.7 },
] as const;

export const SOLO_ARCHETYPE_LABELS: Readonly<Record<string, string>> = {
  'usurpers-wake': "Usurper's Wake",
  'devils-arithmetic': "Devil's Arithmetic",
  'the-other-you': 'The Other You',
  'no-honor-among-thieves': 'No Honor Among Thieves',
  'the-ferryman': 'The Ferryman',
  'shadow-hunt': 'Shadow Hunt',
  'ouroboros-hex': 'Ouroboros Hex',
  'patron-tour': 'The Grand Tour',
};

export type SoloPillarKey = 'sk' | 'dr' | 'tn' | 'ae' | 'sf' | 'mn';

export const SOLO_PILLARS: readonly {
  readonly key: SoloPillarKey;
  readonly short: string;
  readonly label: string;
  readonly weightPct: number;
}[] = [
  { key: 'sk', short: 'SK', label: 'Skill', weightPct: 25 },
  { key: 'dr', short: 'DR', label: 'Deck Reuse', weightPct: 20 },
  { key: 'tn', short: 'TN', label: 'Tension', weightPct: 20 },
  { key: 'ae', short: 'AE', label: 'Anti-Exploit', weightPct: 15 },
  { key: 'sf', short: 'SF', label: 'Spatial Flow', weightPct: 10 },
  { key: 'mn', short: 'MN', label: 'Meaningfulness', weightPct: 10 },
];

export interface SoloRunMeta {
  readonly runId: string;
  readonly startedAt: string;
  readonly gitSha: string;
  readonly host: string;
  readonly gamesPerTier: number;
  readonly notes: string;
}

export interface SoloTierEval {
  readonly agentTier: string;
  readonly numGames: number;
  readonly winRate: number;
  readonly avgTurns: number;
  readonly avgProgressNorm: number;
  readonly zeroExitRate: number;
  readonly pureRotaryRate: number;
  readonly stallRotaryRate: number | null;
  readonly uniqueCoordRatio: number;
  readonly charmCmdPickRate: number;
  readonly charmCmdOfferRate: number;
  readonly sanctuaryUseRate: number;
  readonly clutchRate: number;
  readonly walkingDeadFrac: number;
  readonly avgQGap: number;
  readonly avgMaxNoProgress: number;
  readonly minPowerPickRate: number;
  readonly defeatReasons: Readonly<Record<string, number>>;
  readonly powerOffered: readonly number[];
  readonly powerPicked: readonly number[];
  readonly modeMetrics: Readonly<Record<string, number>>;
}

export interface SoloAudienceCohortScore {
  readonly score1To5: number;
  readonly actionApp: number;
}

export interface SoloAudienceWave2Overlay {
  readonly unifiedSoloBgg: number;
  readonly unifiedCi80: readonly [number, number];
  readonly poll1PRecPlusPct: number;
  readonly avatarRecPlusPct: number;
  readonly avatarBouncePct: number;
  readonly structuralLiftBgg: number;
  readonly avatarLiftBgg: number;
  readonly byCohortD1To5: Readonly<Record<string, number>>;
}

export interface SoloAudienceModeOverlay {
  readonly archetype: string;
  readonly variantId: string;
  readonly unifiedSoloBgg: number;
  readonly baselineSoloBgg?: number;
  readonly quantSoloCqrBgg: number;
  readonly quantCqr80: readonly [number, number] | null;
  readonly unified1PApprovalPct: number;
  readonly topChoiceSharePct: number;
  readonly pollBestPct?: number | null;
  readonly avatarRecPlusPct?: number | null;
  readonly avatarBouncePct?: number | null;
  readonly mechDeltaBgg?: number | null;
  readonly isFinalistUnified?: boolean;
  readonly isWave2Enhanced?: boolean;
  readonly r10PolicyUndertrained?: boolean;
  readonly r10Note?: string | null;
  readonly byCohort: Readonly<Record<string, SoloAudienceCohortScore>>;
  readonly wave2?: SoloAudienceWave2Overlay | null;
}

export interface SoloCqrV2FinalistRow {
  readonly modePrefix: string;
  readonly engineLabel: string;
  readonly archetype: string;
  readonly baselineBgg: number;
  readonly baselineCi80: readonly [number, number];
  readonly baselineRecPlusPct: number;
  readonly baselineAvatarRecPct: number;
  readonly wave2Bgg: number;
  readonly wave2Ci80: readonly [number, number];
  readonly wave2RecPlusPct: number;
  readonly wave2AvatarRecPct: number;
  readonly liftBgg: number;
  readonly avatarLiftBgg: number;
}

export interface SoloBtTournamentRow {
  readonly code: string;
  readonly engineLabel: string;
  readonly archetype: string;
  readonly btLogStrength: number;
  readonly meanPairwiseWinRate: number;
  readonly stationarySingleCellAvatarBgg: number;
  readonly btShrinkageAvatarBgg: number;
}

export interface SoloPortfolioPackageRow {
  readonly packageId: string;
  readonly label: string;
  readonly modeCount: number;
  readonly soloRulebookPages: number;
  readonly firstNightSmoothStartProb: number;
  readonly directRecPlusProb: number;
  readonly empiricalRulebookBloatDragBgg: number;
  readonly portfolio1PSoloBggV3: number;
  readonly projectedOverall1To6PBoxBgg: number;
}

export interface SoloCqrV2CalibrationSummary {
  readonly schemaVersion: string;
  readonly sharedBoxValidation: {
    readonly n: number;
    readonly r2: number;
    readonly mae: number;
    readonly coverage80: number;
    readonly coverage90: number;
  };
  readonly pollValidation: {
    readonly n: number;
    readonly mae: number;
    readonly spearmanRho: number;
    readonly simplexViolations: number;
  };
  readonly benchmarkAnchor: {
    readonly n: number;
    readonly r2: number;
    readonly mae: number;
    readonly pearsonR: number;
    readonly spearmanRho: number;
  };
  readonly hypeAudit: {
    readonly neutralBgg: number;
    readonly hypedBgg: number;
    readonly hypeDeltaBgg: number;
    readonly belowAllFinalists: boolean;
  };
  readonly finalists: readonly SoloCqrV2FinalistRow[];
  readonly btLeaderboard: readonly SoloBtTournamentRow[];
  readonly portfolioPackages: readonly SoloPortfolioPackageRow[];
}

export interface SoloScoreBreakdown {
  readonly total: number;
  readonly sk: number;
  readonly dr: number;
  readonly tn: number;
  readonly ae: number;
  readonly sf: number;
  readonly mn: number;
  readonly passPhase0: boolean;
  readonly notes: string;
}

export interface SoloAblationEntry {
  readonly baseConfigId: string;
  readonly ablationConfigId: string;
  readonly ablationKind: string;
  readonly winRateDelta: number;
  readonly progressDelta: number;
  readonly policyJsd: number;
  readonly numSeeds: number;
}

export interface SoloConfigEntry {
  readonly configId: string;
  readonly archetype: string;
  readonly label: string;
  readonly isControl: boolean;
  readonly commonAxes: readonly string[];
  readonly score: SoloScoreBreakdown;
  readonly tiers: readonly SoloTierEval[];
}

export interface SoloWavePoint {
  readonly waveKey: SoloDatasetKey;
  readonly waveLabel: string;
  readonly evalFamily: 'neural' | 'cpu';
  readonly gamesPerTier: number;
  readonly configCount: number;
  readonly bestConfigLabel: string;
  readonly bestTotal: number;
  readonly bestBgg: number | null;
  readonly sk: number;
  readonly dr: number;
  readonly tn: number;
  readonly ae: number;
  readonly sf: number;
  readonly mn: number;
  readonly primaryWinRate: number | null;
  readonly victoryLapFrac: number | null;
}

export const SoloEvaluatedVariationSchema = v.object({
  label: v.string(),
  wave: v.optional(v.string(), ''),
  status: v.optional(v.string(), 'tested'),
  change: v.string(),
  finding: v.string(),
});

export const SoloUpcomingVariationSchema = v.object({
  name: v.string(),
  hypothesis: v.string(),
  targetMetric: v.optional(v.string(), ''),
});

export const SoloRulesModeSchema = v.object({
  archetype: v.string(),
  name: v.string(),
  tagline: v.optional(v.string(), ''),
  currentChampionLabel: v.optional(v.string(), ''),
  setup: v.optional(v.array(v.string()), []),
  turnStructure: v.optional(v.array(v.string()), []),
  specialRules: v.optional(v.array(v.string()), []),
  winLoss: v.object({
    win: v.string(),
    loss: v.string(),
    difficultyLadder: v.optional(v.array(v.string()), []),
  }),
  evaluatedVariations: v.optional(v.array(SoloEvaluatedVariationSchema), []),
  upcomingWave3Variations: v.optional(v.array(SoloUpcomingVariationSchema), []),
});

export const SoloRulesReportSchema = v.object({
  schemaVersion: v.string(),
  updatedAt: v.optional(v.string(), ''),
  title: v.optional(v.string(), '1P Solo Modes · Rules & Variations'),
  modes: v.array(SoloRulesModeSchema),
});

export type SoloRulesModeSpec = v.InferOutput<typeof SoloRulesModeSchema>;
export type SoloRulesReport = v.InferOutput<typeof SoloRulesReportSchema>;

export interface SoloDatasetPayload {
  readonly ready: boolean;
  readonly dataset: SoloDatasetKey;
  readonly availableDatasets: readonly SoloDatasetKey[];
  readonly datasetLabels: Readonly<Record<SoloDatasetKey, string>>;
  readonly sourceFile: string;
  readonly updatedAt: string | null;
  readonly run: SoloRunMeta | null;
  readonly configs: readonly SoloConfigEntry[];
  readonly ablations: readonly SoloAblationEntry[];
  readonly audienceStudyLabel: string | null;
  readonly audienceByArchetype: Readonly<Record<string, SoloAudienceModeOverlay>>;
  readonly audienceByVariant: Readonly<Record<string, SoloAudienceModeOverlay>>;
  readonly audienceCalibration: SoloCqrV2CalibrationSummary | null;
  readonly convergenceByArchetype: Readonly<Record<string, readonly SoloWavePoint[]>>;
  readonly rulesReport: SoloRulesReport | null;
}

export function humanSoloArchetype(slug: string): string {
  return (
    SOLO_ARCHETYPE_LABELS[slug] ??
    slug
      .split('-')
      .map((w) => (w.length > 0 ? `${w[0]!.toUpperCase()}${w.slice(1)}` : w))
      .join(' ')
  );
}

export function humanSoloTier(tier: string): string {
  return SOLO_TIER_LABELS[tier]?.short ?? tier;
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
      (SOLO_TIER_RANK[a.agentTier] ?? 99) - (SOLO_TIER_RANK[b.agentTier] ?? 99) ||
      a.agentTier.localeCompare(b.agentTier),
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
    chips.push(BOARD_LABELS[common.board] ?? common.board);
  }
  if (typeof common.turn_order === 'string') {
    chips.push(TURN_ORDER_LABELS[common.turn_order] ?? common.turn_order);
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
    chips.push(DEFENSE_LABELS[common.defense_slot] ?? common.defense_slot);
  }
  if (typeof common.erosion === 'string' && common.erosion !== 'none') {
    chips.push(EROSION_LABELS[common.erosion] ?? common.erosion);
  }
  if (typeof common.charm_command === 'string') {
    chips.push(CHARM_CMD_LABELS[common.charm_command] ?? common.charm_command);
  }
  if (typeof common.luck_mode === 'string') {
    chips.push(LUCK_LABELS[common.luck_mode] ?? common.luck_mode);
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
    MODE_METRIC_LABELS[key] ??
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
    .map((c) => audienceByVariant[c.label]?.unifiedSoloBgg ?? null)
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
    const aud = audienceByVariant[cfg.label];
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
    ABLATION_LABELS[kind] ??
    kind
      .split('-')
      .map((w) => (w.length > 0 ? `${w[0]!.toUpperCase()}${w.slice(1)}` : w))
      .join(' ')
  );
}
