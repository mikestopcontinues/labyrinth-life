import { useSearchParams } from '@solidjs/router';
import { ArrowRight } from '@lucide/solid';
import { createDeferred, createMemo, For, Show } from 'solid-js';
import * as v from 'valibot';
import { getSoloQuery } from '~/lib/client/queries';
import { SoloRulesModeCard } from '~/lib/components/SoloRulesModeCard';
import { SoloSharedBoxPlate } from '~/lib/components/SoloSharedBoxPlate';
import {
  SoloEvaluatedVariationsPlate,
  SoloUpcomingVariationsPlate,
} from '~/lib/components/SoloVariationsPlates';
import { ownLookup } from '~/lib/domain/narrow';
import { resolveSoloPlaytestTarget } from '~/lib/domain/playtestLink';
import {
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
import { paths } from '~/router';
import {
  buttonClassName,
  EmptyState,
  FilterBar,
  LinkButton,
  PageHeader,
  PageShell,
  SegmentedControl,
  Select,
} from '~/ui';
import { SoloAllModesParetoPlate } from './solo/SoloAllModesParetoPlate';
import { SoloConfigDetailPlate } from './solo/SoloConfigDetailPlate';
import { SoloConfigsTablePlate } from './solo/SoloConfigsTablePlate';
import { SoloDeepDiagnosticsPlate } from './solo/SoloDeepDiagnosticsPlate';
import { SoloSingleKnobSwapsPlate } from './solo/SoloSingleKnobSwapsPlate';

export default function SoloPage() {
  const [searchParams, setSearchParams] = useSearchParams(paths.rules.solo);
  const requestedDb = createMemo<SoloDatasetKey | null>(() => searchParams.db ?? null);
  const data = createDeferred(() => getSoloQuery(requestedDb()));

  const champions = createMemo(() => pickArchetypeChampions(data().configs));
  const controlsByArchetype = createMemo(() => mapControlsByArchetype(data().configs));
  const ablationByConfig = createMemo(() => mapAblationSummariesByConfig(data().ablations));
  const hasControls = createMemo(() => controlsByArchetype().size > 0);
  const hasAblations = createMemo(() => data().ablations.length > 0);
  const hasAudienceOverlay = createMemo(() => Object.keys(data().audienceByArchetype).length > 0);

  const selectedConfig = createMemo(() => {
    const id = searchParams.config;
    const all = data().configs;
    if (id) {
      const hit = all.find((c) => c.configId === id);
      if (hit) return hit;
    }
    const arch = searchParams.archetype;
    if (arch) {
      const champ = champions().find((c) => c.archetype === arch);
      if (champ) return champ;
    }
    return champions()[0] ?? all[0] ?? null;
  });

  const soloPlayTarget = createMemo(() => {
    const sel = selectedConfig();
    return sel
      ? resolveSoloPlaytestTarget(sel.archetype, {
          configId: sel.configId,
          dataset: data().dataset,
        })
      : null;
  });

  const modeOptions = createMemo(() =>
    champions().map((c) => ({
      value: c.configId,
      label: humanSoloArchetype(c.archetype),
    })),
  );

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
    const exact = data().audienceByVariant[sel.label];
    if (exact) return exact;
    if (isSoloBayesDataset(data().dataset)) return null;
    return data().audienceByArchetype[sel.archetype] ?? null;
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

  const selectedRulesMode = createMemo(() => {
    const sel = selectedConfig();
    const report = data().rulesReport;
    if (!sel || !report) return null;
    return report.modes.find((m) => m.archetype === sel.archetype) ?? null;
  });

  const selectedSwaps = createMemo(() => {
    const sel = selectedConfig();
    if (!sel) return [];
    return ownLookup(data().singleKnobSwapsByConfig, sel.configId) ?? [];
  });

  function selectConfig(configId: string) {
    setSearchParams({ config: configId, archetype: undefined }, { replace: false, scroll: false });
  }

  return (
    <PageShell>
      <PageHeader
        title="Solo Rules"
        actions={
          <>
            <LinkButton href={paths.rules.solo.progress({ db: searchParams.db })} variant="quiet">
              <span>Solo Progress</span>
              <ArrowRight size={12} strokeWidth={1.8} />
            </LinkButton>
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
            <Show when={soloPlayTarget()}>
              {(target) => {
                const variantLabel = () => (target().variant === 'wave1' ? 'Wave 1' : 'v7');
                const btnLabel = () =>
                  target().exactMatch
                    ? `Play ${variantLabel()} in Playtest`
                    : `Play ${variantLabel()} preset`;
                const btnTitle = () =>
                  target().exactMatch
                    ? `Open this exact ${variantLabel()} solo preset in the interactive Playtest browser app`
                    : `This evaluated cell is not a compiled Playtest preset; opens the closest ${variantLabel()} preset for this mode`;
                return (
                  <a
                    class={buttonClassName('primary')}
                    href={target().href}
                    target="_blank"
                    rel="noopener noreferrer"
                    title={btnTitle()}
                  >
                    {btnLabel()}
                  </a>
                );
              }}
            </Show>
          </>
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
            <Show when={modeOptions().length > 1}>
              <FilterBar
                aria-label="Solo mode selector"
                meta={`${champions().length} modes · ${data().configs.length} tested`}
              >
                <SegmentedControl
                  aria-label="Select 1P solo mode"
                  options={modeOptions()}
                  value={
                    champions().find((c) => c.archetype === sel().archetype)?.configId ??
                    sel().configId
                  }
                  onChange={selectConfig}
                />
              </FilterBar>
            </Show>

            <Show when={data().liveSharedBoxSummary}>
              {(sum) => (
                <SoloSharedBoxPlate
                  summary={sum()}
                  selectedEval={sel().liveAudience ?? null}
                  selectedConfigId={sel().configId}
                  selectedLabel={sel().label}
                  onSelectBest={() => selectConfig(sum().bestConfigId)}
                />
              )}
            </Show>

            <SoloAllModesParetoPlate
              configs={data().configs}
              selectedConfigId={sel().configId}
              portfolio={data().livePortfolio ?? null}
              deckMode={
                isSoloBayesDataset(data().dataset) ? (data().bayesStatus?.deckMode ?? null) : null
              }
              onSelectConfig={selectConfig}
            />

            <SoloConfigsTablePlate
              mode="champions"
              distilled
              showPlayAction
              dataset={data().dataset}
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
            />

            <SoloSingleKnobSwapsPlate swaps={selectedSwaps()} onSelectConfig={selectConfig} />

            <SoloDeepDiagnosticsPlate
              config={sel()}
              audience={selectedAudience()}
              audienceStudyLabel={data().audienceStudyLabel}
              archetypeFinalistId={selectedArchetypeFinalistId()}
              ablations={selectedAblations()}
              hasStallRotary={hasStallRotary()}
              onSelectConfig={selectConfig}
            />

            <Show when={selectedRulesMode()}>
              {(mode) => (
                <>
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
                  <SoloEvaluatedVariationsPlate id="solo-evaluated-variations" mode={mode()} />
                  <SoloUpcomingVariationsPlate id="solo-upcoming-variations" mode={mode()} />
                </>
              )}
            </Show>
          </>
        )}
      </Show>
    </PageShell>
  );
}
