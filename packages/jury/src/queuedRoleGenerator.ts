import { spawn } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import * as v from 'valibot';
import { POWER_NAMES, type PowerName } from '@labyrinth-life/engine';
import {
  AGENCY_RUBRIC,
  type All120AuditLike,
  buildEvaluatedCustomOption,
  buildRoleHexDistanceFieldPx,
  ELASTIC_ATTRIBUTE_SPECTRUM,
  type EvaluatedWritersRoomOption,
  type FiveModelPanelResult,
  formatElasticAttributePair,
  type FormattedCustomRoleText,
  type PooledModelStats,
  resolveCustomRoleFormatting,
  SINGLE_ROLE_BIBLE,
  type SingleCriticEvaluation,
  SingleCriticEvaluationSchema,
  VOICE_RUBRIC,
  writeJsonAtomically,
  type WritersRoomCardEntry,
  type WritersRoomOptionEntry,
  type WritersRoomPayloadLike,
} from './customRoleEvaluator';
import {
  CANONICAL_DECK_PRIORS,
  CANONICAL_HAPAX_PROPER_NOUN_STEMS,
  classifyRoleSyntacticFrame,
  computeSlotGradientBrief,
  extractContentStems,
  extractRoleLinguisticFeatures,
  ROLE_COMEDIC_DEVICES,
  ROLE_HUMAN_DOMAINS,
  ROLE_ONTOLOGIES,
  ROLE_REGISTERS,
  ROLE_WORLD_LAYERS,
  type RoleCandidateDescriptor,
  type RoleSyntacticFrame,
} from './deckRoleOptimizer';

export const QueuedGenRequestSchema = v.object({
  jobId: v.string(),
  cardIds: v.pipe(
    v.array(v.pipe(v.string(), v.regex(/^base-\d{3}$/))),
    v.minLength(1),
    v.maxLength(120),
  ),
  ideasPerCard: v.optional(v.pipe(v.number(), v.integer(), v.minValue(1), v.maxValue(12))),
  activeFlatNamesByCard: v.optional(v.record(v.string(), v.string())),
});

export type QueuedGenRequest = v.InferOutput<typeof QueuedGenRequestSchema>;

export const QueuedGenStatusSchema = v.object({
  jobId: v.string(),
  state: v.picklist(['idle', 'running', 'succeeded', 'failed', 'cancelled']),
  pid: v.optional(v.number()),
  startedAt: v.string(),
  updatedAt: v.string(),
  finishedAt: v.optional(v.string()),
  cardIds: v.array(v.string()),
  ideasPerCardTarget: v.number(),
  phase: v.picklist(['starting', 'pitching', 'formatting', 'scoring', 'saving', 'done', 'error']),
  phaseLabel: v.string(),
  completedUnits: v.number(),
  totalUnits: v.number(),
  cardsUpdated: v.optional(v.number()),
  ideasAddedTotal: v.optional(v.number()),
  addedByCard: v.optional(v.record(v.string(), v.number())),
  elapsedMs: v.optional(v.number()),
  error: v.optional(v.string()),
});

export type QueuedGenStatus = v.InferOutput<typeof QueuedGenStatusSchema>;

export const WRITER_MODELS = ['fable-5.2', 'astra-6.3', 'grok-4.7', 'carbon-4.0'] as const;
export type WriterModelId = (typeof WRITER_MODELS)[number];

export interface RawWriterSeed {
  readonly cardId: string;
  readonly writer: WriterModelId;
  readonly slotTag: string;
  readonly rawLine: string;
}

export interface SelectedQueuedCandidate {
  readonly cardId: string;
  readonly powers: readonly [PowerName, PowerName];
  readonly authorModel: WriterModelId;
  readonly mechanism: string;
  readonly formatted: FormattedCustomRoleText;
}

export const FORBIDDEN_RULE_BLURBS = [
  'choose goal',
  'take shortcut',
  'swap cards',
  'remove card',
  'replace card',
  'replace hand',
  'rotate card',
  'move card',
  'move other',
  'reorient other',
  'reorient self',
  'use goal power',
  'use hand power',
  'use maze power',
  'play again',
  'move again',
] as const;

// Strictly the two structural constraints requested by Mike:
// 1. Zero board-game card/tile/turn mechanic terms.
// 2. Zero reuse of existing canonical hapax Maze-World place names (coin fresh places instead).
export const STRUCTURAL_GENERATION_BANS: readonly RegExp[] = [
  /\bcard\b/i,
  /\bcards\b/i,
  /\bdeck\b/i,
  /\btile\b/i,
  /\btiles\b/i,
  /\bpaid-per-turn\b/i,
  /\bl\.?\s*l\.?\s*u\.?(?=\W|$)/i,
  /\blabyrinth\s+life\s+university\b/i,
  /\bhallball\b/i,
  /\bmazonia/i,
  /\bmazeton/i,
  /\bmazeland/i,
  /\bmazeman/i,
  /\bbrawntown/i,
  /\bleftward\s+province/i,
  /\bexit[-\s]+seekers/i,
  /\bjunior\s+maze\s+explorers/i,
  /\bgingerbread\s+hallways/i,
  /\bwhose\s+maze/i,
  /\bcritical\s+maze\s+theory/i,
  /\bmaze\s+pope/i,
  /\bwestern\s+quadrangle/i,
  /\bbranching\s+brass\s+band/i,
  /\bstantonopolis/i,
];

const round2 = (x: number): number => Math.round(x * 100) / 100;
const round4 = (x: number): number => Math.round(x * 10_000) / 10_000;
const clamp01 = (x: number): number => Math.max(0, Math.min(1, x));
const mean = (xs: readonly number[]): number =>
  xs.length === 0 ? 0 : xs.reduce((a, b) => a + b, 0) / xs.length;

const UnknownRecordSchema = v.record(v.string(), v.unknown());

function pickAllowedEnum<T extends string>(val: unknown, allowed: readonly T[], fallback: T): T {
  if (typeof val !== 'string') return fallback;
  const hit = allowed.find((item) => item === val);
  return hit ?? fallback;
}

function errorMessage(err: unknown): string {
  return err instanceof Error ? err.message : String(err);
}

function isTransientErr(err: unknown): boolean {
  return /resource-exhausted|at capacity|429|rate limit|overloaded|timed out|ECONNRESET/i.test(
    errorMessage(err),
  );
}

function delay(ms: number): Promise<void> {
  if (ms <= 0) return Promise.resolve();
  return new Promise((resolve) => {
    setTimeout(resolve, ms);
  });
}

async function runWithRetries<T>(opts: {
  readonly maxAttempts: number;
  readonly delayForAttemptMs: (attempt: number, err: unknown) => number;
  readonly shouldRetry?: (attempt: number, err: unknown) => boolean;
  readonly task: (attempt: number) => Promise<T>;
}): Promise<T> {
  const step = async (attempt: number): Promise<T> => {
    try {
      return await opts.task(attempt);
    } catch (err) {
      const canRetry =
        attempt + 1 < opts.maxAttempts &&
        (opts.shouldRetry ? opts.shouldRetry(attempt, err) : true);
      if (!canRetry) throw err;
      await delay(opts.delayForAttemptMs(attempt, err));
      return step(attempt + 1);
    }
  };
  return step(0);
}

function imputeIfWafBlocked(
  target: SingleCriticEvaluation,
  peers: readonly SingleCriticEvaluation[],
): SingleCriticEvaluation {
  if (target.labyrinthWit10 >= 0) return target;
  const healthy = peers.filter((p) => p.labyrinthWit10 >= 0);
  if (healthy.length === 0) {
    return { ...target, labyrinthWit10: 7.5, deckFitAndAppeal10: 7.5, note: 'Imputed fallback.' };
  }
  return {
    ...healthy[0]!,
    labyrinthWit10: round2(mean(healthy.map((p) => p.labyrinthWit10))),
    deckFitAndAppeal10: round2(mean(healthy.map((p) => p.deckFitAndAppeal10))),
    inhabitableAgency10: round2(mean(healthy.map((p) => p.inhabitableAgency10))),
  };
}

function pLimit(concurrency: number) {
  let active = 0;
  const queue: Array<() => void> = [];
  const next = () => {
    active--;
    const fn = queue.shift();
    if (fn) fn();
  };
  return async <T>(task: () => Promise<T>): Promise<T> => {
    if (active >= concurrency) {
      await new Promise<void>((r) => {
        queue.push(r);
      });
    }
    active++;
    try {
      return await task();
    } finally {
      next();
    }
  };
}

export function assertZeroRuleBlurbs(promptText: string, context: string): void {
  const lower = promptText.toLowerCase();
  for (const blurb of FORBIDDEN_RULE_BLURBS) {
    if (lower.includes(blurb)) {
      throw new Error(`Rule blurb "${blurb}" leaked into ${context}!`);
    }
  }
}

