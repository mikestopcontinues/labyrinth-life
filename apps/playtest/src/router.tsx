import { createRouter, defineRoutes } from '@solidjs/router';
import { PlayPage } from './pages/PlayPage';
import { SettingsPage } from './pages/SettingsPage';
import { SplashPage } from './pages/SplashPage';
import { playSearchSchema } from './search';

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
