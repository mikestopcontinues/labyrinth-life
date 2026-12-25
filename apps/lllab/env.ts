import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import * as v from 'valibot';

const appDir = path.dirname(fileURLToPath(import.meta.url));
const defaultDataDir = path.join(
  os.homedir(),
  '.gemini',
  'antigravity',
  'brain',
  '6d3e3685-3aa0-4c5d-b96a-86835ff47971',
  'lllab-data',
);
const defaultAudienceWorktree = path.resolve(appDir, '../../../labyrinth-life-audience');
const defaultSoloDataDir = path.resolve(appDir, '../../../labyrinth-life-solo/lllab-data');
const defaultSoloBggStudyFile = path.join(
  os.homedir(),
  '.gemini',
  'antigravity',
  'brain',
  '3ad82ad2-1db0-4b42-95f1-b86cfaaa2e67',
  'scratch',
  'solo_bgg_dual_process_study.json',
);

const optionalDir = (fallback: string) =>
  v.pipe(
    v.optional(v.string(), ''),
    v.transform((raw) => {
      const trimmed = raw.trim();
      return trimmed.length > 0 ? path.resolve(trimmed) : fallback;
    }),
  );

export default {
  server: {
    LLLAB_DATA_DIR: optionalDir(defaultDataDir),
    LLLAB_AUDIENCE_WORKTREE: optionalDir(defaultAudienceWorktree),
    LLLAB_AUDIENCE_DATA_DIR: optionalDir(path.join(defaultAudienceWorktree, 'data', 'audience')),
    LLLAB_SOLO_DATA_DIR: optionalDir(defaultSoloDataDir),
    LLLAB_SOLO_BGG_STUDY_FILE: optionalDir(defaultSoloBggStudyFile),
  },
  client: {},
};
