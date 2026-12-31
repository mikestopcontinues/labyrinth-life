import { useSearchParams } from '@solidjs/router';
import { AlertTriangle, ArrowRight } from '@lucide/solid';
import {
  createDeferred,
  createEffect,
  createMemo,
  createSignal,
  For,
  onSettled,
  Show,
} from 'solid-js';
import * as v from 'valibot';
import { evaluateSoloTuner } from '~/lib/client/api';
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
import type {
  SoloTunerEval,
  SoloTunerOption,
  SoloTunerResponse,
} from '~/lib/domain/soloTunerSchemas';
import { paths } from '~/router';
import {
  Button,
  buttonClassName,
  EmptyState,
  FilterBar,
  LinkButton,
  PageHeader,
  PageShell,
  Plate,
  SegmentedControl,
  Select,
} from '~/ui';
import { isEditableTarget } from './rules/rulesLandscapeHelpers';
import { SoloAllModesParetoPlate } from './solo/SoloAllModesParetoPlate';
import { SoloConfigDetailPlate } from './solo/SoloConfigDetailPlate';
import { SoloConfigsTablePlate } from './solo/SoloConfigsTablePlate';
import { SoloDeepDiagnosticsPlate } from './solo/SoloDeepDiagnosticsPlate';
import { SoloRulesetSentence, type SoloTunerMetric } from './solo/SoloRulesetSentence';
import { SoloSingleKnobSwapsPlate } from './solo/SoloSingleKnobSwapsPlate';

