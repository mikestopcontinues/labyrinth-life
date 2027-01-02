import { describe, expect, test } from 'vitest';
import {
  ALLOW_NEGATIVE_SCORES,
  AXIS_BY_ID,
  AXIS_BY_SWEEP_KEY,
  AXIS_CATALOG,
  AXIS_OPTION_VALUES,
  CANONICAL_CORRIDOR_COLOR,
  CANONICAL_POWER_META,
  CANONICAL_RULESET_SPEC,
  CANONICAL_SEAT_COLORS,
  CARD_DEFAULT_INNER_RADIUS,
  CARD_DEFAULT_OUTER_RADIUS,
  CARD_INNER_R,
  CARD_OUTER_R,
  COMPACT_AXIS_SHORT_KEYS,
  corridorsForKey,
  DEAD_END_PENALTY,
  decodeCompactRulesetParams,
  decodeRulesetUrlDiff,
  EIGHT_SHOWCASE_PAIRS,
  encodeCompactRulesetParams,
  encodeRulesetUrlDiff,
  extractRulesetAxisValues,
  getAxisOption,
  getPowerThemeMeta,
  getStaticCardCorridorPaths,
  HUE_PAIRED_ORDER,
  INITIAL_HAND_SIZE,
  MATCH_POINTS,
  MISMATCH_POINTS,
  normalizeAxisOption,
  OPTIONAL_SWEEP_AXIS_KEYS,
  PRINT_CARD_LAYOUT,
  resolveAxisOptionOrDefault,
  resolveAxisSpec,
  RULESET_ENUM_VALUES,
  RULESET_FIELD_CATALOG,
  RULESET_SCHEMA_VERSION,
  STANDARD_CARD_LAYOUT,
  STEPS_PER_MOVE,
  SWEEP_AXIS_OPTION_VALUES,
  VOID_PENALTY,
  type DefenseSlot,
  type LuckMode,
  type PhilosophyMode,
  type RulesetSpec,
  type SanctuaryScope,
} from './index';

