import type { RoleCalibrationStudiesProps } from '~/lib/components/RoleCalibrationStudies';
import type { AblationsPayload } from '~/lib/domain/ablations';
import type {
  CalibrationPoolDocument,
  HumanRoleRatingEntry,
  HumanRoleRatingsStore,
} from '~/lib/domain/humanRoleRater';
import type {
  EvaluateCustomRoleJob,
  EvaluateCustomRolePayload,
  GenerateRoleIdeasJob,
  RoleJob,
  RoleJobsSnapshot,
} from '~/lib/domain/jobs';
import type {
  BayesianRun,
  ConfigAxes,
  DatasetEpoch,
  DynamicPageSpec,
  JointConfigDetail,
  JointRecord,
  LoopsFile,
  ManifestDataset,
  ManifestPage,
  PriorityRequest,
} from '~/lib/domain/schemas';
import type { SoloDatasetKey, SoloDatasetPayload, SoloRulesReport } from '~/lib/domain/solo';
import type { SweepConfig, SweepStatus } from '~/lib/domain/sweep';
import type { ScreenFingerprints } from '~/lib/domain/syncRouting';

async function apiJson<T>(url: string, init?: RequestInit): Promise<T> {
  const headers = new Headers(init?.headers);
  headers.set('Accept', 'application/json');
  if (init?.body !== undefined && !headers.has('Content-Type')) {
    headers.set('Content-Type', 'application/json');
  }
  const res = await fetch(url, {
    ...init,
    headers,
  });
  if (!res.ok) {
    let msg = `API ${res.status}: ${url}`;
    try {
      const errBody: unknown = await res.json();
      if (
        errBody &&
        typeof errBody === 'object' &&
        'error' in errBody &&
        typeof errBody.error === 'string'
      ) {
        msg = errBody.error;
      }
    } catch {
      // Fall back to status message when body is not JSON
    }
    throw new Error(msg);
  }
  const data: unknown = await res.json();
  // oxlint-disable-next-line typescript/no-unsafe-type-assertion -- trusted local lablife-labd HTTP boundary
  return data as T;
}

export interface ResolvedManifest {
  readonly dataDir: string;
  readonly fingerprint: string;
  readonly screens: ScreenFingerprints;
  readonly updatedAt: string | null;
  readonly datasets: readonly (ManifestDataset & {
    readonly size: number | null;
    readonly mtimeIso: string | null;
  })[];
  readonly pages: readonly ManifestPage[];
  readonly hasManifestFile: boolean;
}

export interface RulesPayload {
  readonly ready: boolean;
  readonly epoch: DatasetEpoch;
  readonly availableEpochs: readonly DatasetEpoch[];
  readonly bayesianRun: BayesianRun | null;
  readonly model: string | null;
  readonly sourceFile: string | null;
  readonly records: readonly JointRecord[];
  readonly topPeakKey: string | null;
  readonly initialDetails: Readonly<Record<string, JointConfigDetail>>;
  readonly activeSweepConfig: SweepConfig | null;
  readonly generatedAt: string | null;
  readonly snapshotVersion?: string | null;
}

export interface CqrCalibrationSummary {
  readonly corpusSize: number;
  readonly transferCatalogSize: number;
  readonly standaloneCompetitiveCount: number;
  readonly reviewsCount: number;
  readonly ratingsDemeaned: number;
  readonly cvPearsonR: number;
  readonly cvRSquared: number;
  readonly oofCoverage80Pct: number;
  readonly oofCoverage90Pct: number;
  readonly reviewBetas: {
    readonly apDowntime: number;
    readonly chaosRandom: number;
    readonly ruleClutter: number;
    readonly flatToothless: number;
    readonly takeThatMean: number;
    readonly visualPraise: number;
    readonly agencyCombo: number;
    readonly goodChaosFun: number;
  };
}

export interface RulesCalibrationPayload {
  readonly modelName: string | null;
  readonly generatedAt: string | null;
  readonly cqrCalibrationSummary: CqrCalibrationSummary | null;
  readonly rulesCalibration: {
    readonly corpusSummary: Record<string, unknown> | null;
    readonly groupedCvBenchmarks: readonly Record<string, unknown>[];
    readonly conformalCoverageAudit: readonly Record<string, unknown>[];
    readonly rankStability: Record<string, unknown> | null;
    readonly cohorts: readonly Record<string, unknown>[];
    readonly coalitionWeights: Record<string, unknown> | null;
    readonly bggEmpiricalCorpus: Record<string, unknown> | null;
  };
}

export interface TunerNeighborhoodPayload {
  readonly records: readonly JointRecord[];
  readonly details: Readonly<Record<string, JointConfigDetail>>;
  readonly synthesizedKeys: readonly string[];
}

export interface EnqueuePriorityInput {
  readonly axes: ConfigAxes;
  readonly players: number;
  readonly target: number;
  readonly minGames?: number;
}

