import { createRouter, defineRoutes } from '@solidjs/router';
import { lazy } from 'solid-js';
import { SplashPage } from './pages/SplashPage';
import { playSearchSchema } from './search';

const SettingsPage = lazy(() => import('./pages/SettingsPage'));
const PlayPage = lazy(() => import('./pages/PlayPage'));

const routes = defineRoutes([
  {
    path: '/',
    component: SplashPage,
  },
  {
    path: '/settings',
    search: playSearchSchema,
    component: SettingsPage,
  },
  {
    path: '/play',
    search: playSearchSchema,
    component: PlayPage,
  },
]);

export const Router = createRouter({ routes });
export const { paths } = Router;
