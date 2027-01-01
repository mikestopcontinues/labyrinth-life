import { redirect } from '@sveltejs/kit';

export const ssr = false;
export const prerender = false;

export function load(): never {
  redirect(307, '/style/overview');
}