export interface LoopsPayload {
  readonly loops: LoopsFile | null;
  readonly loopsMtime: string | null;
  readonly datasets: readonly (ManifestDataset & {
    readonly size: number | null;
    readonly mtimeIso: string | null;
    readonly sizeLabel: string;
  })[];
  readonly dataDir: string;
}

export interface OverviewPayload {
  readonly ruleset: {
    readonly ready: boolean;
    readonly epoch: DatasetEpoch;
    readonly model: string | null;
    readonly generatedAt: string | null;
    readonly snapshotVersion?: string | null;
    readonly bayesianRun: BayesianRun | null;
    readonly defaultKey: string | null;
    readonly candidates: readonly JointRecord[];
    readonly initialDetails: Readonly<Record<string, JointConfigDetail>>;
  };
  readonly sweep: {
    readonly config: SweepConfig;
    readonly status: SweepStatus | null;
    readonly pendingPriorityCount: number;
  };
  readonly audience: {
    readonly roles: {
      readonly totalCards: number;
      readonly meanScore: number | null;
      readonly tierCounts: Readonly<Record<string, number>> | null;
      readonly workingBaselineObjective: number | null;
      readonly backupEditedCount: number;
      readonly backupCustomCount: number;
      readonly backupQueuedCount: number;
      readonly backupSavedAt: string | null;
    };
    readonly icons: {
      readonly totalCandidates: number | null;
      readonly mikeWorkingSelection: unknown;
      readonly rankedSets: unknown;
      readonly setReferenced: readonly Record<string, unknown>[];
    } | null;
  };
  readonly rater: {
    readonly poolSize: number;
    readonly totalRatings: number;
    readonly ratersCount: number;
    readonly updatedAt: string | null;
  };
  readonly reports: {
    readonly rulesCount: number;
    readonly audienceCount: number;
  };
}

export interface RoleStudioPayload {
  readonly audit: Record<string, unknown> | null;
  readonly auditSource: 'drop' | 'sims-worktree' | 'missing';
  readonly writersRoom: Record<string, unknown> | null;
  readonly writersRoomMtime: string | null;
  readonly setGradient: Record<string, unknown> | null;
  readonly workingBaselineAudit: Record<string, unknown> | null;
  readonly roleStudies: RoleCalibrationStudiesProps['roleStudies'];
}

export interface IconStudioPayload {
  readonly permutations: {
    readonly generatedAt: unknown;
    readonly totalCandidates: unknown;
    readonly candidatesPerPower: unknown;
    readonly mikeWorkingSelection: unknown;
    readonly rankedSets: unknown;
    readonly loadedPowers: readonly string[];
    readonly candidates: readonly Record<string, unknown>[];
  } | null;
  readonly permutationsMtime: string | null;
  readonly iconStudies: {
    readonly iconAudit: Record<string, unknown> | null;
    readonly legibilityAudit: Record<string, unknown> | null;
  };
}

export interface LoadedSweepData {
  readonly config: SweepConfig;
  readonly configExists: boolean;
  readonly configMtimeIso: string | null;
  readonly status: SweepStatus | null;
  readonly statusMtimeIso: string | null;
  readonly dataDir: string;
}

export interface RoleExplorerBrowserStateBackup {
  savedAt?: string;
  filter?: string;
  sort?: string;
  query?: string;
  viewMode?: string;
  chosenOption?: Record<string, number>;
  chosenFlatName?: Record<string, string>;
  customPrint?: Record<string, string>;
  queuedMap?: Record<string, boolean>;
}

export function fetchManifest(): Promise<ResolvedManifest> {
  return apiJson('/api/manifest');
}

export function fetchRulesData(epoch: DatasetEpoch | null = null): Promise<RulesPayload> {
  const qs = epoch ? `?epoch=${encodeURIComponent(epoch)}` : '';
  return apiJson(`/api/rules${qs}`);
}

export function fetchRulesCalibrationData(): Promise<RulesCalibrationPayload> {
  return apiJson('/api/rules/calibration');
}

export function fetchConfigDetails(
  keys: readonly string[],
  _epoch: DatasetEpoch | null = null,
): Promise<Record<string, JointConfigDetail>> {
  return apiJson('/api/rules/details', {
    method: 'POST',
    body: JSON.stringify({ keys }),
  });
}

export function fetchTunerNeighborhood(
  focusKeys: readonly string[],
  _epoch: DatasetEpoch | null = null,
): Promise<TunerNeighborhoodPayload> {
  return apiJson('/api/rules/tuner', {
    method: 'POST',
    body: JSON.stringify({ focusKeys }),
  });
}

export function fetchPriorityRequests(): Promise<readonly PriorityRequest[]> {
  return apiJson('/api/priority');
}

