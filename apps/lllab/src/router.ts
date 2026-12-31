import { createRouter, intentPreload, useNavigate } from '@solidjs/router';
import { HUE_PAIRED_ORDER } from '@lablife/ui';
import { lazy, onSettled } from 'solid-js';
import * as v from 'valibot';
import type { DatasetEpoch } from '~/lib/domain/schemas';
import {
  getAblationsQuery,
  getDynamicPageQuery,
  getHumanRoleRaterQuery,
  getIconStudioQuery,
  getLoopsQuery,
  getManifestQuery,
  getOverviewQuery,
  getRoleStudioQuery,
  getRulesCalibrationQuery,
  getRulesQuery,
  getSoloQuery,
  getSoloRulesReportQuery,
  getSoloSweepConfigQuery,
  getSweepQuery,
} from '~/lib/client/queries';
import { AblationSortKeySchema } from '~/lib/domain/ablations';
import { SoloDatasetKeySchema, type SoloDatasetKey } from '~/lib/domain/solo';

const DELTA_METRIC_VALUES = ['eb5', 'cqrBgg', 'lossPct', 'teachMin', 'jointScore'] as const;

const RulesSearchSchema = v.object({
  key: v.optional(v.string()),
  base: v.optional(v.string()),
  epoch: v.optional(v.picklist(['mp'])),
  delta: v.optional(v.picklist(DELTA_METRIC_VALUES)),
  board: v.optional(v.picklist(['all', 'open', 'pm18', 'pm9'])),
  turn: v.optional(v.picklist(['all', 'choice', 'play-then-move', 'move-first'])),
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

const SoloSearchSchema = v.object({
  db: v.optional(SoloDatasetKeySchema),
  archetype: v.optional(v.string()),
  config: v.optional(v.string()),
  cell: v.optional(v.string()),
  base: v.optional(v.string()),
});

const AblationsSearchSchema = v.object({
  exp: v.optional(v.string()),
  variant: v.optional(v.string()),
  board: v.optional(v.string()),
  sort: v.optional(AblationSortKeySchema),
});

function parseSoloDbSearch(search: string): SoloDatasetKey | null {
  const raw = new URLSearchParams(search).get('db');
  const parsed = v.safeParse(SoloDatasetKeySchema, raw);
  return parsed.success ? parsed.output : null;
}

function parseEpochSearch(search: string): DatasetEpoch | null {
  const raw = new URLSearchParams(search).get('epoch');
  return raw === 'mp' ? raw : null;
}

function makeRedirect(to: string) {
  return function RedirectRoute() {
    const navigate = useNavigate();
    onSettled(() => {
      navigate(to, { replace: true });
    });
    return null;
  };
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
      path: '/rules',
      search: RulesSearchSchema,
      preload: ({ location }) => {
        void getRulesQuery(parseEpochSearch(location.search));
      },
      component: lazy(() => import('./pages/RulesPage')),
    },
    {
      path: '/rules/progress',
      preload: () => {
        void getLoopsQuery();
        void getSweepQuery();
      },
      component: lazy(() => import('./pages/ProgressPage')),
    },
    {
      path: '/rules/ablations',
      search: AblationsSearchSchema,
      preload: () => {
        void getAblationsQuery();
      },
      component: lazy(() => import('./pages/AblationsPage')),
    },
    {
      path: '/rules/solo',
      search: SoloSearchSchema,
      preload: ({ location }) => {
        void getSoloQuery(parseSoloDbSearch(location.search));
      },
      component: lazy(() => import('./pages/SoloPage')),
    },
    {
      path: '/rules/solo/progress',
      search: SoloSearchSchema,
      preload: ({ location }) => {
        const db = parseSoloDbSearch(location.search);
        void getSoloQuery(db);
        void getSoloSweepConfigQuery(db);
      },
      component: lazy(() => import('./pages/SoloProgressPage')),
    },
    {
      path: '/roles',
      component: makeRedirect('/roles/cards'),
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
      path: '/style',
      component: makeRedirect('/style/overview'),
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
        if (params.slug === 'audience-calibration') {
          void getRulesCalibrationQuery();
        } else if (params.slug === 'solo-rules') {
          void getSoloRulesReportQuery();
        } else if (params.slug === 'ablations') {
          void getAblationsQuery();
        } else if (params.slug) {
          void getDynamicPageQuery(params.slug);
        }
      },
      component: ReportsPage,
    },
    {
      path: '*',
      component: makeRedirect('/'),
    },
  ],
});

export const { paths } = Router;
