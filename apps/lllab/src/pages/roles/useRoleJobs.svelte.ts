import { untrack } from 'svelte';
import * as v from 'valibot';
import {
  cancelRoleJob,
  enqueueEvaluateCustomRole,
  enqueueGenerateRoleIdeas,
  listRoleJobs,
} from '~/lib/client/api';
import { readStorage, writeStorage } from '~/lib/client/persisted';
import { prefetchQuery, revalidateQueries, roleStudioQuerySpec } from '~/lib/client/queries.svelte';
import type { RoleItem } from '~/lib/client/roleStudioState';
import {
  isActiveJobStatus,
  type EvaluateCustomRoleJob,
  type GenerateRoleIdeasJob,
  type RoleJob,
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

export interface RoleJobsController {
  readonly activeJobs: readonly RoleJob[];
  readonly activeGenJob: GenerateRoleIdeasJob | null;
  readonly activeEvalJobByCard: ReadonlyMap<string, EvaluateCustomRoleJob>;
  readonly isGenerating: boolean;
  readonly genActionBusy: boolean;
  readonly genError: string | null;
  readonly schemaError: string | null;
  readonly genNotice: string | null;
  readonly submittingEvalByCard: Readonly<Record<string, boolean>>;
  readonly evalErrorByCard: Readonly<Record<string, string>>;
  setGenError(value: string | null): void;
  dismissGenError(): void;
  dismissSchemaError(): void;
  setGenNotice(value: string | null): void;
  hydrateAppliedJobs(): void;
  refreshJobs(isInitialLoad?: boolean): Promise<void>;
  clearEvalError(cardId: string): void;
  handleEvaluateCustom(role: RoleItem, rawText: string): Promise<void>;
  handleStartGenerateIdeas(
    queuedRoles: readonly RoleItem[],
    allRoles: readonly RoleItem[],
    getActiveText: (role: RoleItem) => string,
  ): Promise<void>;
  handleCancelJob(jobId: string): Promise<void>;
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
  if (active.length > 0) return active[0] ?? null;
  return gens.toSorted(compareNewestFirst)[0] ?? null;
}

export function useRoleJobs(options: UseRoleJobsOptions): RoleJobsController {
  let jobsSnapshot = $state.raw<RoleJobsSnapshot | null>(null);
  let genActionBusy = $state(false);
  let genError = $state<string | null>(null);
  let genErrorJobId = $state<string | null>(null);
  let schemaError = $state<string | null>(null);
  let genNotice = $state<string | null>(null);
  let submittingEvalByCard = $state.raw<Record<string, boolean>>({});
  let evalErrorByCard = $state.raw<Record<string, string>>({});
  let appliedJobIds = $state.raw<readonly string[]>([]);
  let dismissedGenErrorIds = $state.raw<readonly string[]>([]);
  let inFlightRefresh: Promise<void> | null = null;
  let queuedRefresh: { isInitialLoad: boolean } | null = null;
  let genAttemptEpoch = 0;

  function hydrateAppliedJobs(): void {
    const savedApplied = readStorage(APPLIED_JOBS_KEY, StringListSchema, []);
    if (savedApplied.length > 0) appliedJobIds = savedApplied;
    const savedDismissed = readStorage(DISMISSED_GEN_ERRORS_KEY, StringListSchema, []);
    if (savedDismissed.length > 0) {
      dismissedGenErrorIds = savedDismissed.slice(-MAX_DISMISSED_GEN_ERRORS);
    }
  }

  function dismissGenError(): void {
    genAttemptEpoch += 1;
    const failedId = untrack(() => genErrorJobId);
    if (failedId && !dismissedGenErrorIds.includes(failedId)) {
      const next = [...dismissedGenErrorIds, failedId].slice(-MAX_DISMISSED_GEN_ERRORS);
      dismissedGenErrorIds = next;
      writeStorage(DISMISSED_GEN_ERRORS_KEY, next);
    }
    genError = null;
    genErrorJobId = null;
  }

  function dismissSchemaError(): void {
    schemaError = null;
  }

  function markJobApplied(jobId: string): void {
    const prev = untrack(() => appliedJobIds);
    if (prev.includes(jobId)) return;
    const next = [...prev, jobId].slice(-120);
    appliedJobIds = next;
    writeStorage(APPLIED_JOBS_KEY, next);
  }

  function clearEvalError(cardId: string): void {
    if (!Object.hasOwn(evalErrorByCard, cardId)) return;
    const next = { ...evalErrorByCard };
    delete next[cardId];
    evalErrorByCard = next;
  }

  async function processJobsSnapshot(
    snap: RoleJobsSnapshot,
    isInitialLoad: boolean,
    startEpoch: number,
  ): Promise<void> {
    jobsSnapshot = snap;
    const appliedSet = new Set(untrack(() => appliedJobIds));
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
      revalidateQueries(['lllab:roles', 'lllab:manifest']);
      await prefetchQuery(roleStudioQuerySpec());
    }

    for (const job of newlySucceededEvals) {
      markJobApplied(job.id);
      const savedOption = job.result?.savedOption;
      if (!savedOption) continue;
      const cardId = job.payload.cardId;
      untrack(() => options.onEvaluatedCustomRole(cardId, job.payload.customText, savedOption));
      clearEvalError(cardId);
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
        genNotice = `Added ${totalAdded} new idea${totalAdded === 1 ? '' : 's'} across ${totalUpdated} queued card${totalUpdated === 1 ? '' : 's'}.`;
        genError = null;
        genErrorJobId = null;
      }
    }

    for (const job of newlyFailedEvals) {
      markJobApplied(job.id);
      if (!isInitialLoad && job.error) {
        evalErrorByCard = { ...evalErrorByCard, [job.payload.cardId]: job.error };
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
        genError = [...new Set(errors)].join(' · ');
        genErrorJobId = newestFailedId;
      }
    }

    if (isInitialLoad && startEpoch === genAttemptEpoch) {
      const latestGen = pickLatestGenJob(snap.jobs);
      const dismissedSet = new Set(untrack(() => dismissedGenErrorIds));
      const trimmedError = latestGen?.error?.trim() ?? '';
      if (
        latestGen &&
        latestGen.status === 'failed' &&
        trimmedError.length > 0 &&
        !dismissedSet.has(latestGen.id)
      ) {
        genError = trimmedError;
        genErrorJobId = latestGen.id;
      }
    }
  }

  async function runRefreshOnce(isInitialLoad: boolean): Promise<void> {
    const startEpoch = genAttemptEpoch;
    try {
      const snap = await listRoleJobs(40);
      schemaError = null;
      await processJobsSnapshot(snap, isInitialLoad, startEpoch);
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      if (msg.startsWith('Invalid API response from ')) {
        console.error('[lllab] role jobs schema mismatch:', msg);
        schemaError = msg;
      } else {
        console.warn('[lllab] transient role jobs poll error:', msg);
      }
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

  const activeJobs = $derived<readonly RoleJob[]>(
    (jobsSnapshot?.jobs ?? []).filter((j) => isActiveJobStatus(j.status)),
  );
  const hasUnappliedTerminalJobs = $derived.by(() => {
    const applied = new Set(appliedJobIds);
    return (jobsSnapshot?.jobs ?? []).some(
      (j) => (j.status === 'succeeded' || j.status === 'failed') && !applied.has(j.id),
    );
  });
  const activeGenJob = $derived<GenerateRoleIdeasJob | null>(
    activeJobs.find((j): j is GenerateRoleIdeasJob => j.kind === 'generate_role_ideas') ?? null,
  );
  const activeEvalJobByCard = $derived.by(() => {
    const map = new Map<string, EvaluateCustomRoleJob>();
    for (const job of activeJobs) {
      if (job.kind === 'evaluate_custom_role' && !map.has(job.payload.cardId)) {
        map.set(job.payload.cardId, job);
      }
    }
    return map;
  });
  const isGenerating = $derived(activeGenJob !== null);

  $effect(() => {
    const shouldPoll = activeJobs.length > 0 || hasUnappliedTerminalJobs;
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
  });

  async function handleEvaluateCustom(role: RoleItem, rawText: string): Promise<void> {
    const text = rawText.trim();
    if (!text || submittingEvalByCard[role.id] || activeEvalJobByCard.has(role.id)) return;

    submittingEvalByCard = { ...submittingEvalByCard, [role.id]: true };
    clearEvalError(role.id);

    try {
      await enqueueEvaluateCustomRole({ cardId: role.id, customText: text });
      await refreshJobs(false);
    } catch (err) {
      const msg = err instanceof Error ? err.message : String(err);
      evalErrorByCard = { ...evalErrorByCard, [role.id]: msg };
    } finally {
      const next = { ...submittingEvalByCard };
      delete next[role.id];
      submittingEvalByCard = next;
    }
  }

  async function handleStartGenerateIdeas(
    queuedRoles: readonly RoleItem[],
    allRoles: readonly RoleItem[],
    getActiveText: (role: RoleItem) => string,
  ): Promise<void> {
    if (isGenerating || genActionBusy || queuedRoles.length === 0) return;

    const activeFlatNamesByCard: Record<string, string> = {};
    for (const r of allRoles) {
      activeFlatNamesByCard[r.id] = getActiveText(r)
        .replace(/-\s*\n\s*/g, '-')
        .replace(/\s+/g, ' ')
        .trim()
        .toLowerCase();
    }

    genAttemptEpoch += 1;
    genActionBusy = true;
    genError = null;
    genErrorJobId = null;
    genNotice = null;
    try {
      await enqueueGenerateRoleIdeas({
        cardIds: queuedRoles.map((r) => r.id),
        ideasPerCard: 6,
        activeFlatNamesByCard,
      });
      await refreshJobs(false);
    } catch (err) {
      genError = err instanceof Error ? err.message : String(err);
    } finally {
      genActionBusy = false;
    }
  }

  async function handleCancelJob(jobId: string): Promise<void> {
    if (genActionBusy) return;
    genActionBusy = true;
    try {
      await cancelRoleJob(jobId);
      await refreshJobs(false);
    } catch (err) {
      genError = err instanceof Error ? err.message : String(err);
    } finally {
      genActionBusy = false;
    }
  }

  return {
    get activeJobs() {
      return activeJobs;
    },
    get activeGenJob() {
      return activeGenJob;
    },
    get activeEvalJobByCard() {
      return activeEvalJobByCard;
    },
    get isGenerating() {
      return isGenerating;
    },
    get genActionBusy() {
      return genActionBusy;
    },
    get genError() {
      return genError;
    },
    get schemaError() {
      return schemaError;
    },
    get genNotice() {
      return genNotice;
    },
    get submittingEvalByCard() {
      return submittingEvalByCard;
    },
    get evalErrorByCard() {
      return evalErrorByCard;
    },
    setGenError(value: string | null) {
      genError = value;
    },
    dismissGenError,
    dismissSchemaError,
    setGenNotice(value: string | null) {
      genNotice = value;
    },
    hydrateAppliedJobs,
    refreshJobs,
    clearEvalError,
    handleEvaluateCustom,
    handleStartGenerateIdeas,
    handleCancelJob,
  };
}
