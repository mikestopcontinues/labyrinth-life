import { describe, expect, it } from 'vitest';
import {
  BOARD_OPTIONS,
  CANONICAL_AXIS_VALUES,
  compareTargetAxisValues,
  EDITABLE_AXES,
  extractTargetLadderFromKey,
  formatAxisValue,
  formatCompactAxisValue,
  formatRulesetLines,
  formatRulesetRowLabel,
  METRIC_GUIDE,
  POWER_HUES,
  readAxisValue,
  readRecordAxisValue,
  RULE_CATEGORIES,
  type EditableAxisKey,
} from './ruleset';
import type { ConfigAxes } from './schemas';

function makeAxes(overrides: Partial<ConfigAxes> = {}): ConfigAxes {
  return {
    board: 'open',
    turn_order: 'choice',
    hazards: 'physical-only',
    void_rule: 'optional-swap',
    hazard_move: 'ricochet',
    luck: 'draw3-keep3',
    sanctuary_slot: 'deviance',
    sanctuary_mode: 'perim-inhab',
    command: 'hijack3',
    rules_weight: 5,
    know_how_override: 'remove-and-draw',
    deck_exhaustion: 'no-reshuffle-sd',
    move_steps: '5',
    power_use: 'optional',
    fresh_hex: 'once-per-turn',
    goal_swap: 'crossroads3',
    market_mode: 'open-3',
    chapters_mode: 'three-act-33-66',
    side_hustle_mode: 'luck-only',
    greed_reinvention: 'on',
    last_lap_finale: 'on',
    mid_stride_play: 'on',
    creativity_mode: 'board-or-market',
    faith_mode: 'table-goal-fallback',
    two_player_mode: 'twin-explorers-sum',
    target_offset: 2,
    ...overrides,
  };
}

