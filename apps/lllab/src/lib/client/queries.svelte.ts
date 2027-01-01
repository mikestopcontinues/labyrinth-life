import {
  fetchAblationsData,
  fetchDynamicPage,
  fetchHumanRoleRaterData,
  fetchIconStudioData,
  fetchLoopsData,
  fetchManifest,
  fetchOverviewData,
  fetchRoleStudioData,
  fetchRulesCalibrationData,
  fetchRulesData,
  fetchSoloData,
  fetchSoloRulesReport,
  fetchSoloSweepConfig,
  fetchSweepData,
} from '~/lib/client/api';
import type { DatasetEpoch } from '~/lib/domain/schemas';
import type { SoloDatasetKey } from '~/lib/domain/solo';
import {
  createQueryFamily,
  prefetchQuery,
  resetQueryCache,
  revalidateQueries,
  useQuery,
  type QueryResult,
  type QuerySpec,
} from './queryCache.svelte';

export { createQueryFamily, prefetchQuery, resetQueryCache, revalidateQueries, useQuery };
export type { QueryResult, QuerySpec };

type ManifestData = Awaited<ReturnType<typeof fetchManifest>>;
type OverviewData = Awaited<ReturnType<typeof fetchOverviewData>>;
type RulesData = Awaited<ReturnType<typeof fetchRulesData>>;
type RulesCalibrationData = Awaited<ReturnType<typeof fetchRulesCalibrationData>>;
type LoopsData = Awaited<ReturnType<typeof fetchLoopsData>>;
type RoleStudioData = Awaited<ReturnType<typeof fetchRoleStudioData>>;
type HumanRoleRaterData = Awaited<ReturnType<typeof fetchHumanRoleRaterData>>;
type IconStudioData = Awaited<ReturnType<typeof fetchIconStudioData>>;
type SweepData = Awaited<ReturnType<typeof fetchSweepData>>;
type AblationsData = Awaited<ReturnType<typeof fetchAblationsData>>;
type SoloData = Awaited<ReturnType<typeof fetchSoloData>>;
type SoloRulesReportData = Awaited<ReturnType<typeof fetchSoloRulesReport>>;
type SoloSweepConfigData = Awaited<ReturnType<typeof fetchSoloSweepConfig>>;
type DynamicPageData = Awaited<ReturnType<typeof fetchDynamicPage>>;

const manifestFamily = createQueryFamily<ManifestData>('lllab:manifest');
const overviewFamily = createQueryFamily<OverviewData>('lllab:overview');
const rulesFamily = createQueryFamily<RulesData>('lllab:rules');
const rulesCalibrationFamily = createQueryFamily<RulesCalibrationData>('lllab:rules-calibration');
const loopsFamily = createQueryFamily<LoopsData>('lllab:loops');
const roleStudioFamily = createQueryFamily<RoleStudioData>('lllab:roles');
const humanRoleRaterFamily = createQueryFamily<HumanRoleRaterData>('lllab:role-rate');
const iconStudioFamily = createQueryFamily<IconStudioData>('lllab:icons');
const sweepFamily = createQueryFamily<SweepData>('lllab:sweep');
const ablationsFamily = createQueryFamily<AblationsData>('lllab:ablations');
const soloFamily = createQueryFamily<SoloData>('lllab:solo');
const soloRulesReportFamily = createQueryFamily<SoloRulesReportData>('lllab:solo-rules-report');
const soloSweepConfigFamily = createQueryFamily<SoloSweepConfigData>('lllab:solo-sweep-config');
const dynamicPageFamily = createQueryFamily<DynamicPageData>('lllab:page');

function keyPart(value: string | null | undefined): string {
  return value && value.length > 0 ? value : 'default';
}

export function manifestQuerySpec(): QuerySpec<ManifestData> {
  return {
    key: 'lllab:manifest',
    baseKey: 'lllab:manifest',
    fetcher: () => fetchManifest(),
    store: manifestFamily,
  };
}

export function overviewQuerySpec(configKey: string | null = null): QuerySpec<OverviewData> {
  return {
    key: `lllab:overview:${keyPart(configKey)}`,
    baseKey: 'lllab:overview',
    fetcher: () => fetchOverviewData(configKey),
    store: overviewFamily,
  };
}

export function rulesQuerySpec(epoch: DatasetEpoch | null = null): QuerySpec<RulesData> {
  return {
    key: `lllab:rules:${keyPart(epoch)}`,
    baseKey: 'lllab:rules',
    fetcher: () => fetchRulesData(epoch),
    store: rulesFamily,
  };
}

export function rulesCalibrationQuerySpec(): QuerySpec<RulesCalibrationData> {
  return {
    key: 'lllab:rules-calibration',
    baseKey: 'lllab:rules-calibration',
    fetcher: () => fetchRulesCalibrationData(),
    store: rulesCalibrationFamily,
  };
}

