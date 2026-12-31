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
    hazard_move: 'ricochet',
    fresh_hex: 'once-per-turn',
    goal_swap: 'draw1-pick-hand',
    sanctuary_slot: 'know-how',
    sanctuary_mode: 'self-and-card',
    luck: 'draw3-keep3',
    philosophy_mode: 'keep-goal-hand',
    command: 'hijack3',
    stealth_mode: 'local-teleport',
    charm_mode: 'peek-and-swap',
    chapters_mode: 'three-act-33-66',
    side_hustle_mode: 'luck-only',
    greed_reinvention: 'on',
    rules_weight: 5,
    target_offset: 2,
    ...overrides,
  };
}

describe('ruleset domain helpers', () => {
  it('exposes powerSwatch callbacks across editable power axes', () => {
    const byKey = new Map(EDITABLE_AXES.map((a) => [a.key, a]));
    expect(byKey.get('luck')?.powerSwatch?.('draw3-keep3')).toBe(POWER_HUES.luck);
    expect(byKey.get('command')?.powerSwatch?.('canon3')).toBe(POWER_HUES.command);
    expect(byKey.get('sanctuary_slot')?.powerSwatch).toBeUndefined();
    expect(byKey.get('philosophy_mode')?.powerSwatch?.('keep-goal-hand')).toBe(
      POWER_HUES.philosophy,
    );
    expect(byKey.get('stealth_mode')?.powerSwatch?.('white-only')).toBe(POWER_HUES.stealth);
    expect(byKey.get('charm_mode')?.powerSwatch?.('flip-only')).toBe(POWER_HUES.charm);
    expect(byKey.get('greed_reinvention')?.powerSwatch?.('on')).toBe(POWER_HUES.greed);
    expect(RULE_CATEGORIES).toHaveLength(5);
    expect(BOARD_OPTIONS).toHaveLength(2);
    expect(METRIC_GUIDE.length).toBeGreaterThan(10);
  });

  it('extracts target ladders from record keys cleanly', () => {
    expect(extractTargetLadderFromKey(undefined)).toBeNull();
    expect(extractTargetLadderFromKey('open|stop|opt')).toBe('opt');
    expect(extractTargetLadderFromKey('open|stop|cfg-to-2p30-3p24-4p21')).toBe('2p30-3p24-4p21');
    expect(extractTargetLadderFromKey('open|stop|plain')).toBeNull();
  });

  it('reads every EditableAxisKey with both populated and default fallback values', () => {
    const full = makeAxes();
    const expected: Record<EditableAxisKey, string> = {
      board: 'open',
      hazard_move: 'ricochet',
      fresh_hex: 'once-per-turn',
      goal_swap: 'draw1-pick-hand',
      sanctuary_slot: 'know-how',
      sanctuary_mode: 'self-and-card',
      luck: 'draw3-keep3',
      philosophy_mode: 'keep-goal-hand',
      command: 'hijack3',
      stealth_mode: 'local-teleport',
      charm_mode: 'peek-and-swap',
      chapters_mode: 'three-act-33-66',
      side_hustle_mode: 'luck-only',
      greed_reinvention: 'on',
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
      board: 'pm18',
      hazard_move: 'stop',
      sanctuary_slot: 'none',
      sanctuary_mode: 'none',
      luck: 'replace-hand',
      command: 'canon5',
      rules_weight: 3,
    };
    expect(readAxisValue(minimal, 'fresh_hex')).toBe('off');
    expect(readAxisValue(minimal, 'goal_swap')).toBe('draw2-pick1');
    expect(readAxisValue(minimal, 'philosophy_mode')).toBe('discard-blind-top');
    expect(readAxisValue(minimal, 'stealth_mode')).toBe('white-only');
    expect(readAxisValue(minimal, 'charm_mode')).toBe('flip-only');
    expect(readAxisValue(minimal, 'chapters_mode')).toBe('off');
    expect(readAxisValue(minimal, 'side_hustle_mode')).toBe('off');
    expect(readAxisValue(minimal, 'greed_reinvention')).toBe('on');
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
    expect(formatAxisValue('board', 'pm18')).toBe('Playmat (18 Loops)');
    expect(formatAxisValue('board', 'unmapped')).toBe('unmapped');

    expect(formatCompactAxisValue('target_offset', 'opt')).toBe('Auto T*');
    expect(formatCompactAxisValue('target_offset', '0')).toBe('T+0');
    expect(formatCompactAxisValue('target_offset', '2')).toBe('T+2');
    expect(formatCompactAxisValue('target_offset', '-3')).toBe('T-3');
    expect(formatCompactAxisValue('target_offset', '2p30-3p24-4p20')).toBe('30/24/20');
    expect(formatCompactAxisValue('target_offset', '2p30-raw')).toBe('30/raw');
    expect(formatCompactAxisValue('hazard_move', 'ricochet')).toBe('Bounce Both');
    expect(formatCompactAxisValue('hazard_move', 'custom')).toBe('custom');
    expect(formatCompactAxisValue('board', 'open')).toBe('Open Table');
    expect(formatCompactAxisValue('board', 'pm18')).toBe('Playmat (18 Loops)');
    expect(formatCompactAxisValue('sanctuary_mode', 'self-and-card')).toBe('Self & Card');
    expect(formatCompactAxisValue('sanctuary_mode', 'custom')).toBe('custom');
    expect(formatCompactAxisValue('luck', 'draw3-keep3')).toBe('Draw 3, Keep 3');
    expect(formatCompactAxisValue('luck', 'unknown')).toBe('unknown');
  });

  it('formats 3-line ruleset summaries and row labels across standard and rich v13 configs', () => {
    const rich = makeAxes();
    const lines = formatRulesetLines(rich);
    expect(lines.turn.map((t) => t.text)).toEqual([
      'Open Table',
      'Bounce Both',
      'Once per Turn',
      'Three-Act (33% & 66%)',
    ]);
    expect(lines.hazardsVoid.map((t) => t.text)).toEqual([
      'Draw 1, Pick Hand',
      'Local Teleport',
      'Peek & Swap',
    ]);
    expect(lines.powersEndgame.map((t) => t.text)).toEqual([
      'Know-How · Self & Card',
      'Draw 3, Keep 3',
      'Keep Goal in Hand',
      'Hijack 3',
      'Luck Only',
      'On',
    ]);
    expect(formatRulesetRowLabel(rich)).toContain('Local Teleport');

    // When sanctuary_slot is 'philosophy', philosophy_mode is omitted; sanctuary_mode 'none' omits scope suffix
    const phSanctuary = makeAxes({
      board: 'pm18',
      hazard_move: 'stop',
      fresh_hex: 'off',
      goal_swap: 'draw2-pick1',
      sanctuary_slot: 'philosophy',
      sanctuary_mode: 'none',
      luck: 'draw2-keep3',
      philosophy_mode: 'sanctuary',
      command: 'canon5',
      stealth_mode: 'white-only',
      charm_mode: 'flip-only',
      chapters_mode: 'off',
      side_hustle_mode: 'off',
      greed_reinvention: 'off',
    });
    const phLines = formatRulesetLines(phSanctuary);
    expect(phLines.turn.map((t) => t.text)).toEqual(['Playmat (18 Loops)', 'Stop']);
    expect(phLines.hazardsVoid.map((t) => t.text)).toEqual(['Draw 2, Pick 1']);
    expect(phLines.powersEndgame.map((t) => t.text)).toEqual([
      'Philosophy',
      'Draw 2, Keep 3',
      'Canonical 5',
    ]);
  });
});