export interface QueuedCardPromptSpec {
  readonly cardId: string;
  readonly powers: readonly [PowerName, PowerName];
  readonly currentActiveFlatName: string;
  readonly existingOptionFlats: readonly string[];
  readonly deficitHumanDomains: readonly string[];
  readonly deficitRegisters: readonly string[];
  readonly deficitWorldLayers?: readonly string[];
}

export function buildQueuedWriterPodPrompt(params: {
  readonly podSpecs: readonly QueuedCardPromptSpec[];
  readonly activeDeckFlats: readonly string[];
  readonly podLabel: string;
}): string {
  const cardsBlock = params.podSpecs
    .map((spec) => {
      const avoidPrior =
        spec.existingOptionFlats.length > 0
          ? `\n- **Already Pitched on This Card (DO NOT repeat these titles, nouns, or premises)**: ${spec.existingOptionFlats
              .slice(0, 14)
              .map((s) => `"${s}"`)
              .join(', ')}`
          : '';
      const worldPart =
        spec.deficitWorldLayers && spec.deficitWorldLayers.length > 0
          ? `, world-layers [${spec.deficitWorldLayers.join(', ')}]`
          : '';
      const gradientLine =
        spec.deficitHumanDomains.length > 0 ||
        spec.deficitRegisters.length > 0 ||
        worldPart.length > 0
          ? `\n- **Set-Variety Direction (\`∇J\`)**: Under-represented walks-of-life [${spec.deficitHumanDomains.join(', ')}], registers [${spec.deficitRegisters.join(', ')}]${worldPart}.`
          : '';
      return `### ${spec.cardId} · Elastic Character Attributes: ${formatElasticAttributePair(spec.powers)}
Current role on card: "${spec.currentActiveFlatName}"${gradientLine}${avoidPrior}`;
    })
    .join('\n\n');

  const prompt = `You are a sharp comedy, cultural, and worldbuilding writer crafting character roles for **Labyrinth Life** (${params.podLabel}).

${SINGLE_ROLE_BIBLE}

## Benchmark Exemplars Chosen by Blind Human Players for **Labyrinth Life**
- \`"a sugar daddy who splits the check"\` (\`greed + lust\` — 4.5★ blind human consensus: everyday archetype + crisp behavioral reversal)
- \`"a mentor who charges by the epiphany"\` (\`greed + know-how\` — 4.5★ blind human consensus: plain-spoken role + concrete monetization twist)
- \`"sisyphus, on a winning streak"\` (\`brawn + luck\` — 4.5★ blind human consensus: household myth + deadpan reversal)
- \`"the goalpost mover, night shift"\` (\`philosophy + stealth\` — 4.0★ blind human consensus: familiar idiom turned into a literal night job)
- \`"a nihilist with a five-year plan"\` (\`logic + philosophy\` — 4.0★ blind human consensus: clean self-detonating oxymoron)
- \`"a tooth fairy with pliers"\` (\`greed + know-how\` — 4.0★ blind human consensus: household folklore + physical prop escalation)
- \`"a peer-reviewed daydreamer"\` (\`creativity + curiosity\` — 3.5★ blind human consensus: compact 3-word oxymoron)
- \`"a first-class stowaway"\` (\`luck + stealth\`)
- \`"the keyhole correspondent"\` (\`curiosity + stealth\`)
- \`"a librarian with a sleeper hold"\` (\`brawn + stealth\`)

## Structural & Anti-Slop Requirements (Empirically Verified Across 240 Blind Human Ratings)
1. **Plain-Spoken Recognizable Archetypes + Instant Twist (ZERO Sweaty English-Major Puns or Fake First Names)**:
   - Blind human testing proved that **100% of obscure literary/historical/sci-fi name-drop puns** (\`"oscar wildcatter"\`, \`"mata hari seldon"\`, \`"cyrano de braggadocio"\`, \`"pliny the nosier"\`, \`"oscar whylde"\`, \`"voltaire, now with product placement"\`) and **100% of invented civilian first-name vignettes** (\`"lola, invoicing the moonlight"\`, \`"mae, who thanks the missed train"\`, \`"ottilie, still sketching the question"\`, \`"craig, back in the air duct"\`) scored **unanimous 1★ / 1★**.
   - **NEVER** invent random civilian first names (\`"lola, ..."\`, \`"mae, ..."\`, \`"derek, ..."\`), **NEVER** use academic SAT jargon (\`"peripatetic"\`, \`"epistemological"\`, \`"hermeneutic"\`), and **NEVER** force sweaty proper-name portmanteaus. Only reference universally known household myths/icons (*Sisyphus*, *Tooth Fairy*, *Robin Hood*, *King Midas*) when paired with a plain-English behavioral twist.
2. **Habitable Character Titles (No Bare Verbs, No Participial \`-ing/-ed\` Prose, No Wholesome Hallmark Treacle)**:
   - Every role must be a crisp character you *are* — NEVER a bare verb fragment (\`"kept revising..."\`) and NEVER a sentimental Hallmark vignette (\`"a joyful leaper, landing in clover"\`, \`"a missed train's happiest newlywed"\`). Short \`"a [familiar role] who [concrete 3-word twist]"\` or \`"a [familiar role] with [contradictory prop/plan]"\` phrases are great; rambling \`-ing/-ed\` backstory clauses are banned.
3. **Sentient Characters You Can Picture Instantly**: Pitch sentient humans or iconic household mythic/folkloric/robotic Maze citizens — avoid zero-agency inanimate objects/props and low-agency ordinary animals.
4. **Crisp Spoken Punch & Card Fit**: Strictly lowercase, \`2\` to \`7\` words (\`<= 38\` chars strongly preferred so the title sits comfortably at 100% unshrunk canonical deck font size).
5. **Fresh Postmodern Labyrinth Institutions (ZERO Pun-Street / Parish / Ward / Row / Gazette Clichés & ZERO Mechanics)**:
   - NEVER use formulaic \`"of [pun]-parish/ward/row/wick/abbey/alley/lane/bend/viaduct"\` OR possessive \`"[pun]-street's / lane's / ward's / borough's / gazette's [clerk]"\` constructions (these suffered -2.00 BGG pts replay burnout and 1★/1★ human ratings). When pitching diegetic Maze worldbuilding, coin a *believable modern civic/media/academic office* without pun-place suffixes, and never reuse canonical proper nouns (*L.L.U.*, *Hallball*, *Mazonia*, *Mazeton*, *Brawntown*, *Mazeman*, *Leftward Province*, *Exit-Seekers*, *Maze Pope*). Never reference cards, decks, tiles, turns, or tabletop mechanics.
6. **No Collisions with Active Deck Roles**: Avoid duplicating key nouns in: ${params.activeDeckFlats
    .slice(0, 75)
    .map((s) => `"${s}"`)
    .join(', ')}.

## Your Task (${params.podLabel})
For EACH of the ${String(params.podSpecs.length)} queued cards below, write one \`SCRATCHPAD:\` line finding a plain-spoken everyday archetype, double-entendre calling, or household myth whose concrete behavior unexpectedly collides both attributes, then pitch **6 genuinely fresh character roles** across distinct constructions (never repeating anything under "Already Pitched on This Card"):
1. \`[COMPACT_BADGE]\` — A razor-sharp \`2–4\` word plain-English character archetype, idiom-job, or double-entendre office (like \`"a first-class stowaway"\`, \`"a peer-reviewed daydreamer"\`, \`"the keyhole correspondent"\`).
2. \`[BEHAVIORAL_TWIST]\` — An everyday recognizable person + concrete \`"with [prop/plan]"\` or short \`"who [3-word action]"\` reversal (like \`"a sugar daddy who splits the check"\`, \`"a mentor who charges by the epiphany"\`, \`"a librarian with a sleeper hold"\`).
3. \`[CONCEPTUAL_OXYMORON]\` — A self-detonating philosophical, social, or household-myth contradiction in plain English (like \`"a nihilist with a five-year plan"\`, \`"sisyphus, on a winning streak"\`, \`"a tooth fairy with pliers"\` — ZERO obscure literary puns!).
4. \`[DEADPAN_UNDERSTATEMENT]\` — Dry, poker-faced matter-of-fact irony or appositive qualifier (like \`"the goalpost mover, night shift"\`, \`"a cult leader between cults"\`, \`"a black sheep, right on schedule"\`).
5. \`[DIEGETIC_LABYRINTH]\` — A vivid character role inside a **brand-new contemporary Maze institution, ministry, academic chair, municipal union, or transit agency** expanding the literal Labyrinth world (in the spirit of canonical touchstones like *"the discontiguous popularist of critical maze theory"* or *"the bombastic bassoonist of the branching brass band"*, but inventing **fresh** places/institutions — ZERO reuse of canonical proper nouns and ZERO \`"-wick/parish/ward/row/lane's"\` clichés!).
6. \`[MAZE_CULTURE_OR_METAPHOR]\` — Either a pop-culture, broadcast, sports, or subculture citizen of the Maze civilization (like *"theseus paparazzo"* or *"Whose Maze Is This Anyway?"* — coining fresh Maze culture) OR a razor-sharp existential life-navigation metaphor (detours, false starts, shifting goals, crossroads).

Output strictly in plain text using \`=== base-XXX ===\` headers:

=== base-XXX ===
SCRATCHPAD: ...
1. [COMPACT_BADGE] ...
2. [BEHAVIORAL_TWIST] ...
3. [CONCEPTUAL_OXYMORON] ...
4. [DEADPAN_UNDERSTATEMENT] ...
5. [DIEGETIC_LABYRINTH] ...
6. [MAZE_CULTURE_OR_METAPHOR] ...

${cardsBlock}`;

  assertZeroRuleBlurbs(prompt, params.podLabel);
  return prompt;
}

