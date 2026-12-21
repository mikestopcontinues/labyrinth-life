import { useSearchParams } from '@solidjs/router';
import { ArrowRight } from '@lucide/solid';
import {
  createDeferred,
  createEffect,
  createMemo,
  createSignal,
  For,
  onSettled,
  Show,
  untrack,
} from 'solid-js';
import * as v from 'valibot';
import { useConfigDetails } from '~/lib/client/configDetails';
import { cx } from '~/lib/client/cx';
import { readStorage, writeStorage } from '~/lib/client/persisted';
import { getFrontierQuery } from '~/lib/client/queries';
import { BayesianRunBanner } from '~/lib/components/BayesianRunBanner';
import { ConfigDossier } from '~/lib/components/ConfigDossier';
import { ParetoScatter } from '~/lib/components/ParetoScatter';
import { PlateHeader } from '~/lib/components/PlateHeader';
import { ShrinkageDumbbell } from '~/lib/components/ShrinkageDumbbell';
import {
  AUDIENCE_LENSES,
  computeParetoFrontier,
  DEFAULT_ELIGIBILITY,
  type AiMetricMode,
  type AudienceLensKey,
} from '~/lib/domain/landscape';
import { formatAxisValue, isZeroTensionHazard } from '~/lib/domain/ruleset';
import type { DatasetEpoch } from '~/lib/domain/schemas';
import { paths } from '../router';
import styles from './FrontierPage.module.css';

const STORAGE_KEY = 'lllab-frontier-state-v1';

const AudienceLensSchema = v.picklist([
  'coalition',
  'coreBgg',
  'strategy24p',
  'social46p',
  'buyerBgg',
  'negChurn',
]);

const FrontierStorageSchema = v.object({
  excludeZeroTension: v.optional(v.boolean()),
  aiMode: v.optional(v.picklist(['eb246', 'eb5', 'raw'])),
  audienceLens: v.optional(AudienceLensSchema),
  selectedKey: v.optional(v.string()),
});

