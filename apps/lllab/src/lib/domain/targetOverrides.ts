import type {
  ConfigAxes,
  JointConfigDetail,
  JointRecord,
  PlayerCell,
  TargetCurvePoint,
  TargetOpt,
} from './schemas';

const PLAYERS = [2, 3, 4, 5] as const;

const clamp = (x: number, lo: number, hi: number): number => Math.max(lo, Math.min(hi, x));
const round2 = (x: number): number => Math.round(x * 100) / 100;
const round3 = (x: number): number => Math.round(x * 1000) / 1000;
const round4 = (x: number): number => Math.round(x * 10_000) / 10_000;
const avg = (arr: readonly number[]): number =>
  arr.reduce((a, b) => a + b, 0) / Math.max(1, arr.length);

const PROBIT_05 = -1.6448536;
const PROBIT_10 = -1.2815516;
const PROBIT_50 = 0.0;
const PROBIT_90 = 1.2815516;
const PROBIT_95 = 1.6448536;

function stdNormalCdf(z: number): number {
  const sign = z < 0 ? -1 : 1;
  const x = Math.abs(z) / Math.SQRT2;
  const t = 1 / (1 + 0.3275911 * x);
  const erf =
    1 -
    ((((1.061405429 * t - 1.453152027) * t + 1.421413741) * t - 0.284496736) * t + 0.254829592) *
      t *
      Math.exp(-x * x);
  return 0.5 * (1 + sign * erf);
}

/**
 * Piecewise-linear probit-space exceedance `P(Y >= threshold)` across the 5 calibrated CQR knots
 * `(Q05, Q10, Q50, Q90, Q95)`, matching `crates/lablife-audience` verbatim.
 */
function exceedanceFromCalibratedQuantiles(
  threshold: number,
  q05: number,
  q10: number,
  q50: number,
  q90: number,
  q95: number,
): number {
  const k05 = q05;
  const k10 = Math.max(k05 + 0.015, q10);
  const k50 = Math.max(k10 + 0.03, q50);
  const k90 = Math.max(k50 + 0.03, q90);
  const k95 = Math.max(k90 + 0.015, q95);

  let z: number;
  if (threshold <= k05) {
    const tailSlope = (PROBIT_10 - PROBIT_05) / Math.max(0.02, k10 - k05);
    z = PROBIT_05 + (threshold - k05) * Math.min(tailSlope, 12);
  } else if (threshold <= k10) {
    z = PROBIT_05 + ((threshold - k05) / (k10 - k05)) * (PROBIT_10 - PROBIT_05);
  } else if (threshold <= k50) {
    z = PROBIT_10 + ((threshold - k10) / (k50 - k10)) * (PROBIT_50 - PROBIT_10);
  } else if (threshold <= k90) {
    z = PROBIT_50 + ((threshold - k50) / (k90 - k50)) * (PROBIT_90 - PROBIT_50);
  } else if (threshold <= k95) {
    z = PROBIT_90 + ((threshold - k90) / (k95 - k90)) * (PROBIT_95 - PROBIT_90);
  } else {
    const tailSlope = (PROBIT_95 - PROBIT_90) / Math.max(0.02, k95 - k90);
    z = PROBIT_95 + (threshold - k95) * Math.min(tailSlope, 12);
  }
  return clamp(1 - stdNormalCdf(z), 0, 1);
}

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

export function effectiveKnowHow(
  slot: string,
  khOv?: string,
): '' | 'remove-only' | 'remove-and-draw' {
  if (slot === 'know-how') return '';
  if (slot === 'deviance') return khOv === 'remove-only' ? 'remove-only' : 'remove-and-draw';
  return khOv === 'remove-and-draw' ? 'remove-and-draw' : 'remove-only';
}

export function effectiveDeckExhaustion(deck?: string): 'reshuffle' | 'no-reshuffle-sd' {
  return deck === 'no-reshuffle-sd' ? 'no-reshuffle-sd' : 'reshuffle';
}

export function effectiveMoveSteps(_ms?: string): '5' {
  return '5';
}

export function effectivePowerUse(pu?: string): 'mandatory' | 'optional' {
  return pu === 'optional' ? 'optional' : 'mandatory';
}

export function effectiveFreshHex(fh?: string): 'off' | 'once-per-turn' | 'exclude-turn-start' {
  if (fh === 'once-per-turn') return 'once-per-turn';
  if (fh === 'exclude-turn-start') return 'exclude-turn-start';
  return 'off';
}