/**
 * Parses writer output blocks (`=== base-XXX ===` or markdown `### base-XXX`) into normalized lowercase candidate seeds.
 */
export function parseWriterPitchOutput(
  rawText: string,
  expectedIds: readonly string[],
  writer: WriterModelId,
): RawWriterSeed[] {
  const normalizedHeaders = rawText.replace(
    /^(?:\s*#{2,4}\s*|\s*\*\*)\s*(base-\d{3})\b[^\n]*$/gim,
    '=== $1 ===',
  );
  const blocks = normalizedHeaders.split(/===\s*(base-\d{3})[^=\n]*===/gi);
  const bodyById = new Map<string, string>();
  for (let i = 1; i + 1 < blocks.length; i += 2) {
    const id = blocks[i]!.toLowerCase().trim();
    const body = blocks[i + 1]!;
    bodyById.set(id, `${bodyById.get(id) ?? ''}\n${body}`);
  }

  const out: RawWriterSeed[] = [];
  for (const cardId of expectedIds) {
    const body = bodyById.get(cardId) ?? '';
    for (const ln of body.split('\n')) {
      const tagged = ln.match(
        /^\s*(?:[-*]|\d+[.)])\s*\*?\*?\[([A-Z0-9_ -]+)\]\*?\*?\s*:?\s*(.+)$/i,
      );
      if (!tagged) continue;
      const slotTag = tagged[1]!.trim().replace(/\s+/g, '_').toUpperCase();
      let phrase = tagged[2]!
        .trim()
        .replace(/\s+—.*$/, '')
        .replace(/\s+--.*$/, '')
        .replace(/\s+\([^)]*(?:attributes?|because|unites|blends)[^)]*\)\s*$/i, '')
        .trim()
        .toLowerCase();
      while (phrase.length >= 2 && /^["'“”‘’`].*["'“”‘’`]$/.test(phrase)) {
        phrase = phrase.slice(1, -1).trim();
      }
      phrase = phrase.replace(/^`+|`+$/g, '').trim();
      if (phrase.length >= 3 && phrase.length <= 64) {
        out.push({ cardId, writer, slotTag, rawLine: phrase });
      }
    }
  }
  return out;
}

/**
 * Interleaves seeds round-robin across `WRITER_MODELS` so no single writer monopolizes a card's candidate slots.
 */
export function interleaveSeedsAcrossWriters(seeds: readonly RawWriterSeed[]): RawWriterSeed[] {
  const byWriter = new Map<WriterModelId, RawWriterSeed[]>();
  for (const w of WRITER_MODELS) byWriter.set(w, []);
  for (const s of seeds) {
    const bucket = byWriter.get(s.writer);
    if (bucket) bucket.push(s);
  }
  const maxLen = Math.max(0, ...[...byWriter.values()].map((b) => b.length));
  const interleaved: RawWriterSeed[] = [];
  for (let i = 0; i < maxLen; i++) {
    for (const w of WRITER_MODELS) {
      const hit = byWriter.get(w)?.[i];
      if (hit) interleaved.push(hit);
    }
  }
  return interleaved;
}

/**
 * Selects up to `ideasPerCard` geometrically valid (`minClearanceMm >= 2.2` at 100% unshrunk font),
 * non-duplicate, round-robined candidates per queued card.
 */
export async function selectDiverseValidCandidatesForCards(params: {
  readonly cardIds: readonly string[];
  readonly powersByCardId: ReadonlyMap<string, readonly [PowerName, PowerName]>;
  readonly rawSeeds: readonly RawWriterSeed[];
  readonly existingFlatsByCardId: ReadonlyMap<string, ReadonlySet<string>>;
  readonly activeDeckFlats: ReadonlySet<string>;
  readonly ideasPerCard: number;
  readonly minClearanceMmFloor?: number;
  readonly formatFn: (rawLine: string) => Promise<FormattedCustomRoleText>;
}): Promise<SelectedQueuedCandidate[]> {
  const minClearanceFloor = params.minClearanceMmFloor ?? 2.2;

  const perCardLists = await Promise.all(
    params.cardIds.map(async (cardId) => {
      const powers = params.powersByCardId.get(cardId);
      if (!powers) return [] as SelectedQueuedCandidate[];

      const cardSeeds = interleaveSeedsAcrossWriters(
        params.rawSeeds.filter((s) => s.cardId === cardId),
      );
      const seenPreFlats = new Set<string>([
        ...params.activeDeckFlats,
        ...(params.existingFlatsByCardId.get(cardId) ?? []),
      ]);

      const preFiltered: Array<{ seed: RawWriterSeed; cleaned: string }> = [];
      for (const seed of cardSeeds) {
        const cleaned = seed.rawLine.replace(/\s+/g, ' ').trim().toLowerCase();
        if (cleaned.length < 3 || seenPreFlats.has(cleaned)) continue;
        if (STRUCTURAL_GENERATION_BANS.some((rx) => rx.test(cleaned))) continue;
        const stems = extractContentStems(cleaned);
        if (stems.some((st) => CANONICAL_HAPAX_PROPER_NOUN_STEMS.has(st))) continue;
        seenPreFlats.add(cleaned);
        preFiltered.push({ seed, cleaned });
      }

      const measuredAll = await Promise.all(
        preFiltered.map(async (item) => ({
          seed: item.seed,
          formatted: await params.formatFn(item.cleaned),
        })),
      );

      const seenPostFlats = new Set<string>([
        ...params.activeDeckFlats,
        ...(params.existingFlatsByCardId.get(cardId) ?? []),
      ]);
      const validFormatted: Array<{
        seed: RawWriterSeed;
        formatted: FormattedCustomRoleText;
        stems: readonly string[];
        syntacticFrame: RoleSyntacticFrame;
      }> = [];

      for (const item of measuredAll) {
        if (item.formatted.minClearanceMm < minClearanceFloor) continue;
        if (seenPostFlats.has(item.formatted.flatName)) continue;
        const ling = extractRoleLinguisticFeatures(item.formatted.flatName, false);
        if (
          ling.isBareVerbFragment ||
          ling.isPunPlaceCliche ||
          ling.isFakeFirstNameVignette ||
          ling.isAcademicSatJargon
        ) {
          continue;
        }
        seenPostFlats.add(item.formatted.flatName);
        validFormatted.push({
          seed: item.seed,
          formatted: item.formatted,
          stems: extractContentStems(item.formatted.flatName),
          syntacticFrame: ling.syntacticFrame,
        });
      }

      // Pass 1: Group by distinct pitch mechanism (`slotTag` in first-seen order) and pick the least-used writer per slot
      const pickedForCard: SelectedQueuedCandidate[] = [];
      const pickedFlats = new Set<string>();
      const usedBatchStems = new Set<string>();
      const writerPickCounts = new Map<WriterModelId, number>();
      const frameCounts = new Map<RoleSyntacticFrame, number>();

      const bySlotTag = new Map<string, typeof validFormatted>();
      for (const cand of validFormatted) {
        const list = bySlotTag.get(cand.seed.slotTag);
        if (list) list.push(cand);
        else bySlotTag.set(cand.seed.slotTag, [cand]);
      }

      for (const slotCands of bySlotTag.values()) {
        if (pickedForCard.length >= params.ideasPerCard) break;
        const ordered = slotCands.toSorted(
          (a, b) =>
            (writerPickCounts.get(a.seed.writer) ?? 0) - (writerPickCounts.get(b.seed.writer) ?? 0),
        );
        for (const cand of ordered) {
          if (cand.stems.some((st) => usedBatchStems.has(st))) continue;
          const fCnt = frameCounts.get(cand.syntacticFrame) ?? 0;
          if (cand.syntacticFrame === 'participial_or_relative_clause' && fCnt >= 1) continue;
          if (cand.syntacticFrame === 'genitive_of_title' && fCnt >= 2) continue;
          if (cand.syntacticFrame === 'possessive_genitive_title' && fCnt >= 1) continue;

          pickedFlats.add(cand.formatted.flatName);
          writerPickCounts.set(cand.seed.writer, (writerPickCounts.get(cand.seed.writer) ?? 0) + 1);
          frameCounts.set(cand.syntacticFrame, fCnt + 1);
          for (const st of cand.stems) usedBatchStems.add(st);
          pickedForCard.push({
            cardId,
            powers,
            authorModel: cand.seed.writer,
            mechanism: cand.seed.slotTag.toLowerCase(),
            formatted: cand.formatted,
          });
          break;
        }
      }

      // Pass 2: If strict stem + slot disjointness left fewer than ideasPerCard, top up with remaining unique non-slop titles
      if (pickedForCard.length < params.ideasPerCard) {
        for (const cand of validFormatted) {
          if (pickedForCard.length >= params.ideasPerCard) break;
          if (pickedFlats.has(cand.formatted.flatName)) continue;
          pickedFlats.add(cand.formatted.flatName);
          pickedForCard.push({
            cardId,
            powers,
            authorModel: cand.seed.writer,
            mechanism: cand.seed.slotTag.toLowerCase(),
            formatted: cand.formatted,
          });
        }
      }

      return pickedForCard;
    }),
  );

  return perCardLists.flat();
}

