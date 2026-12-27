import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { afterEach, describe, expect, it } from 'vitest';
import {
  formatAblationBoard,
  getAblationStatusMeta,
  sortAblationVariants,
  type PairedCrnAblation,
} from '~/lib/domain/ablations';
import { getAblationsFingerprintFromDir, loadAblationsFromDir } from './ablationsLoader';

const tempDirs: string[] = [];

function createTempDir(): string {
  const dir = mkdtempSync(path.join(os.tmpdir(), 'lllab-ablations-test-'));
  tempDirs.push(dir);
  return dir;
}

afterEach(() => {
  while (tempDirs.length > 0) {
    const d = tempDirs.pop();
    if (d) rmSync(d, { recursive: true, force: true });
  }
});

describe('ablationsLoader', () => {
  it('returns empty payload cleanly when ablations/ directory does not exist', async () => {
    const dir = createTempDir();
    const res = await loadAblationsFromDir(dir);
    expect(res).toEqual({ ready: false, updatedAt: null, index: [], experiments: [] });
    expect(await getAblationsFingerprintFromDir(dir)).toBe('empty');
  });

  it('loads paired-crn-ablation and cqr-counterfactual experiments from ablations/index.json', async () => {
    const dir = createTempDir();
    const abDir = path.join(dir, 'ablations');
    mkdirSync(abDir, { recursive: true });

    writeFileSync(
      path.join(abDir, 'index.json'),
      JSON.stringify({
        schemaVersion: 1,
        updatedAt: '2026-12-27T00:28:05Z',
        experiments: [
          {
            id: 'wave-a-isolated',
            kind: 'paired-crn-ablation',
            title: 'Wave-A Isolated',
            subtitle: 'Test',
            file: 'wave-a-isolated.json',
            generatedAt: '2026-12-27T00:28:05Z',
            status: 'complete',
            totalGames: 600,
            headlineMetric: '+SideHustle 89.17 (+2.46)',
          },
          {
            id: 'box-framing-cqr',
            kind: 'cqr-counterfactual',
            title: 'Box Framing CQR',
            subtitle: 'Test',
            file: 'box-framing-cqr.json',
            generatedAt: '2026-12-27T00:28:05Z',
            status: 'complete',
            totalGames: 0,
            headlineMetric: '1-5P + Minis 7.477',
          },
        ],
      }),
    );

    const paired: PairedCrnAblation = {
      schemaVersion: 1,
      id: 'wave-a-isolated',
      kind: 'paired-crn-ablation',
      title: 'Wave-A Isolated',
      subtitle: 'Test',
      generatedAt: '2026-12-27T00:28:05Z',
      model: 'alphazero-generalist-v11.laz',
      commit: '735a2e4',
      branch: 'feat/wave-a',
      totalGames: 600,
      gamesPerMatch: 60,
      playerCounts: [2, 3, 4, 5, 6],
      baselineId: 'base',
      baselineLabel: 'Open baseline',
      keyTakeaways: ['SideHustle broke ceiling'],
      variants: [
        {
          id: 'base',
          name: 'Baseline',
          board: 'open',
          status: 'baseline',
          category: 'control',
          summary: 'Control',
          gamesPerMatch: 60,
          hardGatePassed: true,
          pareto2to6: 86.71,
          pareto2to5: 85.88,
          deltaPareto2to6: 0,
          deltaPareto2to5: 0,
          minPareto: 81.7,
          pillars: { skill: 75.8, arc: 89.0, fairness: 86.0, pacing: 96.0 },
          deltaSkill: 0,
          metrics: {
            expMinusClbRank: 0.31,
            maxSeatSkewPct: 4.0,
            minPowerHandPlayRatio: 0.56,
            powerBtSpread: 3.9,
            avgLateLeadChanges: 1.4,
            secondHalfClosePct: 65.0,
            avgRunnerUpMargin: 0.35,
            endowmentLossPct: 5.0,
            avgTurns: 32.5,
          },
          byPlayerCount: [
            {
              players: 4,
              target: 18,
              pareto: 86.5,
              skill: 75,
              arc: 89,
              fairness: 86,
              pacing: 96,
              maxSeatSkewPct: 4.0,
              physicalSeatWrsPct: [25, 25, 25, 25],
              avgTurns: 32.5,
              hardGatePassed: true,
            },
          ],
        },
        {
          id: 'sh',
          name: '+SideHustle(Always)',
          board: 'open',
          status: 'winner',
          category: 'isolated',
          summary: 'Winner',
          gamesPerMatch: 60,
          hardGatePassed: true,
          pareto2to6: 89.17,
          pareto2to5: 89.18,
          deltaPareto2to6: 2.46,
          deltaPareto2to5: 3.3,
          minPareto: 85.26,
          pillars: { skill: 82.97, arc: 90.31, fairness: 85.51, pacing: 96.24 },
          deltaSkill: 7.16,
          metrics: {
            expMinusClbRank: 0.387,
            maxSeatSkewPct: 7.7,
            minPowerHandPlayRatio: 0.56,
            powerBtSpread: 3.31,
            avgLateLeadChanges: 1.51,
            secondHalfClosePct: 67.8,
            avgRunnerUpMargin: 0.33,
            endowmentLossPct: 4.7,
            avgTurns: 32.7,
          },
          byPlayerCount: [
            {
              players: 4,
              target: 18,
              pareto: 87.63,
              skill: 74,
              arc: 92.2,
              fairness: 89.2,
              pacing: 96.6,
              maxSeatSkewPct: 8.3,
              physicalSeatWrsPct: [33.3, 25, 23.3, 18.3],
              avgTurns: 33.1,
              hardGatePassed: true,
            },
          ],
        },
      ],
    };

    writeFileSync(path.join(abDir, 'wave-a-isolated.json'), JSON.stringify(paired));
    writeFileSync(
      path.join(abDir, 'box-framing-cqr.json'),
      JSON.stringify({
        schemaVersion: 1,
        id: 'box-framing-cqr',
        kind: 'cqr-counterfactual',
        title: 'Box Framing CQR',
        subtitle: 'Test',
        generatedAt: '2026-12-27T00:28:05Z',
        championId: 'v10-open',
        championEb5: 89.25,
        caveat: 'Miniatures carry a correlation prior.',
        scenarios: [
          {
            id: 'box-2-6p',
            name: '2–6P',
            note: 'Baseline',
            cqrBgg: 7.277,
            deltaBgg: 0,
            cqrRidgeBgg: 7.251,
            probBgg750Pct: 18.6,
            probBgg785Pct: 1.7,
            cqr80: [6.842, 7.611],
            cqr90: [6.61, 7.714],
            bggNorm100: 85.55,
          },
        ],
      }),
    );

    const res = await loadAblationsFromDir(dir);
    expect(res.ready).toBe(true);
    expect(res.experiments).toHaveLength(2);
    expect(res.experiments[0]?.kind).toBe('paired-crn-ablation');
    expect(res.experiments[1]?.kind).toBe('cqr-counterfactual');

    const sortedBySkew = sortAblationVariants(paired.variants, 'seatSkew');
    expect(sortedBySkew[0]?.id).toBe('base');
    expect(getAblationStatusMeta('tainted-by-rat-race')).toEqual({
      label: 'Tainted',
      tone: 'danger',
    });
    expect(getAblationStatusMeta('tested')).toEqual({
      label: 'Tested',
      tone: 'neutral',
    });
    expect(formatAblationBoard('pm9')).toBe('PM9');
    expect(await getAblationsFingerprintFromDir(dir)).toContain('ab/index.json:');
  });
});
