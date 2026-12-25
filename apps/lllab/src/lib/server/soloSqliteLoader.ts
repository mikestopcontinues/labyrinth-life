import 'server-only';
import { existsSync, statSync } from 'node:fs';
import { DatabaseSync } from 'node:sqlite';
import * as v from 'valibot';
import {
  extractCommonSoloChips,
  SOLO_DATASET_META,
  sortSoloTiers,
  type SoloAblationEntry,
  type SoloConfigEntry,
  type SoloDatasetKey,
  type SoloDatasetPayload,
  type SoloRunMeta,
  type SoloTierEval,
} from '~/lib/domain/solo';
import { getSoloDataDir, safeResolve } from './dataRoot';

const RunRowSchema = v.object({
  run_id: v.string(),
  started_at: v.string(),
  git_sha: v.string(),
  host: v.string(),
  games_per_tier: v.number(),
  notes: v.string(),
});

const ConfigScoreRowSchema = v.object({
  config_id: v.string(),
  archetype: v.string(),
  label: v.string(),
  is_control: v.number(),
  config_json: v.string(),
  run_id: v.string(),
  total: v.number(),
  sk: v.number(),
  dr: v.number(),
  tn: v.number(),
  ae: v.number(),
  sf: v.number(),
  mn: v.number(),
  pass_phase0: v.number(),
  notes: v.string(),
});

const EvalRowSchema = v.object({
  config_id: v.string(),
  agent_tier: v.string(),
  num_games: v.number(),
  win_rate: v.number(),
  avg_turns: v.number(),
  avg_progress_norm: v.number(),
  zero_exit_rate: v.number(),
  pure_rotary_rate: v.number(),
  unique_coord_ratio: v.number(),
  charm_cmd_pick_rate: v.number(),
  charm_cmd_offer_rate: v.number(),
  sanctuary_use_rate: v.number(),
  clutch_rate: v.number(),
  walking_dead_frac: v.number(),
  avg_q_gap: v.number(),
  avg_max_no_progress: v.number(),
  min_power_pick_rate: v.number(),
  defeat_reasons_json: v.string(),
  mode_metrics_json: v.string(),
});

const AblationRowSchema = v.object({
  base_config_id: v.string(),
  ablation_config_id: v.string(),
  ablation_kind: v.string(),
  win_rate_delta: v.number(),
  progress_delta: v.number(),
  policy_jsd: v.number(),
  num_seeds: v.number(),
});

const NumberMapSchema = v.record(v.string(), v.number());

function parseNumberMap(rawJson: string): Readonly<Record<string, number>> {
  try {
    const parsed: unknown = JSON.parse(rawJson);
    const res = v.safeParse(NumberMapSchema, parsed);
    return res.success ? res.output : {};
  } catch {
    return {};
  }
}

function parseJsonSafe(rawJson: string): unknown {
  try {
    return JSON.parse(rawJson);
  } catch {
    return null;
  }
}

interface SoloCacheEntry {
  readonly fingerprint: string;
  readonly payload: SoloDatasetPayload;
}

const soloCache = new Map<string, SoloCacheEntry>();

function statSqliteWithWal(absPath: string): { size: number; mtimeMs: number } | null {
  try {
    const dbSt = statSync(absPath);
    if (!dbSt.isFile()) return null;
    let size = dbSt.size;
    let mtimeMs = dbSt.mtimeMs;
    try {
      const walSt = statSync(`${absPath}-wal`);
      size += walSt.size;
      if (walSt.mtimeMs > mtimeMs) mtimeMs = walSt.mtimeMs;
    } catch {
      // -wal absent after checkpoint
    }
    return { size, mtimeMs };
  } catch {
    return null;
  }
}

export function getSoloFingerprint(soloDir = getSoloDataDir()): string {
  const parts: string[] = [];
  for (const key of ['phase1', 'phase0'] as const) {
    const abs = safeResolve(soloDir, SOLO_DATASET_META[key].filename);
    if (!abs) continue;
    const st = statSqliteWithWal(abs);
    if (st) parts.push(`${key}:${st.size}:${Math.floor(st.mtimeMs)}`);
  }
  return parts.join('|') || 'empty';
}

