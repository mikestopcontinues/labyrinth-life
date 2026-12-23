import * as v from 'valibot';

export const BOARD_AXES = ['open', 'pm18', 'pm9', 'pm0'] as const;
export const TURN_ORDER_AXES = [
  'choice',
  'move-first',
  'play-move-power',
  'play-then-move',
] as const;
export const MOVE_STEPS_AXES = ['5', '6', '7'] as const;
export const POWER_USE_AXES = ['mandatory', 'optional'] as const;
export const HAZARDS_AXES = [
  'physical-only',
  'canonical',
  'mismatch-only',
  'dead-end-only',
  'void-only',
  'mismatch-void',
  'all-three',
  'zero-stakes',
] as const;
export const VOID_RULE_AXES = ['auto-replace', 'optional-swap'] as const;
export const GOAL_SWAP_AXES = ['blind-top', 'draw2-pick1', 'crossroads3'] as const;
export const FRESH_HEX_AXES = ['off', 'once-per-turn', 'exclude-turn-start'] as const;
export const HAZARD_MOVE_AXES = ['stop', 'ricochet', 'ricochet-walls-stop-void'] as const;
export const LUCK_AXES = ['replace-hand', 'draw2-keep3', 'draw3-keep3', 'top-deck-power'] as const;
export const SANCTUARY_SLOT_AXES = ['none', 'know-how', 'deviance'] as const;
export const SANCTUARY_MODE_AXES = [
  'none',
  'perim-only',
  'self-only',
  'self-and-perim',
  'perim-inhab',
  'self-or-perim',
] as const;
export const COMMAND_AXES = [
  'canon5',
  'canon3',
  'pos5',
  'pos3',
  'target5',
  'target3',
  'target-pos5',
  'target-pos3',
  'hijack4',
  'hijack3',
] as const;
export const KNOW_HOW_OVERRIDE_AXES = ['default', 'remove-only', 'remove-and-draw'] as const;
export const DECK_EXHAUSTION_AXES = [
  'reshuffle',
  'no-reshuffle-sd',
  'sudden-death-only',
  'no-reshuffle-draw',
] as const;

export const BoardAxisSchema = v.picklist(BOARD_AXES);
export const TurnOrderAxisSchema = v.picklist(TURN_ORDER_AXES);
export const MoveStepsAxisSchema = v.picklist(MOVE_STEPS_AXES);
export const PowerUseAxisSchema = v.picklist(POWER_USE_AXES);
export const HazardsAxisSchema = v.picklist(HAZARDS_AXES);
export const VoidRuleAxisSchema = v.picklist(VOID_RULE_AXES);
export const GoalSwapAxisSchema = v.picklist(GOAL_SWAP_AXES);
export const FreshHexAxisSchema = v.picklist(FRESH_HEX_AXES);
export const HazardMoveAxisSchema = v.picklist(HAZARD_MOVE_AXES);
export const LuckAxisSchema = v.picklist(LUCK_AXES);
export const SanctuarySlotAxisSchema = v.picklist(SANCTUARY_SLOT_AXES);
export const SanctuaryModeAxisSchema = v.picklist(SANCTUARY_MODE_AXES);
export const CommandAxisSchema = v.picklist(COMMAND_AXES);
export const KnowHowOverrideAxisSchema = v.picklist(KNOW_HOW_OVERRIDE_AXES);
export const DeckExhaustionAxisSchema = v.picklist(DECK_EXHAUSTION_AXES);

export type BoardAxis = v.InferOutput<typeof BoardAxisSchema>;
export type TurnOrderAxis = v.InferOutput<typeof TurnOrderAxisSchema>;
export type MoveStepsAxis = v.InferOutput<typeof MoveStepsAxisSchema>;
export type PowerUseAxis = v.InferOutput<typeof PowerUseAxisSchema>;
export type HazardsAxis = v.InferOutput<typeof HazardsAxisSchema>;
export type VoidRuleAxis = v.InferOutput<typeof VoidRuleAxisSchema>;
export type GoalSwapAxis = v.InferOutput<typeof GoalSwapAxisSchema>;
export type FreshHexAxis = v.InferOutput<typeof FreshHexAxisSchema>;
export type HazardMoveAxis = v.InferOutput<typeof HazardMoveAxisSchema>;
export type LuckAxis = v.InferOutput<typeof LuckAxisSchema>;
export type SanctuarySlotAxis = v.InferOutput<typeof SanctuarySlotAxisSchema>;
export type SanctuaryModeAxis = v.InferOutput<typeof SanctuaryModeAxisSchema>;
export type CommandAxis = v.InferOutput<typeof CommandAxisSchema>;
export type KnowHowOverrideAxis = v.InferOutput<typeof KnowHowOverrideAxisSchema>;
export type DeckExhaustionAxis = v.InferOutput<typeof DeckExhaustionAxisSchema>;

