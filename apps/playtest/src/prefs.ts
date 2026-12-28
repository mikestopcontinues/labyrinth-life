import * as v from 'valibot';
import { OPPONENT_MODES, type OpponentMode } from './search';

const PREFS_KEY = 'labyrinth-life.splash-prefs.v1';
const RESUME_KEY = 'labyrinth-life.resume-game.v1';

const splashPrefsSchema = v.object({
  players: v.pipe(v.number(), v.integer(), v.minValue(2), v.maxValue(6)),
  opponentMode: v.picklist(OPPONENT_MODES),
  playmat: v.boolean(),
});

export type SplashPrefs = v.InferOutput<typeof splashPrefsSchema>;

export const DEFAULT_SPLASH_PREFS: SplashPrefs = {
  players: 3,
  opponentMode: 'standard',
  playmat: false,
};

const resumeSummarySchema = v.object({
  href: v.pipe(v.string(), v.regex(/^\/play(\?|$)/)),
  turn: v.pipe(v.number(), v.integer(), v.minValue(0)),
  playerCount: v.pipe(v.number(), v.integer(), v.minValue(2), v.maxValue(6)),
  boardCount: v.pipe(v.number(), v.integer(), v.minValue(0)),
  rulesetName: v.string(),
  updatedAt: v.number(),
});

export type ResumeGameSummary = v.InferOutput<typeof resumeSummarySchema>;

export const readSplashPrefs = (): SplashPrefs => {
  try {
    const raw = window.localStorage.getItem(PREFS_KEY);
    if (!raw) return DEFAULT_SPLASH_PREFS;
    const parsed = v.safeParse(splashPrefsSchema, JSON.parse(raw));
    return parsed.success ? parsed.output : DEFAULT_SPLASH_PREFS;
  } catch {
    return DEFAULT_SPLASH_PREFS;
  }
};

export const writeSplashPrefs = (prefs: SplashPrefs): void => {
  try {
    window.localStorage.setItem(PREFS_KEY, JSON.stringify(prefs));
  } catch {
    // Ignore storage quota/privacy failures
  }
};

export const readResumeSummary = (): ResumeGameSummary | null => {
  try {
    const raw = window.localStorage.getItem(RESUME_KEY);
    if (!raw) return null;
    const parsed = v.safeParse(resumeSummarySchema, JSON.parse(raw));
    return parsed.success ? parsed.output : null;
  } catch {
    return null;
  }
};

export const writeResumeSummary = (summary: ResumeGameSummary): void => {
  try {
    window.localStorage.setItem(RESUME_KEY, JSON.stringify(summary));
  } catch {
    // Ignore storage quota/privacy failures
  }
};

export const clearResumeSummary = (): void => {
  try {
    window.localStorage.removeItem(RESUME_KEY);
  } catch {
    // Ignore storage errors
  }
};

export const inferOpponentMode = (
  controls: readonly string[],
  fallback: OpponentMode = 'standard',
): OpponentMode => {
  if (controls.every((c) => c === 'human')) return 'pass-and-play';
  const ai = controls.find((c) => c !== 'human');
  if (ai === 'az-novice' || ai === 'easy') return 'relaxed';
  if (ai === 'az-casual' || ai === 'medium') return 'standard';
  if (ai === 'az-club' || ai === 'hard' || ai === 'az-expert') return 'sharp';
  if (ai === 'az-master' || ai === 'az-oracle') return 'master';
  return fallback;
};
