import { createRouter, defineRoutes } from '@solidjs/router';
import { playSearchSchema } from './search';

export const ROUTE_PATHS = {
  home: '/',
  settings: '/settings',
  play: '/play',
} as const;

const routePathSpecs = defineRoutes([
  { path: ROUTE_PATHS.home },
  { path: ROUTE_PATHS.settings, search: playSearchSchema },
  { path: ROUTE_PATHS.play, search: playSearchSchema },
]);

export const { paths } = createRouter({ routes: routePathSpecs });
