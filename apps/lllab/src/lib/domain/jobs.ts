import * as v from 'valibot';

export const RoleJobKindSchema = v.picklist(['evaluate_custom_role', 'generate_role_ideas']);
export type RoleJobKind = v.InferOutput<typeof RoleJobKindSchema>;

export const RoleJobStatusSchema = v.picklist([
  'queued',
  'running',
  'succeeded',
  'failed',
  'cancelled',
]);
export type RoleJobStatus = v.InferOutput<typeof RoleJobStatusSchema>;

export const RoleJobProgressSchema = v.object({
  phase: v.string(),
  phaseLabel: v.string(),
  completedUnits: v.number(),
  totalUnits: v.number(),
});
export type RoleJobProgress = v.InferOutput<typeof RoleJobProgressSchema>;

export const EvaluateCustomRolePayloadSchema = v.object({
  cardId: v.pipe(v.string(), v.regex(/^base-\d{3}$/)),
  customText: v.pipe(v.string(), v.trim(), v.minLength(1), v.maxLength(140)),
});
export type EvaluateCustomRolePayload = v.InferOutput<typeof EvaluateCustomRolePayloadSchema>;

export const GenerateRoleIdeasPayloadSchema = v.object({
  cardIds: v.pipe(
    v.array(v.pipe(v.string(), v.regex(/^base-\d{3}$/))),
    v.minLength(1),
    v.maxLength(120),
  ),
  ideasPerCard: v.pipe(v.number(), v.integer(), v.minValue(1), v.maxValue(12)),
  activeFlatNamesByCard: v.optional(v.record(v.string(), v.string())),
});
export type GenerateRoleIdeasPayload = v.InferOutput<typeof GenerateRoleIdeasPayloadSchema>;

export const SavedCustomRoleOptionSchema = v.object({
  optionNumber: v.number(),
  isOriginal: v.boolean(),
  isCoordinateAscentOptimal: v.optional(v.boolean()),
  isPriorSuggestion: v.optional(v.boolean()),
  isUserCustom: v.optional(v.boolean()),
  mechanism: v.optional(v.string()),
  authorModel: v.optional(v.string()),
  flatName: v.string(),
  printName: v.string(),
  minClearanceMm: v.number(),
  composite100: v.number(),
  deltaVsOriginal100: v.number(),
  meanPunch10: v.number(),
  meanAppeal10: v.number(),
  raw10: v.object({
    grok: v.number(),
    fable: v.number(),
    astra: v.number(),
    carbon: v.number(),
    decision2: v.number(),
  }),
  notes: v.object({
    grok: v.optional(v.string()),
    fable: v.optional(v.string()),
    astra: v.optional(v.string()),
    carbon: v.optional(v.string()),
  }),
  punchNote: v.optional(v.string()),
});
export type SavedCustomRoleOption = v.InferOutput<typeof SavedCustomRoleOptionSchema>;

export const FormattedCustomRoleSchema = v.object({
  flatName: v.string(),
  printName: v.string(),
  minClearanceMm: v.number(),
  lineCount: v.number(),
  preservedExplicitLineBreaks: v.boolean(),
});

export const EvaluateCustomRoleResultSchema = v.object({
  cardId: v.string(),
  savedOption: SavedCustomRoleOptionSchema,
  formatted: FormattedCustomRoleSchema,
  elapsedMs: v.number(),
  optionCountOnCard: v.number(),
});
export type EvaluateCustomRoleResult = v.InferOutput<typeof EvaluateCustomRoleResultSchema>;

export const GenerateRoleIdeasResultSchema = v.object({
  cardsUpdated: v.number(),
  ideasAddedTotal: v.number(),
  addedByCard: v.optional(v.record(v.string(), v.number())),
  elapsedMs: v.optional(v.number()),
});
export type GenerateRoleIdeasResult = v.InferOutput<typeof GenerateRoleIdeasResultSchema>;

const BaseRoleJobFields = {
  id: v.string(),
  status: RoleJobStatusSchema,
  priority: v.number(),
  progress: v.nullable(RoleJobProgressSchema),
  error: v.nullable(v.string()),
  workerPid: v.nullable(v.number()),
  createdAt: v.string(),
  startedAt: v.nullable(v.string()),
  updatedAt: v.string(),
  finishedAt: v.nullable(v.string()),
};

export const EvaluateCustomRoleJobSchema = v.object({
  ...BaseRoleJobFields,
  kind: v.literal('evaluate_custom_role'),
  payload: EvaluateCustomRolePayloadSchema,
  result: v.nullable(EvaluateCustomRoleResultSchema),
});
export type EvaluateCustomRoleJob = v.InferOutput<typeof EvaluateCustomRoleJobSchema>;

export const GenerateRoleIdeasJobSchema = v.object({
  ...BaseRoleJobFields,
  kind: v.literal('generate_role_ideas'),
  payload: GenerateRoleIdeasPayloadSchema,
  result: v.nullable(GenerateRoleIdeasResultSchema),
});
export type GenerateRoleIdeasJob = v.InferOutput<typeof GenerateRoleIdeasJobSchema>;

export const RoleJobSchema = v.variant('kind', [
  EvaluateCustomRoleJobSchema,
  GenerateRoleIdeasJobSchema,
]);
export type RoleJob = v.InferOutput<typeof RoleJobSchema>;

export const WorkerStatusSchema = v.object({
  alive: v.boolean(),
  pid: v.nullable(v.number()),
  startedAt: v.nullable(v.string()),
  heartbeatAt: v.nullable(v.string()),
  currentJobId: v.nullable(v.string()),
});
export type WorkerStatus = v.InferOutput<typeof WorkerStatusSchema>;

export const RoleJobsSnapshotSchema = v.object({
  worker: WorkerStatusSchema,
  jobs: v.array(RoleJobSchema),
});
export type RoleJobsSnapshot = v.InferOutput<typeof RoleJobsSnapshotSchema>;

export function isActiveJobStatus(status: RoleJobStatus): boolean {
  return status === 'queued' || status === 'running';
}