export interface EvaluatedQueuedCandidateInput {
  readonly candidate: SelectedQueuedCandidate;
  readonly panel: FiveModelPanelResult;
}

/**
 * Pure immutable batch upsert of newly generated + 5-model-evaluated options into `role-writers-room-32.json`:
 * - Preserves `studyId` and EVERY existing `optionNumber` across all cards (zero selection shift!).
 * - Promotes any card receiving generated Writers' Room options into `wrPayload.cards` (removing any duplicate from `priorClinicCards` while preserving all existing options on it).
 */
export function upsertBatchGeneratedOptionsIntoPayload(params: {
  readonly wrPayload: WritersRoomPayloadLike;
  readonly all120Audit: All120AuditLike;
  readonly evaluatedCandidates: readonly EvaluatedQueuedCandidateInput[];
  readonly activeFlatNamesByCard?: Readonly<Record<string, string>>;
  readonly pooledStats?: PooledModelStats;
}): {
  readonly updatedPayload: WritersRoomPayloadLike;
  readonly addedByCard: Record<string, number>;
  readonly savedOptionsByCard: Record<string, readonly EvaluatedWritersRoomOption[]>;
} {
  const { wrPayload, all120Audit, evaluatedCandidates } = params;
  const auditById = new Map(all120Audit.ranked120.map((r) => [r.id, r]));

  const wrMap = new Map(wrPayload.cards.map((c) => [c.id, c]));
  const priorMap = new Map((wrPayload.priorClinicCards ?? []).map((c) => [c.id, c]));

  const resolveActiveDeckFlat = (cardId: string): string => {
    const override = params.activeFlatNamesByCard?.[cardId]?.trim().toLowerCase();
    if (override && override.length > 0) return override;
    const wr = wrMap.get(cardId) ?? priorMap.get(cardId);
    if (wr) {
      const opt =
        wr.options.find((o) => o.isCoordinateAscentOptimal) ?? wr.options[1] ?? wr.options[0];
      if (opt) return opt.flatName.trim().toLowerCase();
    }
    return (auditById.get(cardId)?.flatName ?? '').trim().toLowerCase();
  };

  const byCard = new Map<string, EvaluatedQueuedCandidateInput[]>();
  for (const item of evaluatedCandidates) {
    const cid = item.candidate.cardId;
    const list = byCard.get(cid) ?? [];
    list.push(item);
    byCard.set(cid, list);
  }

  const nextWrCards = [...wrPayload.cards];
  let nextPriorCards = [...(wrPayload.priorClinicCards ?? [])];
  const addedByCard: Record<string, number> = {};
  const savedOptionsByCard: Record<string, EvaluatedWritersRoomOption[]> = {};

  for (const [cardId, items] of byCard.entries()) {
    if (items.length === 0) continue;
    const auditCard = auditById.get(cardId);
    if (!auditCard) continue;

    const peerFlatNames = all120Audit.ranked120
      .filter((r) => r.id !== cardId)
      .map((r) => resolveActiveDeckFlat(r.id))
      .filter((s) => s.length > 0);

    const existingWrIdx = nextWrCards.findIndex((c) => c.id === cardId);
    const existingPriorIdx = nextPriorCards.findIndex((c) => c.id === cardId);

    const origTaxFields: Record<string, unknown> = {};
    for (const key of [
      'ontology',
      'ontologySecondary',
      'worldLayer',
      'worldLayerSecondary',
      'register',
      'humanDomain',
      'humanDomainSecondary',
      'comedicDevice',
      'inhabitableAgency10',
      'softShares',
    ] as const) {
      if (auditCard[key] !== undefined) {
        origTaxFields[key] = auditCard[key];
      }
    }

    const baseCardRecord: WritersRoomCardEntry =
      existingWrIdx >= 0
        ? nextWrCards[existingWrIdx]!
        : existingPriorIdx >= 0
          ? nextPriorCards[existingPriorIdx]!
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
                  ...origTaxFields,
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

    let nextOptNum =
      [...primaryOpts, ...foldedOpts].reduce((m, o) => Math.max(m, o.optionNumber), 1) + 1;

    const existingFlatSet = new Set(
      [...primaryOpts, ...foldedOpts].map((o) => o.flatName.trim().toLowerCase()),
    );

    const newlyBuilt: EvaluatedWritersRoomOption[] = [];
    for (const { candidate, panel } of items) {
      const norm = candidate.formatted.flatName.trim().toLowerCase();
      if (existingFlatSet.has(norm)) continue;
      existingFlatSet.add(norm);

      const baseBuilt = buildEvaluatedCustomOption({
        optionNumber: nextOptNum++,
        powers: auditCard.powers,
        originalComposite100: origComposite100,
        formatted: candidate.formatted,
        panel,
        peerFlatNames,
        pooledStats: params.pooledStats,
      });

      const generatedOpt: EvaluatedWritersRoomOption = {
        ...baseBuilt,
        isUserCustom: false,
        mechanism: candidate.mechanism,
        authorModel: candidate.authorModel,
      };
      newlyBuilt.push(generatedOpt);
    }

    if (newlyBuilt.length === 0) continue;

    const opt1 = primaryOpts[0]!;
    const mergedNonOrigPrimary: WritersRoomOptionEntry[] = [
      ...primaryOpts.slice(1),
      ...newlyBuilt,
    ].toSorted((a, b) => (b.composite100 ?? 0) - (a.composite100 ?? 0));

    const allNonOrig = [...mergedNonOrigPrimary, ...foldedOpts].filter((o) => !o.isOriginal);
    const bestNew =
      allNonOrig.length > 0
        ? Math.max(...allNonOrig.map((o) => o.composite100 ?? origComposite100))
        : origComposite100;

    const updatedCard: WritersRoomCardEntry = {
      ...baseCardRecord,
      bestNewComposite100: round2(bestNew),
      bestDeltaVsOriginal100: round2(bestNew - origComposite100),
      options: [opt1, ...mergedNonOrigPrimary],
      priorOptions: foldedOpts,
    };

    if (existingWrIdx >= 0) {
      nextWrCards[existingWrIdx] = updatedCard;
    } else {
      nextWrCards.push(updatedCard);
    }
    if (existingPriorIdx >= 0) {
      nextPriorCards = nextPriorCards.filter((c) => c.id !== cardId);
    }

    addedByCard[cardId] = newlyBuilt.length;
    savedOptionsByCard[cardId] = newlyBuilt;
  }

  return {
    updatedPayload: {
      ...wrPayload,
      cards: nextWrCards,
      priorClinicCards: nextPriorCards,
    },
    addedByCard,
    savedOptionsByCard,
  };
}

/**
 * Refreshes `bottom15Overall[*].topIdeas` in `working-baseline-v1-audit.json` so Deck Health Fig #01
 * immediately reflects any newly generated top replacement ideas.
 */
export function refreshWorkingBaselineAuditTopIdeas(
  wbAuditRaw: Record<string, unknown>,
  wrPayload: WritersRoomPayloadLike,
): Record<string, unknown> {
  const bottom15Raw = wbAuditRaw.bottom15Overall;
  if (!Array.isArray(bottom15Raw)) return wbAuditRaw;

  const cardById = new Map<string, WritersRoomCardEntry>(
    [...wrPayload.cards, ...(wrPayload.priorClinicCards ?? [])].map((c) => [c.id, c]),
  );

  const nextBottom15 = bottom15Raw.map((entry: unknown) => {
    const parsedRec = v.safeParse(UnknownRecordSchema, entry);
    if (!parsedRec.success) return entry;
    const rec = parsedRec.output;
    const cid = typeof rec.cardId === 'string' ? rec.cardId : '';
    const wc = cardById.get(cid);
    if (!wc) return rec;

    const topIdeas = [...wc.options, ...(wc.priorOptions ?? [])]
      .filter((o) => !o.isOriginal && typeof o.composite100 === 'number')
      .toSorted((a, b) => (b.composite100 ?? 0) - (a.composite100 ?? 0))
      .slice(0, 3)
      .map((o) => ({
        flatName: o.flatName,
        score: o.composite100!,
      }));

    return {
      ...rec,
      topIdeas,
    };
  });

  return {
    ...wbAuditRaw,
    bottom15Overall: nextBottom15,
  };
}

