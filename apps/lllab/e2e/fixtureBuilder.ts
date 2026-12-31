import { existsSync, mkdirSync, readdirSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { DEFAULT_SWEEP_CONFIG } from '../src/lib/domain/sweep';
import { writeAblationsFixtures, writeReportPageFixtures } from './ablationsFixtureData';
import { ensureSyntheticAudienceFixtures } from './audienceFixtures';
import { FIXTURE_CONFIGS, FIXTURE_KEYS } from './mpFixtureData';
import { buildFixtureSqlite } from './mpFixtureSqlite';
import { buildFixtureSoloSqlite, FIXTURE_SOLO_CONFIG_IDS } from './soloFixtureData';

export { FIXTURE_KEYS, FIXTURE_SOLO_CONFIG_IDS };

const e2eDir = path.dirname(fileURLToPath(import.meta.url));
export const E2E_APP_DIR = path.resolve(e2eDir, '..');
export const E2E_DATA_DIR = path.join(E2E_APP_DIR, '.e2e-data');
const REPO_ROOT = path.resolve(E2E_APP_DIR, '../..');
const REPO_AUDIENCE_DIR = path.join(REPO_ROOT, 'data', 'audience');

const MUTABLE_USER_FILES = new Set([
  'human-role-ratings.json',
  'human-role-ratings.bak.json',
  'user-role-selections-live.json',
  'user-role-selections-live.bak.json',
  'lllab-jobs.sqlite',
  'lllab-jobs.sqlite-wal',
  'lllab-jobs.sqlite-shm',
]);

/**
 * Resolves the optional local live audience directory ONLY when explicitly opted in via
 * `LLLAB_E2E_USE_LIVE_AUDIENCE=1`. Defaults to `null` so local E2E runs stay 100% hermetic
 * and deterministic against pure synthetic fixtures + repo-tracked `bgg-cqr-runtime-model.json`.
 */
function resolveOptInLiveAudienceDir(): string | null {
  if (process.env.LLLAB_E2E_USE_LIVE_AUDIENCE !== '1') return null;
  const configuredRoot =
    process.env.LABLIFE_DATA_DIR?.trim() ||
    process.env.LLLAB_DATA_DIR?.trim() ||
    path.join(os.homedir(), '.local', 'share', 'lablife');
  const candidate = path.join(path.resolve(configuredRoot), 'audience');
  return existsSync(candidate) ? candidate : null;
}

function linkAudienceReadOnlyFixtures(targetAudienceDir: string): void {
  mkdirSync(targetAudienceDir, { recursive: true });

  const liveAudienceDir = resolveOptInLiveAudienceDir();
  if (liveAudienceDir) {
    for (const entry of readdirSync(liveAudienceDir, { withFileTypes: true })) {
      if (MUTABLE_USER_FILES.has(entry.name)) continue;
      if (entry.name.startsWith('priority-') || entry.name.endsWith('.tmp')) continue;
      const src = path.join(liveAudienceDir, entry.name);
      const dst = path.join(targetAudienceDir, entry.name);
      if (!existsSync(dst)) {
        symlinkSync(src, dst);
      }
    }
  }

  // Always expose the repo-tracked BGG CQR runtime model for hermetic local + CI runs.
  const repoCqrModel = path.join(REPO_AUDIENCE_DIR, 'bgg-cqr-runtime-model.json');
  const dstCqrModel = path.join(targetAudienceDir, 'bgg-cqr-runtime-model.json');
  if (existsSync(repoCqrModel) && !existsSync(dstCqrModel)) {
    symlinkSync(repoCqrModel, dstCqrModel);
  }

  ensureSyntheticAudienceFixtures(targetAudienceDir, REPO_ROOT);

  // Always write an isolated empty human-role-ratings.json inside .e2e-data/audience/
  writeFileSync(
    path.join(targetAudienceDir, 'human-role-ratings.json'),
    `${JSON.stringify(
      {
        version: 1,
        updatedAt: '2026-12-23T08:00:00.000Z',
        raters: {},
        ratings: [],
      },
      null,
      2,
    )}\n`,
    'utf8',
  );
}

export function buildE2eFixture(dataDir = E2E_DATA_DIR): string {
  rmSync(dataDir, { recursive: true, force: true });
  mkdirSync(dataDir, { recursive: true });

  buildFixtureSqlite(path.join(dataDir, 'mp-sweep.sqlite'));
  buildFixtureSoloSqlite(path.join(dataDir, 'solo-phase1.sqlite'));

  writeFileSync(
    path.join(dataDir, 'sweep-config.json'),
    `${JSON.stringify(DEFAULT_SWEEP_CONFIG, null, 2)}\n`,
    'utf8',
  );

  writeFileSync(
    path.join(dataDir, 'sweep-status.json'),
    `${JSON.stringify(
      {
        status: 'running',
        iteration: 42,
        activeGridSize: 2_958_336,
        measuredConfigs: FIXTURE_CONFIGS.length,
        measuredCells: FIXTURE_CONFIGS.length * 4,
        totalCells: 2_958_336 * 4,
        walCellCount: FIXTURE_CONFIGS.length * 4,
        totalGames: 48200,
        evalsPerSec: 84200,
        gamesPerSec: 52.4,
        lastBatchSummary: 'Batch #42: 64 cells (e2e fixture)',
        configUpdatedAt: DEFAULT_SWEEP_CONFIG.updatedAt,
        updatedAt: '2026-12-31T08:00:00.000Z',
        warning: null,
      },
      null,
      2,
    )}\n`,
    'utf8',
  );

  writeFileSync(
    path.join(dataDir, 'loops.json'),
    `${JSON.stringify(
      {
        schemaVersion: 2,
        updatedAt: '2026-12-31T08:00:00.000Z',
        loops: [
          {
            loop: 1,
            name: 'E2E Baseline Loop',
            completedAt: '2026-12-31T08:00:00.000Z',
            cumulativeGames: 48200,
            totalConfigs: FIXTURE_CONFIGS.length,
            summary: 'Isolated deterministic v13 fixture loop for Playwright verification',
            keyDiscoveries: ['Open Table ricochet leads 2P–5P combined score (91.75)'],
            nextOpportunities: ['Confirm single-card Sanctuary + Chapters frontier'],
          },
        ],
      },
      null,
      2,
    )}\n`,
    'utf8',
  );

  linkAudienceReadOnlyFixtures(path.join(dataDir, 'audience'));
  writeReportPageFixtures(path.join(dataDir, 'pages'));
  writeAblationsFixtures(path.join(dataDir, 'ablations'));

  return dataDir;
}
