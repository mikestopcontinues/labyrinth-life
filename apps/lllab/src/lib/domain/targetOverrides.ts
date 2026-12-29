import type {
  AppliedTargetOverrides,
  JointConfigDetail,
  JointRecord,
  TargetOpt,
  TargetOverrideSummary,
} from './schemas';

export type { AppliedTargetOverrides, TargetOverrideSummary };

const PLAYERS = [2, 3, 4, 5] as const;

export type TargetOverrideMap = Partial<Record<number, number>>;

export function getRecordTargetOpt(
  record: JointRecord | null | undefined,
  detail?: JointConfigDetail | null,
): TargetOpt | null {
  return detail?.targetOpt ?? record?.bayes?.targetOpt ?? null;
}

export function isDecoupledTargetRecord(
  record: JointRecord | null | undefined,
  detail?: JointConfigDetail | null,
): boolean {
  if (getRecordTargetOpt(record, detail)) return true;
  return Boolean(record?.key.endsWith('|opt'));
}

export function formatTargetVector(targets: readonly number[], sep = '/'): string {
  return targets.slice(0, PLAYERS.length).join(sep);
}

export function hasActiveTargetAtBound(
  opt: Pick<TargetOpt, 'atBounds'> | null | undefined,
): boolean {
  if (!opt) return false;
  return opt.atBounds.slice(0, PLAYERS.length).some(Boolean);
}

export function monotonicDirectionLabel(targets: readonly number[]): string {
  const active = targets.slice(0, PLAYERS.length);
  if (active.length < 2) return 'monotonic';
  const first = active[0]!;
  const last = active.at(-1)!;
  if (first > last) return 'T₂ ≥ … ≥ T₅';
  if (first < last) return 'T₂ ≤ … ≤ T₅';
  return 'flat';
}

export function targetsEqual(a: readonly number[], b: readonly number[]): boolean {
  const n = Math.min(PLAYERS.length, a.length, b.length);
  if (n === 0) return a.length === b.length;
  for (let i = 0; i < n; i++) {
    if (a[i] !== b[i]) return false;
  }
  return true;
}

export function formatTargetShift(
  base: readonly number[],
  cand: readonly number[],
): {
  readonly changed: boolean;
  readonly deltas: readonly number[];
  readonly compactDelta: string;
} {
  const deltas: number[] = [];
  let changed = false;
  for (let i = 0; i < Math.min(PLAYERS.length, base.length, cand.length); i++) {
    const d = cand[i]! - base[i]!;
    if (d !== 0) changed = true;
    deltas.push(d);
  }
  const compactDelta = deltas
    .map((d) => (d > 0 ? `+${d}` : d < 0 ? `−${Math.abs(d)}` : '0'))
    .join('/');
  return { changed, deltas, compactDelta };
}

/**
 * Strips trailing target summary suffix (`· T*:24/20/18/16` or `[2p24-...]`)
 * when a table already renders a dedicated Targets column.
 */
export function stripTrailingTargetsFromLabel(label: string): string {
  return label
    .replace(/\s*·\s*T\*:?\s*\d+(?:\/\d+){3,4}\s*$/i, '')
    .replace(/\s*\[2p\d+-3p\d+-4p\d+-5p\d+(?:-6p\d+)?\]\s*$/i, '')
    .trim();
}

export function parseTargetsParam(raw: string | undefined): TargetOverrideMap {
  if (!raw) return {};
  const parts = raw.split(',').map((s) => Number(s.trim()));
  if (parts.length !== 4 && parts.length !== 5) return {};
  const out: TargetOverrideMap = {};
  for (let i = 0; i < PLAYERS.length; i++) {
    const val = parts[i]!;
    if (!Number.isInteger(val) || val < 3 || val > 50) return {};
    out[PLAYERS[i]!] = val;
  }
  return out;
}

export function serializeTargetsParam(
  overrides: TargetOverrideMap,
  optTargets: readonly number[] | null | undefined,
): string | undefined {
  if (!optTargets || optTargets.length < PLAYERS.length) return undefined;
  let anyDiff = false;
  const nums: number[] = [];
  for (let i = 0; i < PLAYERS.length; i++) {
    const p = PLAYERS[i]!;
    const optT = optTargets[i]!;
    const curT = overrides[p] ?? optT;
    if (curT !== optT) anyDiff = true;
    nums.push(curT);
  }
  return anyDiff ? nums.join(',') : undefined;
}

/** Converts a client `TargetOverrideMap` into a wire-safe `Record<string, number>` for `POST /api/rules/target-overrides`. */
export function toWireTargetOverrides(overrides: TargetOverrideMap): Record<string, number> {
  const out: Record<string, number> = {};
  for (const p of PLAYERS) {
    const val = overrides[p];
    if (val !== undefined) out[String(p)] = val;
  }
  return out;
}
