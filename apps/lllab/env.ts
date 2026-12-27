import os from 'node:os';
import path from 'node:path';
import * as v from 'valibot';

export const DEFAULT_LABLIFE_DATA_DIR = path.join(os.homedir(), '.local', 'share', 'lablife');

const optionalDir = (fallback: string) =>
  v.pipe(
    v.optional(v.string(), ''),
    v.transform((raw) => {
      const trimmed = raw.trim();
      return trimmed.length > 0 ? path.resolve(trimmed) : fallback;
    }),
  );

const optionalPathOverride = v.pipe(
  v.optional(v.string(), ''),
  v.transform((raw) => {
    const trimmed = raw.trim();
    return trimmed.length > 0 ? path.resolve(trimmed) : '';
  }),
);

export default {
  server: {
    LABLIFE_DATA_DIR: optionalPathOverride,
    LLLAB_DATA_DIR: optionalDir(DEFAULT_LABLIFE_DATA_DIR),
    LLLAB_AUDIENCE_DATA_DIR: optionalPathOverride,
    LLLAB_SOLO_DATA_DIR: optionalPathOverride,
    LLLAB_SOLO_BGG_STUDY_FILE: optionalPathOverride,
  },
  client: {},
};
