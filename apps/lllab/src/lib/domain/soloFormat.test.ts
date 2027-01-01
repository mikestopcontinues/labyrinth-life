import { describe, expect, it } from 'vitest';
import { formatSoloVariationSpec, humanizeSoloSwapValue } from './soloFormat';

describe('soloFormat', () => {
  it('parses structured bx/ labels across all 4 crowned solo modes into Multi-Rules-style lines', () => {
    const shadow = formatSoloVariationSpec(
      'bx/shadow-hunt:deck_size=26|goal_entries_to_bank=2|hunter_motion=always-1|open_goal_count=3|stalker_stun_on_match=false|strike_severity=torch-only|target_points=9|torches=3',
    );
    expect(shadow.isStructured).toBe(true);
    expect(shadow.headline).toBe('Target 9 · 26-card deck · 3 torches');
    expect(shadow.ruleTokens).toEqual([
      '2 visits/goal',
      '3 open goals',
      'Hunter steps 1 toward',
      'Lose 1 torch',
    ]);
    expect(shadow.modifierTokens).toEqual(['No Stalker card']);

    const patron = formatSoloVariationSpec(
      'bx/patron-tour:deck_size=26|diva_selfie=false|motion=wandering|open_commissions=2|restless_burn_cards=2|scoring=panorama-3|target_points=13|taste_persona=true',
    );
    expect(patron.headline).toBe('Target 13 · 26-card deck');
    expect(patron.ruleTokens).toContain('Distance (max 3)');
    expect(patron.ruleTokens).toContain('Wandering Patron');
    expect(patron.modifierTokens).toEqual([
      "Patron's Taste",
      'No Selfie turnover',
      'Stall −2 cards',
    ]);

    const twins = formatSoloVariationSpec(
      'bx/the-other-you:collision_rule=lose-life|deck_size=29|follow_steps=4|goal_quota_each=5|muse_on_bank=true|synergy=cross-twin|zero_death_burn_cards=2',
    );
    expect(twins.headline).toBe('5 goals/twin · 29-card deck');
    expect(twins.ruleTokens).toEqual([
      'Orbit link (2–3 hexes)',
      'Follow 4 steps',
      'Cost life / card',
    ]);
    expect(twins.modifierTokens).toEqual(['Twin Muse', 'Deck clock (−2/stall)']);

    const wake = formatSoloVariationSpec(
      'bx/usurpers-wake:deck_size=28|erosion=wake-collapse|obsession=fixed-stun|restless_burn_cards=2|rival_board_mode=gap-pause|rival_race_target=6|win_race_target=12',
    );
    expect(wake.headline).toBe('Race to 12 · 28-card deck · Rival 6 claims');
    expect(wake.ruleTokens).toEqual(['Pause at gaps']);
    expect(wake.modifierTokens).toEqual(['Crumbling tiles', 'Obsession stun', 'Stall −2 cards']);
  });

  it('parses historical wave labels and preserves plain fixture labels verbatim', () => {
    const v7Shadow = formatSoloVariationSpec('v7-shadow/r3-s5-1entry-t12-d30-l3');
    expect(v7Shadow.headline).toBe('Target 12 · 30-card deck · 3 torches');
    expect(v7Shadow.ruleTokens).toEqual(['1 visit/goal']);
    expect(v7Shadow.modifierTokens).toEqual(['Stalker stun']);

    const v7ShadowR2 = formatSoloVariationSpec('v7-shadow/r2-s5-1entry-t11-d30-l3');
    expect(v7ShadowR2.modifierTokens).toEqual(['Stalker stun']);

    const w5NoStun = formatSoloVariationSpec('w5-shadow/s3-s2-1entry-t10-d30-l3');
    const w5Stun = formatSoloVariationSpec('w5-shadow/s5-stalker-stun-1entry-t10-d30-l3');
    expect(w5NoStun.modifierTokens).toEqual(['No Stalker card']);
    expect(w5Stun.modifierTokens).toEqual(['Stalker stun']);
    expect(w5NoStun.allTokens).not.toEqual(w5Stun.allTokens);

    const v7Wake = formatSoloVariationSpec('v7-rival/r3-r4-moatpause-burn2-t12-r4-d30');
    expect(v7Wake.headline).toBe('Target 12 · 30-card deck · Rival 4 claims');
    expect(v7Wake.ruleTokens).toEqual(['Pause at gaps']);
    expect(v7Wake.modifierTokens).toEqual(['Stall −2 cards']);

    const v7Orbit = formatSoloVariationSpec('v7-orbit/r3-o5-muse-zerodeath-53-burn2-d29');
    expect(v7Orbit.headline).toBe('29-card deck');
    expect(v7Orbit.ruleTokens).toEqual(['5-lead / 3-follow']);
    expect(v7Orbit.modifierTokens).toEqual([
      'Twin Muse',
      'Deck-only clock',
      'Deck clock (−2/stall)',
    ]);

    const v7OrbitLives = formatSoloVariationSpec('v7-orbit/alt-o5-muse-lives-53-d32-l3');
    expect(v7OrbitLives.headline).toBe('32-card deck · 3 lives');
    expect(v7OrbitLives.headline).not.toContain('torches');
    expect(v7OrbitLives.ruleTokens).toEqual(['Cost life / card', '5-lead / 3-follow']);

    const w5OrbitLives = formatSoloVariationSpec('w5-orbit/o5-muse-lives-53-d32-l3');
    expect(w5OrbitLives.headline).toBe('32-card deck · 3 lives');
    expect(w5OrbitLives.ruleTokens).toEqual(['Cost life / card', '5-lead / 3-follow']);

    const fixture = formatSoloVariationSpec('uw/e2e-tight-clock');
    expect(fixture.headline).toBe('e2e-tight-clock');
    expect(fixture.isStructured).toBe(false);
  });

  it('handles unknown bx keys, erosion=none, serde swap spellings, and prototype values safely', () => {
    const custom = formatSoloVariationSpec(
      'bx/shadow-hunt:target_points=10|erosion=none|custom_flag=true|constructor=foo',
    );
    expect(custom.headline).toBe('Target 10');
    expect(custom.modifierTokens).toContain('Intact maze');
    expect(custom.modifierTokens).toContain('Custom Flag: On');
    expect(custom.modifierTokens).toContain('Constructor: foo');

    expect(humanizeSoloSwapValue('deck-as-clock(28)')).toBe('28-card deck');
    expect(humanizeSoloSwapValue('separate-clock(24)')).toBe('24-turn clock');
    expect(humanizeSoloSwapValue('distance-scaled(cap=3)')).toBe('Distance-scaled (cap 3)');
    expect(humanizeSoloSwapValue('one-torch-minus1')).toBe('Lose 1 torch & 1 pt');
    expect(humanizeSoloSwapValue('one-torch-only')).toBe('Lose 1 torch');
    expect(humanizeSoloSwapValue('rotate60-cw')).toBe('Spin in place (60°)');
    expect(humanizeSoloSwapValue('score-triggered-one-hex')).toBe('Steps after score');
    expect(humanizeSoloSwapValue('hex-arrow-seek-fast')).toBe('Direct chase');
    expect(humanizeSoloSwapValue('true')).toBe('On');
    expect(humanizeSoloSwapValue('false')).toBe('Off');
    expect(humanizeSoloSwapValue('null')).toBe('None');
    expect(humanizeSoloSwapValue('constructor')).toBe('constructor');
  });
});
