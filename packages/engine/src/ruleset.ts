import {
  applyCompactAxisOverrides,
  CANONICAL_RULESET_SPEC,
  RULESET_ENUM_VALUES,
  validateDefenseCoherence,
  type AxisId,
  type DefenseCoherenceResult,
  type DefenseCoherenceViolation,
  type RulesetSpec,
} from '@lablife/contract';
import * as v from 'valibot';
import { INFINITE_PLAYMAT_RADIUS } from './hex';
import type { PlaymatRimMode } from './types';

export const CANONICAL_TARGET_POINTS: Readonly<Record<number, number>> = {
  2: 24,
  3: 20,
  4: 18,
  5: 16,
  6: 15,
};

export const SANCTUARY_SCOPES = [
  'self-or-perim',
  'self-and-perim',
  'card-only',
  'self-or-card',
  'self-and-card',
] as const;

export const LUCK_MODES = ['draw3-keep3', 'draw2-keep3', 'replace-hand'] as const;

export const PHILOSOPHY_MODES = [
  'discard-blind-top',
  'discard-draw2-pick1',
  'discard-draw1-hand',
  'keep-goal-hand',
] as const;

export const defenseSlotSchema = v.variant('slot', [
  v.object({
    slot: v.literal('none'),
    luck: v.picklist(LUCK_MODES),
    philosophy: v.picklist(PHILOSOPHY_MODES),
  }),
  v.object({
    slot: v.literal('know-how'),
    sanctuary: v.picklist(SANCTUARY_SCOPES),
    luck: v.picklist(LUCK_MODES),
    philosophy: v.picklist(PHILOSOPHY_MODES),
  }),
  v.object({
    slot: v.literal('luck'),
    sanctuary: v.picklist(SANCTUARY_SCOPES),
    philosophy: v.picklist(PHILOSOPHY_MODES),
  }),
  v.object({
    slot: v.literal('philosophy'),
    sanctuary: v.picklist(SANCTUARY_SCOPES),
    luck: v.picklist(LUCK_MODES),
  }),
]);

export const rulesetSpecSchema = v.object({
  board: v.picklist(RULESET_ENUM_VALUES.board),
  hazardMove: v.picklist(RULESET_ENUM_VALUES.hazardMove),
  freshHex: v.picklist(RULESET_ENUM_VALUES.freshHex),
  goalSwap: v.picklist(RULESET_ENUM_VALUES.goalSwap),
  defense: defenseSlotSchema,
  command: v.picklist(RULESET_ENUM_VALUES.command),
  stealth: v.picklist(RULESET_ENUM_VALUES.stealth),
  charm: v.picklist(RULESET_ENUM_VALUES.charm),
  chapters: v.picklist(RULESET_ENUM_VALUES.chapters),
  sideHustle: v.picklist(RULESET_ENUM_VALUES.sideHustle),
  greedReinvention: v.boolean(),
});

export type RulesetPreset = {
  readonly id: string;
  readonly name: string;
  readonly description: string;
  readonly spec: RulesetSpec;
  readonly targetPointsByPlayerCount: Readonly<Record<number, number>>;
};

export const CANONICAL_RULESET: RulesetSpec = CANONICAL_RULESET_SPEC;

const makePreset = (
  meta: {
    readonly id: string;
    readonly name: string;
    readonly description: string;
    readonly targetPointsByPlayerCount?: Readonly<Record<number, number>>;
  },
  axes: Readonly<Partial<Record<AxisId, string>>>,
): RulesetPreset => ({
  id: meta.id,
  name: meta.name,
  description: meta.description,
  spec: applyCompactAxisOverrides(CANONICAL_RULESET_SPEC, axes),
  targetPointsByPlayerCount: meta.targetPointsByPlayerCount ?? CANONICAL_TARGET_POINTS,
});

export const CANONICAL_PRESET: RulesetPreset = makePreset(
  {
    id: 'v13-open-canonical',
    name: 'Canonical (Open Table)',
    description:
      'v13 baseline on an unbounded grid: Choice-per-Turn, Physical 0/−1/−1 (+3 match), Hijack-3 Command, Draw-2-Pick-1 Void Swap, Know-How shields self or 7-card perimeter, Luck Draw 3 Keep 3, Greed Reinvention.',
  },
  {},
);

export const RULESET_PRESETS: readonly RulesetPreset[] = [
  CANONICAL_PRESET,
  makePreset(
    {
      id: 'v13-pm18-canonical',
      name: 'Playmat 18 Loops (37 Hexes)',
      description:
        'Radius-3 Play Mat with 18 full rim U-turn loops and 6 corner voids, keeping all canonical v13 power and scoring rules.',
      targetPointsByPlayerCount: { 2: 26, 3: 22, 4: 20, 5: 18, 6: 16 },
    },
    { board: 'pm18' },
  ),
  makePreset(
    {
      id: 'v13-single-card-sanctuary',
      name: 'Single-Card Sanctuary (Self or Card)',
      description:
        'Shield yourself or place a Cobalt Crest on any unshielded board card to lock it against Brawn, Logic, Deviance, Creativity, and Know-How.',
    },
    { 'sanctuary-slot': 'know-how', 'sanctuary-mode': 'self-or-card' },
  ),
  makePreset(
    {
      id: 'v13-peek-and-swap',
      name: 'Charm Peek & Swap',
      description:
        'Charm reveals an opponent’s hand and lets you swap 1 of your cards for 1 of theirs (or skip), paired with Draw-1-Pick-Hand Void swaps.',
    },
    { charm: 'peek-and-swap', 'goal-swap': 'draw1-pick-hand' },
  ),
  makePreset(
    {
      id: 'v13-keep-goal-hand',
      name: 'Keep-Goal Philosophy & Chapters',
      description:
        'Philosophy pulls your old Goal into your hand so you promote a different hand card; 3-Act Chapters pivot Goals at 33% and 66%.',
    },
    { philosophy: 'keep-goal-hand', chapters: 'three-act-33-66' },
  ),
  makePreset(
    {
      id: 'v13-local-teleport',
      name: 'Stealth Local Teleport (PM18)',
      description:
        'Stealth teleports freely onto any tile on your current card or an adjacent card across the 37-hex Play Mat, with Ricochet hazards.',
      targetPointsByPlayerCount: { 2: 26, 3: 22, 4: 20, 5: 18, 6: 16 },
    },
    { board: 'pm18', stealth: 'local-teleport', 'hazard-move': 'ricochet' },
  ),
];

export const getDefaultTargetPoints = (
  playerCount: number,
  targetLadder: Readonly<Record<number, number>> = CANONICAL_TARGET_POINTS,
): number => targetLadder[playerCount] ?? Math.max(12, 26 - playerCount * 2);

export const getEffectiveBoardRadius = (spec: RulesetSpec): number | null =>
  spec.board === 'pm18' ? INFINITE_PLAYMAT_RADIUS : null;

export const getEffectivePlaymatRadius = (spec: RulesetSpec): number | null =>
  spec.board === 'pm18' ? INFINITE_PLAYMAT_RADIUS : null;

export const getEffectivePlaymatRimMode = (_spec: RulesetSpec): PlaymatRimMode => 'full18-loops';

export { validateDefenseCoherence, type DefenseCoherenceResult, type DefenseCoherenceViolation };

export const createRuleset = (overrides: Partial<RulesetSpec> = {}): RulesetSpec => {
  const merged: RulesetSpec = {
    ...CANONICAL_RULESET,
    ...overrides,
    defense: overrides.defense ?? CANONICAL_RULESET.defense,
  };
  return v.parse(rulesetSpecSchema, merged);
};