describe('@lablife/contract generated single-source-of-truth', () => {
  test('exposes v4 baked constants and canonical Card_N print and interactive geometry', () => {
    expect(RULESET_SCHEMA_VERSION).toBe(4);
    expect(STEPS_PER_MOVE).toBe(5);
    expect(INITIAL_HAND_SIZE).toBe(5);
    expect(MATCH_POINTS).toBe(3);
    expect(MISMATCH_POINTS).toBe(0);
    expect(DEAD_END_PENALTY).toBe(-1);
    expect(VOID_PENALTY).toBe(-1);
    expect(ALLOW_NEGATIVE_SCORES).toBe(false);

    expect(CARD_OUTER_R).toBe(100);
    expect(CARD_INNER_R / CARD_OUTER_R).toBeCloseTo(
      CARD_DEFAULT_INNER_RADIUS / CARD_DEFAULT_OUTER_RADIUS,
      10,
    );
    expect(STANDARD_CARD_LAYOUT.cornerVertices).toHaveLength(6);
    expect(STANDARD_CARD_LAYOUT.powerShoulderGussetPaths).toHaveLength(4);
    expect(STANDARD_CARD_LAYOUT.powerShoulderInsideGussetPaths).toHaveLength(2);
    expect(PRINT_CARD_LAYOUT.outerRadius).toBe(CARD_DEFAULT_OUTER_RADIUS);
    expect(PRINT_CARD_LAYOUT.innerRadius).toBe(CARD_DEFAULT_INNER_RADIUS);

    const paths = getStaticCardCorridorPaths(['wall', 'fork', 'loop', 'west', 'east', 'fork']);
    expect(paths).toHaveLength(12); // 0 + 3 + 2 + 2 + 2 + 3
  });

  test('exposes all 16 canonical powers with corrected OKLCH hues, icons, and unified corridor gray', () => {
    expect(HUE_PAIRED_ORDER).toHaveLength(16);
    expect(EIGHT_SHOWCASE_PAIRS).toHaveLength(8);
    expect(CANONICAL_SEAT_COLORS).toHaveLength(6);
    expect(CANONICAL_CORRIDOR_COLOR).toBe('oklch(66% 0.005 180)');

    expect(CANONICAL_POWER_META['wit']?.hueDeg).toBe(97.2);
    expect(CANONICAL_POWER_META['gusto']?.hueDeg).toBe(203.1);
    expect(CANONICAL_POWER_META['know-how']?.hueDeg).toBe(203.1);

    for (const id of HUE_PAIRED_ORDER) {
      const meta = getPowerThemeMeta(id);
      expect(meta).toBeDefined();
      expect(meta).toBe(CANONICAL_POWER_META[id]);
      expect(meta?.hex).toMatch(/^#[0-9a-f]{6}$/i);
      expect(meta?.iconPath.length).toBeGreaterThan(20);
    }

    expect(getPowerThemeMeta('WIT')?.hueDeg).toBe(97.2);
    expect(getPowerThemeMeta('toString')).toBeUndefined();
    expect(getPowerThemeMeta('constructor')).toBeUndefined();
    expect(getPowerThemeMeta('__proto__')).toBeUndefined();
    expect(corridorsForKey('sample-card')).toHaveLength(6);
  });

  test('encodes and decodes compact 14-axis URL params safely', () => {
    expect(AXIS_CATALOG.groups).toHaveLength(4);
    expect(AXIS_CATALOG.axes).toHaveLength(14);
    expect(OPTIONAL_SWEEP_AXIS_KEYS).toHaveLength(8);
    expect(AXIS_BY_ID['chapters']?.shortKey).toBe('ch');

    const defaultKitEncoded = encodeCompactRulesetParams({
      kit: 'open',
      overrides: {
        board: 'open',
        chapters: 'midlife-50',
        'side-hustle': 'luck-only',
      },
    });
    expect(defaultKitEncoded.get('kit')).toBe('open');
    expect(defaultKitEncoded.get('bd')).toBeNull();
    expect(defaultKitEncoded.get('ch')).toBe('midlife-50');
    expect(defaultKitEncoded.get('sh')).toBe('luck-only');
    expect(decodeCompactRulesetParams(defaultKitEncoded)).toEqual({
      kit: 'open',
      overrides: {
        chapters: 'midlife-50',
        'side-hustle': 'luck-only',
      },
    });

    const pm18Encoded = encodeCompactRulesetParams({
      kit: 'pm18',
      overrides: {
        board: 'open',
        chapters: 'midlife-50',
      },
    });
    expect(pm18Encoded.get('kit')).toBe('pm18');
    expect(pm18Encoded.get('bd')).toBe('open');
    expect(pm18Encoded.get('ch')).toBe('midlife-50');

    const withBaseline = encodeCompactRulesetParams(
      {
        kit: 'pm18',
        overrides: {
          board: 'pm18',
          chapters: 'off',
        },
      },
      { baselineDefaults: { board: 'pm18', chapters: 'midlife-50' } },
    );
    expect(withBaseline.get('bd')).toBeNull();
    expect(withBaseline.get('ch')).toBe('off');

    const dirty = new URLSearchParams(
      'kit=bad%20kit!&ch=bogus&unknown=1&sm=self-or-perimeter&gr=true&ca=peek-and-swap',
    );
    expect(decodeCompactRulesetParams(dirty, 'open')).toEqual({
      kit: 'open',
      overrides: {
        'sanctuary-mode': 'self-or-perim',
        'greed-reinvention': 'on',
        charm: 'peek-and-swap',
      },
    });
  });

  test('exposes canonical alias normalization, 11-field catalog, and prototype-safe lookups', () => {
    expect(resolveAxisSpec('stealth_mode')?.id).toBe('stealth');
    expect(resolveAxisSpec('ca')?.sweepKey).toBe('charm_mode');
    expect(resolveAxisSpec('nonexistent')).toBeUndefined();

    expect(normalizeAxisOption('sanctuary_mode', 'self-and-perimeter')).toBe('self-and-perim');
    expect(normalizeAxisOption('greed_reinvention', 'false')).toBe('off');
    expect(normalizeAxisOption('board', 'pm9')).toBeUndefined();
    expect(normalizeAxisOption('command', 'pos3')).toBeUndefined();
    expect(normalizeAxisOption('sanctuary_slot', 'deviance')).toBeUndefined();

    expect(getAxisOption('charm', 'peek-and-swap')?.value).toBe('peek-and-swap');
    expect(getAxisOption('unknown-axis', 'peek-and-swap')).toBeUndefined();

    expect(resolveAxisOptionOrDefault('philosophy_mode', undefined)).toBe('discard-blind-top');
    expect(resolveAxisOptionOrDefault('philosophy_mode', 'keep-goal-hand')).toBe('keep-goal-hand');
    expect(resolveAxisOptionOrDefault('philosophy_mode', 'bogus')).toBe('discard-blind-top');

    expect(AXIS_OPTION_VALUES.command).toEqual(['canon5', 'canon3', 'hijack3']);
    expect(SWEEP_AXIS_OPTION_VALUES.sanctuary_mode).not.toContain('none');
    expect(SWEEP_AXIS_OPTION_VALUES.luck).not.toContain('sanctuary');
    expect(SWEEP_AXIS_OPTION_VALUES.philosophy_mode).not.toContain('sanctuary');
    expect(AXIS_OPTION_VALUES.sanctuary_mode).toContain('none');
    expect(AXIS_OPTION_VALUES.luck).toContain('sanctuary');
    expect(AXIS_OPTION_VALUES.philosophy_mode).toContain('sanctuary');
    expect(AXIS_BY_SWEEP_KEY.stealth_mode.sweepKey).toBe('stealth_mode');

    expect(RULESET_FIELD_CATALOG.fields).toHaveLength(11);
    expect(Object.keys(CANONICAL_RULESET_SPEC)).toHaveLength(11);
    expect(RULESET_ENUM_VALUES.command).toEqual(['canon5', 'canon3', 'hijack3']);
    expect(RULESET_ENUM_VALUES.goalSwap).toEqual([
      'blind-top',
      'draw2-pick1',
      'draw1-pick-hand',
      'keep-goal-hand',
    ]);
    expect(RULESET_ENUM_VALUES.board).toEqual(['open', 'pm18']);

    // Prototype-key safety
    expect(resolveAxisSpec('toString')).toBeUndefined();
    expect(resolveAxisSpec('constructor')).toBeUndefined();
    expect(normalizeAxisOption('board', 'constructor')).toBeUndefined();
    expect(getAxisOption('board', 'valueOf')).toBeUndefined();
    expect(resolveAxisOptionOrDefault('board', 'toString')).toBe('open');
    expect(decodeCompactRulesetParams(new URLSearchParams('bd=constructor&toString=open'))).toEqual(
      { kit: 'open', overrides: {} },
    );
  });

  test('round-trips EVERY one of the 14 axes and all 107 DefenseSlot states losslessly with zero rx', () => {
    expect(COMPACT_AXIS_SHORT_KEYS).toHaveLength(AXIS_CATALOG.axes.length);
    expect(new Set(COMPACT_AXIS_SHORT_KEYS)).toEqual(
      new Set(AXIS_CATALOG.axes.map((axis) => axis.shortKey)),
    );

    for (const axis of AXIS_CATALOG.axes) {
      for (const opt of axis.options) {
        const params = encodeCompactRulesetParams(
          {
            kit: 'pm18',
            overrides: { [axis.id]: opt.value },
            target: 24,
          },
          { defaultKit: 'open' },
        );
        expect(params.get(axis.shortKey)).toBe(opt.value);
        expect(params.get('target')).toBe('24');

        const decoded = decodeCompactRulesetParams(params, 'open');
        expect(decoded.kit).toBe('pm18');
        expect(decoded.overrides[axis.id]).toBe(opt.value);
        expect(decoded.target).toBe(24);
      }
    }

    const base: RulesetSpec = CANONICAL_RULESET_SPEC;
    const custom: RulesetSpec = {
      board: 'pm18',
      hazardMove: 'ricochet',
      freshHex: 'once-per-turn',
      goalSwap: 'draw1-pick-hand',
      defense: {
        slot: 'philosophy',
        sanctuary: 'self-and-card',
        luck: 'replace-hand',
      },
      command: 'canon5',
      stealth: 'local-teleport',
      charm: 'peek-and-swap',
      chapters: 'three-act-33-66',
      sideHustle: 'know-how-only',
      greedReinvention: false,
    };

    const encoded = encodeRulesetUrlDiff(custom, base);
    expect(encoded.axisParams).toEqual({
      bd: 'pm18',
      hm: 'ricochet',
      fh: 'once-per-turn',
      gs: 'draw1-pick-hand',
      ss: 'philosophy',
      sm: 'self-and-card',
      lk: 'replace-hand',
      cm: 'canon5',
      st: 'local-teleport',
      ca: 'peek-and-swap',
      ch: 'three-act-33-66',
      sh: 'know-how-only',
      gr: 'off',
    });
    const decoded = decodeRulesetUrlDiff(encoded, base);
    expect(decoded.invalidTokens).toEqual([]);
    expect(decoded.spec).toEqual(custom);
    expect(extractRulesetAxisValues(custom)['sanctuary-slot']).toBe('philosophy');
    expect(extractRulesetAxisValues(custom).philosophy).toBe('sanctuary');

    // Every DefenseSlot transition across all 107 states round-trips against multiple bases
    const scopes: readonly SanctuaryScope[] = SWEEP_AXIS_OPTION_VALUES.sanctuary_mode;
    const lucks: readonly LuckMode[] = SWEEP_AXIS_OPTION_VALUES.luck;
    const phils: readonly PhilosophyMode[] = SWEEP_AXIS_OPTION_VALUES.philosophy_mode;

    const defenses: DefenseSlot[] = [];
    for (const luck of lucks) {
      for (const philosophy of phils) {
        defenses.push({ slot: 'none', luck, philosophy });
      }
    }
    for (const sanctuary of scopes) {
      for (const luck of lucks) {
        for (const philosophy of phils) {
          defenses.push({ slot: 'know-how', sanctuary, luck, philosophy });
        }
      }
    }
    for (const sanctuary of scopes) {
      for (const philosophy of phils) {
        defenses.push({ slot: 'luck', sanctuary, philosophy });
      }
    }
    for (const sanctuary of scopes) {
      for (const luck of lucks) {
        defenses.push({ slot: 'philosophy', sanctuary, luck });
      }
    }
    expect(defenses).toHaveLength(107);

    const bases: readonly RulesetSpec[] = [
      base,
      { ...base, defense: { slot: 'none', luck: 'draw2-keep3', philosophy: 'keep-goal-hand' } },
      { ...base, defense: { slot: 'luck', sanctuary: 'card-only', philosophy: 'keep-goal-hand' } },
      { ...base, defense: { slot: 'philosophy', sanctuary: 'card-only', luck: 'replace-hand' } },
    ];
    for (const ref of bases) {
      for (const defense of defenses) {
        const target: RulesetSpec = { ...ref, defense };
        const diff = encodeRulesetUrlDiff(target, ref);
        const rt = decodeRulesetUrlDiff(diff, ref);
        expect(rt.invalidTokens).toEqual([]);
        expect(rt.spec).toEqual(target);
      }
    }

    // Invalid tokens reported cleanly without throwing
    const bad = decodeRulesetUrlDiff(
      { axisParams: { bd: 'pm9', cm: 'canon3', ch: '', sm: 'perim-only' } },
      base,
    );
    expect(bad.spec.command).toBe('canon3');
    expect(bad.invalidTokens).toEqual(['bd=pm9', 'sm=perim-only', 'ch=']);

    // Direct sentinel overrides without `ss`, plus conflicting overrides alongside explicit `ss`
    const toLuck = decodeRulesetUrlDiff({ axisParams: { lk: 'sanctuary' } }, base);
    expect(toLuck.spec.defense.slot).toBe('luck');
    const toPhil = decodeRulesetUrlDiff({ axisParams: { ph: 'sanctuary' } }, base);
    expect(toPhil.spec.defense.slot).toBe('philosophy');
    const toNone = decodeRulesetUrlDiff({ axisParams: { sm: 'none' } }, base);
    expect(toNone.spec.defense.slot).toBe('none');
    const fromNoneScope = decodeRulesetUrlDiff({ axisParams: { sm: 'card-only' } }, toNone.spec);
    expect(fromNoneScope.spec.defense).toEqual({
      slot: 'know-how',
      sanctuary: 'card-only',
      luck: 'draw3-keep3',
      philosophy: 'discard-blind-top',
    });
    const fromLuckOverride = decodeRulesetUrlDiff(
      { axisParams: { lk: 'draw2-keep3' } },
      toLuck.spec,
    );
    expect(fromLuckOverride.spec.defense.slot).toBe('know-how');
    const fromPhilOverride = decodeRulesetUrlDiff(
      { axisParams: { ph: 'keep-goal-hand' } },
      toPhil.spec,
    );
    expect(fromPhilOverride.spec.defense.slot).toBe('know-how');
    const slotWins = decodeRulesetUrlDiff({ axisParams: { ss: 'luck', lk: 'draw2-keep3' } }, base);
    expect(slotWins.spec.defense.slot).toBe('luck');
    const slotWinsPhil = decodeRulesetUrlDiff(
      { axisParams: { ss: 'philosophy', ph: 'keep-goal-hand' } },
      base,
    );
    expect(slotWinsPhil.spec.defense.slot).toBe('philosophy');
    const slotWinsNone = decodeRulesetUrlDiff(
      { axisParams: { ss: 'none', sm: 'card-only' } },
      base,
    );
    expect(slotWinsNone.spec.defense.slot).toBe('none');
    const greedOn = decodeRulesetUrlDiff(
      { axisParams: { gr: 'on' } },
      { ...base, greedReinvention: false },
    );
    expect(greedOn.spec.greedReinvention).toBe(true);

    // omitDefaultKit, invalid override skipped, and invalid target dropped cleanly
    const omitted = encodeCompactRulesetParams(
      { kit: 'open', overrides: { board: 'bogus', chapters: 'midlife-50' }, target: 999 },
      { omitDefaultKit: true },
    );
    expect(omitted.get('kit')).toBeNull();
    expect(omitted.get('bd')).toBeNull();
    expect(omitted.get('target')).toBeNull();
    expect(omitted.get('ch')).toBe('midlife-50');
    expect(decodeCompactRulesetParams(new URLSearchParams('ch=midlife-50&target=999'))).toEqual({
      kit: 'open',
      overrides: { chapters: 'midlife-50' },
    });
    expect(decodeCompactRulesetParams(new URLSearchParams('target=abc'))).toEqual({
      kit: 'open',
      overrides: {},
    });
    expect(decodeCompactRulesetParams(new URLSearchParams(''))).toEqual({
      kit: 'open',
      overrides: {},
    });
  });
});
