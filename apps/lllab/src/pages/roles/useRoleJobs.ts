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
  type GenerateRoleIdeasJob,
  type RoleJobsSnapshot,
} from '~/lib/domain/jobs';

const APPLIED_JOBS_KEY = 'lllab-applied-role-jobs-v1';
const DISMISSED_GEN_ERRORS_KEY = 'lllab-dismissed-role-gen-errors-v1';
const MAX_DISMISSED_GEN_ERRORS = 20;
const StringListSchema = v.array(v.string());

export interface UseRoleJobsOptions {
  readonly onEvaluatedCustomRole: (
    cardId: string,
    customText: string,
    savedOption: { readonly optionNumber: number; readonly flatName: string },
  ) => void;
}

function compareNewestFirst(a: GenerateRoleIdeasJob, b: GenerateRoleIdeasJob): number {
  const ta = Date.parse(a.createdAt);
  const tb = Date.parse(b.createdAt);
  if (Number.isFinite(ta) && Number.isFinite(tb) && ta !== tb) return tb - ta;
  const byCreated = b.createdAt.localeCompare(a.createdAt);
  if (byCreated !== 0) return byCreated;
  const byUpdated = b.updatedAt.localeCompare(a.updatedAt);
  if (byUpdated !== 0) return byUpdated;
  return b.id.localeCompare(a.id);
}

function pickLatestGenJob(jobs: RoleJobsSnapshot['jobs']): GenerateRoleIdeasJob | null {
  const gens = jobs.filter((j): j is GenerateRoleIdeasJob => j.kind === 'generate_role_ideas');
  if (gens.length === 0) return null;
  const active = gens.filter((j) => isActiveJobStatus(j.status)).toSorted(compareNewestFirst);
  if (active.length > 0) return active[0]!;
  return gens.toSorted(compareNewestFirst)[0] ?? null;
}