export function loadSoloDatasetFromDir(
  soloDir: string,
  requested?: SoloDatasetKey | null,
): SoloDatasetPayload {
  const available: SoloDatasetKey[] = [];
  for (const key of ['phase1', 'phase0'] as const) {
    const abs = safeResolve(soloDir, SOLO_DATASET_META[key].filename);
    if (abs && existsSync(abs)) available.push(key);
  }

  const chosen: SoloDatasetKey =
    requested && available.includes(requested)
      ? requested
      : (available[0] ?? requested ?? 'phase1');
  const filename = SOLO_DATASET_META[chosen].filename;
  const dbPath = safeResolve(soloDir, filename);

  if (!dbPath || !available.includes(chosen)) {
    return {
      ready: false,
      dataset: chosen,
      availableDatasets: available,
      sourceFile: filename,
      updatedAt: null,
      run: null,
      configs: [],
      ablations: [],
    };
  }

  const st = statSqliteWithWal(dbPath);
  const cacheKey = `${dbPath}|${available.join(',')}`;
  const fp = st ? `${st.size}:${Math.floor(st.mtimeMs)}` : '0';
  const hit = soloCache.get(cacheKey);
  if (hit && hit.fingerprint === fp) {
    return hit.payload;
  }

  const db = new DatabaseSync(dbPath, { readOnly: true });
  try {
    const runRows = db
      .prepare(
        `SELECT run_id, started_at, git_sha, host, games_per_tier, notes
         FROM solo_runs
         ORDER BY started_at DESC
         LIMIT 1`,
      )
      .all();
    const latestRunRaw = runRows[0] ? v.safeParse(RunRowSchema, runRows[0]) : null;
    const run: SoloRunMeta | null =
      latestRunRaw && latestRunRaw.success
        ? {
            runId: latestRunRaw.output.run_id,
            startedAt: latestRunRaw.output.started_at,
            gitSha: latestRunRaw.output.git_sha,
            host: latestRunRaw.output.host,
            gamesPerTier: latestRunRaw.output.games_per_tier,
            notes: latestRunRaw.output.notes,
          }
        : null;

    const targetRunId = run?.runId ?? null;

    const scoreRowsRaw = targetRunId
      ? db
          .prepare(
            `SELECT c.config_id, c.archetype, c.label, c.is_control, c.config_json,
                    s.run_id, s.total, s.sk, s.dr, s.tn, s.ae, s.sf, s.mn, s.pass_phase0, s.notes
             FROM solo_configs c
             JOIN solo_scores s ON s.config_id = c.config_id
             WHERE s.run_id = ?
             ORDER BY s.total DESC, c.config_id ASC`,
          )
          .all(targetRunId)
      : db
          .prepare(
            `SELECT c.config_id, c.archetype, c.label, c.is_control, c.config_json,
                    s.run_id, s.total, s.sk, s.dr, s.tn, s.ae, s.sf, s.mn, s.pass_phase0, s.notes
             FROM solo_configs c
             JOIN solo_scores s ON s.config_id = c.config_id
             ORDER BY s.total DESC, c.config_id ASC`,
          )
          .all();

    const evalRowsRaw = targetRunId
      ? db
          .prepare(
            `SELECT config_id, agent_tier, num_games, win_rate, avg_turns, avg_progress_norm,
                    zero_exit_rate, pure_rotary_rate, unique_coord_ratio,
                    charm_cmd_pick_rate, charm_cmd_offer_rate, sanctuary_use_rate,
                    clutch_rate, walking_dead_frac, avg_q_gap, avg_max_no_progress,
                    min_power_pick_rate, defeat_reasons_json, mode_metrics_json
             FROM solo_evaluations
             WHERE run_id = ?`,
          )
          .all(targetRunId)
      : db
          .prepare(
            `SELECT config_id, agent_tier, num_games, win_rate, avg_turns, avg_progress_norm,
                    zero_exit_rate, pure_rotary_rate, unique_coord_ratio,
                    charm_cmd_pick_rate, charm_cmd_offer_rate, sanctuary_use_rate,
                    clutch_rate, walking_dead_frac, avg_q_gap, avg_max_no_progress,
                    min_power_pick_rate, defeat_reasons_json, mode_metrics_json
             FROM solo_evaluations`,
          )
          .all();

    const evalsByConfig = new Map<string, SoloTierEval[]>();
    for (const raw of evalRowsRaw) {
      const parsed = v.safeParse(EvalRowSchema, raw);
      if (!parsed.success) continue;
      const r = parsed.output;
      const entry: SoloTierEval = {
        agentTier: r.agent_tier,
        numGames: r.num_games,
        winRate: r.win_rate,
        avgTurns: r.avg_turns,
        avgProgressNorm: r.avg_progress_norm,
        zeroExitRate: r.zero_exit_rate,
        pureRotaryRate: r.pure_rotary_rate,
        uniqueCoordRatio: r.unique_coord_ratio,
        charmCmdPickRate: r.charm_cmd_pick_rate,
        charmCmdOfferRate: r.charm_cmd_offer_rate,
        sanctuaryUseRate: r.sanctuary_use_rate,
        clutchRate: r.clutch_rate,
        walkingDeadFrac: r.walking_dead_frac,
        avgQGap: r.avg_q_gap,
        avgMaxNoProgress: r.avg_max_no_progress,
        minPowerPickRate: r.min_power_pick_rate,
        defeatReasons: parseNumberMap(r.defeat_reasons_json),
        modeMetrics: parseNumberMap(r.mode_metrics_json),
      };
      const list = evalsByConfig.get(r.config_id);
      if (list) list.push(entry);
      else evalsByConfig.set(r.config_id, [entry]);
    }

    const configs: SoloConfigEntry[] = [];
    for (const raw of scoreRowsRaw) {
      const parsed = v.safeParse(ConfigScoreRowSchema, raw);
      if (!parsed.success) continue;
      const r = parsed.output;
      const tiers = sortSoloTiers(evalsByConfig.get(r.config_id) ?? []);
      configs.push({
        configId: r.config_id,
        archetype: r.archetype,
        label: r.label,
        isControl: r.is_control !== 0,
        commonAxes: extractCommonSoloChips(parseJsonSafe(r.config_json)),
        score: {
          total: r.total,
          sk: r.sk,
          dr: r.dr,
          tn: r.tn,
          ae: r.ae,
          sf: r.sf,
          mn: r.mn,
          passPhase0: r.pass_phase0 !== 0,
          notes: r.notes,
        },
        tiers,
      });
    }

    const ablationsRaw = targetRunId
      ? db
          .prepare(
            `SELECT base_config_id, ablation_config_id, ablation_kind,
                    win_rate_delta, progress_delta, policy_jsd, num_seeds
             FROM solo_ablations
             WHERE run_id = ?
             ORDER BY policy_jsd DESC`,
          )
          .all(targetRunId)
      : db
          .prepare(
            `SELECT base_config_id, ablation_config_id, ablation_kind,
                    win_rate_delta, progress_delta, policy_jsd, num_seeds
             FROM solo_ablations
             ORDER BY policy_jsd DESC`,
          )
          .all();

    const ablations: SoloAblationEntry[] = [];
    for (const raw of ablationsRaw) {
      const parsed = v.safeParse(AblationRowSchema, raw);
      if (!parsed.success) continue;
      const r = parsed.output;
      ablations.push({
        baseConfigId: r.base_config_id,
        ablationConfigId: r.ablation_config_id,
        ablationKind: r.ablation_kind,
        winRateDelta: r.win_rate_delta,
        progressDelta: r.progress_delta,
        policyJsd: r.policy_jsd,
        numSeeds: r.num_seeds,
      });
    }

    const payload: SoloDatasetPayload = {
      ready: configs.length > 0,
      dataset: chosen,
      availableDatasets: available,
      sourceFile: filename,
      updatedAt: st ? new Date(st.mtimeMs).toISOString() : null,
      run,
      configs,
      ablations,
    };

    soloCache.set(cacheKey, { fingerprint: fp, payload });
    return payload;
  } finally {
    db.close();
  }
}

export function loadSoloDataset(requested?: SoloDatasetKey | null): SoloDatasetPayload {
  return loadSoloDatasetFromDir(getSoloDataDir(), requested);
}
