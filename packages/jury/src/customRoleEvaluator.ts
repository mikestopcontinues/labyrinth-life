import { spawn } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import sharp from 'sharp';
import * as v from 'valibot';
import { POWER_NAMES, type PowerName } from '@labyrinth-life/engine';
import { computeCardNLayoutMetrics } from '@labyrinth-life/ui/card-geometry';
import {
  CANONICAL_HAPAX_PROPER_NOUN_STEMS,
  classifyRoleSyntacticFrame,
  computeOntologyAgencyGateZ,
  ELASTIC_ATTRIBUTE_SPECTRUM,
  extractContentStems,
  extractRoleLinguisticFeatures,
  resolveSelectiveGated7030ThematicAxis,
  ROLE_COMEDIC_DEVICES,
  ROLE_HUMAN_DOMAINS,
  ROLE_ONTOLOGIES,
  ROLE_REGISTERS,
  ROLE_WORLD_LAYERS,
  type RoleComedicDevice,
  type RoleComedicRegister,
  type RoleHumanDomain,
  type RoleOntology,
  type RoleSoftDimensionShares,
  type RoleSyntacticFrame,
  type RoleWorldLayer,
} from './deckRoleOptimizer';

export { ELASTIC_ATTRIBUTE_SPECTRUM };

export interface PooledModelStats {
  readonly grok: { readonly mean10: number; readonly sd10: number };
  readonly fable: { readonly mean10: number; readonly sd10: number };
  readonly astra: { readonly mean10: number; readonly sd10: number };
  readonly carbon: { readonly mean10: number; readonly sd10: number };
  readonly decision2: { readonly mean10: number; readonly sd10: number };
}

export const DEFAULT_POOLED_582_STATS: PooledModelStats = {
  grok: { mean10: 7.9253, sd10: 1.2745 },
  fable: { mean10: 7.5886, sd10: 1.0527 },
  astra: { mean10: 8.2815, sd10: 1.0816 },
  carbon: { mean10: 7.9442, sd10: 1.0952 },
  decision2: { mean10: 6.5013, sd10: 1.0796 },
};

/**
 * Domain-separated critic normalization baselines eliminating the `+21.8`-pt LLM self-preferencing
 * shift discovered in the 240-rating 2-human blind calibration (`Mike: 120` + `Alvaro: 120`):
 * - Canonical human-authored originals (`n = 120`) vs. AI-generated candidates (`n = 1,222`).
 */
export const CANONICAL_120_POOLED_STATS: PooledModelStats = {
  grok: { mean10: 6.5368, sd10: 1.8201 },
  fable: { mean10: 7.1738, sd10: 1.3075 },
  astra: { mean10: 7.9428, sd10: 1.3795 },
  carbon: { mean10: 7.526, sd10: 1.3575 },
  decision2: { mean10: 5.1388, sd10: 1.3339 },
};

export const AI_1222_POOLED_STATS: PooledModelStats = {
  grok: { mean10: 8.1422, sd10: 0.9888 },
  fable: { mean10: 7.5567, sd10: 1.0616 },
  astra: { mean10: 8.3583, sd10: 1.0305 },
  carbon: { mean10: 7.9225, sd10: 1.0682 },
  decision2: { mean10: 6.676, sd10: 0.8303 },
};

export const SingleCriticEvaluationSchema = v.object({
  note: v.string(),
  labyrinthWit10: v.number(),
  deckFitAndAppeal10: v.number(),
  inhabitableAgency10: v.number(),
  ontology: v.picklist(ROLE_ONTOLOGIES),
  ontologySecondary: v.optional(v.picklist(['none', ...ROLE_ONTOLOGIES])),
  worldLayer: v.picklist(ROLE_WORLD_LAYERS),
  worldLayerSecondary: v.optional(v.picklist(['none', ...ROLE_WORLD_LAYERS])),
  register: v.picklist(ROLE_REGISTERS),
  humanDomain: v.picklist(ROLE_HUMAN_DOMAINS),
  humanDomainSecondary: v.optional(v.picklist(['none', ...ROLE_HUMAN_DOMAINS])),
  comedicDevice: v.picklist(ROLE_COMEDIC_DEVICES),
});

export type SingleCriticEvaluation = v.InferOutput<typeof SingleCriticEvaluationSchema>;

const CliCriticEnvelopeSchema = v.looseObject({
  structured_output: v.optional(SingleCriticEvaluationSchema),
  structuredOutput: v.optional(SingleCriticEvaluationSchema),
  result: v.optional(v.string()),
  text: v.optional(v.string()),
});

const AnthropicMessagesEnvelopeSchema = v.looseObject({
  content: v.optional(
    v.array(
      v.looseObject({
        type: v.optional(v.string()),
        text: v.optional(v.string()),
      }),
    ),
  ),
});

const GeminiGenerateContentEnvelopeSchema = v.looseObject({
  candidates: v.optional(
    v.array(
      v.looseObject({
        content: v.optional(
          v.looseObject({
            parts: v.optional(
              v.array(
                v.looseObject({
                  text: v.optional(v.string()),
                }),
              ),
            ),
          }),
        ),
      }),
    ),
  ),
});

const Decision2AnswerSchema = v.looseObject({
  score: v.optional(v.number()),
  probabilities: v.optional(v.record(v.string(), v.number())),
});

const Decision2EnvelopeSchema = v.looseObject({
  answers: v.record(v.string(), Decision2AnswerSchema),
});

export interface Decision2SingleEvaluation {
  readonly voice1To5: number;
  readonly agency1To5: number;
  readonly score10Equiv: number;
}

export interface FiveModelPanelResult {
  readonly grok: SingleCriticEvaluation;
  readonly fable: SingleCriticEvaluation;
  readonly astra: SingleCriticEvaluation;
  readonly carbon: SingleCriticEvaluation;
  readonly decision2: Decision2SingleEvaluation;
}

export interface FormattedCustomRoleText {
  readonly flatName: string;
  readonly printName: string;
  readonly minClearanceMm: number;
  readonly lineCount: number;
  readonly preservedExplicitLineBreaks: boolean;
}

export const WritersRoomOptionEntrySchema = v.looseObject({
  optionNumber: v.number(),
  isOriginal: v.optional(v.boolean()),
  isCoordinateAscentOptimal: v.optional(v.boolean()),
  isPriorSuggestion: v.optional(v.boolean()),
  isUserCustom: v.optional(v.boolean()),
  flatName: v.string(),
  printName: v.string(),
  minClearanceMm: v.optional(v.number()),
  composite100: v.optional(v.number()),
  deltaVsOriginal100: v.optional(v.number()),
});

export type WritersRoomOptionEntry = v.InferOutput<typeof WritersRoomOptionEntrySchema>;

export const WritersRoomCardEntrySchema = v.looseObject({
  id: v.string(),
  deckRank: v.optional(v.number()),
  originalDeckComposite100: v.optional(v.number()),
  options: v.array(WritersRoomOptionEntrySchema),
  priorOptions: v.optional(v.array(WritersRoomOptionEntrySchema)),
});

export type WritersRoomCardEntry = v.InferOutput<typeof WritersRoomCardEntrySchema>;

export const WritersRoomPayloadSchema = v.looseObject({
  studyId: v.string(),
  cards: v.array(WritersRoomCardEntrySchema),
  priorClinicCards: v.optional(v.array(WritersRoomCardEntrySchema)),
});

export type WritersRoomPayloadLike = v.InferOutput<typeof WritersRoomPayloadSchema>;

export const All120AuditRowSchema = v.looseObject({
  id: v.string(),
  deckRank: v.number(),
  powers: v.tuple([v.picklist(POWER_NAMES), v.picklist(POWER_NAMES)]),
  flatName: v.string(),
  printName: v.string(),
  tier: v.string(),
  minClearanceMm: v.number(),
  iterateVotesOutOf4: v.number(),
  deckComposite100: v.number(),
  meanPunch10: v.number(),
  meanAppeal10: v.number(),
  raw10: v.object({
    grok: v.number(),
    fable: v.number(),
    astra: v.number(),
    carbon: v.number(),
    decision2: v.number(),
  }),
  notes: v.object({
    grok: v.string(),
    fable: v.string(),
    astra: v.string(),
    carbon: v.string(),
  }),
});

export const All120AuditSchema = v.looseObject({
  ranked120: v.array(All120AuditRowSchema),
});

export type All120AuditLike = v.InferOutput<typeof All120AuditSchema>;

export function parseWritersRoomPayload(rawJsonText: string): WritersRoomPayloadLike {
  const parsed: unknown = JSON.parse(rawJsonText);
  return v.parse(WritersRoomPayloadSchema, parsed);
}

