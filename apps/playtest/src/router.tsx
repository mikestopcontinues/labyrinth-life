import { createRouter, defineRoutes } from '@solidjs/router';
import { lazy } from 'solid-js';
import { SplashPage } from './pages/SplashPage';
import { ROUTE_PATHS } from './routes';
import { playSearchSchema } from './search';

export { paths } from './routes';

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