export interface StrictRulesetAxes {
  readonly board: BoardAxis;
  readonly turn_order: TurnOrderAxis;
  readonly move_steps: MoveStepsAxis;
  readonly power_use: PowerUseAxis;
  readonly hazards: HazardsAxis;
  readonly void_rule: VoidRuleAxis;
  readonly goal_swap: GoalSwapAxis;
  readonly fresh_hex: FreshHexAxis;
  readonly hazard_move: HazardMoveAxis;
  readonly luck: LuckAxis;
  readonly sanctuary_slot: SanctuarySlotAxis;
  readonly sanctuary_mode: SanctuaryModeAxis;
  readonly command: CommandAxis;
  readonly rules_weight: number;
  readonly know_how_override: KnowHowOverrideAxis;
  readonly deck_exhaustion: DeckExhaustionAxis;
  readonly target_offset: number;
}

export interface RawRulesetAxesInput {
  readonly board: string;
  readonly turn_order: string;
  readonly hazards: string;
  readonly void_rule: string;
  readonly hazard_move: string;
  readonly luck: string;
  readonly sanctuary_slot: string;
  readonly sanctuary_mode: string;
  readonly command: string;
  readonly rules_weight?: number;
  readonly know_how_override?: string;
  readonly target_offset?: number;
  readonly deck_exhaustion?: string;
  readonly move_steps?: string;
  readonly power_use?: string;
  readonly fresh_hex?: string;
  readonly goal_swap?: string;
}

export type RulesetAxesParseResult =
  | { readonly ok: true; readonly value: StrictRulesetAxes }
  | { readonly ok: false; readonly error: string };

function parseEnumOrErr<const T extends readonly [string, ...string[]]>(
  schema: v.PicklistSchema<T, undefined>,
  raw: string,
  field: string,
):
  | { readonly ok: true; readonly value: T[number] }
  | { readonly ok: false; readonly error: string } {
  const res = v.safeParse(schema, raw);
  if (res.success) return { ok: true, value: res.output };
  return { ok: false, error: `Invalid ${field} axis value: "${raw}"` };
}

