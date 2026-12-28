import { getAxisOption, resolveAxisOptionOrDefault } from '@lablife/contract';
import { POWER_HUES, type EditableAxisKey } from './rulesetMetadata';
import type { ConfigAxes } from './schemas';

export * from './rulesetMetadata';
export * from './rulesetMetricGuide';

export function extractTargetLadderFromKey(recordKey?: string): string | null {
  if (!recordKey) return null;
  const lastSeg = recordKey.split('|').at(-1) ?? '';
  if (lastSeg === 'opt') return 'opt';
  const match = /-to-(.+)$/.exec(lastSeg);
  return match?.[1] ? match[1] : null;
}

export function readAxisValue(axes: ConfigAxes, key: EditableAxisKey, recordKey?: string): string {
  switch (key) {
    case 'move_steps':
      return '5';
    case 'target_offset': {
      const ladder = extractTargetLadderFromKey(recordKey);
      if (ladder) return ladder;
      return String(axes.target_offset ?? 0);
    }
    case 'goal_swap':
      if (axes.void_rule !== 'optional-swap') return 'blind-top';
      return resolveAxisOptionOrDefault('goal_swap', axes.goal_swap);
    case 'know_how_override':
      return axes.know_how_override || 'default';
    case 'board':
    case 'turn_order':
    case 'hazards':
    case 'void_rule':
    case 'hazard_move':
    case 'luck':
    case 'sanctuary_slot':
    case 'sanctuary_mode':
    case 'command':
    case 'deck_exhaustion':
    case 'power_use':
    case 'fresh_hex':
    case 'market_mode':
    case 'chapters_mode':
    case 'side_hustle_mode':
    case 'greed_reinvention':
    case 'last_lap_finale':
    case 'mid_stride_play':
    case 'creativity_mode':
    case 'faith_mode':
    case 'two_player_mode':
      return resolveAxisOptionOrDefault(key, axes[key]);
    default: {
      const exhaustive: never = key;
      return exhaustive;
    }
  }
}

export function readRecordAxisValue(
  record: { readonly key: string; readonly axes: ConfigAxes },
  key: EditableAxisKey,
): string {
  return readAxisValue(record.axes, key, record.key);
}

const NUMERIC_OFFSET_RE = /^-?\d+$/;

export function compareTargetAxisValues(a: string, b: string): number {
  if (a === 'opt' && b === 'opt') return 0;
  if (a === 'opt') return -1;
  if (b === 'opt') return 1;
  const aNum = NUMERIC_OFFSET_RE.test(a);
  const bNum = NUMERIC_OFFSET_RE.test(b);
  if (aNum && bNum) return Number(a) - Number(b);
  if (aNum) return -1;
  if (bNum) return 1;
  return a.localeCompare(b, undefined, { numeric: true });
}

export function formatAxisValue(key: EditableAxisKey, raw: string): string {
  if (key === 'target_offset') {
    if (raw === 'opt') return 'Auto-optimized (2P–5P)';
    if (NUMERIC_OFFSET_RE.test(raw)) {
      const n = Number(raw);
      return n === 0 ? 'T+0 (base)' : n > 0 ? `T+${n}` : `T${n}`;
    }
    const parts = raw.split('-').map((seg) => {
      const m = /^(\d+)p(\d+)$/i.exec(seg);
      return m ? `${m[1]}P=${m[2]}` : seg;
    });
    return parts.join(' · ');
  }
  if (key === 'move_steps') {
    return `${raw} steps`;
  }
  const opt = getAxisOption(key, raw);
  if (!opt) return raw;
  return opt.vector ? `${opt.label} (${opt.vector})` : opt.label;
}

export function formatCompactAxisValue(key: EditableAxisKey, raw: string): string {
  if (key === 'target_offset') {
    if (raw === 'opt') return 'Auto T*';
    if (NUMERIC_OFFSET_RE.test(raw)) {
      const n = Number(raw);
      return n === 0 ? 'T+0' : n > 0 ? `T+${n}` : `T${n}`;
    }
    const nums = raw.split('-').map((seg) => {
      const m = /^\d+p(\d+)$/i.exec(seg);
      return m ? m[1]! : seg;
    });
    return nums.join('/');
  }
  if (key === 'move_steps') return `${raw} steps`;
  const opt = getAxisOption(key, raw);
  if (!opt) return raw;
  return opt.compactLabel ?? opt.vector ?? opt.label;
}

export interface RulesetDisplayToken {
  readonly text: string;
  readonly swatch?: string;
}