describe('ruleset domain helpers', () => {
  it('exposes powerSwatch callbacks across editable power axes', () => {
    const byKey = new Map(EDITABLE_AXES.map((a) => [a.key, a]));
    expect(byKey.get('luck')?.powerSwatch?.('draw3-keep3')).toBe(POWER_HUES.luck);
    expect(byKey.get('command')?.powerSwatch?.('canon3')).toBe(POWER_HUES.command);
    expect(byKey.get('sanctuary_slot')?.powerSwatch?.('none')).toBeNull();
    expect(byKey.get('sanctuary_slot')?.powerSwatch?.('deviance')).toBe(POWER_HUES.deviance);
    expect(byKey.get('sanctuary_slot')?.powerSwatch?.('unknown-power')).toBeNull();
    expect(byKey.get('know_how_override')?.powerSwatch?.('remove-only')).toBe(
      POWER_HUES['know-how'],
    );
    expect(byKey.get('greed_reinvention')?.powerSwatch?.('on')).toBe(POWER_HUES.greed);
    expect(byKey.get('creativity_mode')?.powerSwatch?.('board-only')).toBe(POWER_HUES.creativity);
    expect(byKey.get('faith_mode')?.powerSwatch?.('own-goal-only')).toBe(POWER_HUES.faith);
    expect(RULE_CATEGORIES).toHaveLength(5);
    expect(BOARD_OPTIONS).toHaveLength(3);
    expect(METRIC_GUIDE.length).toBeGreaterThan(10);
  });

  it('extracts target ladders from record keys cleanly', () => {
    expect(extractTargetLadderFromKey(undefined)).toBeNull();
    expect(extractTargetLadderFromKey('open|choice|opt')).toBe('opt');
    expect(extractTargetLadderFromKey('open|choice|cfg-to-2p30-3p24-4p21')).toBe('2p30-3p24-4p21');
    expect(extractTargetLadderFromKey('open|choice|plain')).toBeNull();
  });

  it('reads every EditableAxisKey with both populated and default fallback values', () => {
    const full = makeAxes();
    const expected: Record<EditableAxisKey, string> = {
      board: 'open',
      turn_order: 'choice',
      move_steps: '5',
      power_use: 'optional',
      fresh_hex: 'once-per-turn',
      mid_stride_play: 'on',
      two_player_mode: 'twin-explorers-sum',
      hazards: 'physical-only',
      hazard_move: 'ricochet',
      void_rule: 'optional-swap',
      goal_swap: 'crossroads3',
      market_mode: 'open-3',
      luck: 'draw3-keep3',
      command: 'hijack3',
      sanctuary_slot: 'deviance',
      sanctuary_mode: 'perim-inhab',
      know_how_override: 'remove-and-draw',
      side_hustle_mode: 'luck-only',
      greed_reinvention: 'on',
      creativity_mode: 'board-or-market',
      faith_mode: 'table-goal-fallback',
      deck_exhaustion: 'no-reshuffle-sd',
      chapters_mode: 'three-act-33-66',
      last_lap_finale: 'on',
      target_offset: '2',
    };

    for (const key of Object.keys(CANONICAL_AXIS_VALUES) as EditableAxisKey[]) {
      expect(readAxisValue(full, key)).toBe(expected[key]);
    }

    // Record key overrides target_offset when ladder or opt is present
    expect(readRecordAxisValue({ key: 'a|b|opt', axes: full }, 'target_offset')).toBe('opt');
    expect(readRecordAxisValue({ key: 'a|b|t-to-2p32-3p26', axes: full }, 'target_offset')).toBe(
      '2p32-3p26',
    );

    // Defaults when optional/empty axes are omitted
    const minimal: ConfigAxes = {
      board: 'pm9',
      turn_order: 'move-first',
      hazards: 'canonical',
      void_rule: 'auto-replace',
      hazard_move: 'stop',
      luck: 'replace-hand',
      sanctuary_slot: 'none',
      sanctuary_mode: 'none',
      command: 'canon5',
      rules_weight: 3,
      goal_swap: 'crossroads3', // ignored because void_rule !== 'optional-swap'
    };
    expect(readAxisValue(minimal, 'power_use')).toBe('mandatory');
    expect(readAxisValue(minimal, 'goal_swap')).toBe('blind-top');
    expect(
      readAxisValue({ ...minimal, void_rule: 'optional-swap', goal_swap: undefined }, 'goal_swap'),
    ).toBe('blind-top');
    expect(readAxisValue(minimal, 'fresh_hex')).toBe('off');
    expect(readAxisValue(minimal, 'know_how_override')).toBe('default');
    expect(readAxisValue(minimal, 'deck_exhaustion')).toBe('reshuffle');
    expect(readAxisValue(minimal, 'market_mode')).toBe('blind-deck');
    expect(readAxisValue(minimal, 'chapters_mode')).toBe('off');
    expect(readAxisValue(minimal, 'side_hustle_mode')).toBe('off');
    expect(readAxisValue(minimal, 'greed_reinvention')).toBe('off');
    expect(readAxisValue(minimal, 'last_lap_finale')).toBe('off');
    expect(readAxisValue(minimal, 'mid_stride_play')).toBe('off');
    expect(readAxisValue(minimal, 'creativity_mode')).toBe('board-only');
    expect(readAxisValue(minimal, 'faith_mode')).toBe('own-goal-only');
    expect(readAxisValue(minimal, 'two_player_mode')).toBe('standard');
    expect(readAxisValue(minimal, 'target_offset')).toBe('0');
  });

  it('sorts target axis values ordering opt first, numeric offsets second, and ladders naturally', () => {
    const unsorted = ['2p32-3p26', '2', 'opt', '-2', '0', '2p28-3p24'];
    expect(unsorted.toSorted(compareTargetAxisValues)).toEqual([
      'opt',
      '-2',
      '0',
      '2',
      '2p28-3p24',
      '2p32-3p26',
    ]);
    expect(compareTargetAxisValues('opt', 'opt')).toBe(0);
    expect(compareTargetAxisValues('2p30', 'opt')).toBeGreaterThan(0);
    expect(compareTargetAxisValues('2p30', '2')).toBeGreaterThan(0);
  });

  it('formats full and compact axis values including target ladders and fallbacks', () => {
    expect(formatAxisValue('target_offset', 'opt')).toBe('Auto-optimized (2P–5P)');
    expect(formatAxisValue('target_offset', '0')).toBe('T+0 (base)');
    expect(formatAxisValue('target_offset', '3')).toBe('T+3');
    expect(formatAxisValue('target_offset', '-2')).toBe('T-2');
    expect(formatAxisValue('target_offset', '2p30-3p24-custom')).toBe('2P=30 · 3P=24 · custom');
    expect(formatAxisValue('board', 'pm18')).toBe('Play Mat · 18 loops');
    expect(formatAxisValue('board', 'unmapped')).toBe('unmapped');

    expect(formatCompactAxisValue('target_offset', 'opt')).toBe('Auto T*');
    expect(formatCompactAxisValue('target_offset', '0')).toBe('T+0');
    expect(formatCompactAxisValue('target_offset', '2')).toBe('T+2');
    expect(formatCompactAxisValue('target_offset', '-3')).toBe('T-3');
    expect(formatCompactAxisValue('target_offset', '2p30-3p24-4p20')).toBe('30/24/20');
    expect(formatCompactAxisValue('target_offset', '2p30-raw')).toBe('30/raw');
    expect(formatCompactAxisValue('hazards', 'physical-only')).toBe('0 / −1 / −1');
    expect(formatCompactAxisValue('hazards', 'custom')).toBe('custom');
    expect(formatCompactAxisValue('hazard_move', 'ricochet')).toBe('Bounce / Bounce');
    expect(formatCompactAxisValue('hazard_move', 'custom')).toBe('custom');
    expect(formatCompactAxisValue('board', 'open')).toBe('Open');
    expect(formatCompactAxisValue('board', 'pm9')).toBe('PM9');
    expect(formatCompactAxisValue('move_steps', '5')).toBe('5 steps');
    expect(formatCompactAxisValue('sanctuary_mode', 'self-and-perim')).toBe('Self & Ring');
    expect(formatCompactAxisValue('sanctuary_mode', 'custom')).toBe('custom');
    expect(formatCompactAxisValue('luck', 'draw3-keep3')).toBe('Draw 3, keep 3');
    expect(formatCompactAxisValue('luck', 'unknown')).toBe('unknown');
  });

  it('formats 3-line ruleset summaries and row labels across standard and rich Wave-B configs', () => {
    const rich = makeAxes();
    const lines = formatRulesetLines(rich);
    expect(lines.turn.map((t) => t.text)).toEqual([
      'Open',
      'Choice',
      'Optional power',
      'Once / turn',
      'Mid-Stride Play',
      'Twin Explorers (Sum)',
    ]);
    expect(lines.hazardsVoid.map((t) => t.text)).toEqual([
      '0 / −1 / −1',
      'Bounce / Bounce',
      'Optional swap',
      'Crossroads (3)',
      'Open Market (3)',
    ]);
    expect(lines.powersEndgame.map((t) => t.text)).toEqual([
      'Draw 3, keep 3',
      'Hijack (3)',
      'Deviance · Ring & Pawns',
      'Remove & draw',
      'Luck follow-up',
      'Greed Reinvention',
      'Board or Market',
      'Table fallback',
      'Sudden Death',
      'Three Acts (33%/66%)',
      'Last Lap Finale',
    ]);
    expect(formatRulesetRowLabel(rich)).toContain('Twin Explorers (Sum)');

    // When sanctuary_slot is 'know-how', know_how_override is omitted; sanctuary_mode 'none' omits scope suffix
    const khSanctuary = makeAxes({
      board: 'pm18',
      power_use: 'mandatory',
      fresh_hex: 'off',
      mid_stride_play: 'off',
      two_player_mode: 'standard',
      void_rule: 'auto-replace',
      market_mode: 'blind-deck',
      sanctuary_slot: 'know-how',
      sanctuary_mode: 'none',
      know_how_override: 'remove-only',
      side_hustle_mode: 'off',
      greed_reinvention: 'off',
      creativity_mode: 'board-only',
      faith_mode: 'own-goal-only',
      chapters_mode: 'off',
      last_lap_finale: 'off',
      deck_exhaustion: '',
    });
    const khLines = formatRulesetLines(khSanctuary);
    expect(khLines.turn.map((t) => t.text)).toEqual(['PM18', 'Choice', 'Mandatory power']);
    expect(khLines.powersEndgame.map((t) => t.text)).toEqual([
      'Draw 3, keep 3',
      'Hijack (3)',
      'Know-How',
      'Reshuffle',
    ]);
  });
});