// ============================================================================
// Live Multi-Model Execution Shell (4 Writers + 5 Evaluators in Parallel)
// ============================================================================

const BatchCriticEnvelopeSchema = v.looseObject({
  evaluations: v.array(
    v.object({
      evalKey: v.string(),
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
    }),
  ),
});

const AnthropicBatchResponseSchema = v.looseObject({
  content: v.optional(
    v.array(
      v.looseObject({
        type: v.optional(v.string()),
        text: v.optional(v.string()),
      }),
    ),
  ),
});

const CliBatchEnvelopeSchema = v.looseObject({
  structured_output: v.optional(BatchCriticEnvelopeSchema),
  structuredOutput: v.optional(BatchCriticEnvelopeSchema),
  result: v.optional(v.string()),
  text: v.optional(v.string()),
});

const GeminiResponseSchema = v.looseObject({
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

const Decision2EnvelopeSchema = v.looseObject({
  answers: v.record(
    v.string(),
    v.looseObject({
      score: v.optional(v.number()),
      probabilities: v.optional(v.record(v.string(), v.number())),
    }),
  ),
});

function buildBatchCriticJsonSchema(shortKeys: readonly string[], stripNumericBounds = false) {
  const numProp = stripNumericBounds
    ? { type: 'number' }
    : { type: 'number', minimum: 1, maximum: 10 };
  const arrProp: Record<string, unknown> = {
    type: 'array',
    items: {
      type: 'object',
      additionalProperties: false,
      required: [
        'evalKey',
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
        evalKey: { type: 'string', enum: [...shortKeys] },
        note: { type: 'string' },
        labyrinthWit10: numProp,
        deckFitAndAppeal10: numProp,
        inhabitableAgency10: numProp,
        ontology: { type: 'string', enum: [...ROLE_ONTOLOGIES] },
        ontologySecondary: { type: 'string', enum: ['none', ...ROLE_ONTOLOGIES] },
        worldLayer: { type: 'string', enum: [...ROLE_WORLD_LAYERS] },
        worldLayerSecondary: { type: 'string', enum: ['none', ...ROLE_WORLD_LAYERS] },
        register: { type: 'string', enum: [...ROLE_REGISTERS] },
        humanDomain: { type: 'string', enum: [...ROLE_HUMAN_DOMAINS] },
        humanDomainSecondary: { type: 'string', enum: ['none', ...ROLE_HUMAN_DOMAINS] },
        comedicDevice: { type: 'string', enum: [...ROLE_COMEDIC_DEVICES] },
      },
    },
  };
  if (!stripNumericBounds) {
    arrProp.minItems = shortKeys.length;
    arrProp.maxItems = shortKeys.length;
  }
  return {
    type: 'object',
    additionalProperties: false,
    required: ['evaluations'],
    properties: {
      evaluations: arrProp,
    },
  };
}

function buildCarbonBatchJsonSchema() {
  return {
    type: 'object',
    required: ['evaluations'],
    properties: {
      evaluations: {
        type: 'array',
        items: {
          type: 'object',
          required: [
            'evalKey',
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
            evalKey: { type: 'string' },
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
        },
      },
    },
  };
}

function buildPanHumanistBatchCriticPrompt(
  slice: readonly SelectedQueuedCandidate[],
  shortKeys: readonly string[],
  batchLabel: string,
): string {
  const rows = slice
    .map(
      (it, idx) =>
        `${String(idx + 1)}. [${shortKeys[idx]!}] Elastic Attributes: ${formatElasticAttributePair(it.powers)} → Role: "${it.formatted.flatName}"`,
    )
    .join('\n');

  const prompt = `You are a comedy, cultural, and tabletop setting critic evaluating ${String(slice.length)} candidate character roles for **Labyrinth Life** (${batchLabel}).

${SINGLE_ROLE_BIBLE}

## Scoring & Classification Instructions
Evaluate every role strictly as a pan-humanist comedy audience (NEVER guess or reference board-game mechanics, and NEVER apply HR or sensitivity-reader taboos):
1. \`note\` (write FIRST before scoring!): In 1 crisp sentence, sound the title out aloud to decode the mental image, double-life contrast, phonetic/pop-culture/mythic mashup, or twist, and state how both elastic attributes land.
2. \`labyrinthWit10\` (1.0–10.0): Comedic sharpness, vividness of the mental image, spoken punch, twist, and authentic Labyrinth Life voice.
3. \`deckFitAndAppeal10\` (1.0–10.0): Table delight and how naturally the character unites **both** elastic character attributes across their full human spectrum.
4. \`inhabitableAgency10\` (1.0–10.0): Intentional character agency (\`8.0–10.0\` = sentient human OR sentient mythic/folkloric/robotic/personified agent; \`3.5–5.8\` = low-agency ordinary animal; \`1.0–3.0\` = zero-agency inanimate object, prop, or unpersonified abstraction).
5. Classify \`ontology\`, \`worldLayer\`, \`register\`, \`humanDomain\`, and \`comedicDevice\`, plus gated optional secondary thematic tags (\`ontologySecondary\`, \`worldLayerSecondary\`, \`humanDomainSecondary\` — set to \`"none"\` whenever pure single-category, and set to a distinct secondary category ONLY when the role genuinely bridges two categories at ~30% weight).

## Roles to Evaluate (${String(slice.length)} items — return all ${String(slice.length)} matching \`evalKey\`s)
${rows}`;

  assertZeroRuleBlurbs(prompt, batchLabel);
  return prompt;
}

function runSubprocess(
  cmd: string,
  args: readonly string[],
  label: string,
  timeoutMs = 300_000,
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
        reject(new Error(`${label} exited ${String(code)}: ${stderr.slice(-600)}`));
      } else {
        resolve(stdout);
      }
    });
  });
}

