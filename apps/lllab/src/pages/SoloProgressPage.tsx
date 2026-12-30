import { useNavigate, useSearchParams } from '@solidjs/router';
import { ArrowRight } from '@lucide/solid';
import { createDeferred, createMemo, createSignal, For, Show } from 'solid-js';
import * as v from 'valibot';
import { getSoloQuery } from '~/lib/client/queries';
import {
  computeSoloParetoFrontier,
  formatSoloDeckMode,
  getOracleEvalTier,
  getPrimaryEvalTier,
  humanSoloArchetype,
  humanSoloTier,
  isSoloBayesDataset,
  isSoloOracleTier,
  mapAblationSummariesByConfig,
  mapControlsByArchetype,
  pickArchetypeChampions,
  SOLO_DATASET_META,
  SoloDatasetKeySchema,
  type SoloDatasetKey,
} from '~/lib/domain/solo';
import { summarizeBayesStatus } from '~/lib/domain/soloPareto';
import { paths } from '~/router';
import {
  Badge,
  Button,
  EmptyState,
  FilterBar,
  LinkButton,
  MetricGrid,
  MetricTile,
  PageHeader,
  PageShell,
  Plate,
  PlateBody,
  PlateHeader,
  Select,
} from '~/ui';
import { SoloCalibrationPlate } from './solo/SoloCalibrationPlate';
import { SoloConfigsTablePlate } from './solo/SoloConfigsTablePlate';
import { SoloFrontierPlate } from './solo/SoloFrontierPlate';

