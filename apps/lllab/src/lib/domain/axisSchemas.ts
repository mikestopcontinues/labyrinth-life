import * as v from 'valibot';

export const BOARD_AXES = ['open', 'pm18', 'pm9'] as const;
export const TURN_ORDER_AXES = ['choice', 'move-first', 'play-then-move'] as const;
export const MOVE_STEPS_AXES = ['5'] as const;
export const POWER_USE_AXES = ['mandatory', 'optional'] as const;
export const HAZARDS_AXES = ['physical-only', 'canonical', 'mismatch-only', 'all-three'] as const;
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
export const COMMAND_AXES = ['canon5', 'canon3', 'pos5', 'pos3', 'hijack3'] as const;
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