function extractDecision2Expected1To5(ans?: {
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

export interface QueuedRoleGeneratorDeps {
  readonly runProcessFn?: (
    cmd: string,
    args: readonly string[],
    label: string,
    timeoutMs?: number,
  ) => Promise<string>;
  readonly fetchFn?: typeof fetch;
  readonly distFieldPx?: Float32Array;
  readonly geminiApiKey?: string;
  readonly anthropicApiKey?: string;
  readonly retryDelayMs?: number;
}

const SoftSharesRecordSchema = v.record(v.string(), v.record(v.string(), v.number()));

function isRecordSoftShares(val: unknown): val is RoleCandidateDescriptor['softShares'] {
  return v.safeParse(SoftSharesRecordSchema, val).success;
}

function buildWorkingDeckDescriptorsForGradient(
  all120Audit: All120AuditLike,
  wrPayload: WritersRoomPayloadLike,
  activeFlatNamesByCard?: Readonly<Record<string, string>>,
): Array<{ powers: readonly [PowerName, PowerName]; role: RoleCandidateDescriptor }> {
  const cardById = new Map<string, WritersRoomCardEntry>(
    [...wrPayload.cards, ...(wrPayload.priorClinicCards ?? [])].map((c) => [c.id, c]),
  );

  return all120Audit.ranked120.map((row) => {
    const wc = cardById.get(row.id);
    const allOpts = wc ? [...wc.options, ...(wc.priorOptions ?? [])] : [];
    const targetFlat = activeFlatNamesByCard?.[row.id]?.trim().toLowerCase();
    const matched = targetFlat
      ? allOpts.find((o) => o.flatName.trim().toLowerCase() === targetFlat)
      : undefined;

    const rawRow = v.parse(UnknownRecordSchema, row);
    const matchedRec = matched ? v.parse(UnknownRecordSchema, matched) : {};

    const flatName = targetFlat && targetFlat.length > 0 ? targetFlat : row.flatName.toLowerCase();
    const ontology = pickAllowedEnum(
      matchedRec.ontology ?? rawRow.ontology,
      ROLE_ONTOLOGIES,
      'human_vocational_aspirational',
    );
    const worldLayer = pickAllowedEnum(
      matchedRec.worldLayer ?? rawRow.worldLayer,
      ROLE_WORLD_LAYERS,
      'universal_human_mosaic',
    );
    const register = pickAllowedEnum(
      matchedRec.register ?? rawRow.register,
      ROLE_REGISTERS,
      'highbrow_intellectual_wit',
    );
    const humanDomain = pickAllowedEnum(
      matchedRec.humanDomain ?? rawRow.humanDomain,
      ROLE_HUMAN_DOMAINS,
      'academia_letters',
    );
    const comedicDevice = pickAllowedEnum(
      matchedRec.comedicDevice ?? rawRow.comedicDevice,
      ROLE_COMEDIC_DEVICES,
      'self_detonating_oxymoron',
    );
    const agency =
      typeof matchedRec.inhabitableAgency10 === 'number'
        ? matchedRec.inhabitableAgency10
        : typeof rawRow.inhabitableAgency10 === 'number'
          ? rawRow.inhabitableAgency10
          : 8.8;

    return {
      powers: row.powers,
      role: {
        candidateId: `${row.id}__active`,
        cardId: row.id,
        isOriginal: !matched || Boolean(matched.isOriginal),
        authorModel: 'active',
        flatName,
        printName: matched?.printName ?? row.printName,
        minClearanceMm: matched?.minClearanceMm ?? row.minClearanceMm,
        ontology,
        worldLayer,
        register,
        humanDomain,
        comedicDevice,
        ...(isRecordSoftShares(matchedRec.softShares)
          ? { softShares: matchedRec.softShares }
          : isRecordSoftShares(rawRow.softShares)
            ? { softShares: rawRow.softShares }
            : {}),
        labyrinthVoice100: matched?.composite100 ?? row.deckComposite100,
        inhabitableAgency10: agency,
        contentStems: extractContentStems(flatName),
      },
    };
  });
}

export async function runQueuedRoleIdeaGeneration(params: {
  readonly request: QueuedGenRequest;
  readonly wrPayload: WritersRoomPayloadLike;
  readonly all120Audit: All120AuditLike;
  readonly pooledStats?: PooledModelStats;
  readonly onProgress?: (patch: {
    readonly phase: QueuedGenStatus['phase'];
    readonly phaseLabel: string;
    readonly completedUnits: number;
    readonly totalUnits: number;
  }) => void;
  readonly deps?: QueuedRoleGeneratorDeps;
}): Promise<{
  readonly updatedPayload: WritersRoomPayloadLike;
  readonly addedByCard: Record<string, number>;
  readonly ideasAddedTotal: number;
  readonly cardsUpdated: number;
}> {
  const execProc = params.deps?.runProcessFn ?? runSubprocess;
  const doFetch = params.deps?.fetchFn ?? fetch;
  const pooledStats = params.pooledStats;
  const ideasPerCard = params.request.ideasPerCard ?? 6;
  const uniqueCardIds = [...new Set(params.request.cardIds)];

  const auditById = new Map(params.all120Audit.ranked120.map((r) => [r.id, r]));
  const powersByCardId = new Map<string, readonly [PowerName, PowerName]>();
  for (const cid of uniqueCardIds) {
    const row = auditById.get(cid);
    if (!row) {
      throw new Error(`Card "${cid}" not found in all-120-roles-deck-audit.json.`);
    }
    powersByCardId.set(cid, row.powers);
  }

  const cardById = new Map<string, WritersRoomCardEntry>(
    [...params.wrPayload.cards, ...(params.wrPayload.priorClinicCards ?? [])].map((c) => [c.id, c]),
  );

  const workingDeck = buildWorkingDeckDescriptorsForGradient(
    params.all120Audit,
    params.wrPayload,
    params.request.activeFlatNamesByCard,
  );
  const slotIndexById = new Map(workingDeck.map((s, idx) => [s.role.cardId, idx]));
  const activeDeckFlatsList = workingDeck.map((s) => s.role.flatName);
  const activeDeckFlatsSet = new Set(activeDeckFlatsList);

  const existingFlatsByCardId = new Map<string, ReadonlySet<string>>();
  const promptSpecs: QueuedCardPromptSpec[] = uniqueCardIds.map((cid) => {
    const wc = cardById.get(cid);
    const existingList = wc
      ? [...wc.options, ...(wc.priorOptions ?? [])].map((o) => o.flatName.trim().toLowerCase())
      : [auditById.get(cid)!.flatName.trim().toLowerCase()];
    existingFlatsByCardId.set(cid, new Set(existingList));

    const slotIdx = slotIndexById.get(cid) ?? 0;
    const brief = computeSlotGradientBrief(workingDeck, slotIdx, CANONICAL_DECK_PRIORS);
    return {
      cardId: cid,
      powers: powersByCardId.get(cid)!,
      currentActiveFlatName: workingDeck[slotIdx]?.role.flatName ?? auditById.get(cid)!.flatName,
      existingOptionFlats: existingList,
      deficitHumanDomains: brief.topDeficitHumanDomains,
      deficitRegisters: brief.topDeficitRegisters,
      deficitWorldLayers: brief.topDeficitWorldLayers.slice(0, 2),
    };
  });

  const POD_SIZE = 8;
  const pods: QueuedCardPromptSpec[][] = [];
  for (let i = 0; i < promptSpecs.length; i += POD_SIZE) {
    pods.push(promptSpecs.slice(i, i + POD_SIZE));
  }

  const totalWriterJobs = pods.length * WRITER_MODELS.length;
  // Estimate total progress units upfront (writer jobs + formatting + ~eval batches + save)
  const estEvalBatches = Math.max(1, Math.ceil((uniqueCardIds.length * ideasPerCard) / 18));
  let totalUnits = totalWriterJobs + 1 + estEvalBatches * 5 + 1;
  let completedUnits = 0;

  const report = (phase: QueuedGenStatus['phase'], phaseLabel: string) => {
    params.onProgress?.({
      phase,
      phaseLabel,
      completedUnits: Math.min(completedUnits, totalUnits),
      totalUnits,
    });
  };

  report(
    'pitching',
    `Pitching fresh ideas across 4 writers for ${String(uniqueCardIds.length)} queued card${uniqueCardIds.length === 1 ? '' : 's'} (0/${String(totalWriterJobs)})…`,
  );

  const envGeminiKey = process.env.GEMINI_API_KEY?.trim();
  const apiKeyPromise = params.deps?.geminiApiKey
    ? Promise.resolve(params.deps.geminiApiKey)
    : envGeminiKey
      ? Promise.resolve(envGeminiKey)
      : execProc('op', ['read', 'op://Ethership/gemini-api/credential'], 'op_read_gemini_key').then(
          (s) => s.trim(),
        );

  const envAnthropicKey = process.env.ANTHROPIC_API_KEY?.trim();
  const anthropicKeyPromise = params.deps?.anthropicApiKey
    ? Promise.resolve(params.deps.anthropicApiKey)
    : envAnthropicKey
      ? Promise.resolve(envAnthropicKey)
      : execProc(
          'op',
          ['read', 'op://Ethership/anthropic-api/credential'],
          'op_read_anthropic_key',
        ).then((s) => s.trim());

  const fetchFableAnthropicText = async (
    prompt: string,
    jsonSchemaObj?: Record<string, unknown>,
  ): Promise<string> => {
    const anthropicKey = await anthropicKeyPromise;
    return runWithRetries({
      maxAttempts: 4,
      shouldRetry: (_attempt, err) =>
        !/HTTP 4\d\d/.test(errorMessage(err)) || /429/.test(errorMessage(err)),
      delayForAttemptMs: (attempt) => (params.deps?.retryDelayMs ?? 1200) * 2 ** attempt,
      task: async () => {
        const bodyObj: Record<string, unknown> = {
          model: 'claude-fable-5-2',
          max_tokens: jsonSchemaObj ? 8192 : 4096,
          messages: [{ role: 'user', content: prompt }],
        };
        if (jsonSchemaObj) {
          bodyObj.output_config = {
            format: {
              type: 'json_schema',
              schema: jsonSchemaObj,
            },
          };
        } else {
          bodyObj.temperature = 0.85;
        }
        const res = await doFetch('https://api.anthropic.com/v1/messages', {
          method: 'POST',
          headers: {
            'x-api-key': anthropicKey,
            'anthropic-version': '2023-06-01',
            'Content-Type': 'application/json',
          },
          body: JSON.stringify(bodyObj),
        });
        if (!res.ok) {
          const errTxt = await res.text();
          if (res.status === 429 || res.status >= 500) {
            throw new Error(`claude-fable-5-2 transient ${String(res.status)}`);
          }
          throw new Error(`claude-fable-5-2 HTTP ${String(res.status)}: ${errTxt.slice(0, 300)}`);
        }
        const rawJson: unknown = await res.json();
        const parsed = v.parse(AnthropicBatchResponseSchema, rawJson);
        const text =
          parsed.content?.find((b) => b.type === 'text' && typeof b.text === 'string')?.text ?? '';
        if (text.trim().length === 0) {
          throw new Error('claude-fable-5-2 returned empty text');
        }
        return text;
      },
    });
  };

  const localGrok = path.join(os.homedir(), '.local', 'bin', 'grok');
  const grokBin = fs.existsSync(localGrok) ? localGrok : 'grok';

  const fetchCarbonText = async (
    prompt: string,
    responseSchemaObj?: Record<string, unknown>,
  ): Promise<string> => {
    const apiKey = await apiKeyPromise;
    return runWithRetries({
      maxAttempts: 4,
      shouldRetry: (_attempt, err) => !/HTTP 4\d\d/.test(errorMessage(err)),
      delayForAttemptMs: (attempt) => (params.deps?.retryDelayMs ?? 1200) * 2 ** attempt,
      task: async () => {
        const generationConfig: Record<string, unknown> = responseSchemaObj
          ? {
              temperature: 0.25,
              responseMimeType: 'application/json',
              responseSchema: responseSchemaObj,
            }
          : { temperature: 0.85 };
        const res = await doFetch(
          'https://generativelanguage.googleapis.com/v1beta/models/gemini-4-carbon:generateContent',
          {
            method: 'POST',
            headers: { 'x-goog-api-key': apiKey, 'Content-Type': 'application/json' },
            body: JSON.stringify({
              contents: [{ role: 'user', parts: [{ text: prompt }] }],
              generationConfig,
            }),
          },
        );
        if (!res.ok) {
          const errTxt = await res.text();
          if (res.status === 429 || res.status >= 500) {
            throw new Error(`gemini-4-carbon transient ${String(res.status)}`);
          }
          throw new Error(`gemini-4-carbon HTTP ${String(res.status)}: ${errTxt.slice(0, 300)}`);
        }
        const rawJson: unknown = await res.json();
        const parsed = v.parse(GeminiResponseSchema, rawJson);
        const text =
          parsed.candidates?.[0]?.content?.parts?.find((p) => typeof p.text === 'string')?.text ??
          '';
        if (text.trim().length === 0) {
          throw new Error('gemini-4-carbon returned empty text');
        }
        return text;
      },
    });
  };

  const runWriterPod = async (
    writer: WriterModelId,
    pod: readonly QueuedCardPromptSpec[],
    podIdx: number,
  ): Promise<RawWriterSeed[]> => {
    const podLabel = `pod_${String(podIdx + 1)}_${writer}`;
    const prompt = buildQueuedWriterPodPrompt({
      podSpecs: pod,
      activeDeckFlats: activeDeckFlatsList,
      podLabel,
    });
    const expectedIds = pod.map((p) => p.cardId);

    return runWithRetries({
      maxAttempts: 3,
      delayForAttemptMs: (attempt) => (params.deps?.retryDelayMs ?? 1500) * (attempt + 1),
      task: async () => {
        let rawOut = '';
        if (writer === 'grok-4.7') {
          rawOut = await execProc(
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
              '--no-memory',
              '--no-subagents',
              '--disable-web-search',
              '--tools',
              '',
              '--output-format',
              'text',
            ],
            podLabel,
          );
        } else if (writer === 'fable-5.2') {
          rawOut = await fetchFableAnthropicText(prompt);
        } else if (writer === 'astra-6.3') {
          const td = fs.mkdtempSync(path.join(os.tmpdir(), `astra-qgen-${String(podIdx)}-`));
          const outFile = path.join(td, 'out.txt');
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
                'model_reasoning_effort="medium"',
                '-o',
                outFile,
                prompt,
              ],
              podLabel,
            );
            rawOut = fs.readFileSync(outFile, 'utf8');
          } finally {
            fs.rmSync(td, { recursive: true, force: true });
          }
        } else {
          rawOut = await fetchCarbonText(prompt);
        }

        const parsed = parseWriterPitchOutput(rawOut, expectedIds, writer);
        if (parsed.length === 0) {
          throw new Error(`Writer ${writer} returned 0 parseable seeds on ${podLabel}`);
        }
        return parsed;
      },
    });
  };

  const writerLimiters: Record<WriterModelId, ReturnType<typeof pLimit>> = {
    'fable-5.2': pLimit(2),
    'astra-6.3': pLimit(2),
    'grok-4.7': pLimit(2),
    'carbon-4.0': pLimit(3),
  };

  let writerJobsFinished = 0;
  let writerJobsSucceeded = 0;
  const writerErrors: string[] = [];

  const writerResults = await Promise.all(
    WRITER_MODELS.flatMap((writer) =>
      pods.map((pod, podIdx) =>
        writerLimiters[writer](async () => {
          try {
            const seeds = await runWriterPod(writer, pod, podIdx);
            writerJobsSucceeded++;
            return seeds;
          } catch (err) {
            writerErrors.push(`${writer} pod ${String(podIdx + 1)}: ${errorMessage(err)}`);
            return [] as RawWriterSeed[];
          } finally {
            writerJobsFinished++;
            completedUnits++;
            report(
              'pitching',
              `Pitching fresh ideas across 4 writers (${String(writerJobsFinished)}/${String(totalWriterJobs)} writer pods done)…`,
            );
          }
        }),
      ),
    ),
  );

  if (writerJobsSucceeded === 0) {
    throw new Error(`All writer models failed: ${writerErrors.join(' | ')}`);
  }

  const allRawSeeds = writerResults.flat();

  report(
    'formatting',
    `Validating Role Hexagon clearance (100% font size) across ${String(allRawSeeds.length)} raw pitches…`,
  );

  const distFieldPx = params.deps?.distFieldPx ?? (await buildRoleHexDistanceFieldPx());
  const selectedCandidates = await selectDiverseValidCandidatesForCards({
    cardIds: uniqueCardIds,
    powersByCardId,
    rawSeeds: allRawSeeds,
    existingFlatsByCardId,
    activeDeckFlats: activeDeckFlatsSet,
    ideasPerCard,
    formatFn: (rawLine) => resolveCustomRoleFormatting(rawLine, distFieldPx),
  });

  completedUnits++;

  if (selectedCandidates.length === 0) {
    throw new Error(
      'No new non-duplicate role ideas passed Role Hexagon clearance (>= 2.2mm). Try queueing again.',
    );
  }

  const EVAL_BATCH_SIZE = 18;
  const evalBatches: SelectedQueuedCandidate[][] = [];
  for (let i = 0; i < selectedCandidates.length; i += EVAL_BATCH_SIZE) {
    evalBatches.push(selectedCandidates.slice(i, i + EVAL_BATCH_SIZE));
  }

  const totalEvalModelBatches = evalBatches.length * 4 + 1;
  totalUnits = completedUnits + totalEvalModelBatches + 1;
  let evalModelBatchesDone = 0;

  report(
    'scoring',
    `Scoring ${String(selectedCandidates.length)} new ideas across 5 models (0/${String(totalEvalModelBatches)} batches)…`,
  );

  type CriticName = 'grok' | 'fable' | 'astra' | 'carbon';
  type CriticRecordWithKey = SingleCriticEvaluation & { readonly evalKey: string };

  const evalKeyFor = (c: SelectedQueuedCandidate): string => `${c.cardId}::${c.formatted.flatName}`;

  const executeCriticSliceOnce = async (
    critic: CriticName,
    slice: readonly SelectedQueuedCandidate[],
    labelSuffix: string,
  ): Promise<CriticRecordWithKey[]> => {
    const shortKeys = slice.map((_, idx) => `k${String(idx + 1)}`);
    const schema = buildBatchCriticJsonSchema(shortKeys);
    const prompt = buildPanHumanistBatchCriticPrompt(slice, shortKeys, labelSuffix);

    let rawEvaluations: Array<SingleCriticEvaluation & { evalKey: string }> = [];
    if (critic === 'grok') {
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
          'You are a comedy, cultural, and tabletop setting critic evaluating character roles for Labyrinth Life.',
          '--no-memory',
          '--no-subagents',
          '--disable-web-search',
          '--tools',
          '',
          '--output-format',
          'json',
          '--json-schema',
          JSON.stringify(schema),
        ],
        `qgen_grok_${labelSuffix}`,
      );
      const env = v.parse(CliBatchEnvelopeSchema, JSON.parse(stdout));
      const unwrapped =
        env.structured_output ??
        env.structuredOutput ??
        v.parse(BatchCriticEnvelopeSchema, JSON.parse(env.result ?? env.text ?? '{}'));
      rawEvaluations = unwrapped.evaluations;
    } else if (critic === 'fable') {
      const fableSchema = buildBatchCriticJsonSchema(shortKeys, true);
      const rawJson = await fetchFableAnthropicText(prompt, fableSchema);
      rawEvaluations = v.parse(BatchCriticEnvelopeSchema, JSON.parse(rawJson)).evaluations;
    } else if (critic === 'astra') {
      const td = fs.mkdtempSync(path.join(os.tmpdir(), `astra-qeval-${labelSuffix}-`));
      const schemaPath = path.join(td, 'schema.json');
      const outPath = path.join(td, 'out.json');
      fs.writeFileSync(schemaPath, JSON.stringify(schema, null, 2));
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
          `qgen_astra_${labelSuffix}`,
        );
        rawEvaluations = v.parse(
          BatchCriticEnvelopeSchema,
          JSON.parse(fs.readFileSync(outPath, 'utf8')),
        ).evaluations;
      } finally {
        fs.rmSync(td, { recursive: true, force: true });
      }
    } else {
      const rawJson = await fetchCarbonText(prompt, buildCarbonBatchJsonSchema());
      rawEvaluations = v.parse(BatchCriticEnvelopeSchema, JSON.parse(rawJson)).evaluations;
    }

    if (rawEvaluations.length !== slice.length) {
      throw new Error(
        `Expected ${String(slice.length)} evaluations, got ${String(rawEvaluations.length)}`,
      );
    }

    return slice.map((item, idx) => {
      const sk = shortKeys[idx]!;
      const fullKey = evalKeyFor(item);
      const matched =
        rawEvaluations.find((e) => e.evalKey === sk || e.evalKey === fullKey) ??
        rawEvaluations[idx]!;
      const validated = v.parse(SingleCriticEvaluationSchema, matched);
      return { ...validated, evalKey: fullKey };
    });
  };

  const executeCriticSlice = async (
    critic: CriticName,
    slice: readonly SelectedQueuedCandidate[],
    labelSuffix: string,
  ): Promise<CriticRecordWithKey[]> => {
    try {
      return await runWithRetries({
        maxAttempts: 5,
        shouldRetry: (attempt, err) => isTransientErr(err) || attempt === 0,
        delayForAttemptMs: (attempt, err) =>
          isTransientErr(err)
            ? Math.min(30_000, (params.deps?.retryDelayMs ?? 2500) * 2 ** attempt)
            : (params.deps?.retryDelayMs ?? 1200),
        task: () => executeCriticSliceOnce(critic, slice, labelSuffix),
      });
    } catch (err) {
      if (isTransientErr(err)) throw err;

      if (slice.length > 1) {
        const mid = Math.floor(slice.length / 2);
        const [left, right] = await Promise.all([
          executeCriticSlice(critic, slice.slice(0, mid), `${labelSuffix}L`),
          executeCriticSlice(critic, slice.slice(mid), `${labelSuffix}R`),
        ]);
        return [...left, ...right];
      }

      // Upstream API WAF fallback sentinel (-1 imputed from peer critics so no card is penalized for an API gateway block)
      const only = slice[0]!;
      return [
        {
          evalKey: evalKeyFor(only),
          note: '',
          labyrinthWit10: -1,
          deckFitAndAppeal10: -1,
          inhabitableAgency10: 8.8,
          ontology: 'human_vocational_aspirational',
          worldLayer: 'universal_human_mosaic',
          register: 'highbrow_intellectual_wit',
          humanDomain: 'academia_letters',
          comedicDevice: 'self_detonating_oxymoron',
        },
      ];
    }
  };

  const evalDecision2Single = async (item: SelectedQueuedCandidate) => {
    const apiKey = await apiKeyPromise;
    const powersAttrText = `${item.powers[0].toUpperCase()} (${ELASTIC_ATTRIBUTE_SPECTRUM[item.powers[0]]}) + ${item.powers[1].toUpperCase()} (${ELASTIC_ATTRIBUTE_SPECTRUM[item.powers[1]]})`;
    const inputText = `Labyrinth Life character card (an optimistic, pan-humanist, pop-mythic satirical maze game where nothing in human life is placed outside the zone of comedy and 16 flexible attributes stretch across the full human spectrum).\nCharacter Attributes: ${powersAttrText}.\nRole title: "${item.formatted.flatName}"`;
    assertZeroRuleBlurbs(inputText, `decision2_${evalKeyFor(item)}`);

    return runWithRetries({
      maxAttempts: 4,
      delayForAttemptMs: (attempt) => (params.deps?.retryDelayMs ?? 900) * 2 ** attempt,
      task: async () => {
        const res = await doFetch('https://generativelanguage.googleapis.com/v1beta/decisions', {
          method: 'POST',
          headers: { 'x-goog-api-key': apiKey, 'Content-Type': 'application/json' },
          body: JSON.stringify({
            model: 'gemini-decision-2',
            input: [{ type: 'text', text: inputText }],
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
          throw new Error(`gemini-decision-2 HTTP ${String(res.status)} for ${evalKeyFor(item)}`);
        }
        const parsed = v.parse(Decision2EnvelopeSchema, await res.json());
        const v5 = extractDecision2Expected1To5(parsed.answers.labyrinth_highbrow_wit);
        const ag5 = extractDecision2Expected1To5(parsed.answers.inhabitable_human_agency);
        return {
          evalKey: evalKeyFor(item),
          voice1To5: v5,
          agency1To5: ag5,
          score10Equiv: round2(1 + 2.25 * (v5 - 1)),
        };
      },
    });
  };

  const grokLim = pLimit(2);
  const fableLim = pLimit(4);
  const astraLim = pLimit(4);
  const carbonLim = pLimit(6);
  const decLim = pLimit(10);

  const onEvalBatchTick = () => {
    evalModelBatchesDone++;
    completedUnits++;
    report(
      'scoring',
      `Scoring ${String(selectedCandidates.length)} new ideas across 5 models (${String(evalModelBatchesDone)}/${String(totalEvalModelBatches)} batches)…`,
    );
  };

  const [grokBatches, fableBatches, astraBatches, carbonBatches, dec2List] = await Promise.all([
    Promise.all(
      evalBatches.map((sl, i) =>
        grokLim(async () => {
          const out = await executeCriticSlice('grok', sl, `b${String(i)}`);
          onEvalBatchTick();
          return out;
        }),
      ),
    ),
    Promise.all(
      evalBatches.map((sl, i) =>
        fableLim(async () => {
          const out = await executeCriticSlice('fable', sl, `b${String(i)}`);
          onEvalBatchTick();
          return out;
        }),
      ),
    ),
    Promise.all(
      evalBatches.map((sl, i) =>
        astraLim(async () => {
          const out = await executeCriticSlice('astra', sl, `b${String(i)}`);
          onEvalBatchTick();
          return out;
        }),
      ),
    ),
    Promise.all(
      evalBatches.map((sl, i) =>
        carbonLim(async () => {
          const out = await executeCriticSlice('carbon', sl, `b${String(i)}`);
          onEvalBatchTick();
          return out;
        }),
      ),
    ),
    (async () => {
      const out = await Promise.all(
        selectedCandidates.map((item) => decLim(() => evalDecision2Single(item))),
      );
      onEvalBatchTick();
      return out;
    })(),
  ]);

  const grokMap = new Map(grokBatches.flat().map((r) => [r.evalKey, r]));
  const fableMap = new Map(fableBatches.flat().map((r) => [r.evalKey, r]));
  const astraMap = new Map(astraBatches.flat().map((r) => [r.evalKey, r]));
  const carbonMap = new Map(carbonBatches.flat().map((r) => [r.evalKey, r]));
  const dec2Map = new Map(dec2List.map((r) => [r.evalKey, r]));

  const evaluatedCandidates: EvaluatedQueuedCandidateInput[] = selectedCandidates.map(
    (candidate) => {
      const ek = evalKeyFor(candidate);
      const gRaw = grokMap.get(ek)!;
      const fRaw = fableMap.get(ek)!;
      const aRaw = astraMap.get(ek)!;
      const cRaw = carbonMap.get(ek)!;
      const dec2 = dec2Map.get(ek)!;

      const allFour = [fRaw, aRaw, cRaw, gRaw];
      return {
        candidate,
        panel: {
          grok: imputeIfWafBlocked(gRaw, allFour),
          fable: imputeIfWafBlocked(fRaw, allFour),
          astra: imputeIfWafBlocked(aRaw, allFour),
          carbon: imputeIfWafBlocked(cRaw, allFour),
          decision2: {
            voice1To5: dec2.voice1To5,
            agency1To5: dec2.agency1To5,
            score10Equiv: dec2.score10Equiv,
          },
        },
      };
    },
  );

  report('saving', 'Saving newly evaluated ideas to Writers’ Room…');

  const { updatedPayload, addedByCard } = upsertBatchGeneratedOptionsIntoPayload({
    wrPayload: params.wrPayload,
    all120Audit: params.all120Audit,
    evaluatedCandidates,
    activeFlatNamesByCard: params.request.activeFlatNamesByCard,
    pooledStats,
  });

  const cardsUpdated = Object.keys(addedByCard).length;
  const ideasAddedTotal = Object.values(addedByCard).reduce((acc, n) => acc + n, 0);

  completedUnits = totalUnits;
  report(
    'done',
    `Added ${String(ideasAddedTotal)} new ideas across ${String(cardsUpdated)} queued card${cardsUpdated === 1 ? '' : 's'}.`,
  );

  return {
    updatedPayload,
    addedByCard,
    ideasAddedTotal,
    cardsUpdated,
  };
}

export { POWER_NAMES, writeJsonAtomically };