export function useRoleJobs(options: UseRoleJobsOptions) {
  const [jobsSnapshot, setJobsSnapshot] = createSignal<RoleJobsSnapshot | null>(null);
  const [genActionBusy, setGenActionBusy] = createSignal(false);
  const [genError, setGenError] = createSignal<string | null>(null);
  const [genErrorJobId, setGenErrorJobId] = createSignal<string | null>(null);
  const [genNotice, setGenNotice] = createSignal<string | null>(null);
  const [submittingEvalByCard, setSubmittingEvalByCard] = createSignal<Record<string, boolean>>({});
  const [evalErrorByCard, setEvalErrorByCard] = createSignal<Record<string, string>>({});
  const [appliedJobIds, setAppliedJobIds] = createSignal<readonly string[]>([]);
  const [dismissedGenErrorIds, setDismissedGenErrorIds] = createSignal<readonly string[]>([]);
  let inFlightRefresh: Promise<void> | null = null;
  let queuedRefresh: { isInitialLoad: boolean } | null = null;
  let genAttemptEpoch = 0;

  function hydrateAppliedJobs() {
    const savedApplied = readStorage(APPLIED_JOBS_KEY, StringListSchema, []);
    if (savedApplied.length > 0) setAppliedJobIds(savedApplied);
    const savedDismissed = readStorage(DISMISSED_GEN_ERRORS_KEY, StringListSchema, []);
    if (savedDismissed.length > 0) {
      setDismissedGenErrorIds(savedDismissed.slice(-MAX_DISMISSED_GEN_ERRORS));
    }
  }

  function dismissGenError() {
    genAttemptEpoch += 1;
    const failedId = untrack(genErrorJobId);
    if (failedId) {
      setDismissedGenErrorIds((prev) => {
        if (prev.includes(failedId)) return prev;
        const next = [...prev, failedId].slice(-MAX_DISMISSED_GEN_ERRORS);
        writeStorage(DISMISSED_GEN_ERRORS_KEY, next);
        return next;
      });
    }
    setGenError(null);
    setGenErrorJobId(null);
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

  async function processJobsSnapshot(
    snap: RoleJobsSnapshot,
    isInitialLoad: boolean,
    startEpoch: number,
  ) {
    setJobsSnapshot(snap);
    const appliedSet = new Set(untrack(appliedJobIds));
    const newlySucceededEvals: EvaluateCustomRoleJob[] = [];
    const newlySucceededGens: GenerateRoleIdeasJob[] = [];
    const newlyFailedGens: GenerateRoleIdeasJob[] = [];
    const newlyFailedEvals: EvaluateCustomRoleJob[] = [];

    for (const job of snap.jobs) {
      if (appliedSet.has(job.id)) continue;
      if (job.status === 'succeeded') {
        if (job.kind === 'evaluate_custom_role' && job.result) {
          newlySucceededEvals.push(job);
        } else if (job.kind === 'generate_role_ideas') {
          newlySucceededGens.push(job);
        }
      } else if (job.status === 'failed') {
        if (job.kind === 'evaluate_custom_role') {
          newlyFailedEvals.push(job);
        } else if (job.kind === 'generate_role_ideas') {
          newlyFailedGens.push(job);
        }
      }
    }

    if (!isInitialLoad && (newlySucceededEvals.length > 0 || newlySucceededGens.length > 0)) {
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

    if (newlySucceededGens.length > 0) {
      let totalAdded = 0;
      let totalUpdated = 0;
      for (const genJob of newlySucceededGens) {
        markJobApplied(genJob.id);
        totalAdded += genJob.result?.ideasAddedTotal ?? 0;
        totalUpdated += genJob.result?.cardsUpdated ?? genJob.payload.cardIds.length;
      }
      if (!isInitialLoad) {
        setGenNotice(
          `Added ${totalAdded} new idea${totalAdded === 1 ? '' : 's'} across ${totalUpdated} queued card${totalUpdated === 1 ? '' : 's'}.`,
        );
        setGenError(null);
        setGenErrorJobId(null);
      }
    }

    for (const job of newlyFailedEvals) {
      markJobApplied(job.id);
      if (!isInitialLoad && job.error) {
        setEvalErrorByCard((prev) => ({ ...prev, [job.payload.cardId]: job.error! }));
      }
    }

    if (newlyFailedGens.length > 0) {
      const sortedFailed = newlyFailedGens.toSorted(compareNewestFirst);
      const errors: string[] = [];
      let newestFailedId: string | null = null;
      for (const genJob of sortedFailed) {
        markJobApplied(genJob.id);
        const trimmed = genJob.error?.trim() ?? '';
        if (!isInitialLoad && trimmed.length > 0) {
          errors.push(trimmed);
          newestFailedId ??= genJob.id;
        }
      }
      if (errors.length > 0 && startEpoch === genAttemptEpoch) {
        setGenError([...new Set(errors)].join(' · '));
        setGenErrorJobId(newestFailedId);
      }
    }

    // Preserve the most recent Generate Ideas failure across page reloads until the user
    // explicitly dismisses that job ID, starts a new attempt, or a newer job supersedes it.
    if (isInitialLoad && startEpoch === genAttemptEpoch) {
      const latestGen = pickLatestGenJob(snap.jobs);
      const dismissedSet = new Set(untrack(dismissedGenErrorIds));
      const trimmedError = latestGen?.error?.trim() ?? '';
      if (
        latestGen &&
        latestGen.status === 'failed' &&
        trimmedError.length > 0 &&
        !dismissedSet.has(latestGen.id)
      ) {
        setGenError(trimmedError);
        setGenErrorJobId(latestGen.id);
      }
    }
  }

  async function runRefreshOnce(isInitialLoad: boolean) {
    const startEpoch = genAttemptEpoch;
    try {
      const snap = await listRoleJobs(40);
      await processJobsSnapshot(snap, isInitialLoad, startEpoch);
    } catch {
      // ignore transient poll hiccups
    }
  }

  function drainRefresh(isInitialLoad: boolean): Promise<void> {
    return runRefreshOnce(isInitialLoad).then(() => {
      if (!queuedRefresh) return undefined;
      const next = queuedRefresh;
      queuedRefresh = null;
      return drainRefresh(next.isInitialLoad);
    });
  }

  function refreshJobs(isInitialLoad = false): Promise<void> {
    if (inFlightRefresh) {
      queuedRefresh = {
        isInitialLoad: (queuedRefresh?.isInitialLoad ?? true) && isInitialLoad,
      };
      return inFlightRefresh;
    }
    const loop = drainRefresh(isInitialLoad);
    inFlightRefresh = loop;
    void loop.finally(() => {
      if (inFlightRefresh === loop) {
        inFlightRefresh = null;
      }
    });
    return loop;
  }

  const activeJobs = createMemo(() =>
    (jobsSnapshot()?.jobs ?? []).filter((j) => isActiveJobStatus(j.status)),
  );
  const hasUnappliedTerminalJobs = createMemo(() => {
    const applied = new Set(appliedJobIds());
    return (jobsSnapshot()?.jobs ?? []).some(
      (j) => (j.status === 'succeeded' || j.status === 'failed') && !applied.has(j.id),
    );
  });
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

  // Poll durable SQLite job queue every 2s while any job is active OR any terminal job remains
  // unapplied (e.g. after a transient query refresh failure), and refresh on tab focus.
  createEffect(
    () => activeJobs().length > 0 || hasUnappliedTerminalJobs(),
    (shouldPoll) => {
      if (!shouldPoll || typeof document === 'undefined') return undefined;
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

    genAttemptEpoch += 1;
    setGenActionBusy(true);
    setGenError(null);
    setGenErrorJobId(null);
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
    dismissGenError,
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