export default function FrontierPage() {
  const [searchParams, setSearchParams] = useSearchParams(paths);
  const requestedEpoch = createMemo<DatasetEpoch | undefined>(() => searchParams.epoch);
  const data = createDeferred(() => getFrontierQuery(requestedEpoch()));

  const [excludeZeroTension, setExcludeZeroTension] = createSignal(
    untrack(() => searchParams.tension === '1'),
  );
  const [aiMode, setAiMode] = createSignal<AiMetricMode>(untrack(() => searchParams.ai ?? 'eb246'));
  const [audienceLens, setAudienceLens] = createSignal<AudienceLensKey>(
    untrack(() => searchParams.lens ?? 'coalition'),
  );
  const [selectedKey, setSelectedKey] = createSignal(untrack(() => searchParams.key ?? ''));
  const [hydrated, setHydrated] = createSignal(false);

  onSettled(() => {
    const d = data();
    const saved = readStorage(STORAGE_KEY, v.nullable(FrontierStorageSchema), null);
    if (saved) {
      if (typeof saved.excludeZeroTension === 'boolean') {
        setExcludeZeroTension(saved.excludeZeroTension);
      }
      if (saved.aiMode) setAiMode(saved.aiMode);
      if (saved.audienceLens) setAudienceLens(saved.audienceLens);
      if (saved.selectedKey && d.ready && d.records.some((r) => r.key === saved.selectedKey)) {
        setSelectedKey(saved.selectedKey);
      }
    }
    if (searchParams.tension === '1') setExcludeZeroTension(true);
    else if (searchParams.tension === '0') setExcludeZeroTension(false);
    if (searchParams.ai) setAiMode(searchParams.ai);
    if (searchParams.lens) setAudienceLens(searchParams.lens);
    if (searchParams.key && d.ready && d.records.some((r) => r.key === searchParams.key)) {
      setSelectedKey(searchParams.key);
    }
    setHydrated(true);
  });

  createEffect(
    () => ({
      h: hydrated(),
      excludeZeroTension: excludeZeroTension(),
      aiMode: aiMode(),
      audienceLens: audienceLens(),
      selectedKey: selectedKey(),
    }),
    ({ h, ...state }) => {
      if (!h) return;
      writeStorage(STORAGE_KEY, state);
      const nextLens = state.audienceLens === 'coalition' ? undefined : state.audienceLens;
      const nextAi = state.aiMode === 'eb246' ? undefined : state.aiMode;
      const nextTension = state.excludeZeroTension ? '1' : undefined;
      const nextKey = state.selectedKey || undefined;
      const cur = untrack(() => ({
        lens: searchParams.lens,
        ai: searchParams.ai,
        tension: searchParams.tension,
        key: searchParams.key,
      }));
      if (
        cur.lens !== nextLens ||
        cur.ai !== nextAi ||
        cur.tension !== nextTension ||
        cur.key !== nextKey
      ) {
        setSearchParams(
          { lens: nextLens, ai: nextAi, tension: nextTension, key: nextKey },
          { replace: true, scroll: false },
        );
      }
    },
  );

  const initialKey = createMemo(() => {
    const d = data();
    if (!d.ready) return '';
    return d.frontier.at(-2)?.key ?? d.frontier[0]?.key ?? d.records[0]?.key ?? '';
  });

  const activeKey = createMemo(() => selectedKey() || initialKey());

  const filter = createMemo(() => ({
    ...DEFAULT_ELIGIBILITY,
    excludeZeroTension: excludeZeroTension(),
  }));

  const activeFrontier = createMemo(() => {
    const d = data();
    if (!d.ready) return [];
    const excl = excludeZeroTension();
    const pool = d.records.filter(
      (r) =>
        r.axes.board === 'open' &&
        r.coherent &&
        r.okAll &&
        (!excl || !isZeroTensionHazard(r.axes.hazards)),
    );
    return computeParetoFrontier(pool, audienceLens(), aiMode());
  });

  const selectedRecord = createMemo(() => {
    const d = data();
    if (!d.ready) return null;
    const key = activeKey();
    return d.records.find((r) => r.key === key) ?? d.frontier[0] ?? d.records[0] ?? null;
  });

  const baselineRecord = createMemo(() => {
    const d = data();
    if (!d.ready) return null;
    return (
      d.records.find((r) => r.tags.includes('W3') && r.axes.board === 'open') ??
      d.frontier[0] ??
      null
    );
  });

  const detailFor = useConfigDetails(
    () => {
      const d = data();
      return d.ready ? d.initialDetails : {};
    },
    () => [selectedRecord()?.key, baselineRecord()?.key],
    () => {
      const d = data();
      return d.ready ? d.epoch : requestedEpoch();
    },
  );

  function handleSelectEpoch(nextEpoch: DatasetEpoch) {
    setSelectedKey('');
    setSearchParams({ epoch: nextEpoch, key: undefined }, { replace: true, scroll: false });
  }

  return (
    <Show
      when={(() => {
        const cur = data();
        return cur.ready ? cur : false;
      })()}
      fallback={
        <section class={`plate ${styles.emptyPlate}`}>
          <span class="eyebrow">Awaiting live data drop</span>
          <h1>
            No joint Rules × Audience dataset found in <code>lllab-data/</code>
          </h1>
          <p class="prose-muted">
            Expecting <code>v7-joint-rules-audience.json</code> from Labyrinth Life Rules. Check{' '}
            <a href={paths.explore()} class={styles.inlineLink}>
              Explore
            </a>{' '}
            for the manifest contract.
          </p>
        </section>
      }
    >
      {(d) => {
        return (
          <div class={styles.deck}>
            <header class={styles.editorialLead}>
              <div class={styles.leadMain}>
                <h1 class={styles.leadTitle}>
                  {formatAxisValue('hazards', d().meta.leadingHazard)} sweeps{' '}
                  {d().meta.leadingHazardTop15Count}/15 top BGG configs and anchors the joint
                  frontier.
                </h1>
              </div>

              <div class={styles.leadLinks}>
                <a href={paths.tuner({ epoch: d().epoch })} class="btn btn-active">
                  <span>Open Counterfactual Tuner</span>
                  <ArrowRight size={13} strokeWidth={1.9} />
                </a>
              </div>
            </header>

            <BayesianRunBanner
              epoch={d().epoch}
              availableEpochs={d().availableEpochs}
              bayesianRun={d().bayesianRun}
              model={d().model}
              onSelectEpoch={handleSelectEpoch}
              onSelectTopKey={setSelectedKey}
            />

            <div class={styles.heroGrid}>
              <section class="plate">
                <PlateHeader
                  number="#01"
                  title={`Standard-play frontier spans ${activeFrontier().length} non-dominated Open-Table configs`}
                  caption={`${d().meta.passingCount.toLocaleString()} coherent & passing of ${d().meta.totalConfigs.toLocaleString()} configs · N=${d().meta.minAvgN}–${d().meta.maxAvgN} games/match`}
                  controls={
                    <>
                      <select
                        id="frontier-audience-lens"
                        name="audienceLens"
                        class={styles.sel}
                        aria-label="Audience Y-axis lens"
                        value={audienceLens()}
                        onChange={(e) => {
                          const parsed = v.safeParse(AudienceLensSchema, e.currentTarget.value);
                          if (parsed.success) setAudienceLens(parsed.output);
                        }}
                      >
                        <For each={AUDIENCE_LENSES}>
                          {(lens) => <option value={lens.key}>{lens.label}</option>}
                        </For>
                      </select>
                      <button
                        type="button"
                        class={cx('btn', excludeZeroTension() && 'btn-active')}
                        onClick={() => setExcludeZeroTension(!excludeZeroTension())}
                      >
                        {excludeZeroTension() ? 'Tension floor: ON' : 'Tension floor: OFF'}
                      </button>
                      <div class={styles.segToggle} role="group" aria-label="AI metric mode">
                        <button
                          type="button"
                          class={cx(styles.segOpt, aiMode() === 'eb246' && styles.isOn)}
                          onClick={() => setAiMode('eb246')}
                        >
                          EB246
                        </button>
                        <button
                          type="button"
                          class={cx(styles.segOpt, aiMode() === 'eb5' && styles.isOn)}
                          onClick={() => setAiMode('eb5')}
                          title="All-5-player-count Empirical Bayes (2P–6P)"
                        >
                          EB5
                        </button>
                        <button
                          type="button"
                          class={cx(styles.segOpt, aiMode() === 'raw' && styles.isOn)}
                          onClick={() => setAiMode('raw')}
                        >
                          Raw
                        </button>
                      </div>
                    </>
                  }
                />

                <ParetoScatter
                  records={d().records}
                  frontier={activeFrontier()}
                  selectedKey={selectedRecord()?.key ?? ''}
                  baselineKey={baselineRecord()?.key ?? null}
                  filter={filter()}
                  aiMode={aiMode()}
                  audienceLens={audienceLens()}
                  height="460px"
                  onSelect={setSelectedKey}
                />

                <div class={styles.marginNotes}>
                  <div class={styles.noteItem}>
                    <span class="eyebrow">Tension Floor Calibration</span>
                    <p>
                      Spatial-stakes floor penalizes <span class="mono">0/0/0</span> and{' '}
                      <span class="mono">0/0/−1</span> flatness (
                      <span class="mono">[ToothlessWalls]</span>); toggle to inspect filtered
                      rankings.
                    </p>
                  </div>
                  <div class={styles.noteItem}>
                    <span class="eyebrow">Exploit Penalties Active</span>
                    <p>
                      Audience model now flags dead-end wall ramming (
                      <span class="mono">[WallRamExploit]</span>) and live-goal void cycling (
                      <span class="mono">[VoidCycleExploit]</span>).
                    </p>
                  </div>
                  <div class={styles.noteItem}>
                    <span class="eyebrow">Sample Precision · N</span>
                    <p>
                      Gap 1 peaks (<span class="mono">raw 85.4–85.9</span>) sit at{' '}
                      <span class="mono">N=24–36</span>; Wave 3 finalists sit at{' '}
                      <span class="mono">N=180</span>. Compare <span class="mono">EB246</span>{' '}
                      before adopting.
                    </p>
                  </div>
                </div>
              </section>

              <Show when={selectedRecord()}>
                {(rec) => (
                  <ConfigDossier
                    record={rec()}
                    baseline={baselineRecord()}
                    detail={detailFor(rec().key)}
                    baselineDetail={detailFor(baselineRecord()?.key)}
                    exploreHref={paths.tuner({ key: rec().key })}
                  />
                )}
              </Show>
            </div>

            <section class="plate">
              <PlateHeader
                number="#02"
                title={`The ${activeFrontier().length} non-dominated Open-Table configurations`}
                caption="Maximizing AI EB246 and active audience lens simultaneously · click any row to inspect dossier"
              />
              <div class={styles.tblScroll}>
                <table class="ledger">
                  <thead>
                    <tr>
                      <th>#</th>
                      <th>Ruleset</th>
                      <th class="num">EB246</th>
                      <th class="num">Raw</th>
                      <th class="num">N</th>
                      <th class="num">BGG</th>
                      <th class="num">Loss%</th>
                      <th class="num">DEd</th>
                      <th class="num">Teach</th>
                      <th>Tension</th>
                    </tr>
                  </thead>
                  <tbody>
                    <For each={activeFrontier()}>
                      {(r, i) => (
                        <tr
                          class={cx(r.key === selectedRecord()?.key && 'is-selected')}
                          onClick={() => setSelectedKey(r.key)}
                        >
                          <td class="mono">{i() + 1}</td>
                          <td>{r.label}</td>
                          <td class="num">
                            <strong>{r.ai.eb246.toFixed(2)}</strong>
                          </td>
                          <td class="num">{r.ai.raw.toFixed(1)}</td>
                          <td class={cx('num', r.ai.avgN <= 36 && styles.lowN)}>{r.ai.avgN}</td>
                          <td class="num">{r.audience.coalition.toFixed(3)}</td>
                          <td class="num">{r.ai.lossPct.toFixed(1)}%</td>
                          <td class="num">{r.ai.ded.toFixed(2)}</td>
                          <td class="num">{r.audience.teachMin.toFixed(1)}m</td>
                          <td>
                            <Show
                              when={isZeroTensionHazard(r.axes.hazards)}
                              fallback={<span class={`mono ${styles.okTxt}`}>hazard active</span>}
                            >
                              <span class="mark-tag mark-tag-caution">no floor</span>
                            </Show>
                          </td>
                        </tr>
                      )}
                    </For>
                  </tbody>
                </table>
              </div>
            </section>

            <div class={styles.lowerGrid}>
              <section class="plate">
                <PlateHeader
                  number="#03"
                  title="Empirical-Bayes shrinkage separates sturdy N=180 winners from noisy peaks"
                  caption="Top local peaks (beating every observed coherent 1-edit neighbor on EB246)"
                />
                <ShrinkageDumbbell
                  peaks={d().peaks}
                  selectedKey={selectedRecord()?.key ?? ''}
                  onSelect={setSelectedKey}
                />
              </section>

              <section class="plate">
                <PlateHeader
                  number={`Loop ${d().meta.latestLoopNumber}`}
                  title={`Headline discoveries feeding Loop ${d().meta.latestLoopNumber + 1}`}
                  caption={d().meta.latestLoopName ?? undefined}
                />
                <ul class={styles.discList}>
                  <For each={d().keyDiscoveries}>{(item) => <li>{item}</li>}</For>
                </ul>
                <div class={styles.discFoot}>
                  <a href={paths.loops()} class="btn">
                    Read full loop chronicle
                  </a>
                </div>
              </section>
            </div>
          </div>
        );
      }}
    </Show>
  );
}
