import type { PlaySearchInput } from './search';

const appendSearchParams = (basePath: string, search?: PlaySearchInput): string => {
  if (!search) return basePath;
  const params = new URLSearchParams();
  for (const [key, val] of Object.entries(search)) {
    if (val === undefined || val === null || val === '') continue;
    if (typeof val === 'boolean') {
      params.set(key, val ? '1' : '0');
    } else {
      params.set(key, String(val));
    }
  }
  const qs = params.toString();
  return qs.length > 0 ? `${basePath}?${qs}` : basePath;
};

export const paths = {
  home: (): string => '/',
  settings: (search?: PlaySearchInput): string => appendSearchParams('/settings', search),
  play: (search?: PlaySearchInput): string => appendSearchParams('/play', search),
};
