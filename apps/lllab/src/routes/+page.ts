import { browser } from '$app/env';
import { getOverviewQuery } from '~/lib/client/queries.svelte';

export const ssr = false;
export const prerender = false;

export function load(): void {
  if (browser) {
    void getOverviewQuery().catch(() => {});
  }
}
