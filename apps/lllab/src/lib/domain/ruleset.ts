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
    case 'target_offset': {
      const ladder = extractTargetLadderFromKey(recordKey);
      if (ladder) return ladder;
      return String(axes.target_offset ?? 0);
    }
    case 'board':
    case 'hazard_move':
    case 'fresh_hex':
    case 'goal_swap':
    case 'sanctuary_slot':
    case 'sanctuary_mode':
    case 'luck':
    case 'philosophy_mode':
    case 'command':
    case 'stealth_mode':
    case 'charm_mode':
    case 'chapters_mode':
    case 'side_hustle_mode':
    case 'greed_reinvention':
      return resolveAxisOptionOrDefault(key, axes[key] || undefined);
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
    { text: formatAxisValue('hazard_move', axes.hazard_move) },
  ];
  if (axes.fresh_hex && axes.fresh_hex !== 'off') {
    turn.push({ text: formatAxisValue('fresh_hex', axes.fresh_hex) });
  }
  if (axes.chapters_mode && axes.chapters_mode !== 'off') {
    turn.push({ text: formatAxisValue('chapters_mode', axes.chapters_mode) });
  }

  const hazardsVoid: RulesetDisplayToken[] = [
    {
      text: formatAxisValue('goal_swap', axes.goal_swap || 'draw2-pick1'),
    },
  ];
  if (axes.stealth_mode && axes.stealth_mode !== 'white-only') {
    hazardsVoid.push({
      text: formatAxisValue('stealth_mode', axes.stealth_mode),
      swatch: POWER_HUES.stealth,
    });
  }
  if (axes.charm_mode && axes.charm_mode !== 'flip-only') {
    hazardsVoid.push({
      text: formatAxisValue('charm_mode', axes.charm_mode),
      swatch: POWER_HUES.charm,
    });
  }

  const powersEndgame: RulesetDisplayToken[] = [];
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
  if (axes.sanctuary_slot !== 'luck') {
    powersEndgame.push({ text: formatAxisValue('luck', axes.luck), swatch: POWER_HUES.luck });
  }
  if (
    axes.sanctuary_slot !== 'philosophy' &&
    axes.philosophy_mode &&
    axes.philosophy_mode !== 'discard-blind-top'
  ) {
    powersEndgame.push({
      text: formatAxisValue('philosophy_mode', axes.philosophy_mode),
      swatch: POWER_HUES.philosophy,
    });
  }
  powersEndgame.push({
    text: formatAxisValue('command', axes.command),
    swatch: POWER_HUES.command,
  });
  if (axes.side_hustle_mode && axes.side_hustle_mode !== 'off') {
    powersEndgame.push({ text: formatAxisValue('side_hustle_mode', axes.side_hustle_mode) });
  }
  if (axes.greed_reinvention === 'on') {
    powersEndgame.push({
      text: formatAxisValue('greed_reinvention', 'on'),
      swatch: POWER_HUES.greed,
    });
  }

  return { turn, hazardsVoid, powersEndgame };
}

export function formatRulesetRowLabel(axes: ConfigAxes): string {
  const lines = formatRulesetLines(axes);
  return [...lines.turn, ...lines.hazardsVoid, ...lines.powersEndgame]
    .map((t) => t.text)
    .join(' · ');
}