export default function SoloPage() {
  const [searchParams, setSearchParams] = useSearchParams(paths.rules.solo);
  const requestedDb = createMemo<SoloDatasetKey | null>(() => searchParams.db ?? null);
  const data = createDeferred(() => getSoloQuery(requestedDb()));

  const [tuner, setTuner] = createSignal<SoloTunerResponse | null>(null);
  const [tunerPending, setTunerPending] = createSignal(false);
  const [tunerError, setTunerError] = createSignal<string | null>(null);
  const [tunerRetryTick, setTunerRetryTick] = createSignal(0);
  const [tunerMetric, setTunerMetric] = createSignal<SoloTunerMetric>('soloScore');
  const [previousTunerEval, setPreviousTunerEval] = createSignal<SoloTunerEval | null>(null);
  const [stepBackDepth, setStepBackDepth] = createSignal(0);

  const champions = createMemo(() => pickArchetypeChampions(data().configs));
  const controlsByArchetype = createMemo(() => mapControlsByArchetype(data().configs));
  const ablationByConfig = createMemo(() => mapAblationSummariesByConfig(data().ablations));
  const hasControls = createMemo(() => controlsByArchetype().size > 0);
  const hasAblations = createMemo(() => data().ablations.length > 0);
  const hasAudienceOverlay = createMemo(() => Object.keys(data().audienceByArchetype).length > 0);

  const selectedConfig = createMemo(() => {
    if (searchParams.cell) {
      const te = tuner()?.selected;
      if (te?.configId) {
        const match = data().configs.find((c) => c.configId === te.configId);
        if (match) return match;
      }
      return null;
    }
    const id = searchParams.config;
    const all = data().configs;
    if (id) {
      const hit = all.find((c) => c.configId === id);
      if (hit) return hit;
    }
    const arch = searchParams.archetype;
    if (arch) {
      return champions().find((c) => c.archetype === arch) ?? null;
    }
    return champions()[0] ?? all[0] ?? null;
  });

  const activeArchetype = createMemo(
    () => selectedConfig()?.archetype ?? tuner()?.modeId ?? searchParams.archetype ?? '',
  );

  // Sync live Wave-6 surrogate tuner whenever dataset, active cell/config/mode, or baseline changes.
  let tunerSeq = 0;
  let lastTunerDataset: string | null = null;
  createEffect(
    () => ({
      ready: data().ready,
      dataset: data().dataset,
      updatedAt: data().updatedAt,
      cell: searchParams.cell,
      configId: selectedConfig()?.configId ?? searchParams.config,
      modeId: selectedConfig()?.archetype ?? searchParams.archetype,
      base: searchParams.base,
      retry: tunerRetryTick(),
    }),
    ({ ready, dataset, cell, configId, modeId, base }) => {
      if (!ready || typeof window === 'undefined') return;
      if (lastTunerDataset !== null && lastTunerDataset !== dataset) {
        setTuner(null);
        setTunerError(null);
        setPreviousTunerEval(null);
        setStepBackDepth(0);
      }
      lastTunerDataset = dataset;
      const seq = ++tunerSeq;
      setTunerPending(true);
      setTunerError(null);
      const isBaseCell = Boolean(base && base.includes(':'));
      void evaluateSoloTuner({
        dataset,
        cellKey: cell,
        configId: cell ? undefined : configId,
        modeId,
        baselineCellKey: isBaseCell ? base : undefined,
        baselineConfigId: base && !isBaseCell ? base : undefined,
      })
        .then((res) => {
          if (seq === tunerSeq) {
            setTuner(res);
            setTunerError(null);
            setTunerPending(false);
          }
        })
        .catch((err: unknown) => {
          if (seq === tunerSeq) {
            setTunerError(err instanceof Error ? err.message : String(err));
            setTunerPending(false);
          }
        });
    },
  );

  const tunerActive = createMemo(() => Boolean(tuner()?.supported && tuner()?.axes?.length));
  const activeSurrogateEval = createMemo(() =>
    searchParams.cell && tuner()?.selected?.source === 'surrogate' ? tuner()!.selected! : null,
  );

  const soloPlayTarget = createMemo(() => {
    const arch = activeArchetype();
    if (!arch) return null;
    return resolveSoloPlaytestTarget(arch, {
      configId: selectedConfig()?.configId,
      dataset: data().dataset,
    });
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
    const arch = activeArchetype();
    const report = data().rulesReport;
    if (!arch || !report) return null;
    return report.modes.find((m) => m.archetype === arch) ?? null;
  });

  const selectedSwaps = createMemo(() => {
    const sel = selectedConfig();
    if (!sel) return [];
    return ownLookup(data().singleKnobSwapsByConfig, sel.configId) ?? [];
  });

  function selectConfig(configId: string) {
    setPreviousTunerEval(tuner()?.selected ?? null);
    setStepBackDepth((d) => d + 1);
    setSearchParams(
      { config: configId, cell: undefined, archetype: undefined },
      { replace: false, scroll: false },
    );
  }

  function selectMode(modeId: string) {
    setPreviousTunerEval(tuner()?.selected ?? null);
    setStepBackDepth((d) => d + 1);
    const champ = champions().find((c) => c.archetype === modeId);
    setSearchParams(
      { archetype: modeId, config: champ?.configId, cell: undefined },
      { replace: false, scroll: false },
    );
  }

  function selectTunerOption(_axisName: string, opt: SoloTunerOption) {
    if (!opt.coherent || opt.isCurrent) return;
    setPreviousTunerEval(tuner()?.selected ?? null);
    setStepBackDepth((d) => d + 1);
    if (opt.source === 'measured' && opt.configId) {
      setSearchParams(
        { config: opt.configId, cell: undefined, archetype: undefined },
        { replace: false, scroll: false },
      );
    } else if (opt.cellKey) {
      setSearchParams(
        { cell: opt.cellKey, config: undefined, archetype: undefined },
        { replace: false, scroll: false },
      );
    }
  }

  function togglePinBaseline() {
    if (tunerPending()) return;
    const curCell = tuner()?.selected?.cellKey;
    const curId = selectedConfig()?.configId;
    const nextRef = curCell ?? curId;
    if (!nextRef) return;
    const isSame = searchParams.base === nextRef || (curId && searchParams.base === curId);
    setSearchParams({ base: isSame ? undefined : nextRef }, { replace: true, scroll: false });
  }

  function stepBack() {
    if (stepBackDepth() <= 0 || typeof window === 'undefined') return;
    setStepBackDepth((d) => Math.max(0, d - 1));
    window.history.back();
  }

  function onPopState() {
    setStepBackDepth((d) => Math.max(0, d - 1));
  }

  function onKeyDown(ev: KeyboardEvent) {
    if (
      ev.key === 'Backspace' &&
      !ev.metaKey &&
      !ev.ctrlKey &&
      !ev.altKey &&
      !isEditableTarget(ev.target)
    ) {
      if (stepBackDepth() > 0) {
        ev.preventDefault();
        stepBack();
      }
    }
  }

  onSettled(() => {
    window.addEventListener('popstate', onPopState);
    window.addEventListener('keydown', onKeyDown);
    return () => {
      window.removeEventListener('popstate', onPopState);
      window.removeEventListener('keydown', onKeyDown);
    };
  });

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
                        cell: undefined,
                        base: undefined,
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
        when={data().ready && data().configs.length > 0}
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
        <>
          <Show when={tunerError()}>
            {(msg) => (
              <Plate role="alert">
                <div
                  style={{
                    padding: '10px 14px',
                    display: 'flex',
                    'align-items': 'center',
                    'justify-content': 'space-between',
                    gap: '12px',
                    color: 'var(--delta-neg)',
                  }}
                >
                  <span style={{ display: 'inline-flex', 'align-items': 'center', gap: '8px' }}>
                    <AlertTriangle size={14} strokeWidth={2} />
                    <span>Live solo tuner unavailable: {msg()}</span>
                  </span>
                  <Button onClick={() => setTunerRetryTick((n) => n + 1)}>Retry</Button>
                </div>
              </Plate>
            )}
          </Show>

          <Show
            when={
              !tunerPending() &&
              !tunerError() &&
              searchParams.cell &&
              tuner() &&
              !tuner()!.supported
            }
          >
            <Plate role="alert">
              <div
                style={{
                  padding: '10px 14px',
                  display: 'flex',
                  'align-items': 'center',
                  gap: '8px',
                }}
              >
                <AlertTriangle size={14} strokeWidth={2} />
                <span>
                  {tuner()!.reason ?? 'Requested solo ruleset cell could not be resolved.'}
                </span>
              </div>
            </Plate>
          </Show>

          <Show
            when={tunerActive() && tuner()}
            fallback={
              <Show when={modeOptions().length > 1 && selectedConfig()}>
                {(sel) => (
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
                )}
              </Show>
            }
          >
            {(t) => (
              <SoloRulesetSentence
                tuner={t()}
                metric={tunerMetric()}
                pending={tunerPending()}
                previousEval={previousTunerEval()}
                isPinnedBaseline={Boolean(
                  searchParams.base &&
                  (searchParams.base === t().selected?.cellKey ||
                    searchParams.base === selectedConfig()?.configId),
                )}
                hasBaseline={Boolean(searchParams.base)}
                canGoBack={stepBackDepth() > 0}
                onSelectMode={selectMode}
                onSelectOption={selectTunerOption}
                onTogglePin={togglePinBaseline}
                onBack={stepBack}
                onJumpTarget={(_cellKey, configId) => selectConfig(configId)}
              />
            )}
          </Show>

          <Show when={data().liveSharedBoxSummary}>
            {(sum) => (
              <SoloSharedBoxPlate
                summary={sum()}
                selectedEval={selectedConfig()?.liveAudience ?? null}
                selectedConfigId={selectedConfig()?.configId ?? ''}
                selectedLabel={selectedConfig()?.label ?? activeSurrogateEval()?.label ?? ''}
                onSelectBest={() => selectConfig(sum().bestConfigId)}
              />
            )}
          </Show>

          <SoloAllModesParetoPlate
            configs={data().configs}
            selectedConfigId={selectedConfig()?.configId ?? ''}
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
            selectedConfigId={selectedConfig()?.configId ?? ''}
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
            config={selectedConfig()}
            surrogateEval={activeSurrogateEval()}
            modeLabel={tuner()?.modeLabel ?? null}
            control={selectedControl()}
            oracleTier={selectedOracleTier()}
            audience={selectedAudience()}
          />

          <SoloSingleKnobSwapsPlate
            swaps={selectedSwaps()}
            tunerAxes={tunerActive() ? tuner()?.axes : undefined}
            metric={tunerMetric()}
            onChangeMetric={setTunerMetric}
            onSelectConfig={selectConfig}
            onSelectTunerOption={tunerActive() ? selectTunerOption : undefined}
          />

          <Show when={selectedConfig()}>
            {(sel) => (
              <SoloDeepDiagnosticsPlate
                config={sel()}
                audience={selectedAudience()}
                audienceStudyLabel={data().audienceStudyLabel}
                archetypeFinalistId={selectedArchetypeFinalistId()}
                ablations={selectedAblations()}
                hasStallRotary={hasStallRotary()}
                onSelectConfig={selectConfig}
              />
            )}
          </Show>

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
      </Show>
    </PageShell>
  );
}
