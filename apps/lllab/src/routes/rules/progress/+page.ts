import { browser } from '$app/env';
import { getLoopsQuery, getSweepQuery } from '~/lib/client/queries.svelte';

export const prerender = true;
export const ssr = false;

export function load(): void {
  if (browser) {
    void getLoopsQuery().catch(() => {});
    void getSweepQuery().catch(() => {});
  }
}
