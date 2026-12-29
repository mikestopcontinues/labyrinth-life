import { createRouter, defineRoutes } from '@solidjs/router';
import { lazy } from 'solid-js';
import { playSearchSchema } from './search';

const ROUTE_PATHS = {
  home: '/',
  settings: '/settings',
  play: '/play',
} as const;

const SplashPage = lazy(() => import('./pages/SplashPage'));
const SettingsPage = lazy(() => import('./pages/SettingsPage'));
const PlayPage = lazy(() => import('./pages/PlayPage'));

const routes = defineRoutes([
  {
    path: ROUTE_PATHS.home,
    component: SplashPage,
  },
  {
    path: ROUTE_PATHS.settings,
    search: playSearchSchema,
    component: SettingsPage,
  },
  {
    path: ROUTE_PATHS.play,
    search: playSearchSchema,
    component: PlayPage,
  },
]);

export const Router = createRouter({ routes });
export const { paths } = Router;
