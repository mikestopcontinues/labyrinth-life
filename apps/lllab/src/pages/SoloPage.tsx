import { useSearchParams } from '@solidjs/router';
import { createDeferred, createMemo, createSignal, For, Show } from 'solid-js';
import * as v from 'valibot';
import { getSoloQuery } from '~/lib/client/queries';
import { SoloRulesModeCard } from '~/lib/components/SoloRulesModeCard';
import { SoloSharedBoxPlate } from '~/lib/components/SoloSharedBoxPlate';
import {
  computeSoloParetoFrontier,
  getOracleEvalTier,
  getPrimaryEvalTier,
  humanSoloArchetype,
  humanSoloTier,
  isSoloOracleTier,
  mapAblationSummariesByConfig,
  mapControlsByArchetype,
  pickArchetypeChampions,
  SOLO_DATASET_META,
  SoloDatasetKeySchema,
  type SoloDatasetKey,
} from '~/lib/domain/solo';
import { paths } from '~/router';
import { Button, EmptyState, FilterBar, PageHeader, PageShell, Select } from '~/ui';
import { SoloCalibrationPlate } from './solo/SoloCalibrationPlate';
import { SoloConfigDetailPlate } from './solo/SoloConfigDetailPlate';
import { SoloConfigsTablePlate } from './solo/SoloConfigsTablePlate';
import { SoloFrontierPlate } from './solo/SoloFrontierPlate';

export default function SoloPage() {
  const [searchParams, setSearchParams] = useSearchParams(paths.rules.solo);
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
  const hasAudienceOverlay = createMemo(() => Object.keys(data().audienceByArchetype).length > 0);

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

  const maxTierCount = createMemo(() =>
    data().configs.reduce((acc, c) => Math.max(acc, c.tiers.length), 0),
  );

  const primaryTierColLabel = createMemo(() => {
    const sample = data().configs.find((c) => c.tiers.length > 0);
    const tier = sample ? getPrimaryEvalTier(sample.tiers) : null;
    return tier ? `${humanSoloTier(tier.agentTier)}%` : 'Win%';
  });

  const selectedAblations = createMemo(() => {
    const sel = selectedConfig();
    if (!sel) return [];
    return data()
      .ablations.filter((a) => a.baseConfigId === sel.configId)
      .toSorted(
        (a, b) =>
          Math.abs(b.winRateDelta) - Math.abs(a.winRateDelta) ||
          b.policyJsd - a.policyJsd ||
          a.ablationKind.localeCompare(b.ablationKind),
      );
  });

  const selectedControl = createMemo(() => {
    const sel = selectedConfig();
    if (!sel || sel.isControl) return null;
    return controlsByArchetype().get(sel.archetype) ?? null;
  });

  const selectedAudience = createMemo(() => {
    const sel = selectedConfig();
    if (!sel) return null;
    return data().audienceByVariant[sel.label] ?? data().audienceByArchetype[sel.archetype] ?? null;
  });

  const configIdByLabel = createMemo(() => {
    const map = new Map<string, string>();
    for (const c of data().configs) map.set(c.label, c.configId);
    return map;
  });

  const selectedArchetypeFinalistId = createMemo(() => {
    const sel = selectedConfig();
    const cal = data().audienceCalibration;
    if (!sel || !cal) return null;
    const fin = cal.finalists.find((f) => f.archetype === sel.archetype);
    if (!fin || fin.engineLabel === sel.label) return null;
    return configIdByLabel().get(fin.engineLabel) ?? null;
  });

  const selectedOracleTier = createMemo(() => {
    const sel = selectedConfig();
    return sel ? getOracleEvalTier(sel.tiers) : null;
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

  const selectedRulesMode = createMemo(() => {
    const sel = selectedConfig();
    const report = data().rulesReport;
    if (!sel || !report) return null;
    return report.modes.find((m) => m.archetype === sel.archetype) ?? null;
  });

  function selectConfig(configId: string) {
    setSearchParams({ config: configId }, { replace: false, scroll: false });
  }

  return (
    <PageShell>
      <PageHeader
        title="Solo (1P)"
        actions={
          <Show when={data().availableDatasets.length > 1}>
            <Select
              id="solo-dataset-select"
              name="soloDataset"
              aria-label="Solo sweep dataset"
              value={data().dataset}
              onChange={(e) => {
                const parsed = v.safeParse(SoloDatasetKeySchema, e.currentTarget.value);
                if (parsed.success) {
                  setSearchParams(
                    {
                      db: parsed.output === data().availableDatasets[0] ? undefined : parsed.output,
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
        }
      />

      <Show
        when={data().ready && selectedConfig()}
        fallback={
          <EmptyState
            eyebrow="Solo telemetry unavailable"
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
              aria-label="Solo filters"
              meta={
                <>
                  {filteredConfigs().length} configs · {archetypes().length} archetypes ·{' '}
                  {maxTierCount()} tiers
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
                id="solo-archetype-filter"
                name="soloArchetype"
                aria-label="Filter by archetype"
                value={archetypeFilter()}
                onChange={(e) => {
                  const next = e.currentTarget.value;
                  setSearchParams(
                    { archetype: next === 'all' ? undefined : next },
                    { replace: true, scroll: false },
                  );
                }}
              >
                <option value="all">All archetypes ({archetypes().length})</option>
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

            <Show when={data().liveSharedBoxSummary}>
              {(sum) => (
                <SoloSharedBoxPlate
                  summary={sum()}
                  selectedEval={sel().liveAudience ?? null}
                  selectedLabel={sel().label}
                  selectedArchetype={sel().archetype}
                  onSelectBest={() => selectConfig(sum().bestConfigId)}
                />
              )}
            </Show>

            <SoloConfigsTablePlate
              mode="champions"
              title="Archetype Champions"
              configs={champions()}
              selectedConfigId={sel().configId}
              hasControls={hasControls()}
              hasAudienceOverlay={hasAudienceOverlay()}
              audienceStudyLabel={data().audienceStudyLabel}
              hasAblations={hasAblations()}
              hasOracleTier={hasOracleTier()}
              hasStallRotary={hasStallRotary()}
              primaryTierColLabel={primaryTierColLabel()}
              oracleTierColLabel={oracleTierColLabel()}
              controlsByArchetype={controlsByArchetype()}
              ablationByConfig={ablationByConfig()}
              audienceByVariant={data().audienceByVariant}
              audienceByArchetype={data().audienceByArchetype}
              onSelectConfig={selectConfig}
            />

            <SoloConfigDetailPlate
              config={sel()}
              control={selectedControl()}
              oracleTier={selectedOracleTier()}
              audience={selectedAudience()}
              audienceStudyLabel={data().audienceStudyLabel}
              archetypeFinalistId={selectedArchetypeFinalistId()}
              ablations={selectedAblations()}
              hasStallRotary={hasStallRotary()}
              onSelectConfig={selectConfig}
            />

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

            <Show when={selectedRulesMode()}>
              {(mode) => (
                <SoloRulesModeCard
                  mode={mode()}
                  headerAction={
                    <a
                      href={paths.reports('solo-rules')}
                      class="mono"
                      style={{ 'font-size': '11px' }}
                    >
                      Full Report →
                    </a>
                  }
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
              onSelectConfig={selectConfig}
            />
          </>
        )}
      </Show>
    </PageShell>
  );
}
