import { createRouter, intentPreload } from '@solidjs/router';
import { HUE_PAIRED_ORDER } from '@labyrinth-life/ui';
import { lazy } from 'solid-js';
import * as v from 'valibot';
import type { DatasetEpoch } from '~/lib/domain/schemas';
import {
  getDynamicPageQuery,
  getFrontierQuery,
  getHumanRoleRaterQuery,
  getIconStudioQuery,
  getLoopsQuery,
  getManifestQuery,
  getOverviewQuery,
  getRoleStudioQuery,
  getSweepQuery,
  getTunerQuery,
} from '~/lib/client/queries';

const AUDIENCE_LENS_VALUES = [
  'coalition',
  'cqrBgg',
  'probBgg750',
  'coreBgg',
  'strategy24p',
  'social46p',
  'buyerBgg',
  'negChurn',
] as const;

const AI_MODE_VALUES = ['eb246', 'eb5', 'raw'] as const;

const DELTA_METRIC_VALUES = [
  'eb246',
  'eb5',
  'raw',
  'coalition',
  'cqrBgg',
  'lossPct',
  'teachMin',
  'jointScore',
] as const;

const FrontierSearchSchema = v.object({
  key: v.optional(v.string()),
  epoch: v.optional(v.picklist(['v9', 'v7'])),
  board: v.optional(v.picklist(['all', 'open', 'pm18', 'pm9', 'pm0'])),
  lens: v.optional(v.picklist(AUDIENCE_LENS_VALUES)),
  ai: v.optional(v.picklist(AI_MODE_VALUES)),
});

const TunerSearchSchema = v.object({
  key: v.optional(v.string()),
  base: v.optional(v.string()),
  epoch: v.optional(v.picklist(['v9', 'v7'])),
  lens: v.optional(v.picklist(AUDIENCE_LENS_VALUES)),
  ai: v.optional(v.picklist(AI_MODE_VALUES)),
  delta: v.optional(v.picklist(DELTA_METRIC_VALUES)),
  board: v.optional(v.picklist(['all', 'open', 'pm18', 'pm9', 'pm0'])),
  turn: v.optional(
    v.picklist(['all', 'choice', 'play-move-power', 'play-then-move', 'move-first']),
  ),
  minN: v.optional(v.string()),
  targets: v.optional(v.string()),
});

const RoleSearchSchema = v.object({
  focus: v.optional(v.string()),
  filter: v.optional(
    v.picklist(['all', 'bottom15', 'queued', 'edited', 'unedited', 'top_classic']),
  ),
  ontology: v.optional(v.string()),
  worldLayer: v.optional(v.string()),
  register: v.optional(v.string()),
  comedicDevice: v.optional(v.string()),
  humanDomain: v.optional(v.string()),
  stem: v.optional(v.string()),
  sort: v.optional(
    v.picklist(['weakest', 'strongest', 'grok_low', 'fable_low', 'punch_low', 'id']),
  ),
  view: v.optional(v.picklist(['grid', 'table'])),
});

const RoleRateSearchSchema = v.object({
  rater: v.optional(v.string()),
});

const IconSearchSchema = v.object({
  power: v.optional(v.string()),
  set: v.optional(v.string()),
});

function parseEpochSearch(search: string): DatasetEpoch | null {
  const raw = new URLSearchParams(search).get('epoch');
  return raw === 'v9' || raw === 'v7' ? raw : null;
}

function parseIconPowerSearch(search: string): string | null {
  const raw = new URLSearchParams(search).get('power');
  return raw && HUE_PAIRED_ORDER.includes(raw) ? raw : null;
}

const ReportsPage = lazy(() => import('./pages/ReportsPage'));

export const Router = createRouter({
  preload: () => {
    void getManifestQuery();
  },
  preloadLinks: intentPreload(),
  routes: [
    {
      path: '/',
      preload: () => {
        void getOverviewQuery();
      },
      component: lazy(() => import('./pages/OverviewPage')),
    },
    {
      path: '/rules/top',
      search: FrontierSearchSchema,
      preload: ({ location }) => {
        void getFrontierQuery(parseEpochSearch(location.search));
      },
      component: lazy(() => import('./pages/FrontierPage')),
    },
    {
      path: '/rules/tuner',
      search: TunerSearchSchema,
      preload: ({ location }) => {
        void getTunerQuery(parseEpochSearch(location.search));
      },
      component: lazy(() => import('./pages/TunerPage')),
    },
    {
      path: '/rules/progress',
      preload: () => {
        void getLoopsQuery();
      },
      component: lazy(() => import('./pages/LoopsPage')),
    },
    {
      path: '/rules/sweep',
      preload: () => {
        void getSweepQuery();
      },
      component: lazy(() => import('./pages/SweepPage')),
    },
    {
      path: '/roles/cards',
      search: RoleSearchSchema,
      preload: () => {
        void getRoleStudioQuery();
      },
      component: lazy(() => import('./pages/RolesPage')),
    },
    {
      path: '/roles/health',
      preload: () => {
        void getRoleStudioQuery();
      },
      component: lazy(() => import('./pages/RoleHealthPage')),
    },
    {
      path: '/roles/rater',
      search: RoleRateSearchSchema,
      preload: () => {
        void getHumanRoleRaterQuery();
      },
      component: lazy(() => import('./pages/RoleRatePage')),
    },
    {
      path: '/roles/insights',
      preload: () => {
        void getHumanRoleRaterQuery();
      },
      component: lazy(() => import('./pages/RoleInsightsPage')),
    },
    {
      path: '/style/overview',
      preload: () => {
        void getIconStudioQuery(null);
      },
      component: lazy(() => import('./pages/StyleOverviewPage')),
    },
    {
      path: '/style/icons',
      search: IconSearchSchema,
      preload: ({ location }) => {
        void getIconStudioQuery(parseIconPowerSearch(location.search));
      },
      component: lazy(() => import('./pages/IconsPage')),
    },
    {
      path: '/reports',
      preload: () => {
        void getManifestQuery();
      },
      component: ReportsPage,
    },
    {
      path: '/reports/:slug',
      preload: ({ params }) => {
        void getManifestQuery();
        if (params.slug) void getDynamicPageQuery(params.slug);
      },
      component: ReportsPage,
    },
  ],
});

export const { paths } = Router;