export function submitPriorityTargetRequest(input: EnqueuePriorityInput): Promise<{
  readonly request: PriorityRequest;
  readonly deduplicated: boolean;
  readonly pendingCount: number;
}> {
  return apiJson('/api/priority', {
    method: 'POST',
    body: JSON.stringify(input),
  });
}

export function submitPriorityTargetRequests(inputs: readonly EnqueuePriorityInput[]): Promise<{
  readonly requests: readonly PriorityRequest[];
  readonly addedCount: number;
  readonly deduplicatedCount: number;
  readonly pendingCount: number;
}> {
  return apiJson('/api/priority/batch', {
    method: 'POST',
    body: JSON.stringify(inputs),
  });
}

export function fetchLoopsData(): Promise<LoopsPayload> {
  return apiJson('/api/loops');
}

export function fetchOverviewData(): Promise<OverviewPayload> {
  return apiJson('/api/overview');
}

export function fetchRoleStudioData(): Promise<RoleStudioPayload> {
  return apiJson('/api/roles/studio');
}

export function fetchHumanRoleRaterData(): Promise<{
  readonly pool: CalibrationPoolDocument | null;
  readonly store: HumanRoleRatingsStore;
}> {
  return apiJson('/api/roles/rater');
}

export function recordHumanRoleRating(input: unknown): Promise<{
  readonly store: HumanRoleRatingsStore;
  readonly entry: HumanRoleRatingEntry;
}> {
  return apiJson('/api/roles/rater', {
    method: 'POST',
    body: JSON.stringify(input),
  });
}

export function undoHumanRoleRating(input: unknown): Promise<{
  readonly store: HumanRoleRatingsStore;
}> {
  return apiJson('/api/roles/rater', {
    method: 'DELETE',
    body: JSON.stringify(input),
  });
}

export function fetchIconStudioData(
  initialPower: string | null = null,
): Promise<IconStudioPayload> {
  const qs = initialPower ? `?power=${encodeURIComponent(initialPower)}` : '';
  return apiJson(`/api/icons/studio${qs}`);
}

export function fetchIconCandidatesForPower(power: string): Promise<{
  readonly power: string;
  readonly candidates: readonly Record<string, unknown>[];
}> {
  return apiJson(`/api/icons/candidates/${encodeURIComponent(power)}`);
}

export function fetchDynamicPage(slug: string): Promise<{ readonly spec: DynamicPageSpec | null }> {
  return apiJson(`/api/pages/${encodeURIComponent(slug)}`);
}

export function fetchSweepData(): Promise<LoadedSweepData> {
  return apiJson('/api/sweep');
}

export function saveSweepConfig(config: unknown): Promise<{
  readonly ok: true;
  readonly config: SweepConfig;
  readonly totalConfigs: number;
}> {
  return apiJson('/api/sweep', {
    method: 'POST',
    body: JSON.stringify(config),
  });
}

export function saveRoleExplorerBrowserState(
  payload: unknown,
): Promise<{ ok: true; skippedEmpty?: boolean; skippedClobber?: boolean; path?: string }> {
  return apiJson('/api/roles/browser-state', {
    method: 'POST',
    body: JSON.stringify(payload),
  });
}

export function listRoleJobs(limit = 40): Promise<RoleJobsSnapshot> {
  return apiJson(`/api/roles/jobs?limit=${encodeURIComponent(String(limit))}`);
}

export function enqueueEvaluateCustomRole(input: EvaluateCustomRolePayload): Promise<{
  readonly job: EvaluateCustomRoleJob;
  readonly deduplicated: boolean;
}> {
  return apiJson('/api/roles/jobs/eval', {
    method: 'POST',
    body: JSON.stringify(input),
  });
}

export function enqueueGenerateRoleIdeas(input: {
  readonly cardIds: readonly string[];
  readonly ideasPerCard?: number;
  readonly activeFlatNamesByCard?: Record<string, string>;
}): Promise<{
  readonly job: GenerateRoleIdeasJob;
  readonly deduplicated: boolean;
}> {
  return apiJson('/api/roles/jobs/generate', {
    method: 'POST',
    body: JSON.stringify(input),
  });
}

export function cancelRoleJob(jobId: string): Promise<RoleJob | null> {
  return apiJson(`/api/roles/jobs/${encodeURIComponent(jobId)}/cancel`, {
    method: 'POST',
  });
}

export function fetchSoloData(dataset: SoloDatasetKey | null = null): Promise<SoloDatasetPayload> {
  const qs = dataset ? `?dataset=${encodeURIComponent(dataset)}` : '';
  return apiJson(`/api/solo${qs}`);
}

export function fetchSoloRulesReport(): Promise<SoloRulesReport | null> {
  return apiJson('/api/solo/rules-report');
}

export function fetchAblationsData(): Promise<AblationsPayload> {
  return apiJson('/api/ablations');
}
