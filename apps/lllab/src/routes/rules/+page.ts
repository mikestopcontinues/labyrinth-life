import { browser } from '$app/env';
import { getRulesQuery } from '~/lib/client/queries.svelte';
import { parseEpochSearch } from '~/lib/client/searchParams';

export const prerender = true;
export const ssr = false;

export function load({ url }: { readonly url: URL }): void {
  if (browser) {
    void getRulesQuery(parseEpochSearch(url.searchParams)).catch(() => {});
  }
}
