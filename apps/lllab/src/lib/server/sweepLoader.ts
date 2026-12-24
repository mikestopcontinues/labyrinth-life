import 'server-only';
import { existsSync } from 'node:fs';
import { mkdir, rename, writeFile } from 'node:fs/promises';
import path from 'node:path';
import * as v from 'valibot';
import {
  computeSweepStats,
  DEFAULT_SWEEP_CONFIG,
  SweepConfigSchema,
  SweepStatusSchema,
  type SweepConfig,
  type SweepStatus,
} from '~/lib/domain/sweep';
import { getDataDir, readCachedJson, safeResolve } from './dataRoot';

export interface LoadedSweepData {
  readonly config: SweepConfig;
  readonly configExists: boolean;
  readonly configMtimeIso: string | null;
  readonly status: SweepStatus | null;
  readonly statusMtimeIso: string | null;
  readonly dataDir: string;
}

export async function loadSweepData(): Promise<LoadedSweepData> {
  const dir = getDataDir();
  const cfgPath = safeResolve(dir, 'sweep-config.json');
  const statusPath = safeResolve(dir, 'sweep-status.json');

  const [cfgRes, statusRes] = await Promise.all([
    cfgPath ? readCachedJson(cfgPath, (raw) => v.parse(SweepConfigSchema, raw)) : null,
    statusPath ? readCachedJson(statusPath, (raw) => v.parse(SweepStatusSchema, raw)) : null,
  ]);
  const rawConfigFileExists = cfgPath !== null && existsSync(cfgPath);
  if (rawConfigFileExists && cfgRes === null) {
    console.error(
      `[sweepLoader] sweep-config.json exists at ${cfgPath} but failed SweepConfigSchema validation (falling back to DEFAULT_SWEEP_CONFIG).`,
    );
  }

  return {
    config: cfgRes?.data ?? DEFAULT_SWEEP_CONFIG,
    configExists: cfgRes !== null,
    configMtimeIso: cfgRes?.mtimeIso ?? null,
    status: statusRes?.data ?? null,
    statusMtimeIso: statusRes?.mtimeIso ?? null,
    dataDir: dir,
  };
}

export async function writeSweepConfig(rawInput: unknown): Promise<{
  readonly ok: true;
  readonly config: SweepConfig;
  readonly totalConfigs: number;
}> {
  const parsed = v.parse(SweepConfigSchema, rawInput);
  const stats = computeSweepStats(parsed);
  if (stats.validationErrors.length > 0) {
    throw new Error(stats.validationErrors[0] ?? 'Invalid sweep configuration.');
  }

  const { target_ladders: _dropAxisLadders, ...cleanAxes } = parsed.axes;
  const { targetLadders: _dropLadders, ...restConfig } = parsed;
  const stamped: SweepConfig = {
    ...restConfig,
    axes: {
      ...cleanAxes,
      move_steps:
        cleanAxes.move_steps && cleanAxes.move_steps.length > 0 ? cleanAxes.move_steps : ['5'],
      power_use:
        cleanAxes.power_use && cleanAxes.power_use.length > 0 ? cleanAxes.power_use : ['mandatory'],
      fresh_hex:
        cleanAxes.fresh_hex && cleanAxes.fresh_hex.length > 0 ? cleanAxes.fresh_hex : ['off'],
      goal_swap:
        cleanAxes.goal_swap && cleanAxes.goal_swap.length > 0 ? cleanAxes.goal_swap : ['blind-top'],
    },
    schemaVersion: 1,
    updatedAt: new Date().toISOString(),
    updatedBy: 'lllab-sweep-ui',
  };

  const dir = getDataDir();
  await mkdir(dir, { recursive: true });
  const targetPath = safeResolve(dir, 'sweep-config.json');
  if (!targetPath) {
    throw new Error('Could not resolve sweep-config.json path inside data directory.');
  }

  const tmpPath = path.join(dir, `.sweep-config.${process.pid}.${Date.now()}.tmp`);
  await writeFile(tmpPath, `${JSON.stringify(stamped, null, 2)}\n`, 'utf8');
  await rename(tmpPath, targetPath);

  return {
    ok: true,
    config: stamped,
    totalConfigs: stats.totalConfigs,
  };
}