export function effectiveGoalSwap(
  voidRule: string,
  gs?: string,
): 'blind-top' | 'draw2-pick1' | 'crossroads3' {
  if (voidRule !== 'optional-swap') return 'blind-top';
  if (gs === 'draw2-pick1') return 'draw2-pick1';
  if (gs === 'crossroads3') return 'crossroads3';
  return 'blind-top';
}

export function effectiveMarketMode(m?: string): 'blind-deck' | 'open-2' | 'open-3' {
  if (m === 'open-2') return 'open-2';
  if (m === 'open-3') return 'open-3';
  return 'blind-deck';
}

export function effectiveChaptersMode(
  c?: string,
): 'off' | 'midlife-50' | 'late-twist-66' | 'three-act-33-66' {
  if (c === 'midlife-50' || c === 'late-twist-66' || c === 'three-act-33-66') return c;
  return 'off';
}

export function effectiveSideHustleMode(
  s?: string,
): 'off' | 'luck-only' | 'know-how-only' | 'greed-only' {
  if (s === 'luck-only' || s === 'know-how-only' || s === 'greed-only') return s;
  return 'off';
}

export function effectiveGreedReinvention(g?: string): 'off' | 'on' {
  return g === 'on' ? 'on' : 'off';
}

export function effectiveLastLapFinale(l?: string): 'off' | 'on' {
  return l === 'on' ? 'on' : 'off';
}

export function effectiveMidStridePlay(m?: string): 'off' | 'on' {
  return m === 'on' ? 'on' : 'off';
}

export function effectiveCreativityMode(
  marketMode: string,
  c?: string,
): 'board-only' | 'board-or-market' {
  return marketMode !== 'blind-deck' && c === 'board-or-market' ? 'board-or-market' : 'board-only';
}

export function effectiveFaithMode(f?: string): 'own-goal-only' | 'table-goal-fallback' {
  return f === 'table-goal-fallback' ? 'table-goal-fallback' : 'own-goal-only';
}

export function effectiveTwoPlayerMode(
  tp?: string,
): 'standard' | 'twin-explorers-min' | 'twin-explorers-sum' {
  if (tp === 'twin-explorers-min' || tp === 'twin-explorers-sum') return tp;
  return 'standard';
}

/**
 * Normalizes a `ConfigAxes` object into a plain JSON-safe object (zero `undefined` fields)
 * containing every canonical axis expected by Rust `RulesetAxes` & `priority-requests.json`.
 */
export function canonicalizeAxesForPriorityQueue(axes: ConfigAxes): ConfigAxes {
  const effMkt = effectiveMarketMode(axes.market_mode);
  const rawGs = effectiveGoalSwap(axes.void_rule, axes.goal_swap);
  const effGs = effMkt !== 'blind-deck' && rawGs === 'crossroads3' ? 'draw2-pick1' : rawGs;
  const effSlot = axes.sanctuary_slot;
  const effLuck =
    effSlot === 'luck' ? 'sanctuary' : axes.luck === 'sanctuary' ? 'draw2-keep3' : axes.luck;
  const effSm = effSlot === 'none' ? 'none' : axes.sanctuary_mode;
  return {
    board: axes.board,
    turn_order: axes.turn_order,
    hazards: axes.hazards,
    void_rule: axes.void_rule,
    hazard_move: axes.hazard_move,
    luck: effLuck,
    sanctuary_slot: effSlot,
    sanctuary_mode: effSm,
    command: axes.command,
    rules_weight: axes.rules_weight,
    know_how_override: effectiveKnowHow(effSlot, axes.know_how_override),
    deck_exhaustion: effectiveDeckExhaustion(axes.deck_exhaustion),
    move_steps: effectiveMoveSteps(axes.move_steps),
    power_use: effectivePowerUse(axes.power_use),
    fresh_hex: effectiveFreshHex(axes.fresh_hex),
    goal_swap: effGs,
    market_mode: effMkt,
    chapters_mode: effectiveChaptersMode(axes.chapters_mode),
    side_hustle_mode: effectiveSideHustleMode(axes.side_hustle_mode),
    greed_reinvention: effectiveGreedReinvention(axes.greed_reinvention),
    last_lap_finale: effectiveLastLapFinale(axes.last_lap_finale),
    mid_stride_play: effectiveMidStridePlay(axes.mid_stride_play),
    creativity_mode: effectiveCreativityMode(effMkt, axes.creativity_mode),
    faith_mode: effectiveFaithMode(axes.faith_mode),
    two_player_mode: effectiveTwoPlayerMode(axes.two_player_mode),
  };
}

