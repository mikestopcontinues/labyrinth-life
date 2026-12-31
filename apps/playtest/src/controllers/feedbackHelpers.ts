import {
  diffRulesetFromBase,
  RULESET_VARIATION_CATALOG,
  type RulesetConfig,
  type TunableRulesetKey,
} from '@lablife/engine';
import * as v from 'valibot';
import { PLAYTEST_CANONICAL_RULESET } from '../lockedRulesetAxes';

export type RuleDiffDisplayRow = {
  readonly key: TunableRulesetKey;
  readonly label: string;
  readonly canonicalValue: string;
  readonly activeValue: string;
};

export type PlaytestFeedbackDraft = {
  readonly funRating: number;
  readonly tensionRating: number;
  readonly clarityRating: number;
  readonly notes: string;
};

export type SaveFeedbackOutcome =
  | { readonly ok: true; readonly mode: 'server'; readonly replayId: string }
  | { readonly ok: true; readonly mode: 'download'; readonly replayId: string | null }
  | { readonly ok: false; readonly error: string };

export const MAX_FEEDBACK_NOTES_CHARS = 2000;

const formatVariationValue = (key: TunableRulesetKey, value: unknown): string => {
  const spec = RULESET_VARIATION_CATALOG[key];
  if (value === null || value === undefined) {
    return spec.control === 'nullable-number' ? spec.nullLabel : 'None';
  }
  if (typeof value === 'boolean') {
    return value ? 'Enabled' : 'Off';
  }
  if (Array.isArray(value)) {
    return value.length === 0 ? 'None' : value.join(', ');
  }
  if (typeof value !== 'string' && typeof value !== 'number') {
    return JSON.stringify(value);
  }
  const str = String(value);
  if (spec.control === 'select') {
    const opt = spec.options.find((o) => o.value === str);
    return opt?.label ?? str;
  }
  if ((spec.control === 'number' || spec.control === 'nullable-number') && spec.unit) {
    return `${str} ${spec.unit}`;
  }
  return str;
};

/**
 * Formats every active rule deviation from Canonical into human-readable rows
 * for the Playtest Active Rules diff drawer.
 */
export const buildRuleDiffRows = (
  ruleset: RulesetConfig,
  baseline: RulesetConfig = PLAYTEST_CANONICAL_RULESET,
): readonly RuleDiffDisplayRow[] =>
  diffRulesetFromBase(ruleset, baseline).map((diff) => {
    const spec = RULESET_VARIATION_CATALOG[diff.key];
    return {
      key: diff.key,
      label: spec.label,
      canonicalValue: formatVariationValue(diff.key, diff.baseValue),
      activeValue: formatVariationValue(diff.key, diff.currentValue),
    };
  });

const isValidRating = (value: number): boolean =>
  Number.isInteger(value) && value >= 1 && value <= 5;

export const validatePlaytestFeedbackDraft = (draft: PlaytestFeedbackDraft): string | null => {
  if (
    !isValidRating(draft.funRating) ||
    !isValidRating(draft.tensionRating) ||
    !isValidRating(draft.clarityRating)
  ) {
    return 'Pick a 1–5 rating for Fun, Tension, and Clarity.';
  }
  if (draft.notes.trim().length > MAX_FEEDBACK_NOTES_CHARS) {
    return `Notes must be at most ${String(MAX_FEEDBACK_NOTES_CHARS)} characters.`;
  }
  return null;
};

const replayIdResponseSchema = v.object({
  id: v.pipe(v.string(), v.trim(), v.minLength(1)),
});

const makeFeedbackResponseSchema = (expectedReplayId: string) =>
  v.object({
    replayId: v.literal(expectedReplayId),
    updatedAt: v.pipe(v.string(), v.trim(), v.minLength(1)),
  });

const sanitizeFilenameSegment = (raw: string): string =>
  raw.replace(/[^a-zA-Z0-9_-]+/g, '_').replace(/^_+|_+$/g, '') || 'match';

const triggerJsonDownload = (filename: string, payload: unknown): void => {
  const prettyJson = `${JSON.stringify(payload, null, 2)}\n`;
  const blob = new Blob([prettyJson], { type: 'application/json' });
  const url = URL.createObjectURL(blob);
  const a = document.createElement('a');
  a.href = url;
  a.download = filename;
  a.click();
  URL.revokeObjectURL(url);
};

/**
 * Persists a canonical `GameReplay` to D1 (`POST /api/replays`) if not already saved,
 * then stores playtest ratings & notes in the additive `playtest_feedback` table
 * (`PUT /api/replays/:id/feedback`). Falls back to downloading a JSON bundle enriched
 * with `playtestFeedback` when offline or when the backend returns invalid/error responses.
 */
export const saveReplayWithFeedback = async (params: {
  readonly seed: string;
  readonly existingReplayId: string | null;
  readonly getReplayJson: () => string;
  readonly draft: PlaytestFeedbackDraft;
  readonly rulesetSummary: string;
  readonly urlSearch: string;
}): Promise<SaveFeedbackOutcome> => {
  const validationError = validatePlaytestFeedbackDraft(params.draft);
  if (validationError !== null) {
    return { ok: false, error: validationError };
  }

  let canonicalJson: string;
  try {
    canonicalJson = params.getReplayJson();
  } catch (err) {
    return { ok: false, error: err instanceof Error ? err.message : String(err) };
  }

  const trimmedNotes = params.draft.notes.trim();
  const feedbackPayload = {
    funRating: params.draft.funRating,
    tensionRating: params.draft.tensionRating,
    clarityRating: params.draft.clarityRating,
    notes: trimmedNotes,
    rulesetSummary: params.rulesetSummary.slice(0, 240),
    urlSearch: params.urlSearch.startsWith('?') ? params.urlSearch.slice(0, 1024) : '',
  };

  let replayId = params.existingReplayId;
  try {
    if (replayId === null) {
      const replayRes = await fetch('/api/replays', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: canonicalJson,
      });
      if (replayRes.ok) {
        const rawBody: unknown = await replayRes.json();
        const parsedReplay = v.safeParse(replayIdResponseSchema, rawBody);
        if (parsedReplay.success) {
          replayId = parsedReplay.output.id;
        }
      }
    }

    if (replayId !== null) {
      const fbRes = await fetch(`/api/replays/${encodeURIComponent(replayId)}/feedback`, {
        method: 'PUT',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify(feedbackPayload),
      });
      if (fbRes.ok) {
        const rawFb: unknown = await fbRes.json();
        const parsedFb = v.safeParse(makeFeedbackResponseSchema(replayId), rawFb);
        if (parsedFb.success) {
          return { ok: true, mode: 'server', replayId };
        }
      }
    }
  } catch {
    // Fall back to offline enriched JSON export below.
  }

  try {
    const parsedReplay: unknown = JSON.parse(canonicalJson);
    const enriched =
      parsedReplay && typeof parsedReplay === 'object' && !Array.isArray(parsedReplay)
        ? {
            ...parsedReplay,
            playtestFeedback: {
              ...feedbackPayload,
              recordedAt: new Date().toISOString(),
            },
          }
        : { replay: parsedReplay, playtestFeedback: feedbackPayload };
    const safeSeed = sanitizeFilenameSegment(params.seed);
    triggerJsonDownload(`lablife-playtest-${safeSeed}.json`, enriched);
    return { ok: true, mode: 'download', replayId };
  } catch (err) {
    return {
      ok: false,
      error: err instanceof Error ? err.message : 'Failed to export offline replay bundle.',
    };
  }
};
