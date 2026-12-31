import { revalidate, useSearchParams } from '@solidjs/router';
import { AlertTriangle, ArrowRight, Check, Cpu, RefreshCw, RotateCcw, Save } from '@lucide/solid';
import { createDeferred, createMemo, createSignal, For, Show, untrack } from 'solid-js';
import * as v from 'valibot';
import { saveSoloSweepConfig, syncSoloFromCosmo } from '~/lib/client/api';
import { getSoloQuery, getSoloSweepConfigQuery } from '~/lib/client/queries';
import {
  computeSoloParetoFrontier,
  formatSoloDeckMode,
  isSoloBayesDataset,
  pickArchetypeChampions,
  SOLO_DATASET_META,
  SoloDatasetKeySchema,
  type SoloDatasetKey,
} from '~/lib/domain/solo';
import { summarizeBayesStatus } from '~/lib/domain/soloPareto';
import {
  computeSoloSweepStats,
  soloSweepConfigDraftEqual,
  type SoloSweepConfig,
} from '~/lib/domain/soloTunerSchemas';
import { paths } from '~/router';
import {
  Badge,
  type BadgeTone,
  Button,
  EmptyState,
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
import progressStyles from './ProgressPage.module.css';
import { SoloCalibrationPlate } from './solo/SoloCalibrationPlate';
import { SoloFrontierPlate } from './solo/SoloFrontierPlate';
import { SoloSweepGridEditorPlate } from './solo/SoloSweepGridEditorPlate';

export default function SoloProgressPage() {
  const [searchParams, setSearchParams] = useSearchParams(paths.rules.solo.progress);
  const requestedDb = createMemo<SoloDatasetKey | null>(() => searchParams.db ?? null);
  const data = createDeferred(() => getSoloQuery(requestedDb()));
  const sweepData = createDeferred(() => getSoloSweepConfigQuery(requestedDb()));

  const [localDraft, setLocalDraft] = createSignal<SoloSweepConfig | null>(null);
  const [savedOverride, setSavedOverride] = createSignal<SoloSweepConfig | null>(null);
  const [saving, setSaving] = createSignal(false);
  const [syncing, setSyncing] = createSignal(false);
  const [actionError, setActionError] = createSignal<string | null>(null);
  const [savedBanner, setSavedBanner] = createSignal<{
    tone: 'saved' | 'caution';
    text: string;
  } | null>(null);

  const serverConfig = createMemo(() => {
    const s = sweepData().config;
    const ov = savedOverride();
    return ov && s.updatedAt < ov.updatedAt ? ov : s;
  });
  const draft = createMemo(() => localDraft() ?? serverConfig());
  const sweepStats = createMemo(() => computeSoloSweepStats(draft(), sweepData().spaceMeta));

  const isDirty = createMemo(() => {
    const local = localDraft();
    if (!local) return false;
    return !soloSweepConfigDraftEqual(local, serverConfig());
  });

  function setDraft(updater: (prev: SoloSweepConfig) => SoloSweepConfig) {
    setLocalDraft((prev) => {
      const base = prev ?? structuredClone(untrack(() => serverConfig()));
      return updater(base);
    });
  }

  function toggleMode(modeId: string) {
    setSavedBanner(null);
    setActionError(null);
    setDraft((prev) => {
      const enabled = prev.enabledModes.includes(modeId)
        ? prev.enabledModes.filter((id) => id !== modeId)
        : [...prev.enabledModes, modeId];
      return { ...prev, enabledModes: enabled };
    });
  }

  function toggleAxisOption(modeId: string, axisName: string, value: string) {
    setSavedBanner(null);
    setActionError(null);
    setDraft((prev) => {
      const modeMeta = sweepData().spaceMeta.modes.find((m) => m.modeId === modeId);
      const axMeta = modeMeta?.axes.find((a) => a.name === axisName);
      const order = axMeta ? axMeta.options.map((o) => o.value) : [];
      const modeMap = prev.modes[modeId] ?? {};
      const cur = modeMap[axisName] ?? [];
      const next = cur.includes(value)
        ? cur.filter((item) => item !== value)
        : [...cur, value].toSorted((a, b) => order.indexOf(a) - order.indexOf(b));
      return {
        ...prev,
        modes: {
          ...prev.modes,
          [modeId]: {
            ...modeMap,
            [axisName]: next,
          },
        },
      };
    });
  }

  function updateSampler(patch: Partial<SoloSweepConfig['sampler']>) {
    setSavedBanner(null);
    setActionError(null);
    setDraft((prev) => ({
      ...prev,
      sampler: { ...prev.sampler, ...patch },
    }));
  }

  function resetDraft() {
    setSavedBanner(null);
    setActionError(null);
    setLocalDraft(null);
  }

  async function handleSave() {
    if (saving() || sweepStats().validationErrors.length > 0) return;
    const submitted = draft();
    setSaving(true);
    setActionError(null);
    setSavedBanner(null);
    try {
      const res = await saveSoloSweepConfig(submitted);
      setSavedOverride(res.config);
      revalidate(getSoloSweepConfigQuery.key);
      const curLocal = localDraft();
      if (curLocal && soloSweepConfigDraftEqual(curLocal, submitted)) {
        setLocalDraft(null);
      }
      if (res.cosmoSynced) {
        setSavedBanner({
          tone: 'saved',
          text: `Saved ${res.activeGridSize.toLocaleString()} active cells and pushed live to Cosmo.`,
        });
      } else if (res.cosmoError) {
        setSavedBanner({
          tone: 'caution',
          text: `Saved ${res.activeGridSize.toLocaleString()} active cells locally (Cosmo push warning: ${res.cosmoError}).`,
        });
      } else {
        setSavedBanner({
          tone: 'saved',
          text: `Saved ${res.activeGridSize.toLocaleString()} active cells locally (Cosmo sync disabled).`,
        });
      }
    } catch (err) {
      setActionError(err instanceof Error ? err.message : String(err));
    } finally {
      setSaving(false);
    }
  }

  async function handleSyncFromCosmo() {
    if (syncing()) return;
    setSyncing(true);
    setActionError(null);
    setSavedBanner(null);
    try {
      await syncSoloFromCosmo();
      revalidate(getSoloQuery.key);
      revalidate(getSoloSweepConfigQuery.key);
      setSavedBanner({
        tone: 'saved',
        text: 'Synced latest Solo Wave-6 database and status sidecar from Cosmo.',
      });
    } catch (err) {
      setActionError(err instanceof Error ? err.message : String(err));
    } finally {
      setSyncing(false);
    }
  }

  const champions = createMemo(() => pickArchetypeChampions(data().configs));
  const selectedConfig = createMemo(() => {
    const id = searchParams.config;
    const all = data().configs;
    if (id) {
      const hit = all.find((c) => c.configId === id);
      if (hit) return hit;
    }
    return all[0] ?? null;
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
    const st = activeBayesStatus();
    return st ? summarizeBayesStatus(st) : [];
  });

  const statusTelemetry = createMemo(() => {
    const st = activeBayesStatus() ?? sweepData().status;
    if (!st) return null;
    const screened = st.modes.reduce((sum, m) => sum + m.screened, 0);
    const promoted = st.modes.reduce((sum, m) => sum + m.promoted, 0);
    return {
      iteration: st.iteration,
      screened,
      promoted,
      totalCells:
        st.activeGridSize && st.activeGridSize > 0 ? st.activeGridSize : st.totalCoherentCells,
      host: st.host ?? sweepData().cosmoHost ?? 'local',
      state: st.state ?? 'idle',
      warning: st.warning ?? null,
    };
  });

  const runningGridSize = createMemo(
    () => statusTelemetry()?.totalCells ?? sweepData().activeGridSize,
  );
  const gridDelta = createMemo(() => sweepStats().totalActiveCells - runningGridSize());
  const gridDeltaBadge = createMemo<{ tone: BadgeTone; label: string } | null>(() => {
    if (!sweepData().configExists && !isDirty() && !statusTelemetry()) return null;
    const targetName = statusTelemetry() ? 'Cosmo' : 'saved';
    const d = gridDelta();
    if (d === 0) return { tone: 'neutral', label: `Matches ${targetName} grid` };
    return {
      tone: d > 0 ? 'caution' : 'accent',
      label: `${d > 0 ? '+' : '−'}${Math.abs(d).toLocaleString()} vs ${targetName} (${runningGridSize().toLocaleString()})`,
    };
  });

  const syncBadge = createMemo<{ badgeTone: BadgeTone; label: string; detail: string }>(() => {
    if (isDirty()) {
      return {
        badgeTone: 'caution',
        label: 'Unsaved edits',
        detail: 'Save & Apply to update solo-sweep-config.json.',
      };
    }
    if (sweepData().configError) {
      return {
        badgeTone: 'caution',
        label: 'Config warning',
        detail: sweepData().configError!,
      };
    }
    const st = statusTelemetry();
    if (st?.warning) {
      return {
        badgeTone: 'caution',
        label: 'Cosmo warning',
        detail: st.warning,
      };
    }
    if (!sweepData().cosmoHost) {
      return {
        badgeTone: 'neutral',
        label: 'Local only',
        detail: 'Cosmo SSH push is disabled for this data directory.',
      };
    }
    if (!st) {
      return {
        badgeTone: 'neutral',
        label: 'Config saved',
        detail: 'Waiting for Cosmo status sidecar.',
      };
    }
    if (st.state === 'idle') {
      return {
        badgeTone: 'baseline',
        label: 'Idle · Grid Complete',
        detail: `Active grid complete on ${st.host} — enable more options to continue.`,
      };
    }
    if (st.state === 'running') {
      return {
        badgeTone: 'accent',
        label: 'Live on Cosmo',
        detail: `Batch #${st.iteration} running on ${st.host}.`,
      };
    }
    return {
      badgeTone: 'neutral',
      label: `Cosmo ${st.state}`,
      detail: `Latest batch #${st.iteration} on ${st.host}.`,
    };
  });

  function selectConfig(configId: string) {
    setSearchParams({ config: configId }, { replace: false, scroll: false });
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
            <Badge tone={syncBadge().badgeTone} title={syncBadge().detail}>
              {syncBadge().label}
            </Badge>
          </>
        }
      />

      <Plate class={progressStyles.impactBar} aria-label="Live solo sweep impact summary">
        <div class={progressStyles.impactMain}>
          <div class={progressStyles.impactStat}>
            <span class="eyebrow">Active Permutations</span>
            <div class={`${progressStyles.bigCount} mono`}>
              <strong>{sweepStats().totalActiveCells.toLocaleString()}</strong>
              <span class={progressStyles.subCount}>
                cells · {sweepStats().enabledModeCount}/{sweepData().spaceMeta.modes.length} modes
              </span>
              <Show when={gridDeltaBadge()}>
                {(badge) => <Badge tone={badge().tone}>{badge().label}</Badge>}
              </Show>
            </div>
          </div>

          <Show when={statusTelemetry()}>
            {(st) => (
              <div class={`${progressStyles.telemetryInline} mono`}>
                <Cpu size={13} strokeWidth={1.8} />
                <span>
                  Batch #{st().iteration} ·{' '}
                  <strong>
                    {st().screened.toLocaleString()}/{st().totalCells.toLocaleString()}
                  </strong>{' '}
                  screened · <strong>{st().promoted.toLocaleString()}</strong> promoted ·{' '}
                  {st().host}
                </span>
              </div>
            )}
          </Show>

          <div class={progressStyles.impactActions}>
            <Button
              disabled={!sweepData().cosmoHost || syncing()}
              onClick={() => void handleSyncFromCosmo()}
              title={
                sweepData().cosmoHost
                  ? `Pull latest Solo Wave-6 DB & status from ${sweepData().cosmoHost}`
                  : 'Cosmo sync disabled in isolated environment'
              }
            >
              <RefreshCw size={13} strokeWidth={1.8} />
              <span>{syncing() ? 'Syncing…' : 'Sync from Cosmo'}</span>
            </Button>
            <Button disabled={!isDirty() || saving()} onClick={resetDraft}>
              <RotateCcw size={13} strokeWidth={1.8} />
              <span>Reset</span>
            </Button>
            <Button
              variant="primary"
              disabled={saving() || !isDirty() || sweepStats().validationErrors.length > 0}
              onClick={() => void handleSave()}
            >
              <Save size={13} strokeWidth={1.8} />
              <span>{saving() ? 'Saving…' : 'Save & Apply to Cosmo'}</span>
            </Button>
          </div>
        </div>

        <Show when={sweepStats().validationErrors.length > 0}>
          <div class={`${progressStyles.alertStrip} ${progressStyles.isBlocked}`}>
            <AlertTriangle size={14} strokeWidth={2} />
            <span>{sweepStats().validationErrors[0]}</span>
          </div>
        </Show>

        <Show when={actionError()}>
          {(err) => (
            <div class={`${progressStyles.alertStrip} ${progressStyles.isBlocked}`}>
              <AlertTriangle size={14} strokeWidth={2} />
              <span>{err()}</span>
            </div>
          )}
        </Show>

        <Show when={savedBanner()}>
          {(banner) => (
            <div
              class={`${progressStyles.alertStrip} ${banner().tone === 'caution' ? progressStyles.isCaution : progressStyles.isSaved}`}
            >
              <Show
                when={banner().tone === 'caution'}
                fallback={<Check size={14} strokeWidth={2.2} />}
              >
                <AlertTriangle size={14} strokeWidth={2} />
              </Show>
              <span>{banner().text}</span>
            </div>
          )}
        </Show>
      </Plate>

      <Show
        when={data().ready && selectedConfig()}
        fallback={
          <EmptyState
            eyebrow="Solo progress unavailable"
            title="No 1P Solo sweep database found"
            description={
              <>
                Expected <code>solo-bayes-wave6.sqlite</code> or <code>solo-phase1.sqlite</code> in{' '}
                <code>LLLAB_SOLO_DATA_DIR</code>.
              </>
            }
          />
        }
      >
        {(sel) => (
          <>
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
          </>
        )}
      </Show>

      <SoloSweepGridEditorPlate
        draft={draft()}
        spaceMeta={sweepData().spaceMeta}
        stats={sweepStats()}
        disabled={saving()}
        onToggleMode={toggleMode}
        onToggleAxisOption={toggleAxisOption}
        onUpdateSampler={updateSampler}
      />
    </PageShell>
  );
}
