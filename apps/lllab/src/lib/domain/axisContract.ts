import { AXIS_BY_ID, type AxisId, type AxisSpec } from '@lablife/contract';

/**
 * Maps LLLab sweep snake_case axis keys to canonical Rust-generated `@lablife/contract` `AxisId`s
 * so axis copy and option semantics stay grounded in `crates/lablife-core/src/axes/catalog.rs`.
 */
export const SWEEP_TO_CONTRACT_AXIS_ID = {
  board: 'board',
  turn_order: 'turn-order',
  hazards: 'hazards',
  void_rule: 'void-rule',
  hazard_move: 'hazard-move',
  luck: 'luck',
  sanctuary_slot: 'sanctuary-slot',
  sanctuary_mode: 'sanctuary-mode',
  know_how_override: 'know-how-override',
  command: 'command',
  deck_exhaustion: 'deck-exhaustion',
  power_use: 'power-use',
  fresh_hex: 'fresh-hex',
  goal_swap: 'goal-swap',
  market_mode: 'market',
  chapters_mode: 'chapters',
  side_hustle_mode: 'side-hustle',
  greed_reinvention: 'greed-reinvention',
  last_lap_finale: 'last-lap',
  mid_stride_play: 'mid-stride',
  creativity_mode: 'creativity',
  faith_mode: 'faith',
  two_player_mode: 'two-player-mode',
} as const satisfies Record<string, AxisId>;

export type ContractBackedAxisKey = keyof typeof SWEEP_TO_CONTRACT_AXIS_ID;

const SWEEP_TO_CONTRACT_OPTION: Partial<
  Record<ContractBackedAxisKey, Readonly<Record<string, string>>>
> = {
  turn_order: { 'play-then-move': 'play-first' },
  hazards: { 'physical-only': 'phys0', canonical: 'canon' },
  void_rule: { 'auto-replace': 'replace-goal' },
  hazard_move: { 'ricochet-walls-stop-void': 'ricochet-wall' },
  luck: { 'replace-hand': 'discard-draw' },
  command: { canon5: 'canonical', pos3: 'positional-3', hijack3: 'hijack-3' },
  fresh_hex: { 'exclude-turn-start': 'exclude-start' },
  last_lap_finale: { on: 'earliest-tie' },
  market_mode: { 'open-2': 'open2', 'open-3': 'open3' },
};

export function getContractAxisSpec(key: ContractBackedAxisKey): AxisSpec | undefined {
  return AXIS_BY_ID[SWEEP_TO_CONTRACT_AXIS_ID[key]];
}

export function contractAxisDescription(key: ContractBackedAxisKey): string {
  return getContractAxisSpec(key)?.description ?? '';
}

export function contractOptionDescription(
  key: ContractBackedAxisKey,
  sweepValue: string,
): string | undefined {
  const mapped = SWEEP_TO_CONTRACT_OPTION[key]?.[sweepValue] ?? sweepValue;
  return getContractAxisSpec(key)?.options.find((opt) => opt.value === mapped)?.description;
}