export function normalizeStrictRulesetAxes(raw: RawRulesetAxesInput): RulesetAxesParseResult {
  const board = parseEnumOrErr(BoardAxisSchema, raw.board, 'board');
  if (!board.ok) return board;
  const turnOrder = parseEnumOrErr(TurnOrderAxisSchema, raw.turn_order, 'turn_order');
  if (!turnOrder.ok) return turnOrder;
  const moveSteps = parseEnumOrErr(MoveStepsAxisSchema, raw.move_steps || '5', 'move_steps');
  if (!moveSteps.ok) return moveSteps;
  const powerUse = parseEnumOrErr(PowerUseAxisSchema, raw.power_use || 'mandatory', 'power_use');
  if (!powerUse.ok) return powerUse;
  const hazards = parseEnumOrErr(HazardsAxisSchema, raw.hazards, 'hazards');
  if (!hazards.ok) return hazards;
  const voidRule = parseEnumOrErr(VoidRuleAxisSchema, raw.void_rule, 'void_rule');
  if (!voidRule.ok) return voidRule;
  const goalSwap = parseEnumOrErr(GoalSwapAxisSchema, raw.goal_swap || 'blind-top', 'goal_swap');
  if (!goalSwap.ok) return goalSwap;
  const freshHex = parseEnumOrErr(FreshHexAxisSchema, raw.fresh_hex || 'off', 'fresh_hex');
  if (!freshHex.ok) return freshHex;
  const hazardMove = parseEnumOrErr(HazardMoveAxisSchema, raw.hazard_move, 'hazard_move');
  if (!hazardMove.ok) return hazardMove;
  const luck = parseEnumOrErr(LuckAxisSchema, raw.luck, 'luck');
  if (!luck.ok) return luck;
  const sanctuarySlot = parseEnumOrErr(
    SanctuarySlotAxisSchema,
    raw.sanctuary_slot,
    'sanctuary_slot',
  );
  if (!sanctuarySlot.ok) return sanctuarySlot;
  const sanctuaryMode = parseEnumOrErr(
    SanctuaryModeAxisSchema,
    raw.sanctuary_mode || 'none',
    'sanctuary_mode',
  );
  if (!sanctuaryMode.ok) return sanctuaryMode;
  const command = parseEnumOrErr(CommandAxisSchema, raw.command, 'command');
  if (!command.ok) return command;
  const khRaw =
    !raw.know_how_override || raw.know_how_override === '' ? 'default' : raw.know_how_override;
  const knowHowOverride = parseEnumOrErr(KnowHowOverrideAxisSchema, khRaw, 'know_how_override');
  if (!knowHowOverride.ok) return knowHowOverride;
  const deckExhaustion = parseEnumOrErr(
    DeckExhaustionAxisSchema,
    raw.deck_exhaustion || 'reshuffle',
    'deck_exhaustion',
  );
  if (!deckExhaustion.ok) return deckExhaustion;

  return {
    ok: true,
    value: {
      board: board.value,
      turn_order: turnOrder.value,
      move_steps: moveSteps.value,
      power_use: powerUse.value,
      hazards: hazards.value,
      void_rule: voidRule.value,
      goal_swap: goalSwap.value,
      fresh_hex: freshHex.value,
      hazard_move: hazardMove.value,
      luck: luck.value,
      sanctuary_slot: sanctuarySlot.value,
      sanctuary_mode: sanctuaryMode.value,
      command: command.value,
      rules_weight: Number.isFinite(raw.rules_weight) ? (raw.rules_weight ?? 5) : 5,
      know_how_override: knowHowOverride.value,
      deck_exhaustion: deckExhaustion.value,
      target_offset: Number.isFinite(raw.target_offset) ? (raw.target_offset ?? 0) : 0,
    },
  };
}

export interface HazardChannels {
  readonly negMismatch: 0 | 1;
  readonly negDeadEnd: 0 | 1;
  readonly negVoid: 0 | 1;
}

export function resolveHazardChannels(hazards: HazardsAxis): HazardChannels {
  switch (hazards) {
    case 'canonical':
      return { negMismatch: 1, negDeadEnd: 1, negVoid: 0 };
    case 'all-three':
      return { negMismatch: 1, negDeadEnd: 1, negVoid: 1 };
    case 'mismatch-only':
      return { negMismatch: 1, negDeadEnd: 0, negVoid: 0 };
    case 'physical-only':
      return { negMismatch: 0, negDeadEnd: 1, negVoid: 1 };
    case 'dead-end-only':
      return { negMismatch: 0, negDeadEnd: 1, negVoid: 0 };
    case 'mismatch-void':
      return { negMismatch: 1, negDeadEnd: 0, negVoid: 1 };
    case 'void-only':
      return { negMismatch: 0, negDeadEnd: 0, negVoid: 1 };
    case 'zero-stakes':
      return { negMismatch: 0, negDeadEnd: 0, negVoid: 0 };
  }
  return hazards satisfies never;
}

export type EffectiveKnowHowMode = 'sanctuary' | 'remove-only' | 'remove-and-draw';

export function resolveEffectiveKnowHowMode(
  sanctuarySlot: SanctuarySlotAxis,
  knowHowOverride: KnowHowOverrideAxis,
): EffectiveKnowHowMode {
  switch (sanctuarySlot) {
    case 'know-how':
      return 'sanctuary';
    case 'deviance': {
      switch (knowHowOverride) {
        case 'remove-only':
          return 'remove-only';
        case 'default':
        case 'remove-and-draw':
          return 'remove-and-draw';
      }
      return knowHowOverride satisfies never;
    }
    case 'none': {
      switch (knowHowOverride) {
        case 'remove-and-draw':
          return 'remove-and-draw';
        case 'default':
        case 'remove-only':
          return 'remove-only';
      }
      return knowHowOverride satisfies never;
    }
  }
  return sanctuarySlot satisfies never;
}
