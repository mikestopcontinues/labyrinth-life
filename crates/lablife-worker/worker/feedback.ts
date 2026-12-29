/**
 * Pure validation and serialization helpers for optional post-game playtest feedback
 * attached to immutable `game_replay` rows (`GET|PUT /api/replays/:id/feedback`).
 */

export const MAX_FEEDBACK_BODY_BYTES = 16 * 1024;
const MAX_FEEDBACK_NOTES_LEN = 2000;
const MAX_FEEDBACK_SUMMARY_LEN = 240;
const MAX_FEEDBACK_URL_SEARCH_LEN = 1024;

interface ParsedPlaytestFeedback {
  readonly funRating: number;
  readonly tensionRating: number;
  readonly clarityRating: number;
  readonly notes: string;
  readonly rulesetSummary: string;
  readonly urlSearch: string;
}

export interface PlaytestFeedbackRow {
  readonly replay_id: string;
  readonly fun_rating: number;
  readonly tension_rating: number;
  readonly clarity_rating: number;
  readonly notes: string;
  readonly ruleset_summary: string;
  readonly url_search: string;
  readonly updated_at: string;
}

export type PlaytestFeedbackParseResult =
  | { readonly ok: true; readonly value: ParsedPlaytestFeedback }
  | { readonly ok: false; readonly error: string };

function readOwn(obj: object, key: string): unknown {
  return Object.hasOwn(obj, key) ? Reflect.get(obj, key) : undefined;
}

function isRating(value: unknown): value is number {
  return typeof value === 'number' && Number.isInteger(value) && value >= 1 && value <= 5;
}

function parseOptionalBoundedString(
  raw: unknown,
  fieldName: string,
  maxLen: number,
): { readonly ok: true; readonly value: string } | { readonly ok: false; readonly error: string } {
  if (raw === undefined || raw === null) {
    return { ok: true, value: '' };
  }
  if (typeof raw !== 'string') {
    return { ok: false, error: `${fieldName} must be a string` };
  }
  const trimmed = raw.trim();
  if (trimmed.length > maxLen) {
    return { ok: false, error: `${fieldName} must be at most ${String(maxLen)} characters` };
  }
  return { ok: true, value: trimmed };
}

/**
 * Validates the JSON body for `PUT /api/replays/:id/feedback`.
 */
export function parsePlaytestFeedbackBody(rawBody: string): PlaytestFeedbackParseResult {
  let parsed: unknown;
  try {
    parsed = JSON.parse(rawBody);
  } catch {
    return { ok: false, error: 'Invalid JSON body for playtest feedback' };
  }
  if (typeof parsed !== 'object' || parsed === null || Array.isArray(parsed)) {
    return { ok: false, error: 'Playtest feedback payload must be a JSON object' };
  }

  const funRating = readOwn(parsed, 'funRating');
  const tensionRating = readOwn(parsed, 'tensionRating');
  const clarityRating = readOwn(parsed, 'clarityRating');

  if (!isRating(funRating) || !isRating(tensionRating) || !isRating(clarityRating)) {
    return {
      ok: false,
      error: 'funRating, tensionRating, and clarityRating must each be integers between 1 and 5',
    };
  }

  const notes = parseOptionalBoundedString(readOwn(parsed, 'notes'), 'notes', MAX_FEEDBACK_NOTES_LEN);
  if (!notes.ok) return notes;

  const rulesetSummary = parseOptionalBoundedString(
    readOwn(parsed, 'rulesetSummary'),
    'rulesetSummary',
    MAX_FEEDBACK_SUMMARY_LEN,
  );
  if (!rulesetSummary.ok) return rulesetSummary;

  const urlSearch = parseOptionalBoundedString(
    readOwn(parsed, 'urlSearch'),
    'urlSearch',
    MAX_FEEDBACK_URL_SEARCH_LEN,
  );
  if (!urlSearch.ok) return urlSearch;
  if (urlSearch.value.length > 0 && !urlSearch.value.startsWith('?')) {
    return { ok: false, error: 'urlSearch must start with ?' };
  }

  return {
    ok: true,
    value: {
      funRating,
      tensionRating,
      clarityRating,
      notes: notes.value,
      rulesetSummary: rulesetSummary.value,
      urlSearch: urlSearch.value,
    },
  };
}

/**
 * Formats a persisted `playtest_feedback` row as the canonical camelCase API JSON shape.
 */
export function formatPlaytestFeedbackResponse(row: PlaytestFeedbackRow) {
  return {
    replayId: row.replay_id,
    funRating: row.fun_rating,
    tensionRating: row.tension_rating,
    clarityRating: row.clarity_rating,
    notes: row.notes,
    rulesetSummary: row.ruleset_summary,
    urlSearch: row.url_search,
    updatedAt: row.updated_at,
  };
}