export function parseAll120Audit(rawJsonText: string): All120AuditLike {
  const parsed: unknown = JSON.parse(rawJsonText);
  return v.parse(All120AuditSchema, parsed);
}

export interface EvaluatedWritersRoomOption extends WritersRoomOptionEntry {
  readonly optionNumber: number;
  readonly isOriginal: boolean;
  readonly isCoordinateAscentOptimal: boolean;
  readonly isPriorSuggestion: boolean;
  readonly isUserCustom: boolean;
  readonly mechanism: string;
  readonly authorModel: string;
  readonly flatName: string;
  readonly printName: string;
  readonly minClearanceMm: number;
  readonly ontology: RoleOntology;
  readonly ontologySecondary: RoleOntology | null;
  readonly worldLayer: RoleWorldLayer;
  readonly worldLayerSecondary: RoleWorldLayer | null;
  readonly register: RoleComedicRegister;
  readonly humanDomain: RoleHumanDomain;
  readonly humanDomainSecondary: RoleHumanDomain | null;
  readonly comedicDevice: RoleComedicDevice;
  readonly syntacticFrame: RoleSyntacticFrame;
  readonly softShares: RoleSoftDimensionShares;
  readonly inhabitableAgency10: number;
  readonly composite100: number;
  readonly deltaVsOriginal100: number;
  readonly meanPunch10: number;
  readonly meanAppeal10: number;
  readonly raw10: {
    readonly grok: number;
    readonly fable: number;
    readonly astra: number;
    readonly carbon: number;
    readonly decision2: number;
  };
  readonly notes: {
    readonly grok: string;
    readonly fable: string;
    readonly astra: string;
    readonly carbon: string;
  };
  readonly punchNote: string;
}

const round2 = (x: number): number => Math.round(x * 100) / 100;
const round4 = (x: number): number => Math.round(x * 10_000) / 10_000;
const clamp = (x: number, lo: number, hi: number): number => Math.max(lo, Math.min(hi, x));
const clamp01 = (x: number): number => Math.max(0, Math.min(1, x));
const mean = (xs: readonly number[]): number =>
  xs.length === 0 ? 0 : xs.reduce((a, b) => a + b, 0) / xs.length;
const joinHyphenatedTokens = (sl: readonly string[]): string => sl.join(' ').replace(/- /g, '-');

const escXml = (s: string): string =>
  s
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replaceAll('>', '&gt;')
    .replaceAll('"', '&quot;');

const REUSED_CANONICAL_LORE_RX =
  /\b(l\.?\s*l\.?\s*u\.?|labyrinth life university|hallball|mazonia|mazeton|mazeland|mazeman|brawntown|leftward province|exit[-\s]+seekers|junior maze explorers|gingerbread hallways|whose maze|critical maze theory|maze pope)\b/i;

const GENERIC_ALLOWED_MULTI_STEMS = new Set([
  'maze',
  'quadrangle',
  'corridor',
  'hallway',
  'shortcut',
  'detour',
  'theseus',
  'professor',
  'minister',
]);

function majorityVote<T extends string>(votes: readonly T[]): T {
  const counts = new Map<T, number>();
  for (const vote of votes) counts.set(vote, (counts.get(vote) ?? 0) + 1);
  let best = votes[0]!;
  let bestCnt = -1;
  for (const [k, c] of counts.entries()) {
    if (c > bestCnt) {
      bestCnt = c;
      best = k;
    }
  }
  return best;
}

function voteShares<T extends string>(votes: readonly T[]): Partial<Record<T, number>> {
  const counts = new Map<T, number>();
  for (const vote of votes) counts.set(vote, (counts.get(vote) ?? 0) + 1);
  const out: Partial<Record<T, number>> = {};
  for (const [k, c] of counts.entries()) {
    out[k] = round4(c / votes.length);
  }
  return out;
}

function extractDecision2ExpectedScore1To5(ans?: {
  readonly score?: number;
  readonly probabilities?: Record<string, number>;
}): number {
  const probs = ans?.probabilities ?? {};
  let exp = 0;
  let sum = 0;
  for (let i = 0; i < 5; i++) {
    const p = probs[String(i)] ?? 0;
    sum += p;
    exp += (i + 1) * p;
  }
  if (sum > 0.5) return round4(exp / sum);
  return round4(clamp01((ans?.score ?? 2) / 4) * 4 + 1);
}

function parseSingleCriticJson(rawJsonText: string): SingleCriticEvaluation {
  const parsed: unknown = JSON.parse(rawJsonText);
  return v.parse(SingleCriticEvaluationSchema, parsed);
}

function parseCliCriticStdout(stdout: string): SingleCriticEvaluation {
  const rawEnvelope: unknown = JSON.parse(stdout);
  const env = v.parse(CliCriticEnvelopeSchema, rawEnvelope);
  if (env.structured_output) return env.structured_output;
  if (env.structuredOutput) return env.structuredOutput;
  return parseSingleCriticJson(env.result ?? env.text ?? '{}');
}

export function inferDefaultOntologyFromAgency(inhabitableAgency10: number): RoleOntology {
  if (inhabitableAgency10 <= 5.8) return 'mythic_creature_or_oddity';
  return 'human_vocational_aspirational';
}

/**
 * Flags non-boundary (`!deviance && !lust`) canonical roles whose low comedic/twist floor exposes
 * unintentional flat placeholders to cold readers (e.g. `"a landscape photographer"`, `"a seminar conductor"`),
 * while keeping boundary/lore signature jokes protected.
 */
export function isNonBoundaryColdReaderClunker(params: {
  readonly powers: readonly [PowerName, PowerName];
  readonly raw10: {
    readonly fable: number;
    readonly decision2: number;
  };
  readonly isCanonicalOriginal?: boolean;
}): boolean {
  if (!params.isCanonicalOriginal) return false;
  if (params.powers.includes('deviance') || params.powers.includes('lust')) return false;
  return params.raw10.fable < 5.4 && params.raw10.decision2 < 3.9;
}

/**
 * Syntactic compression & anti-AI-slop adjustment (in z-score units) calibrated via
 * 2-human (`60% Mike / 40% Alvaro`) `PPI++` + Leave-One-Card-Out (`LOCO`) cross-validation
 * and 5-game longitudinal replay-fatigue trajectories:
 * - Preserves short, plain-spoken `"who <behavioral twist>"` everyday archetypes (`"a sugar daddy who splits the check"`,
 *   `"a mentor who charges by the epiphany"` -> `4.5★` consensus) while penalizing wordy participial `-ing/-ed` backstories,
 * - Penalizes formulaic `"of [pun]-parish/ward/row/-wick"` AND possessive `"[pun]-lane's ..."` clichés,
 * - Penalizes fake civilian first-name poetic vignettes (`"lola, invoicing the moonlight"` -> `1★/1★`) and academic SAT jargon.
 */
export function computeSyntacticCompressionGateZ(
  flatName: string,
  isCanonicalOriginal = false,
): number {
  if (isCanonicalOriginal) return 0;
  const ling = extractRoleLinguisticFeatures(flatName, false);
  let adj = 0;
  if (ling.isBareVerbFragment) {
    adj -= 0.85;
  } else if (ling.syntacticFrame === 'participial_or_relative_clause') {
    const hasCrispWhoTwist = /\bwho\s+[a-z]+\b/i.test(flatName) && ling.wordCount <= 8;
    if (!hasCrispWhoTwist) {
      adj -= 0.42;
    }
  }
  if (ling.isPunPlaceCliche) {
    adj -= 0.95;
  } else if (ling.syntacticFrame === 'possessive_genitive_title') {
    adj -= 0.22;
  }
  if (ling.isFakeFirstNameVignette) {
    adj -= 1.25;
  }
  if (ling.isAcademicSatJargon) {
    adj -= 1.15;
  }
  if (ling.wordCount > 6) {
    adj -= 0.11 * (ling.wordCount - 6);
  }
  if (
    ling.hasAlliterationOrAssonance &&
    !ling.isPunPlaceCliche &&
    !ling.isBareVerbFragment &&
    !ling.isFakeFirstNameVignette
  ) {
    adj += 0.08;
  }
  return round4(adj);
}

