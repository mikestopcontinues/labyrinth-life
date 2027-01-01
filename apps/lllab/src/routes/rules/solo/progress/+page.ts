import { browser } from '$app/env';
import { getSoloQuery, getSoloSweepConfigQuery } from '~/lib/client/queries.svelte';
import { parseSoloDbSearch } from '~/lib/client/searchParams';

export const prerender = true;
export const ssr = false;

export function load({ url }: { readonly url: URL }): void {
  if (browser) {
    const db = parseSoloDbSearch(url.searchParams);
    void getSoloQuery(db).catch(() => {});
    void getSoloSweepConfigQuery(db).catch(() => {});
  }
}
