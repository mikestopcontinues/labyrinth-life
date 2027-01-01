import { browser } from '$app/env';
import * as v from 'valibot';
import { readStorage } from '~/lib/client/persisted';
import { getOverviewQuery } from '~/lib/client/queries.svelte';
import { RULES_STORAGE_KEY } from '~/pages/rules/rulesLandscapeHelpers';

const SavedKeySchema = v.object({
  selectedKey: v.optional(v.string()),
  key: v.optional(v.string()),
});

export const ssr = false;
export const prerender = false;

export function load(): void {
  if (browser) {
    const saved = readStorage(RULES_STORAGE_KEY, v.nullable(SavedKeySchema), null);
    const savedKey = saved?.selectedKey || saved?.key || null;
    void getOverviewQuery(savedKey).catch(() => {});
  }
}
