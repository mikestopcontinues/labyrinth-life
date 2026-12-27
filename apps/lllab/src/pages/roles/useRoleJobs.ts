import { revalidate } from '@solidjs/router';
import { createEffect, createMemo, createSignal, untrack } from 'solid-js';
import * as v from 'valibot';
import {
  cancelRoleJob,
  enqueueEvaluateCustomRole,
  enqueueGenerateRoleIdeas,
  listRoleJobs,
} from '~/lib/client/api';
import { readStorage, writeStorage } from '~/lib/client/persisted';
import { getRoleStudioQuery } from '~/lib/client/queries';
import type { RoleItem } from '~/lib/client/roleStudioState';
import {
  isActiveJobStatus,
  type EvaluateCustomRoleJob,
  type RoleJob,
  type RoleJobsSnapshot,
} from '~/lib/domain/jobs';

const APPLIED_JOBS_KEY = 'lllab-applied-role-jobs-v1';
const AppliedJobsSchema = v.array(v.string());

export interface UseRoleJobsOptions {
  readonly onEvaluatedCustomRole: (
    cardId: string,
    customText: string,
    savedOption: { readonly optionNumber: number; readonly flatName: string },
  ) => void;
}

export function useRoleJobs(options: UseRoleJobsOptions) {
  const [jobsSnapshot, setJobsSnapshot] = createSignal<RoleJobsSnapshot | null>(null);
  const [genActionBusy, setGenActionBusy] = createSignal(false);
  const [genError, setGenError] = createSignal<string | null>(null);
  const [genNotice, setGenNotice] = createSignal<string | null>(null);
  const [submittingEvalByCard, setSubmittingEvalByCard] = createSignal<Record<string, boolean>>({});
  const [evalErrorByCard, setEvalErrorByCard] = createSignal<Record<string, string>>({});
  const [appliedJobIds, setAppliedJobIds] = createSignal<readonly string[]>([]);

  function hydrateAppliedJobs() {
    const savedApplied = readStorage(APPLIED_JOBS_KEY, AppliedJobsSchema, []);
    if (savedApplied.length > 0) setAppliedJobIds(savedApplied);
  }

  function markJobApplied(jobId: string) {
    setAppliedJobIds((prev) => {
      if (prev.includes(jobId)) return prev;
      const next = [...prev, jobId].slice(-120);
      writeStorage(APPLIED_JOBS_KEY, next);
      return next;
    });
  }

  function clearEvalError(cardId: string) {
    if (!evalErrorByCard()[cardId]) return;
    setEvalErrorByCard((prev) => {
      if (!Object.hasOwn(prev, cardId)) return prev;
      const next = { ...prev };
      delete next[cardId];
      return next;
    });
  }

  async function processJobsSnapshot(snap: RoleJobsSnapshot, isInitialLoad: boolean) {
    setJobsSnapshot(snap);
    const appliedSet = new Set(untrack(appliedJobIds));
    const newlySucceededEvals: EvaluateCustomRoleJob[] = [];
    let newlySucceededGen: RoleJob | null = null;
    let newlyFailedGen: RoleJob | null = null;
    const newlyFailedEvals: EvaluateCustomRoleJob[] = [];

    for (const job of snap.jobs) {
      if (appliedSet.has(job.id)) continue;
      if (job.status === 'succeeded') {
        if (job.kind === 'evaluate_custom_role' && job.result) {
          newlySucceededEvals.push(job);
        } else if (job.kind === 'generate_role_ideas') {
          newlySucceededGen = job;
        }
      } else if (job.status === 'failed') {
        if (job.kind === 'evaluate_custom_role') {
          newlyFailedEvals.push(job);
        } else if (job.kind === 'generate_role_ideas') {
          newlyFailedGen = job;
        }
      }
    }

    if (!isInitialLoad && (newlySucceededEvals.length > 0 || newlySucceededGen)) {
      revalidate(getRoleStudioQuery.key);
      await getRoleStudioQuery();
    }

    for (const job of newlySucceededEvals) {
      markJobApplied(job.id);
      if (!job.result) continue;
      const cardId = job.payload.cardId;
      untrack(() =>
        options.onEvaluatedCustomRole(cardId, job.payload.customText, job.result!.savedOption),
      );
      setEvalErrorByCard((prev) => {
        if (!Object.hasOwn(prev, cardId)) return prev;
        const next = { ...prev };
        delete next[cardId];
        return next;
      });
    }

    if (newlySucceededGen && newlySucceededGen.kind === 'generate_role_ideas') {
      markJobApplied(newlySucceededGen.id);
      if (!isInitialLoad) {
        const added = newlySucceededGen.result?.ideasAddedTotal ?? 0;
        const updated =
          newlySucceededGen.result?.cardsUpdated ?? newlySucceededGen.payload.cardIds.length;
        setGenNotice(
          `Added ${added} new idea${added === 1 ? '' : 's'} across ${updated} queued card${updated === 1 ? '' : 's'}.`,
        );
        setGenError(null);
      }
    }

    for (const job of newlyFailedEvals) {
      markJobApplied(job.id);
      if (!isInitialLoad && job.error) {
        setEvalErrorByCard((prev) => ({ ...prev, [job.payload.cardId]: job.error! }));
      }
    }

    if (newlyFailedGen) {
      markJobApplied(newlyFailedGen.id);
      if (!isInitialLoad && newlyFailedGen.error) {
        setGenError(newlyFailedGen.error);
      }
    }
  }

  async function refreshJobs(isInitialLoad = false) {
    try {
      const snap = await listRoleJobs(40);
      await processJobsSnapshot(snap, isInitialLoad);
    } catch {
      // ignore transient poll hiccups
    }
  }

  const activeJobs = createMemo(() =>
    (jobsSnapshot()?.jobs ?? []).filter((j) => isActiveJobStatus(j.status)),
  );
  const activeGenJob = createMemo(
    () => activeJobs().find((j) => j.kind === 'generate_role_ideas') ?? null,
  );
  const activeEvalJobByCard = createMemo(() => {
    const map = new Map<string, EvaluateCustomRoleJob>();
    for (const job of activeJobs()) {
      if (job.kind === 'evaluate_custom_role' && !map.has(job.payload.cardId)) {
        map.set(job.payload.cardId, job);
      }
    }
    return map;
  });
  const isGenerating = createMemo(() => activeGenJob() !== null);

  // Poll durable SQLite job queue every 2s while any job is queued or running, and refresh on tab focus.
  createEffect(
    () => activeJobs().length > 0,
    (hasActive) => {
      if (!hasActive) return undefined;
      let alive = true;
      const timer = setInterval(() => {
        if (!alive || document.hidden) return;
        void refreshJobs(false);
      }, 2000);
      const onVis = () => {
        if (alive && !document.hidden) void refreshJobs(false);
      };
      document.addEventListener('visibilitychange', onVis);
      return () => {
        alive = false;
        clearInterval(timer);
        document.removeEventListener('visibilitychange', onVis);
      };
    },
  );

  async function handleEvaluateCustom(role: RoleItem, rawText: string) {
    const text = rawText.trim();
    if (!text || submittingEvalByCard()[role.id] || activeEvalJobByCard().has(role.id)) return;

    setSubmittingEvalByCard((prev) => ({ ...prev, [role.id]: true }));
    setEvalErrorByCard((prev) => {
      if (!Object.hasOwn(prev, role.id)) return prev;
      const next = { ...prev };
      delete next[role.id];
      return next;
    });

    try {
      await enqueueEvaluateCustomRole({ cardId: role.id, customText: text });
      await refreshJobs(false);
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      setEvalErrorByCard((prev) => ({ ...prev, [role.id]: msg }));
    } finally {
      setSubmittingEvalByCard((prev) => {
        const next = { ...prev };
        delete next[role.id];
        return next;
      });
    }
  }

  async function handleStartGenerateIdeas(
    queuedRoles: readonly RoleItem[],
    allRoles: readonly RoleItem[],
    getActiveText: (role: RoleItem) => string,
  ) {
    if (isGenerating() || genActionBusy() || queuedRoles.length === 0) return;

    const activeFlatNamesByCard: Record<string, string> = {};
    for (const r of allRoles) {
      activeFlatNamesByCard[r.id] = getActiveText(r)
        .replace(/-\s*\n\s*/g, '-')
        .replace(/\s+/g, ' ')
        .trim()
        .toLowerCase();
    }

    setGenActionBusy(true);
    setGenError(null);
    setGenNotice(null);
    try {
      await enqueueGenerateRoleIdeas({
        cardIds: queuedRoles.map((r) => r.id),
        ideasPerCard: 6,
        activeFlatNamesByCard,
      });
      await refreshJobs(false);
    } catch (err) {
      setGenError(err instanceof Error ? err.message : String(err));
    } finally {
      setGenActionBusy(false);
    }
  }

  async function handleCancelJob(jobId: string) {
    if (genActionBusy()) return;
    setGenActionBusy(true);
    try {
      await cancelRoleJob(jobId);
      await refreshJobs(false);
    } catch (err) {
      setGenError(err instanceof Error ? err.message : String(err));
    } finally {
      setGenActionBusy(false);
    }
  }

  return {
    activeJobs,
    activeGenJob,
    activeEvalJobByCard,
    isGenerating,
    genActionBusy,
    genError,
    setGenError,
    genNotice,
    setGenNotice,
    submittingEvalByCard,
    evalErrorByCard,
    hydrateAppliedJobs,
    refreshJobs,
    clearEvalError,
    handleEvaluateCustom,
    handleStartGenerateIdeas,
    handleCancelJob,
  };
}