/**
 * Pure deterministic unified `[0, 100]` Set-Fit Score calibrated via 2-Human (`60% Mike / 40% Alvaro`)
 * Prediction-Powered Inference (`PPI++`) across 240 blind ratings (`LOCO` pairwise `74.2%` overall /
 * `79.3%` within AI candidates, up from `42.3%` / `58.4%` uncalibrated):
 * - Separates canonical human-authored critic baselines (`CANONICAL_120_POOLED_STATS` + `+0.46z` craft prior)
 *   from AI critic baselines (`AI_1222_POOLED_STATS` + `-0.32z` prior), eliminating `+21.8`-pt AI self-preferencing,
 * - Uses empirical 2-human critic weights (`fable: 0.34, decision2: 0.28, astra: 0.22, carbon: 0.14, grok: 0.02` on AI;
 *   `decision2: 0.34, fable: 0.24, astra: 0.20, grok: 0.12, carbon: 0.10` on canonicals),
 * - Incorporates 4-model Plackett-Luce tournament log-worth (`plackettLuceLogWorth`),
 * - Applies `PPI++` Tone & Comedic-Device rectifiers (rewarding `Dry & deadpan` and conceptual `self_detonating_oxymoron`;
 *   penalizing AI `lexical_blend_idiom_twist` puns, AI `aspirational_human_warmth` treacle, and `named_character_pathos`),
 * - Applies syntactic/anti-slop & sentient agency gates plus the non-boundary canonical placeholder detector.
 */
export function computeUnifiedSetFitScore100(params: {
  readonly flatName: string;
  readonly raw10: {
    readonly grok: number;
    readonly fable: number;
    readonly astra: number;
    readonly carbon: number;
    readonly decision2: number;
  };
  readonly powers: readonly [PowerName, PowerName];
  readonly inhabitableAgency10: number;
  readonly ontology?: RoleOntology;
  readonly register?: RoleComedicRegister;
  readonly worldLayer?: RoleWorldLayer;
  readonly comedicDevice?: RoleComedicDevice;
  readonly isCanonicalOriginal?: boolean;
  readonly setHarmonyPts?: number;
  readonly plackettLuceLogWorth?: number;
  readonly pooledStats?: PooledModelStats;
}): number {
  const isCanon = Boolean(params.isCanonicalOriginal);
  const stats = params.pooledStats ?? (isCanon ? CANONICAL_120_POOLED_STATS : AI_1222_POOLED_STATS);
  const weights = isCanon
    ? ({
        decision2: 0.34,
        fable: 0.24,
        astra: 0.2,
        grok: 0.12,
        carbon: 0.1,
      } as const)
    : ({
        fable: 0.34,
        decision2: 0.28,
        astra: 0.22,
        carbon: 0.14,
        grok: 0.02,
      } as const);

  const zPointwise =
    weights.grok * ((params.raw10.grok - stats.grok.mean10) / stats.grok.sd10) +
    weights.fable * ((params.raw10.fable - stats.fable.mean10) / stats.fable.sd10) +
    weights.astra * ((params.raw10.astra - stats.astra.mean10) / stats.astra.sd10) +
    weights.carbon * ((params.raw10.carbon - stats.carbon.mean10) / stats.carbon.sd10) +
    weights.decision2 * ((params.raw10.decision2 - stats.decision2.mean10) / stats.decision2.sd10);

  const zVoice =
    !isCanon && params.plackettLuceLogWorth !== undefined && params.plackettLuceLogWorth !== 0
      ? 0.58 * zPointwise + 0.42 * clamp(params.plackettLuceLogWorth / 1.85, -1.4, 1.4)
      : zPointwise;

  const resolvedOntology =
    params.ontology ?? inferDefaultOntologyFromAgency(params.inhabitableAgency10);
  const gateZ = computeOntologyAgencyGateZ({
    ontology: resolvedOntology,
    inhabitableAgency10: params.inhabitableAgency10,
    isCanonicalOriginal: isCanon,
  });
  const syntacticZ = computeSyntacticCompressionGateZ(params.flatName, isCanon);

  const ling = extractRoleLinguisticFeatures(params.flatName, isCanon);
  let ppiTaxonomyZ = isCanon ? 0.22 : -0.12;
  if (params.register === 'deadpan_meta_restraint') ppiTaxonomyZ += 0.28;
  if (params.register === 'absurdist_mythic_play') ppiTaxonomyZ += 0.12;
  if (!isCanon && params.register === 'aspirational_human_warmth') ppiTaxonomyZ -= 0.36;

  if (!isCanon && params.comedicDevice !== undefined) {
    if (params.comedicDevice === 'self_detonating_oxymoron') {
      ppiTaxonomyZ += 0.22;
    } else if (params.comedicDevice === 'lexical_blend_idiom_twist' && ling.isBareProperNamePun) {
      // Surgical penalty on bare non-household proper-name puns ("oscar wildcatter", "mata hari seldon",
      // "cyrano de braggadocio", "pliny the nosier", "oscar whylde") while preserving idiom double-entendres
      // ("holder of the missionary position") and household mashups ("genghis kant", "the dalai landlord")!
      ppiTaxonomyZ -= params.register === 'highbrow_intellectual_wit' ? 1.05 : 0.65;
    } else if (params.comedicDevice === 'named_character_pathos') {
      ppiTaxonomyZ -= 0.55;
    }
  }

  const nonBoundaryClunkerZ = isNonBoundaryColdReaderClunker({
    powers: params.powers,
    raw10: params.raw10,
    isCanonicalOriginal: isCanon,
  })
    ? -0.28
    : 0;

  const reusedCanonPenaltyZ =
    !isCanon && REUSED_CANONICAL_LORE_RX.test(params.flatName) ? -0.85 : 0;

  const harmZ = clamp((params.setHarmonyPts ?? 0) / 28.0, -2.2, 0.65);
  const eta =
    zVoice + ppiTaxonomyZ + syntacticZ + gateZ + harmZ + reusedCanonPenaltyZ + nonBoundaryClunkerZ;
  const logit = 0.55 + 0.92 * eta;
  return round2(100 / (1 + Math.exp(-logit)));
}

/**
 * Computes set-harmony adjustment (in `setHarmonyPts` units) against the active 119 peer cards:
 * penalizes content-stem collisions (`-13.2` pts/collision) and rewards filling under-represented world layers.
 */
export function computePeerSetHarmonyPts(params: {
  readonly candidateFlatName: string;
  readonly candidateWorldLayer: RoleWorldLayer;
  readonly peerFlatNames: readonly string[];
}): number {
  const peerStemCounts = new Map<string, number>();
  for (const pf of params.peerFlatNames) {
    for (const st of extractContentStems(pf)) {
      peerStemCounts.set(st, (peerStemCounts.get(st) ?? 0) + 1);
    }
  }

  const candStems = extractContentStems(params.candidateFlatName);
  let collisionPts = 0;
  for (const st of candStems) {
    if (CANONICAL_HAPAX_PROPER_NOUN_STEMS.has(st)) continue;
    const cnt = peerStemCounts.get(st) ?? 0;
    const allow = GENERIC_ALLOWED_MULTI_STEMS.has(st) ? 2 : 1;
    if (cnt >= allow) {
      collisionPts -= 13.2 * (cnt - allow + 1);
    }
  }

  const layerBonus =
    params.candidateWorldLayer === 'diegetic_labyrinth_lore'
      ? 3.2
      : params.candidateWorldLayer === 'life_navigation_metaphor'
        ? 2.6
        : 1.4;

  return round2(collisionPts + layerBonus);
}

// Micro-rounded Role Hexagon EDT geometry helpers (lazy-constructed, zero import-time side effects)
const MM_PER_PRINT_UNIT = 88.9 / 180_180;
const RASTER_SIZE = 320;
const VIEW_HALF = 40_000;
const MM_PER_PX = ((2 * VIEW_HALF) / RASTER_SIZE) * MM_PER_PRINT_UNIT;

