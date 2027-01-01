import { browser } from '$app/env';
import { getSoloQuery } from '~/lib/client/queries.svelte';
import { parseSoloDbSearch } from '~/lib/client/searchParams';

export const prerender = true;
export const ssr = false;

export function load({ url }: { readonly url: URL }): void {
  if (browser) {
    void getSoloQuery(parseSoloDbSearch(url.searchParams)).catch(() => {});
  }
}