export interface RulesetDisplayLines {
  readonly turn: readonly RulesetDisplayToken[];
  readonly hazardsVoid: readonly RulesetDisplayToken[];
  readonly powersEndgame: readonly RulesetDisplayToken[];
}

export function formatRulesetLines(axes: ConfigAxes): RulesetDisplayLines {
  const turn: RulesetDisplayToken[] = [
    { text: formatCompactAxisValue('board', axes.board) },
    { text: formatAxisValue('turn_order', axes.turn_order) },
    {
      text: formatAxisValue('power_use', axes.power_use === 'optional' ? 'optional' : 'mandatory'),
    },
  ];
  if (axes.fresh_hex && axes.fresh_hex !== 'off') {
    turn.push({ text: formatAxisValue('fresh_hex', axes.fresh_hex) });
  }
  if (axes.mid_stride_play === 'on') {
    turn.push({ text: formatAxisValue('mid_stride_play', 'on') });
  }
  if (axes.two_player_mode && axes.two_player_mode !== 'standard') {
    turn.push({ text: formatAxisValue('two_player_mode', axes.two_player_mode) });
  }

  const hazardsVoid: RulesetDisplayToken[] = [
    { text: formatCompactAxisValue('hazards', axes.hazards) },
    { text: formatCompactAxisValue('hazard_move', axes.hazard_move) },
    { text: formatAxisValue('void_rule', axes.void_rule) },
  ];
  if (axes.void_rule === 'optional-swap') {
    hazardsVoid.push({
      text: formatAxisValue('goal_swap', axes.goal_swap ?? 'blind-top'),
    });
  }
  if (axes.market_mode && axes.market_mode !== 'blind-deck') {
    hazardsVoid.push({ text: formatAxisValue('market_mode', axes.market_mode) });
  }

  const powersEndgame: RulesetDisplayToken[] = [
    { text: formatAxisValue('luck', axes.luck), swatch: POWER_HUES.luck },
    { text: formatAxisValue('command', axes.command), swatch: POWER_HUES.command },
  ];
  if (axes.sanctuary_slot !== 'none') {
    const scope =
      axes.sanctuary_mode && axes.sanctuary_mode !== 'none'
        ? ` · ${formatCompactAxisValue('sanctuary_mode', axes.sanctuary_mode)}`
        : '';
    powersEndgame.push({
      text: `${formatAxisValue('sanctuary_slot', axes.sanctuary_slot)}${scope}`,
      swatch: POWER_HUES[axes.sanctuary_slot],
    });
  }
  if (
    axes.sanctuary_slot !== 'know-how' &&
    axes.know_how_override &&
    axes.know_how_override !== 'default'
  ) {
    powersEndgame.push({
      text: formatAxisValue('know_how_override', axes.know_how_override),
      swatch: POWER_HUES['know-how'],
    });
  }
  if (axes.side_hustle_mode && axes.side_hustle_mode !== 'off') {
    powersEndgame.push({ text: formatAxisValue('side_hustle_mode', axes.side_hustle_mode) });
  }
  if (axes.greed_reinvention === 'on') {
    powersEndgame.push({
      text: formatAxisValue('greed_reinvention', 'on'),
      swatch: POWER_HUES.greed,
    });
  }
  if (axes.creativity_mode === 'board-or-market') {
    powersEndgame.push({
      text: formatAxisValue('creativity_mode', 'board-or-market'),
      swatch: POWER_HUES.creativity,
    });
  }
  if (axes.faith_mode === 'table-goal-fallback') {
    powersEndgame.push({
      text: formatAxisValue('faith_mode', 'table-goal-fallback'),
      swatch: POWER_HUES.faith,
    });
  }
  powersEndgame.push({
    text: formatAxisValue('deck_exhaustion', axes.deck_exhaustion || 'reshuffle'),
  });
  if (axes.chapters_mode && axes.chapters_mode !== 'off') {
    powersEndgame.push({ text: formatAxisValue('chapters_mode', axes.chapters_mode) });
  }
  if (axes.last_lap_finale === 'on') {
    powersEndgame.push({ text: formatAxisValue('last_lap_finale', 'on') });
  }

  return { turn, hazardsVoid, powersEndgame };
}

export function formatRulesetRowLabel(axes: ConfigAxes): string {
  const lines = formatRulesetLines(axes);
  return [...lines.turn, ...lines.hazardsVoid, ...lines.powersEndgame]
    .map((t) => t.text)
    .join(' · ');
}