export default function SoloProgressPage() {
  const navigate = useNavigate();
  const [searchParams, setSearchParams] = useSearchParams(paths.rules.solo.progress);
  const requestedDb = createMemo<SoloDatasetKey | null>(() => searchParams.db ?? null);
  const data = createDeferred(() => getSoloQuery(requestedDb()));

  const [hideControls, setHideControls] = createSignal(false);
  const archetypeFilter = createMemo(() => searchParams.archetype ?? 'all');

  const archetypes = createMemo(() => {
    const seen = new Set<string>();
    for (const c of data().configs) seen.add(c.archetype);
    return [...seen].toSorted((a, b) => humanSoloArchetype(a).localeCompare(humanSoloArchetype(b)));
  });

  const champions = createMemo(() => pickArchetypeChampions(data().configs));
  const controlsByArchetype = createMemo(() => mapControlsByArchetype(data().configs));
  const ablationByConfig = createMemo(() => mapAblationSummariesByConfig(data().ablations));
  const hasControls = createMemo(() => controlsByArchetype().size > 0);
  const hasAblations = createMemo(() => data().ablations.length > 0);

  const filteredConfigs = createMemo(() => {
    const arch = archetypeFilter();
    const noCtrl = hideControls();
    return data().configs.filter((c) => {
      if (arch !== 'all' && c.archetype !== arch) return false;
      if (noCtrl && c.isControl) return false;
      return true;
    });
  });

  const selectedConfig = createMemo(() => {
    const id = searchParams.config;
    const all = data().configs;
    if (id) {
      const hit = all.find((c) => c.configId === id);
      if (hit) return hit;
    }
    return filteredConfigs()[0] ?? all[0] ?? null;
  });

  const hasOracleTier = createMemo(() =>
    data().configs.some((c) => c.tiers.some((t) => isSoloOracleTier(t.agentTier))),
  );

  const oracleTierColLabel = createMemo(() => {
    for (const c of data().configs) {
      const orc = getOracleEvalTier(c.tiers);
      if (orc) return humanSoloTier(orc.agentTier);
    }
    return 'Oracle';
  });

  const hasStallRotary = createMemo(() =>
    data().configs.some((c) => c.tiers.some((t) => t.stallRotaryRate !== null)),
  );

  const primaryTierColLabel = createMemo(() => {
    const sample = data().configs.find((c) => c.tiers.length > 0);
    const tier = sample ? getPrimaryEvalTier(sample.tiers) : null;
    return tier ? `${humanSoloTier(tier.agentTier)}%` : 'Win%';
  });

  const configIdByLabel = createMemo(() => {
    const map = new Map<string, string>();
    for (const c of data().configs) map.set(c.label, c.configId);
    return map;
  });

  const selectedArchetypeConfigs = createMemo(() => {
    const sel = selectedConfig();
    if (!sel) return [];
    return data().configs.filter((c) => c.archetype === sel.archetype);
  });

  const selectedPareto = createMemo(() =>
    computeSoloParetoFrontier(
      selectedArchetypeConfigs(),
      data().audienceByVariant,
      data().audienceStudyLabel,
    ),
  );

  const bggShortLabel = createMemo(() =>
    data().audienceStudyLabel === 'SoloCQR v3' ? 'BGG v3' : 'BGG v2',
  );

  const selectedConvergence = createMemo(() => {
    const sel = selectedConfig();
    if (!sel) return [];
    return data().convergenceByArchetype[sel.archetype] ?? [];
  });

  const activeBayesStatus = createMemo(() =>
    isSoloBayesDataset(data().dataset) ? (data().bayesStatus ?? null) : null,
  );
  const bayesDeckModeLabel = createMemo(() => formatSoloDeckMode(activeBayesStatus()?.deckMode));
  const bayesStatusItems = createMemo(() => {
    const status = activeBayesStatus();
    if (!status) return [];
    return summarizeBayesStatus(status);
  });

  function selectConfig(configId: string) {
    setSearchParams({ config: configId }, { replace: false, scroll: false });
  }

  function inspectInSoloRules(configId: string) {
    navigate(
      paths.rules.solo({
        db: searchParams.db,
        archetype: searchParams.archetype,
        config: configId,
      }),
    );
  }

  return (
    <PageShell>
      <PageHeader
        title="Solo Progress"
        actions={
          <>
            <LinkButton href={paths.rules.solo({ db: searchParams.db })} variant="quiet">
              <span>Solo Rules</span>
              <ArrowRight size={12} strokeWidth={1.8} />
            </LinkButton>
            <Show when={data().availableDatasets.length > 1}>
              <Select
                id="solo-progress-dataset-select"
                name="soloDataset"
                aria-label="Solo sweep dataset"
                value={data().dataset}
                onChange={(e) => {
                  const parsed = v.safeParse(SoloDatasetKeySchema, e.currentTarget.value);
                  if (parsed.success) {
                    setSearchParams(
                      {
                        db:
                          parsed.output === data().availableDatasets[0] ? undefined : parsed.output,
                        config: undefined,
                      },
                      { replace: true, scroll: false },
                    );
                  }
                }}
              >
                <For each={data().availableDatasets} keyed={(k) => k}>
                  {(k) => (
                    <option value={k()}>
                      {data().datasetLabels[k()] ?? SOLO_DATASET_META[k()].label}
                    </option>
                  )}
                </For>
              </Select>
            </Show>
          </>
        }
      />

      <Show
        when={data().ready && selectedConfig()}
        fallback={
          <EmptyState
            eyebrow="Solo progress unavailable"
            title="No 1P Solo sweep database found"
            description={
              <>
                Expected <code>solo-phase1.sqlite</code> or <code>solo-sweep.sqlite</code> in{' '}
                <code>LLLAB_SOLO_DATA_DIR</code>.
              </>
            }
          />
        }
      >
        {(sel) => (
          <>
            <FilterBar
              aria-label="Solo progress filters"
              meta={
                <>
                  {filteredConfigs().length} configs · {archetypes().length} modes
                  <Show
                    when={
                      data().run && data().run!.host && data().run!.host !== 'unknown'
                        ? data().run!.host
                        : null
                    }
                  >
                    {(host) => <> · {host()}</>}
                  </Show>
                </>
              }
            >
              <Select
                id="solo-progress-archetype-filter"
                name="soloArchetype"
                aria-label="Filter by mode"
                value={archetypeFilter()}
                onChange={(e) => {
                  const next = e.currentTarget.value;
                  setSearchParams(
                    { archetype: next === 'all' ? undefined : next, config: undefined },
                    { replace: true, scroll: false },
                  );
                }}
              >
                <option value="all">All modes ({archetypes().length})</option>
                <For each={archetypes()} keyed={(a) => a}>
                  {(a) => <option value={a()}>{humanSoloArchetype(a())}</option>}
                </For>
              </Select>

              <Button
                active={hideControls()}
                aria-pressed={hideControls() ? 'true' : 'false'}
                onClick={() => setHideControls((prev) => !prev)}
              >
                Hide controls
              </Button>
            </FilterBar>

            <Show when={bayesStatusItems().length > 0}>
              <Plate id="solo-bayes-status" aria-label="Cross-mode Bayes explorer status">
                <PlateHeader
                  title="Cross-Mode Bayes Status"
                  controls={
                    <Show when={bayesDeckModeLabel()}>
                      {(label) => <Badge tone="baseline">{label()}</Badge>}
                    </Show>
                  }
                />
                <PlateBody>
                  <MetricGrid
                    columns={
                      bayesStatusItems().length >= 4
                        ? 4
                        : bayesStatusItems().length === 3
                          ? 3
                          : 'auto'
                    }
                  >
                    <For each={bayesStatusItems()} keyed={(item) => item.label}>
                      {(item) => (
                        <MetricTile label={item().label} value={item().value} note={item().note} />
                      )}
                    </For>
                  </MetricGrid>
                </PlateBody>
              </Plate>
            </Show>

            <Show when={selectedPareto().points.length >= 2 || selectedConvergence().length >= 2}>
              <SoloFrontierPlate
                archetype={sel().archetype}
                selectedConfigId={sel().configId}
                variantCount={selectedArchetypeConfigs().length}
                pareto={selectedPareto()}
                convergence={selectedConvergence()}
                bggShortLabel={bggShortLabel()}
                onSelectConfig={selectConfig}
              />
            </Show>

            <Show when={data().audienceCalibration}>
              {(cal) => (
                <SoloCalibrationPlate
                  calibration={cal()}
                  audienceStudyLabel={data().audienceStudyLabel}
                  selectedConfigId={sel().configId}
                  configIdByLabel={configIdByLabel()}
                  champions={champions()}
                  onSelectConfig={selectConfig}
                />
              )}
            </Show>

            <SoloConfigsTablePlate
              mode="all"
              title="All Tested Configs"
              configs={filteredConfigs()}
              selectedConfigId={sel().configId}
              hasControls={hasControls()}
              hasAblations={hasAblations()}
              hasOracleTier={hasOracleTier()}
              hasStallRotary={hasStallRotary()}
              primaryTierColLabel={primaryTierColLabel()}
              oracleTierColLabel={oracleTierColLabel()}
              controlsByArchetype={controlsByArchetype()}
              ablationByConfig={ablationByConfig()}
              audienceByVariant={data().audienceByVariant}
              onSelectConfig={inspectInSoloRules}
            />
          </>
        )}
      </Show>
    </PageShell>
  );
}