/**
 * Canonical 26-segment deduplication key matching Rust's `lablife_lab::surrogate::semantic_cell_key`.
 */
export function semanticPriorityCellKey(axes: ConfigAxes, players: number, target: number): string {
  const c = canonicalizeAxesForPriorityQueue(axes);
  return [
    c.board,
    c.turn_order,
    c.hazards,
    c.void_rule,
    c.hazard_move,
    c.luck,
    c.sanctuary_slot,
    c.sanctuary_mode,
    c.command,
    c.know_how_override ?? '',
    c.deck_exhaustion ?? 'reshuffle',
    c.move_steps ?? '5',
    c.power_use ?? 'mandatory',
    c.fresh_hex ?? 'off',
    c.goal_swap ?? 'blind-top',
    c.market_mode ?? 'blind-deck',
    c.chapters_mode ?? 'off',
    c.side_hustle_mode ?? 'off',
    c.greed_reinvention ?? 'off',
    c.last_lap_finale ?? 'off',
    c.mid_stride_play ?? 'off',
    c.creativity_mode ?? 'board-only',
    c.faith_mode ?? 'own-goal-only',
    c.two_player_mode ?? 'standard',
    String(players),
    String(target),
  ].join('|');
}

function pointBggDelta(pt: TargetCurvePoint): number {
  if (pt.bggDelta !== undefined) return pt.bggDelta;
  // Exact inverse of joint_p = 0.55 * pm + 0.45 * ((7.4 + bggDelta - 3.0) * 20)
  return (pt.jointP - 0.55 * pt.pm) / 9 - 4.4;
}

export interface TargetOverrideSummary {
  readonly dAi5: number;
  readonly dBgg: number;
  readonly dJoint5: number;
  readonly dTurns: number;
  readonly activeTargets: readonly [number, number, number, number, number];
}

export interface AppliedTargetOverrides {
  readonly record: JointRecord;
  readonly detail: JointConfigDetail | null;
  readonly isOverridden: boolean;
  readonly activeTargets: readonly [number, number, number, number, number] | null;
  readonly overrideSummary: TargetOverrideSummary | null;
}

/**
 * Live recomputes a ruleset's `JointRecord` and `JointConfigDetail` when the user
 * overrides one or more player counts' point targets (`2P..6P`) on the Tuner.
 */
