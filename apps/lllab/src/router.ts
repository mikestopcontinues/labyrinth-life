import { createRouter, intentPreload } from '@solidjs/router';
import { lazy } from 'solid-js';
import * as v from 'valibot';
import {
  getDynamicPageQuery,
  getFrontierQuery,
  getIconStudioQuery,
  getLoopsQuery,
  getManifestQuery,
  getRoleStudioQuery,
  getSimsQuery,
  getTunerQuery,
} from '$lib/client/queries';

const TunerSearchSchema = v.object({
  key: v.optional(v.string()),
});

const RoleSearchSchema = v.object({
  focus: v.optional(v.string()),
});

export const Router = createRouter({
  preload: () => {
    void getManifestQuery();
  },
  preloadLinks: intentPreload(),
  routes: [
    {
      path: '/',
      preload: () => {
        void getFrontierQuery();
      },
      component: lazy(() => import('./pages/FrontierPage')),
    },
    {
      path: '/tuner',
      search: TunerSearchSchema,
      preload: () => {
        void getTunerQuery();
      },
      component: lazy(() => import('./pages/TunerPage')),
    },
    {
      path: '/loops',
      preload: () => {
        void getLoopsQuery();
      },
      component: lazy(() => import('./pages/LoopsPage')),
    },
    {
      path: '/sims',
      preload: () => {
        void getSimsQuery();
      },
      component: lazy(() => import('./pages/SimsPage')),
    },
    {
      path: '/sims/roles',
      search: RoleSearchSchema,
      preload: () => {
        void getRoleStudioQuery();
      },
      component: lazy(() => import('./pages/RolesPage')),
    },
    {
      path: '/sims/icons',
      preload: () => {
        void getIconStudioQuery();
      },
      component: lazy(() => import('./pages/IconsPage')),
    },
    {
      path: '/explore',
      preload: () => {
        void getManifestQuery();
      },
      component: lazy(() => import('./pages/ExplorePage')),
    },
    {
      path: '/explore/:slug',
      preload: ({ params }) => {
        if (params.slug) void getDynamicPageQuery(params.slug);
      },
      component: lazy(() => import('./pages/ExploreSlugPage')),
    },
  ],
});

export const { paths } = Router;
