import * as v from 'valibot';
import { describe, expect, it } from 'vitest';
import { isActiveJobStatus, RoleJobsSnapshotSchema, type RoleJobStatus } from './jobs';

describe('role jobs domain schemas and status helpers', () => {
  it('distinguishes active vs terminal job statuses', () => {
    const active: readonly RoleJobStatus[] = ['queued', 'running'];
    const terminal: readonly RoleJobStatus[] = ['succeeded', 'failed', 'cancelled'];
    for (const s of active) expect(isActiveJobStatus(s)).toBe(true);
    for (const s of terminal) expect(isActiveJobStatus(s)).toBe(false);
  });

  it('validates RoleJobsSnapshot containing both job kinds and rejects malformed payloads', () => {
    const snapshot = v.parse(RoleJobsSnapshotSchema, {
      worker: {
        alive: true,
        pid: 4242,
        startedAt: '2026-12-27T00:00:00Z',
        heartbeatAt: '2026-12-27T00:01:00Z',
        currentJobId: 'job-1',
      },
      jobs: [
        {
          id: 'job-1',
          kind: 'evaluate_custom_role',
          status: 'running',
          priority: 10,
          progress: {
            phase: 'scoring',
            phaseLabel: 'Scoring judges',
            completedUnits: 2,
            totalUnits: 4,
          },
          error: null,
          workerPid: 4242,
          createdAt: '2026-12-27T00:00:00Z',
          startedAt: '2026-12-27T00:00:02Z',
          updatedAt: '2026-12-27T00:01:00Z',
          finishedAt: null,
          payload: {
            cardId: 'base-001',
            customText: '  the maze cartographer  ',
          },
          result: null,
        },
        {
          id: 'job-2',
          kind: 'generate_role_ideas',
          status: 'succeeded',
          priority: 5,
          progress: null,
          error: null,
          workerPid: 4242,
          createdAt: '2026-12-27T00:00:00Z',
          startedAt: '2026-12-27T00:00:01Z',
          updatedAt: '2026-12-27T00:00:10Z',
          finishedAt: '2026-12-27T00:00:10Z',
          payload: {
            cardIds: ['base-001', 'base-002'],
            ideasPerCard: 6,
          },
          result: {
            cardsUpdated: 2,
            ideasAddedTotal: 12,
          },
        },
      ],
    });

    expect(snapshot.jobs).toHaveLength(2);
    expect(
      snapshot.jobs[0]?.kind === 'evaluate_custom_role' && snapshot.jobs[0].payload.customText,
    ).toBe('the maze cartographer');

    const invalidCard = v.safeParse(RoleJobsSnapshotSchema, {
      worker: { alive: false, pid: null, startedAt: null, heartbeatAt: null, currentJobId: null },
      jobs: [
        {
          id: 'bad',
          kind: 'evaluate_custom_role',
          status: 'queued',
          priority: 0,
          progress: null,
          error: null,
          workerPid: null,
          createdAt: '2026-12-27T00:00:00Z',
          startedAt: null,
          updatedAt: '2026-12-27T00:00:00Z',
          finishedAt: null,
          payload: { cardId: 'invalid-id', customText: 'ok' },
          result: null,
        },
      ],
    });
    expect(invalidCard.success).toBe(false);
  });
});
