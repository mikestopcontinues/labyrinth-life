import { browser } from '$app/env';
import { getAblationsQuery } from '~/lib/client/queries.svelte';

export const prerender = true;
export const ssr = false;

export function load(): void {
  if (browser) {
    void getAblationsQuery().catch(() => {});
  }
}