export function loopsQuerySpec(): QuerySpec<LoopsData> {
  return {
    key: 'lllab:loops',
    baseKey: 'lllab:loops',
    fetcher: () => fetchLoopsData(),
    store: loopsFamily,
  };
}

export function roleStudioQuerySpec(): QuerySpec<RoleStudioData> {
  return {
    key: 'lllab:roles',
    baseKey: 'lllab:roles',
    fetcher: () => fetchRoleStudioData(),
    store: roleStudioFamily,
  };
}

export function humanRoleRaterQuerySpec(): QuerySpec<HumanRoleRaterData> {
  return {
    key: 'lllab:role-rate',
    baseKey: 'lllab:role-rate',
    fetcher: () => fetchHumanRoleRaterData(),
    store: humanRoleRaterFamily,
  };
}

export function iconStudioQuerySpec(initialPower: string | null = null): QuerySpec<IconStudioData> {
  return {
    key: `lllab:icons:${keyPart(initialPower)}`,
    baseKey: 'lllab:icons',
    fetcher: () => fetchIconStudioData(initialPower),
    store: iconStudioFamily,
  };
}

export function sweepQuerySpec(): QuerySpec<SweepData> {
  return {
    key: 'lllab:sweep',
    baseKey: 'lllab:sweep',
    fetcher: () => fetchSweepData(),
    store: sweepFamily,
  };
}

export function ablationsQuerySpec(): QuerySpec<AblationsData> {
  return {
    key: 'lllab:ablations',
    baseKey: 'lllab:ablations',
    fetcher: () => fetchAblationsData(),
    store: ablationsFamily,
  };
}

export function soloQuerySpec(dataset: SoloDatasetKey | null = null): QuerySpec<SoloData> {
  return {
    key: `lllab:solo:${keyPart(dataset)}`,
    baseKey: 'lllab:solo',
    fetcher: () => fetchSoloData(dataset),
    store: soloFamily,
  };
}

export function soloRulesReportQuerySpec(): QuerySpec<SoloRulesReportData> {
  return {
    key: 'lllab:solo-rules-report',
    baseKey: 'lllab:solo-rules-report',
    fetcher: () => fetchSoloRulesReport(),
    store: soloRulesReportFamily,
  };
}

export function soloSweepConfigQuerySpec(
  dataset: SoloDatasetKey | null = null,
): QuerySpec<SoloSweepConfigData> {
  return {
    key: `lllab:solo-sweep-config:${keyPart(dataset)}`,
    baseKey: 'lllab:solo-sweep-config',
    fetcher: () => fetchSoloSweepConfig(dataset),
    store: soloSweepConfigFamily,
  };
}

export function dynamicPageQuerySpec(slug: string): QuerySpec<DynamicPageData> {
  return {
    key: `lllab:page:${slug}`,
    baseKey: 'lllab:page',
    fetcher: () => fetchDynamicPage(slug),
    store: dynamicPageFamily,
  };
}

export function getManifestQuery(): Promise<ManifestData> {
  return prefetchQuery(manifestQuerySpec());
}

export function getOverviewQuery(configKey: string | null = null): Promise<OverviewData> {
  return prefetchQuery(overviewQuerySpec(configKey));
}

export function getRulesQuery(epoch: DatasetEpoch | null = null): Promise<RulesData> {
  return prefetchQuery(rulesQuerySpec(epoch));
}

export function getRulesCalibrationQuery(): Promise<RulesCalibrationData> {
  return prefetchQuery(rulesCalibrationQuerySpec());
}

export function getLoopsQuery(): Promise<LoopsData> {
  return prefetchQuery(loopsQuerySpec());
}

export function getRoleStudioQuery(): Promise<RoleStudioData> {
  return prefetchQuery(roleStudioQuerySpec());
}

export function getHumanRoleRaterQuery(): Promise<HumanRoleRaterData> {
  return prefetchQuery(humanRoleRaterQuerySpec());
}

export function getIconStudioQuery(initialPower: string | null = null): Promise<IconStudioData> {
  return prefetchQuery(iconStudioQuerySpec(initialPower));
}

export function getSweepQuery(): Promise<SweepData> {
  return prefetchQuery(sweepQuerySpec());
}

export function getAblationsQuery(): Promise<AblationsData> {
  return prefetchQuery(ablationsQuerySpec());
}

export function getSoloQuery(dataset: SoloDatasetKey | null = null): Promise<SoloData> {
  return prefetchQuery(soloQuerySpec(dataset));
}

export function getSoloRulesReportQuery(): Promise<SoloRulesReportData> {
  return prefetchQuery(soloRulesReportQuerySpec());
}

export function getSoloSweepConfigQuery(
  dataset: SoloDatasetKey | null = null,
): Promise<SoloSweepConfigData> {
  return prefetchQuery(soloSweepConfigQuerySpec(dataset));
}

export function getDynamicPageQuery(slug: string): Promise<DynamicPageData> {
  return prefetchQuery(dynamicPageQuerySpec(slug));
}