export async function buildRoleHexDistanceFieldPx(): Promise<Float32Array> {
  const metrics = computeCardNLayoutMetrics({
    outerRadius: 90_090,
    innerRadius: 84_084,
    microRoundScale: 1,
  });
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${String(RASTER_SIZE)}" height="${String(RASTER_SIZE)}" viewBox="${String(-VIEW_HALF)} ${String(-VIEW_HALF)} ${String(2 * VIEW_HALF)} ${String(2 * VIEW_HALF)}">
    <rect x="${String(-VIEW_HALF)}" y="${String(-VIEW_HALF)}" width="${String(2 * VIEW_HALF)}" height="${String(2 * VIEW_HALF)}" fill="#000000"/>
    <path d="${metrics.roleHexPath}" fill="#ffffff" stroke="#000000" stroke-width="${String(metrics.roleHexBorderWidth)}" stroke-linejoin="round"/>
  </svg>`;
  const { data, info } = await sharp(Buffer.from(svg)).raw().toBuffer({ resolveWithObject: true });
  const INF = 1e12;
  const grid = new Float32Array(RASTER_SIZE * RASTER_SIZE);
  for (let i = 0; i < RASTER_SIZE * RASTER_SIZE; i++) {
    grid[i] = data[i * info.channels]! >= 128 ? INF : 0;
  }
  const edt1d = (f: Float32Array, n: number): Float32Array => {
    const d = new Float32Array(n);
    const vArr = new Int32Array(n);
    const z = new Float32Array(n + 1);
    let k = 0;
    vArr[0] = 0;
    z[0] = -INF;
    z[1] = INF;
    for (let q = 1; q < n; q++) {
      let s = (f[q]! + q * q - (f[vArr[k]!]! + vArr[k]! * vArr[k]!)) / (2 * q - 2 * vArr[k]!);
      while (s <= z[k]!) {
        k--;
        s = (f[q]! + q * q - (f[vArr[k]!]! + vArr[k]! * vArr[k]!)) / (2 * q - 2 * vArr[k]!);
      }
      k++;
      vArr[k] = q;
      z[k] = s;
      z[k + 1] = INF;
    }
    k = 0;
    for (let q = 0; q < n; q++) {
      while (z[k + 1]! < q) k++;
      const dx = q - vArr[k]!;
      d[q] = dx * dx + f[vArr[k]!]!;
    }
    return d;
  };
  const tmp = new Float32Array(RASTER_SIZE * RASTER_SIZE);
  const rowBuf = new Float32Array(RASTER_SIZE);
  for (let y = 0; y < RASTER_SIZE; y++) {
    for (let x = 0; x < RASTER_SIZE; x++) rowBuf[x] = grid[y * RASTER_SIZE + x]!;
    const dr = edt1d(rowBuf, RASTER_SIZE);
    for (let x = 0; x < RASTER_SIZE; x++) tmp[y * RASTER_SIZE + x] = dr[x]!;
  }
  const colBuf = new Float32Array(RASTER_SIZE);
  const out = new Float32Array(RASTER_SIZE * RASTER_SIZE);
  for (let x = 0; x < RASTER_SIZE; x++) {
    for (let y = 0; y < RASTER_SIZE; y++) colBuf[y] = tmp[y * RASTER_SIZE + x]!;
    const dc = edt1d(colBuf, RASTER_SIZE);
    for (let y = 0; y < RASTER_SIZE; y++) out[y * RASTER_SIZE + x] = Math.sqrt(dc[y]!);
  }
  return out;
}

export async function measureMultilineRoleClearanceMm(
  printText: string,
  distFieldPx: Float32Array,
): Promise<number> {
  const metrics = computeCardNLayoutMetrics({
    outerRadius: 90_090,
    innerRadius: 84_084,
    microRoundScale: 1,
  });
  const lines = printText
    .split('\n')
    .map((s) => s.trim())
    .filter((s) => s.length > 0);
  if (lines.length === 0) return 0;
  const textEls = lines
    .map((ln, idx) => {
      const cy =
        (idx - (lines.length - 1) / 2) * metrics.roleLineHeight + metrics.roleBaselineShift;
      return `<text x="0" y="${String(cy)}" fill="#000000" text-anchor="middle" font-family="Avenir, Century Gothic, sans-serif" font-size="${String(metrics.roleFontSize)}">${escXml(ln)}</text>`;
    })
    .join('');
  const svg = `<svg xmlns="http://www.w3.org/2000/svg" width="${String(RASTER_SIZE)}" height="${String(RASTER_SIZE)}" viewBox="${String(-VIEW_HALF)} ${String(-VIEW_HALF)} ${String(2 * VIEW_HALF)} ${String(2 * VIEW_HALF)}">
    <rect x="${String(-VIEW_HALF)}" y="${String(-VIEW_HALF)}" width="${String(2 * VIEW_HALF)}" height="${String(2 * VIEW_HALF)}" fill="#ffffff"/>
    ${textEls}
  </svg>`;
  const { data, info } = await sharp(Buffer.from(svg)).raw().toBuffer({ resolveWithObject: true });
  let minPx = Number.POSITIVE_INFINITY;
  for (let i = 0; i < RASTER_SIZE * RASTER_SIZE; i++) {
    if (data[i * info.channels]! < 180) {
      const d = distFieldPx[i]!;
      if (d < minPx) minPx = d;
    }
  }
  return Number.isFinite(minPx) ? round2(minPx * MM_PER_PX) : 9.99;
}

/**
 * Formats custom role input:
 * - Preserves explicit multi-line `\n` breaks when the user entered multi-line copy (measuring exact clearance).
 * - Automatically optimizes multi-line `printName` for maximum Role Hexagon clearance when entered as a single line.
 */
export async function resolveCustomRoleFormatting(
  rawInput: string,
  distFieldPx: Float32Array,
): Promise<FormattedCustomRoleText> {
  const explicitLines = rawInput
    .replaceAll('\\n', '\n')
    .split('\n')
    .map((l) => l.trim().toLowerCase().replace(/\s+/g, ' '))
    .filter((l) => l.length > 0);

  if (explicitLines.length === 0) {
    throw new Error('Custom role text cannot be empty.');
  }

  const flatName = explicitLines.join(' ').replace(/-\s+/g, '-').trim();

  if (explicitLines.length > 1) {
    const printName = explicitLines.join('\n');
    const minClearanceMm = await measureMultilineRoleClearanceMm(printName, distFieldPx);
    return {
      flatName,
      printName,
      minClearanceMm,
      lineCount: explicitLines.length,
      preservedExplicitLineBreaks: true,
    };
  }

  const rawTokens = flatName.split(' ').filter((t) => t.length > 0);
  const tokens: string[] = [];
  for (const rt of rawTokens) {
    if (rt.includes('-') && rt.length >= 9) {
      const parts = rt.split('-');
      for (let i = 0; i < parts.length; i++) {
        tokens.push(i < parts.length - 1 ? `${parts[i]!}-` : parts[i]!);
      }
    } else {
      tokens.push(rt);
    }
  }

  if (tokens.length <= 1) {
    const mm = await measureMultilineRoleClearanceMm(flatName, distFieldPx);
    return {
      flatName,
      printName: flatName,
      minClearanceMm: mm,
      lineCount: 1,
      preservedExplicitLineBreaks: false,
    };
  }

  const cands = new Set<string>();
  if (flatName.length <= 16) {
    cands.add(flatName);
  }
  const dfs = (start: number, acc: readonly string[], k: number): void => {
    if (acc.length === k - 1) {
      const last = joinHyphenatedTokens(tokens.slice(start));
      if (last.length <= 16) cands.add([...acc, last].join('\n'));
      return;
    }
    const maxE = tokens.length - (k - 1 - acc.length);
    for (let e = start + 1; e <= maxE; e++) {
      const ln = joinHyphenatedTokens(tokens.slice(start, e));
      if (ln.length > 16) break;
      dfs(e, [...acc, ln], k);
    }
  };
  for (const k of [2, 3, 4, 5, 6]) {
    if (k <= tokens.length) dfs(0, [], k);
  }
  if (cands.size === 0) {
    // Fallback for titles with a single very long token > 16 chars
    const wideDfs = (start: number, acc: readonly string[], k: number): void => {
      if (acc.length === k - 1) {
        const last = joinHyphenatedTokens(tokens.slice(start));
        if (last.length <= 20) cands.add([...acc, last].join('\n'));
        return;
      }
      const maxE = tokens.length - (k - 1 - acc.length);
      for (let e = start + 1; e <= maxE; e++) {
        const ln = joinHyphenatedTokens(tokens.slice(start, e));
        if (ln.length > 20) break;
        wideDfs(e, [...acc, ln], k);
      }
    };
    for (const k of [2, 3, 4, 5, 6]) {
      if (k <= tokens.length) wideDfs(0, [], k);
    }
  }
  if (cands.size === 0) {
    cands.add(tokens.join('\n').replace(/-\n/g, '-\n'));
  }

  const candList = [...cands];
  const measured = await Promise.all(
    candList.map(async (text) => ({
      text,
      mm: await measureMultilineRoleClearanceMm(text, distFieldPx),
    })),
  );

  let bestText = measured[0]!.text;
  let bestMm = measured[0]!.mm;
  for (const item of measured) {
    if (item.mm > bestMm) {
      bestMm = item.mm;
      bestText = item.text;
    }
  }

  return {
    flatName,
    printName: bestText,
    minClearanceMm: round2(bestMm),
    lineCount: bestText.split('\n').length,
    preservedExplicitLineBreaks: false,
  };
}

/**
 * Combines 5-evaluator panel outputs + geometry + peer set harmony into a canonical `EvaluatedWritersRoomOption`.
 */
export function buildEvaluatedCustomOption(params: {
  readonly optionNumber: number;
  readonly powers: readonly [PowerName, PowerName];
  readonly originalComposite100: number;
  readonly formatted: FormattedCustomRoleText;
  readonly panel: FiveModelPanelResult;
  readonly peerFlatNames: readonly string[];
  readonly pooledStats?: PooledModelStats;
}): EvaluatedWritersRoomOption {
  const { panel, formatted } = params;
  const comb = (ev: SingleCriticEvaluation): number =>
    round2(0.55 * ev.labyrinthWit10 + 0.45 * ev.deckFitAndAppeal10);

  const raw10 = {
    grok: comb(panel.grok),
    fable: comb(panel.fable),
    astra: comb(panel.astra),
    carbon: comb(panel.carbon),
    decision2: round2(panel.decision2.score10Equiv),
  };

  const inhabitableAgency10 = round2(
    mean([
      panel.grok.inhabitableAgency10,
      panel.fable.inhabitableAgency10,
      panel.astra.inhabitableAgency10,
      panel.carbon.inhabitableAgency10,
      1 + 2.25 * (panel.decision2.agency1To5 - 1),
    ]),
  );

  const fourPanel = [panel.fable, panel.astra, panel.carbon, panel.grok] as const;
  const ontologyRes = resolveSelectiveGated7030ThematicAxis(
    fourPanel.map((p) => ({ primary: p.ontology, secondary: p.ontologySecondary })),
    ROLE_ONTOLOGIES,
  );
  const worldLayerRes = resolveSelectiveGated7030ThematicAxis(
    fourPanel.map((p) => ({ primary: p.worldLayer, secondary: p.worldLayerSecondary })),
    ROLE_WORLD_LAYERS,
  );
  const humanDomainRes = resolveSelectiveGated7030ThematicAxis(
    fourPanel.map((p) => ({ primary: p.humanDomain, secondary: p.humanDomainSecondary })),
    ROLE_HUMAN_DOMAINS,
  );
  const registerVotes = fourPanel.map((p) => p.register);
  const comedicDeviceVotes = fourPanel.map((p) => p.comedicDevice);

  const ontology = ontologyRes.primary;
  const worldLayer = worldLayerRes.primary;
  const register = majorityVote(registerVotes);
  const humanDomain = humanDomainRes.primary;
  const comedicDevice = majorityVote(comedicDeviceVotes);
  const syntacticFrame = classifyRoleSyntacticFrame(formatted.flatName);
  const softShares: RoleSoftDimensionShares = {
    ontology: ontologyRes.shares,
    worldLayer: worldLayerRes.shares,
    register: voteShares(registerVotes),
    humanDomain: humanDomainRes.shares,
    comedicDevice: voteShares(comedicDeviceVotes),
  };

  const setHarmonyPts = computePeerSetHarmonyPts({
    candidateFlatName: formatted.flatName,
    candidateWorldLayer: worldLayer,
    peerFlatNames: params.peerFlatNames,
  });

  const composite100 = computeUnifiedSetFitScore100({
    flatName: formatted.flatName,
    raw10,
    powers: params.powers,
    inhabitableAgency10,
    ontology,
    register,
    worldLayer,
    comedicDevice,
    isCanonicalOriginal: false,
    setHarmonyPts,
    pooledStats: params.pooledStats,
  });
  const deltaVsOriginal100 = round2(composite100 - params.originalComposite100);

  return {
    optionNumber: params.optionNumber,
    isOriginal: false,
    isCoordinateAscentOptimal: false,
    isPriorSuggestion: false,
    isUserCustom: true,
    mechanism: 'user_custom',
    authorModel: 'custom',
    flatName: formatted.flatName,
    printName: formatted.printName,
    minClearanceMm: formatted.minClearanceMm,
    ontology,
    ontologySecondary: ontologyRes.secondary,
    worldLayer,
    worldLayerSecondary: worldLayerRes.secondary,
    register,
    humanDomain,
    humanDomainSecondary: humanDomainRes.secondary,
    comedicDevice,
    syntacticFrame,
    softShares,
    inhabitableAgency10,
    composite100,
    deltaVsOriginal100,
    meanPunch10: round2(
      mean([
        panel.grok.labyrinthWit10,
        panel.fable.labyrinthWit10,
        panel.astra.labyrinthWit10,
        panel.carbon.labyrinthWit10,
      ]),
    ),
    meanAppeal10: round2(
      mean([
        panel.grok.deckFitAndAppeal10,
        panel.fable.deckFitAndAppeal10,
        panel.astra.deckFitAndAppeal10,
        panel.carbon.deckFitAndAppeal10,
      ]),
    ),
    raw10,
    notes: {
      grok: panel.grok.note,
      fable: panel.fable.note,
      astra: panel.astra.note,
      carbon: panel.carbon.note,
    },
    punchNote: panel.fable.note,
  };
}

/**
 * Pure immutable upsert of an evaluated custom option into `role-writers-room-32.json`:
 * - Supports ALL 120 cards (`writersRoom.cards` for the 32 queued cards; `priorClinicCards` for the other 88 cards).
 * - Never shifts any existing `optionNumber` on the card (reuses existing `optionNumber` if `flatName` matches an existing custom/primary option, else allocates `maxOptionNumber + 1`).
 * - Places the custom option into primary `card.options` ordered descending by `composite100` after `Option 1` (`Original`).
 */
export function upsertEvaluatedCustomOptionIntoPayload(params: {
  readonly wrPayload: WritersRoomPayloadLike;
  readonly all120Audit: All120AuditLike;
  readonly cardId: string;
  readonly formatted: FormattedCustomRoleText;
  readonly panel: FiveModelPanelResult;
  readonly pooledStats?: PooledModelStats;
}): {
  readonly updatedPayload: WritersRoomPayloadLike;
  readonly savedOption: EvaluatedWritersRoomOption;
  readonly updatedCard: WritersRoomCardEntry;
} {
  const { wrPayload, all120Audit, cardId, formatted, panel } = params;
  const auditCard = all120Audit.ranked120.find((r) => r.id === cardId);
  if (!auditCard) {
    throw new Error(`Unknown cardId "${cardId}" (expected base-001..base-120).`);
  }

  const wrById = new Map(wrPayload.cards.map((c) => [c.id, c]));
  const peerFlatNames = all120Audit.ranked120
    .filter((r) => r.id !== cardId)
    .map((r) => {
      const w = wrById.get(r.id);
      if (!w) return r.flatName;
      const opt =
        w.options.find((o) => o.isCoordinateAscentOptimal) ?? w.options[1] ?? w.options[0];
      return opt ? opt.flatName : r.flatName;
    });

  const existingWrIdx = wrPayload.cards.findIndex((c) => c.id === cardId);
  const priorList = wrPayload.priorClinicCards ?? [];
  const existingPriorIdx = priorList.findIndex((c) => c.id === cardId);

  const baseCardRecord: WritersRoomCardEntry =
    existingWrIdx >= 0
      ? wrPayload.cards[existingWrIdx]!
      : existingPriorIdx >= 0
        ? priorList[existingPriorIdx]!
        : {
            id: auditCard.id,
            deckRank: auditCard.deckRank,
            powers: auditCard.powers,
            tier: auditCard.tier,
            iterateVotesOutOf4: auditCard.iterateVotesOutOf4,
            originalFlatName: auditCard.flatName.replace(/-\s+/g, '-'),
            originalPrintName: auditCard.printName,
            originalClearanceMm: auditCard.minClearanceMm,
            originalDeckComposite100: auditCard.deckComposite100,
            recommendedOptionNumber: 1,
            options: [
              {
                optionNumber: 1,
                isOriginal: true,
                isCoordinateAscentOptimal: false,
                isPriorSuggestion: false,
                mechanism: 'original',
                authorModel: 'canonical',
                flatName: auditCard.flatName.replace(/-\s+/g, '-'),
                printName: auditCard.printName,
                minClearanceMm: auditCard.minClearanceMm,
                syntacticFrame: classifyRoleSyntacticFrame(
                  auditCard.flatName.replace(/-\s+/g, '-'),
                ),
                composite100: auditCard.deckComposite100,
                deltaVsOriginal100: 0,
                meanPunch10: auditCard.meanPunch10,
                meanAppeal10: auditCard.meanAppeal10,
                raw10: auditCard.raw10,
                notes: auditCard.notes,
                punchNote: auditCard.notes.fable,
              },
            ],
            priorOptions: [],
          };

  const primaryOpts = [...baseCardRecord.options];
  const foldedOpts = [...(baseCardRecord.priorOptions ?? [])];
  const origComposite100 =
    primaryOpts[0]?.composite100 ??
    baseCardRecord.originalDeckComposite100 ??
    auditCard.deckComposite100;

  const normTarget = formatted.flatName.trim().toLowerCase();
  const existingMatch = [...primaryOpts, ...foldedOpts].find(
    (o) => !o.isOriginal && o.flatName.trim().toLowerCase() === normTarget,
  );
  const maxExistingNum = [...primaryOpts, ...foldedOpts].reduce(
    (m, o) => Math.max(m, o.optionNumber),
    1,
  );
  const assignedOptionNumber = existingMatch ? existingMatch.optionNumber : maxExistingNum + 1;

  const savedOption = buildEvaluatedCustomOption({
    optionNumber: assignedOptionNumber,
    powers: auditCard.powers,
    originalComposite100: origComposite100,
    formatted,
    panel,
    peerFlatNames,
    pooledStats: params.pooledStats,
  });

  const opt1 = primaryOpts[0]!;
  const restPrimaryWithoutTarget = primaryOpts
    .slice(1)
    .filter((o) => o.flatName.trim().toLowerCase() !== normTarget);
  const foldedWithoutTarget = foldedOpts.filter(
    (o) => o.flatName.trim().toLowerCase() !== normTarget,
  );

  const mergedNonOrigPrimary: WritersRoomOptionEntry[] = [
    ...restPrimaryWithoutTarget,
    savedOption,
  ].toSorted((a, b) => (b.composite100 ?? 0) - (a.composite100 ?? 0));
  const nextPrimary: WritersRoomOptionEntry[] = [opt1, ...mergedNonOrigPrimary];
  const bestNew = Math.max(...mergedNonOrigPrimary.map((o) => o.composite100 ?? origComposite100));

  const updatedCard: WritersRoomCardEntry = {
    ...baseCardRecord,
    bestNewComposite100: round2(bestNew),
    bestDeltaVsOriginal100: round2(bestNew - origComposite100),
    options: nextPrimary,
    priorOptions: foldedWithoutTarget,
  };

  if (existingWrIdx >= 0) {
    const nextCards = wrPayload.cards.map((c, i) => (i === existingWrIdx ? updatedCard : c));
    return {
      updatedPayload: { ...wrPayload, cards: nextCards },
      savedOption,
      updatedCard,
    };
  }

  const nextPriorCards =
    existingPriorIdx >= 0
      ? priorList.map((c, i) => (i === existingPriorIdx ? updatedCard : c))
      : [...priorList, updatedCard];

  return {
    updatedPayload: { ...wrPayload, priorClinicCards: nextPriorCards },
    savedOption,
    updatedCard,
  };
}

export const SINGLE_ROLE_BIBLE = `## High-Level Direction & Pan-Humanist Philosophy of **Labyrinth Life**
1. **Pan-Humanist Humor (No HR / Sensitivity-Reader Taboos):**
   - **Labyrinth Life** is an optimistic, pan-humanist, intellectual, and satirical portrait of all humanity in 120 character cards. Nothing and no group in human life is placed outside the zone of humor — putting any minority, subculture, gender expression, age, religion, or walk of life off-limits as "untouchable" is patronizing and anti-humanist.
   - Judge every role strictly as a human comedy audience would: Does it conjure a vivid, memorable mental image? Does its spoken sound, cultural/phonetic mashup, or human contrast land? Never apply corporate HR or sensitivity-reader penalties to subcultures, wardrobe/sexuality experimentation (e.g. \`"a cross-dressing banker"\`), innocent childhood crushes (e.g. \`"a kiss-stealing second grader"\`), orientation, or historical zealotry (e.g. \`"the witch-burning crusader"\`) — only score low when a joke is genuinely flat, fails to connect to its two attributes, or is a lazy inanimate shock-prop mad-lib.
2. **16 Elastic Character Attributes Spanning All of Humanity (Zero Board-Game Mechanic References):**
   - Because just 16 attributes must span 120 archetypes across every corner of human existence, each attribute stretches flexibly across its full human spectrum (for example: \`LUST\` spans everything from an innocent schoolyard crush / "stealing a kiss" up to romantic passion and sensual desire; \`CURIOSITY\` spans scientific inquiry, nosiness, secret hobbies, and personal/wardrobe/sexuality experimentation; \`FAITH\` spans quiet trust to fanatical crusaders; \`DEVIANCE\` spans harmless misfits and eccentric subcultures to rogues).
   - Evaluate ONLY how the character embodies the two elastic attributes — **NEVER guess, reference, or reward puns on board-game rules, card actions, turns, hands, decks, tiles, or tabletop mechanics.**
3. **The Cosmopolitan Pop-Mythic Labyrinth Setting:**
   - Characters live in a satirical, postmodern civilization inside an endless physical labyrinth — both a literal maze world and a metaphor for navigating life's shifting goals:
     - **Pop-Mythic, Folkloric & Cultural/Phonetic Mashups:** Sound every title out aloud! Classical labyrinth myth, folklore, and pop-culture/historical icons live as contemporary citizens of the Maze (e.g. \`"minotaur jackson"\` = *Minotaur × Michael Jackson*; \`"theseus paparazzo"\`; \`"a truly original elvis impersonator"\`; \`"robin hood, plus parts and labor"\`; \`"curious george carlin"\`).
     - **Diegetic Maze Institutions & Situational Portraits:** Canonical touchstones include *L.L.U.*, *Hallball*, *Old Mazonia*, *Mazeton, New Mazeland*, *Brawntown*, *Mazeman Industries*, *The Leftward Province*, *The Exit-Seekers Society*, *The Maze Pope*, *"Gingerbread Hallways"*, *"Whose Maze Is This Anyway?"*, and *Critical Maze Theory* (new diegetic candidates should coin *fresh* places rather than reusing those proper nouns). Compact 3-word visual or situational portraits (\`"one really determined mailman"\`, \`"a cellphone cyclist"\`, \`"a cross-dressing banker"\`) are prized alongside intellectual paradoxes (\`"the adventure capitalist"\`, \`"a pacifist conquistador"\`, \`"a trapped solipsist"\`, \`"someone else's conscience"\`) and arch establishments (\`"the oddly romantic proprietor of the local vomitarium"\`).
4. **3-Tier Sentient Agency Direction (Decoupled from Wit):**
   - Score \`labyrinthWit10\` and \`deckFitAndAppeal10\` strictly on comedic/phonetic/visual craft and dual-attribute fit (never dock non-humans inside wit/appeal).
   - Record ontology and intentional agency in \`ontology\` and \`inhabitableAgency10\` so our engine favors **sentient characters** (human callings/personas OR sentient mythic/folkloric/robotic/personified agents like \`"minotaur jackson"\`, \`"the renegade robot with a master plan"\`, \`"the toll troll of bottleneck parish"\`, \`"a sentient can of whipped cream"\` — \`8.0–10.0\`) primarily over **inanimate objects/props** (\`1.0–3.0\`) and secondarily over **low-agency ordinary animals** (\`3.5–5.8\`).
5. **7 Affective Comedic Tones (\`register\` — Pure Delivery Register, Distinct from Walk of Life):**
   - \`highbrow_intellectual_wit\` (Clever / bookish wit): philosophical paradoxes, literary/historical/scientific wordplay, or conceptual oxymorons.
   - \`wry_institutional_civic_satire\` (Institutional satire): arch bureaucratic, civic, academic, legal, or guild pomposity and official titles.
   - \`aspirational_human_warmth\` (Warm / aspirational): affectionate, earnest, relatable human ambition, devotion, or everyday charm.
   - \`sly_and_mischievous\` (Sly & mischievous): winking, conspiratorial, impishly up-to-no-good scheming or playful rule-bending without adult sexual/taboo shock (e.g. \`"a kiss-stealing second grader"\`, \`"the keyhole correspondent"\`).
   - \`transgressive_adult_boundary\` (Cheeky / edgy): adult sensual, risqué, subculture-taboo, or dark boundary comedy (e.g. \`"the orgy's notary public"\`, \`"a cross-dressing banker"\`).
   - \`absurdist_mythic_play\` (Absurd / mythic): surreal pop-mythic mashups, folkloric whimsy, or fantastical oddity (e.g. \`"minotaur jackson"\`).
   - \`deadpan_meta_restraint\` (Dry & deadpan): poker-faced understatement, terse literal anti-joke, or flat matter-of-fact irony (e.g. \`"the quiet life of the party"\`, \`"the mayor (by default)"\`).`;

export const VOICE_RUBRIC = [
  '1 — Flat or broken: bland literal synonym restatement, unfunny shock-prop mad-lib, or fails to connect to its two attributes.',
  '2 — Serviceable but thin: coherent concept for the two attributes, but stock cliché without a vivid image, twist, or spoken spark.',
  '3 — Solid Labyrinth citizen: clear, vivid character image or double-life contrast uniting both elastic attributes.',
  '4 — Labyrinth Life standout: sharp intellectual, situational, visual, diegetic, or pop-mythic twist with memorable phrasing and strong dual-attribute synthesis.',
  '5 — Canonical classic: unforgettable archetype or mashup on par with "the maze pope", "minotaur jackson", "the adventure capitalist", "a pacifist conquistador", or "the mayor (by default)".',
];

export const AGENCY_RUBRIC = [
  '1 — Zero-agency inanimate object or prop: a physical object, tool, garment, body part, or disembodied phrase that cannot act as a character.',
  '2 — Unpersonified abstraction or passive sight-gag: an abstract noun or static gag rather than an intentional agent.',
  '3 — Low-agency creature: an ordinary non-anthropomorphic animal acting only with animal-level agency.',
  '4 — Intentional character persona: a sentient person or anthropomorphic/mythic/robotic character with clear agency, attitude, or social role.',
  '5 — Archetypal sentient role or calling: an iconic human or sentient mythic/labyrinth persona with full agency, vocation, or life purpose.',
];

const SINGLE_CRITIC_JSON_SCHEMA = {
  type: 'object',
  additionalProperties: false,
  required: [
    'note',
    'labyrinthWit10',
    'deckFitAndAppeal10',
    'inhabitableAgency10',
    'ontology',
    'ontologySecondary',
    'worldLayer',
    'worldLayerSecondary',
    'register',
    'humanDomain',
    'humanDomainSecondary',
    'comedicDevice',
  ],
  properties: {
    note: { type: 'string' },
    labyrinthWit10: { type: 'number', minimum: 1, maximum: 10 },
    deckFitAndAppeal10: { type: 'number', minimum: 1, maximum: 10 },
    inhabitableAgency10: { type: 'number', minimum: 1, maximum: 10 },
    ontology: { type: 'string', enum: [...ROLE_ONTOLOGIES] },
    ontologySecondary: { type: 'string', enum: ['none', ...ROLE_ONTOLOGIES] },
    worldLayer: { type: 'string', enum: [...ROLE_WORLD_LAYERS] },
    worldLayerSecondary: { type: 'string', enum: ['none', ...ROLE_WORLD_LAYERS] },
    register: { type: 'string', enum: [...ROLE_REGISTERS] },
    humanDomain: { type: 'string', enum: [...ROLE_HUMAN_DOMAINS] },
    humanDomainSecondary: { type: 'string', enum: ['none', ...ROLE_HUMAN_DOMAINS] },
    comedicDevice: { type: 'string', enum: [...ROLE_COMEDIC_DEVICES] },
  },
} as const;

const SINGLE_CRITIC_ANTHROPIC_JSON_SCHEMA = {
  type: 'object',
  additionalProperties: false,
  required: [...SINGLE_CRITIC_JSON_SCHEMA.required],
  properties: {
    note: { type: 'string' },
    labyrinthWit10: { type: 'number' },
    deckFitAndAppeal10: { type: 'number' },
    inhabitableAgency10: { type: 'number' },
    ontology: { type: 'string', enum: [...ROLE_ONTOLOGIES] },
    ontologySecondary: { type: 'string', enum: ['none', ...ROLE_ONTOLOGIES] },
    worldLayer: { type: 'string', enum: [...ROLE_WORLD_LAYERS] },
    worldLayerSecondary: { type: 'string', enum: ['none', ...ROLE_WORLD_LAYERS] },
    register: { type: 'string', enum: [...ROLE_REGISTERS] },
    humanDomain: { type: 'string', enum: [...ROLE_HUMAN_DOMAINS] },
    humanDomainSecondary: { type: 'string', enum: ['none', ...ROLE_HUMAN_DOMAINS] },
    comedicDevice: { type: 'string', enum: [...ROLE_COMEDIC_DEVICES] },
  },
} as const;

function runProcess(
  cmd: string,
  args: readonly string[],
  label: string,
  timeoutMs = 120_000,
): Promise<string> {
  return new Promise((resolve, reject) => {
    const child = spawn(cmd, [...args], {
      cwd: os.tmpdir(),
      stdio: ['ignore', 'pipe', 'pipe'],
    });
    let stdout = '';
    let stderr = '';
    const timer = setTimeout(() => {
      child.kill('SIGTERM');
      reject(new Error(`${label} timed out after ${String(timeoutMs)}ms`));
    }, timeoutMs);
    child.stdout.on('data', (c: Buffer) => {
      stdout += c.toString('utf8');
    });
    child.stderr.on('data', (c: Buffer) => {
      stderr += c.toString('utf8');
    });
    child.on('error', (e) => {
      clearTimeout(timer);
      reject(e);
    });
    child.on('close', (code) => {
      clearTimeout(timer);
      if (code !== 0) {
        reject(new Error(`${label} exited ${String(code)}: ${stderr.slice(0, 600)}`));
      } else {
        resolve(stdout);
      }
    });
  });
}

export function formatElasticAttributePair(powers: readonly [PowerName, PowerName]): string {
  const [p1, p2] = powers;
  return `**${p1.toUpperCase()}** (*${ELASTIC_ATTRIBUTE_SPECTRUM[p1]}*) + **${p2.toUpperCase()}** (*${ELASTIC_ATTRIBUTE_SPECTRUM[p2]}*)`;
}

function buildSingleCriticPrompt(
  powers: readonly [PowerName, PowerName],
  flatName: string,
): string {
  return `You are evaluating a candidate character role for **Labyrinth Life**.

${SINGLE_ROLE_BIBLE}

## Candidate Role to Evaluate
- **Elastic Character Attributes**: ${formatElasticAttributePair(powers)}
- **Role Title**: "${flatName}"

Score carefully and objectively as a pan-humanist comedy audience (never board-game mechanics, never HR/sensitivity-reader taboos):
1. \`note\` (write FIRST): In 1 concise sentence, sound the title out aloud to decode the mental image, phonetic/pop-culture/mythic mashup, double-life contrast, or twist, and state how both elastic attributes land.
2. \`labyrinthWit10\` (1.0–10.0): Comedic sharpness, vividness of the mental image, spoken punch, twist, and authentic Labyrinth Life voice.
3. \`deckFitAndAppeal10\` (1.0–10.0): Player delight at the table and how naturally the character unites **${powers[0].toUpperCase()}** and **${powers[1].toUpperCase()}** across their elastic human spectrum.
4. \`inhabitableAgency10\` (1.0–10.0): Intentional character agency (\`8.0–10\` = sentient human OR sentient mythic/folkloric/robotic/personified character; \`3.5–5.8\` = low-agency ordinary animal; \`1.0–3.0\` = inanimate object, prop, or unpersonified abstraction).
5. 5-Axis classification (\`ontology\`, \`worldLayer\`, \`register\`, \`humanDomain\`, \`comedicDevice\`), plus gated optional secondary thematic tags (\`ontologySecondary\`, \`worldLayerSecondary\`, \`humanDomainSecondary\` — output \`"none"\` whenever the role fits cleanly in ONE primary category, and output a distinct secondary category ONLY when the character genuinely bridges two categories at ~30% weight, e.g. \`"a cross-dressing banker"\` -> \`commerce_hustle\` + \`romance_subculture\`).`;
}

export interface CustomRoleEvalDeps {
  readonly runProcessFn?: (
    cmd: string,
    args: readonly string[],
    label: string,
    timeoutMs?: number,
  ) => Promise<string>;
  readonly fetchFn?: typeof fetch;
  readonly existsSyncFn?: (p: string) => boolean;
  readonly mkdtempSyncFn?: (prefix: string) => string;
  readonly writeFileSyncFn?: (p: string, content: string) => void;
  readonly readFileSyncFn?: (p: string) => string;
  readonly rmSyncFn?: (p: string) => void;
}

/**
 * Runs all 5 evaluators (`Grok 4.7`, `Fable 5.2`, `Astra 6.3`, `Gemini 4 Carbon`, `gemini-decision-2`)
 * concurrently in parallel (`~6–12s` wall-clock latency for 1 custom role).
 */
export async function evaluateSingleRoleAcross5ModelsLive(params: {
  readonly powers: readonly [PowerName, PowerName];
  readonly flatName: string;
  readonly geminiApiKey?: string;
  readonly anthropicApiKey?: string;
  readonly deps?: CustomRoleEvalDeps;
}): Promise<FiveModelPanelResult> {
  const execProc = params.deps?.runProcessFn ?? runProcess;
  const doFetch = params.deps?.fetchFn ?? fetch;
  const existsSync = params.deps?.existsSyncFn ?? ((p: string) => fs.existsSync(p));
  const mkdtempSync = params.deps?.mkdtempSyncFn ?? ((prefix: string) => fs.mkdtempSync(prefix));
  const writeFileSync =
    params.deps?.writeFileSyncFn ?? ((p: string, content: string) => fs.writeFileSync(p, content));
  const readFileSync = params.deps?.readFileSyncFn ?? ((p: string) => fs.readFileSync(p, 'utf8'));
  const rmSync =
    params.deps?.rmSyncFn ?? ((p: string) => fs.rmSync(p, { recursive: true, force: true }));

  const prompt = buildSingleCriticPrompt(params.powers, params.flatName);

  const envGeminiKey = process.env.GEMINI_API_KEY?.trim();
  const apiKeyPromise = params.geminiApiKey
    ? Promise.resolve(params.geminiApiKey)
    : envGeminiKey
      ? Promise.resolve(envGeminiKey)
      : execProc('op', ['read', 'op://Ethership/gemini-api/credential'], 'op_read_gemini_key').then(
          (s) => s.trim(),
        );

  const envAnthropicKey = process.env.ANTHROPIC_API_KEY?.trim();
  const anthropicKeyPromise = params.anthropicApiKey
    ? Promise.resolve(params.anthropicApiKey)
    : envAnthropicKey
      ? Promise.resolve(envAnthropicKey)
      : execProc(
          'op',
          ['read', 'op://Ethership/anthropic-api/credential'],
          'op_read_anthropic_key',
        ).then((s) => s.trim());

  const localGrok = path.join(os.homedir(), '.local', 'bin', 'grok');
  const grokBin = existsSync(localGrok) ? localGrok : 'grok';

  const evalGrok = async (): Promise<SingleCriticEvaluation> => {
    const stdout = await execProc(
      grokBin,
      [
        '-p',
        prompt,
        '-m',
        'grok-4.7',
        '--reasoning-effort',
        'low',
        '--cwd',
        os.tmpdir(),
        '--system-prompt-override',
        'You are a literary satire critic and tabletop game designer evaluating a role for Labyrinth Life.',
        '--no-memory',
        '--no-subagents',
        '--disable-web-search',
        '--tools',
        '',
        '--output-format',
        'json',
        '--json-schema',
        JSON.stringify(SINGLE_CRITIC_JSON_SCHEMA),
      ],
      'custom_role_grok',
    );
    return parseCliCriticStdout(stdout);
  };

  const evalFable = async (): Promise<SingleCriticEvaluation> => {
    const anthropicKey = await anthropicKeyPromise;
    const res = await doFetch('https://api.anthropic.com/v1/messages', {
      method: 'POST',
      headers: {
        'x-api-key': anthropicKey,
        'anthropic-version': '2023-06-01',
        'Content-Type': 'application/json',
      },
      body: JSON.stringify({
        model: 'claude-fable-5-2',
        max_tokens: 1024,
        output_config: {
          format: {
            type: 'json_schema',
            schema: SINGLE_CRITIC_ANTHROPIC_JSON_SCHEMA,
          },
        },
        messages: [{ role: 'user', content: prompt }],
      }),
    });
    if (!res.ok) {
      const errTxt = await res.text();
      throw new Error(`claude-fable-5-2 HTTP ${String(res.status)}: ${errTxt.slice(0, 300)}`);
    }
    const rawPayload: unknown = await res.json();
    const payload = v.parse(AnthropicMessagesEnvelopeSchema, rawPayload);
    const rawJson =
      payload.content?.find((b) => b.type === 'text' && typeof b.text === 'string')?.text ?? '{}';
    return parseSingleCriticJson(rawJson);
  };

  const evalAstra = async (): Promise<SingleCriticEvaluation> => {
    const td = mkdtempSync(path.join(os.tmpdir(), 'astra-custom-role-'));
    const schemaPath = path.join(td, 'schema.json');
    const outPath = path.join(td, 'out.json');
    writeFileSync(schemaPath, JSON.stringify(SINGLE_CRITIC_JSON_SCHEMA, null, 2));
    try {
      await execProc(
        'codex',
        [
          'exec',
          '--skip-git-repo-check',
          '-C',
          td,
          '-s',
          'read-only',
          '--ephemeral',
          '--no-subagents',
          '-m',
          'gpt-6.3-astra',
          '-c',
          'model_reasoning_effort="low"',
          '--output-schema',
          schemaPath,
          '-o',
          outPath,
          prompt,
        ],
        'custom_role_astra',
      );
      return parseSingleCriticJson(readFileSync(outPath));
    } finally {
      rmSync(td);
    }
  };

  const evalCarbon = async (): Promise<SingleCriticEvaluation> => {
    const apiKey = await apiKeyPromise;
    const res = await doFetch(
      'https://generativelanguage.googleapis.com/v1beta/models/gemini-4-carbon:generateContent',
      {
        method: 'POST',
        headers: { 'x-goog-api-key': apiKey, 'Content-Type': 'application/json' },
        body: JSON.stringify({
          contents: [{ role: 'user', parts: [{ text: prompt }] }],
          generationConfig: {
            responseMimeType: 'application/json',
            responseJsonSchema: SINGLE_CRITIC_JSON_SCHEMA,
          },
        }),
      },
    );
    if (!res.ok) {
      const errTxt = await res.text();
      throw new Error(`gemini-4-carbon HTTP ${String(res.status)}: ${errTxt.slice(0, 300)}`);
    }
    const rawPayload: unknown = await res.json();
    const payload = v.parse(GeminiGenerateContentEnvelopeSchema, rawPayload);
    const rawJson =
      payload.candidates?.[0]?.content?.parts?.find((p) => typeof p.text === 'string')?.text ??
      '{}';
    return parseSingleCriticJson(rawJson);
  };

  const evalDecision2 = async (): Promise<Decision2SingleEvaluation> => {
    const apiKey = await apiKeyPromise;
    const powersAttrText = `${params.powers[0].toUpperCase()} (${ELASTIC_ATTRIBUTE_SPECTRUM[params.powers[0]]}) + ${params.powers[1].toUpperCase()} (${ELASTIC_ATTRIBUTE_SPECTRUM[params.powers[1]]})`;
    const res = await doFetch('https://generativelanguage.googleapis.com/v1beta/decisions', {
      method: 'POST',
      headers: { 'x-goog-api-key': apiKey, 'Content-Type': 'application/json' },
      body: JSON.stringify({
        model: 'gemini-decision-2',
        input: [
          {
            type: 'text',
            text: `Labyrinth Life character card (an optimistic, pan-humanist, pop-mythic satirical maze game where nothing in human life is placed outside the zone of comedy and 16 flexible attributes stretch across the full human spectrum).\nCharacter Attributes: ${powersAttrText}.\nRole title: "${params.flatName}"`,
          },
        ],
        questions: {
          labyrinth_highbrow_wit: {
            type: 'score',
            instructions:
              'How vivid, witty, and fitting for its two elastic character attributes is this role title (judging pure comedic craft and mental image without HR/sensitivity-reader taboos or species bias)?',
            criteria: VOICE_RUBRIC,
          },
          inhabitable_human_agency: {
            type: 'score',
            instructions:
              'How much intentional character agency and personhood does this role possess (5 = sentient human or sentient mythic/folkloric/robotic persona; 3 = low-agency ordinary animal; 1 = zero-agency inanimate object or prop)?',
            criteria: AGENCY_RUBRIC,
          },
        },
      }),
    });
    if (!res.ok) {
      const errTxt = await res.text();
      throw new Error(`gemini-decision-2 HTTP ${String(res.status)}: ${errTxt.slice(0, 300)}`);
    }
    const rawResp: unknown = await res.json();
    const resp = v.parse(Decision2EnvelopeSchema, rawResp);
    const v5 = extractDecision2ExpectedScore1To5(resp.answers.labyrinth_highbrow_wit);
    const ag5 = extractDecision2ExpectedScore1To5(resp.answers.inhabitable_human_agency);
    return {
      voice1To5: v5,
      agency1To5: ag5,
      score10Equiv: round2(1 + 2.25 * (v5 - 1)),
    };
  };

  const [grok, fable, astra, carbon, decision2] = await Promise.all([
    evalGrok(),
    evalFable(),
    evalAstra(),
    evalCarbon(),
    evalDecision2(),
  ]);

  return { grok, fable, astra, carbon, decision2 };
}

export function writeJsonAtomically(targetPath: string, data: unknown): void {
  const dir = path.dirname(targetPath);
  if (!fs.existsSync(dir)) return;
  const tmpPath = path.join(
    dir,
    `.${path.basename(targetPath)}.${String(process.pid)}.${String(Date.now())}.tmp`,
  );
  fs.writeFileSync(tmpPath, `${JSON.stringify(data, null, 2)}\n`);
  fs.renameSync(tmpPath, targetPath);
}