export function applyTargetOverrides(
  record: JointRecord,
  detail: JointConfigDetail | null | undefined,
  overrides: TargetOverrideMap,
): AppliedTargetOverrides {
  const targetOpt = getRecordTargetOpt(record, detail);
  const curves = detail?.targetCurves;

  if (!curves || curves.length === 0) {
    return {
      record,
      detail: detail ?? null,
      isOverridden: false,
      activeTargets: targetOpt ? targetOpt.optimal : null,
      overrideSummary: null,
    };
  }

  const byPlayer = new Map<number, TargetCurvePoint[]>();
  for (const p of PLAYERS) byPlayer.set(p, []);
  for (const pt of curves) {
    byPlayer.get(pt.players)?.push(pt);
  }

  const optPts: TargetCurvePoint[] = [];
  const curPts: TargetCurvePoint[] = [];
  let anyDiff = false;

  for (let i = 0; i < PLAYERS.length; i++) {
    const p = PLAYERS[i]!;
    const pts = byPlayer.get(p) ?? [];
    const optTarget = targetOpt?.optimal[i];
    const optPt =
      (optTarget !== undefined ? pts.find((pt) => pt.target === optTarget) : undefined) ??
      pts.find((pt) => pt.isOpt) ??
      pts[0];
    if (!optPt) {
      return {
        record,
        detail: detail ?? null,
        isOverridden: false,
        activeTargets: targetOpt ? targetOpt.optimal : null,
        overrideSummary: null,
      };
    }
    const desired = overrides[p];
    const curPt =
      (desired !== undefined ? pts.find((pt) => pt.target === desired) : undefined) ?? optPt;
    if (curPt.target !== optPt.target) anyDiff = true;
    optPts.push(optPt);
    curPts.push(curPt);
  }

  const activeTargets: [number, number, number, number, number] = [
    curPts[0]!.target,
    curPts[1]!.target,
    curPts[2]!.target,
    curPts[3]!.target,
    curPts[3]!.target,
  ];

  if (!anyDiff) {
    return {
      record,
      detail: detail ?? null,
      isOverridden: false,
      activeTargets,
      overrideSummary: null,
    };
  }

  const existingCellsByP = new Map((detail?.cells ?? record.cells).map((c) => [c.p, c]));
  const nextCells: PlayerCell[] = curPts.map((pt) => {
    const prev = existingCellsByP.get(pt.players);
    return {
      p: pt.players,
      t: pt.target,
      n: pt.n,
      pm: round2(pt.pm),
      sk: round2(pt.skill),
      pc: round2(pt.pacing),
      ar: round2(pt.arc),
      fr: round2(pt.fairness),
      tr: round2(pt.turns),
      p95: Math.round(pt.p95 ?? prev?.p95 ?? pt.turns * 1.45),
      sd: round2(pt.sdPct),
      ls: round2(pt.lossPct),
      vl: prev?.vl ?? 0,
      de: prev?.de ?? 0,
      ok: pt.pOk >= 0.5,
      se: round2(pt.se),
      ci90: [round2(pt.ci90Lo), round2(pt.ci90Hi)],
      pOk: round3(pt.pOk),
    };
  });

  const baseAi5 = record.ai.eb5 ?? record.ai.eb246;
  const optPmAvg = avg(optPts.map((pt) => pt.pm));
  const curPmAvg = avg(curPts.map((pt) => pt.pm));
  const dAi5 = curPmAvg - optPmAvg;

  const optPm246 = (optPts[0]!.pm + optPts[2]!.pm) / 2;
  const curPm246 = (curPts[0]!.pm + curPts[2]!.pm) / 2;
  const dAi246 = curPm246 - optPm246;

  // Each curve point's `bggDelta` (`g_p · Δx_p`) carries its 1/4 player-count slice weight
  // across `2P..=5P`, so total BGG shift across 2P..5P is the SUM (not average).
  const dBgg = curPts.reduce(
    (acc, pt, i) => acc + (pointBggDelta(pt) - pointBggDelta(optPts[i]!)),
    0,
  );

  const nextEb5 = round2(clamp(baseAi5 + dAi5, 0, 100));
  const nextEb246 = round2(clamp(record.ai.eb246 + dAi246, 0, 100));
  const nextRaw = round2(clamp(record.ai.raw + dAi5, 0, 100));

  const nextCoalition = round3(clamp(record.audience.coalition + dBgg, 3.0, 9.5));
  const nextCqrBgg =
    record.audience.cqrBgg !== undefined
      ? round3(clamp(record.audience.cqrBgg + dBgg, 3.0, 9.5))
      : undefined;
  const nextPrimaryBgg = nextCqrBgg ?? nextCoalition;
  const nextBggNorm = round2(clamp((nextPrimaryBgg - 3.0) * 20, 0, 100));
  const nextJointScore = round2(0.55 * nextEb246 + 0.45 * nextBggNorm);
  const nextJoint5p = round2(0.55 * nextEb5 + 0.45 * nextBggNorm);
  const baseJoint5p = record.jointScore5p ?? record.jointScore;

  const optTurnsAvg = avg(optPts.map((pt) => pt.turns));
  const curTurnsAvg = avg(curPts.map((pt) => pt.turns));
  const dTurns = curTurnsAvg - optTurnsAvg;
  const turnScale = optTurnsAvg > 1 ? curTurnsAvg / optTurnsAvg : 1;

  const nextPoll = (detail?.poll ?? record.audience.poll).map((entry) => {
    const idx = entry.p - 2;
    if (idx < 0 || idx >= PLAYERS.length) return entry;
    const oTurns = optPts[idx]!.turns;
    const cTurns = curPts[idx]!.turns;
    const ratio = oTurns > 1 ? cTurns / oTurns : 1;
    return {
      ...entry,
      min: Math.max(8, Math.round(entry.min * ratio)),
    };
  });

  const nextCohorts = (detail?.cohorts ?? record.audience.cohorts).map((c) => ({
    ...c,
    bgg: round3(clamp(c.bgg + dBgg, 3.0, 9.5)),
  }));

  const nextRecord: JointRecord = {
    ...record,
    okAll: nextCells.every((c) => c.ok),
    ai: {
      ...record.ai,
      raw: nextRaw,
      raw246: nextEb246,
      eb246: nextEb246,
      eb5: nextEb5,
      skill: round2(avg(nextCells.map((c) => c.sk))),
      pacing: round2(avg(nextCells.map((c) => c.pc))),
      arc: round2(avg(nextCells.map((c) => c.ar))),
      fairness: round2(avg(nextCells.map((c) => c.fr))),
      turns: round2(curTurnsAvg),
      p95: Math.round(avg(nextCells.map((c) => c.p95))),
      sdPct: round2(avg(nextCells.map((c) => c.sd))),
      lossPct: round2(avg(nextCells.map((c) => c.ls))),
      vl: round2(avg(nextCells.map((c) => c.vl))),
      ded: round2(avg(nextCells.map((c) => c.de))),
      avgN: Math.round(avg(nextCells.map((c) => c.n))),
    },
    audience: {
      ...record.audience,
      coalition: nextCoalition,
      bggNorm100: nextBggNorm,
      coreBgg: round3(clamp(record.audience.coreBgg + dBgg, 3.0, 9.5)),
      addrBgg: round3(clamp(record.audience.addrBgg + dBgg, 3.0, 9.5)),
      buyerBgg: round3(clamp(record.audience.buyerBgg + dBgg, 3.0, 9.5)),
      strategy24p: round3(clamp(record.audience.strategy24p + dBgg, 3.0, 9.5)),
      social46p: round3(clamp(record.audience.social46p + dBgg, 3.0, 9.5)),
      playTimeMin: Math.max(10, Math.round(record.audience.playTimeMin * turnScale)),
      ...(nextCqrBgg !== undefined ? { cqrBgg: nextCqrBgg } : {}),
      ...(record.audience.cqrCatalogBgg !== undefined
        ? { cqrCatalogBgg: round3(clamp(record.audience.cqrCatalogBgg + dBgg, 3.0, 9.5)) }
        : {}),
      ...(record.audience.cqr80 !== undefined
        ? {
            cqr80: [
              round3(clamp(record.audience.cqr80[0] + dBgg, 3.0, 9.5)),
              round3(clamp(record.audience.cqr80[1] + dBgg, 3.0, 9.5)),
            ] as [number, number],
          }
        : {}),
      ...(record.audience.cqr90 !== undefined
        ? {
            cqr90: [
              round3(clamp(record.audience.cqr90[0] + dBgg, 3.0, 9.5)),
              round3(clamp(record.audience.cqr90[1] + dBgg, 3.0, 9.5)),
            ] as [number, number],
          }
        : {}),
      ...(nextCqrBgg !== undefined &&
      record.audience.cqr80 !== undefined &&
      record.audience.cqr90 !== undefined
        ? (() => {
            const q05 = clamp(record.audience.cqr90[0] + dBgg, 3.0, 9.5);
            const q10 = clamp(record.audience.cqr80[0] + dBgg, 3.0, 9.5);
            const q90 = clamp(record.audience.cqr80[1] + dBgg, 3.0, 9.5);
            const q95 = clamp(record.audience.cqr90[1] + dBgg, 3.0, 9.5);
            const q50 = clamp(nextCqrBgg, q10 + 0.015, q90 - 0.015);
            return {
              probBgg750: round4(exceedanceFromCalibratedQuantiles(7.5, q05, q10, q50, q90, q95)),
              probBgg785: round4(exceedanceFromCalibratedQuantiles(7.85, q05, q10, q50, q90, q95)),
            };
          })()
        : {}),
    },
    jointScore: nextJointScore,
    jointScore5p: nextJoint5p,
  };

  const nextDetail: JointConfigDetail | null = detail
    ? {
        ...detail,
        cells: nextCells,
        cohorts: nextCohorts,
        poll: nextPoll,
      }
    : null;

  return {
    record: nextRecord,
    detail: nextDetail,
    isOverridden: true,
    activeTargets,
    overrideSummary: {
      dAi5: round2(dAi5),
      dBgg: round3(dBgg),
      dJoint5: round2(nextJoint5p - baseJoint5p),
      dTurns: round2(dTurns),
      activeTargets,
    },
  };
}
