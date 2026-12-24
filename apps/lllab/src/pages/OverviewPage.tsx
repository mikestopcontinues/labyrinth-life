import { ArrowRight } from '@lucide/solid';
import {
  CANONICAL_POWER_META,
  CARD_N_CORRIDOR_COLOR,
  CardSvg,
  EIGHT_SHOWCASE_PAIRS,
  HUE_PAIRED_ORDER,
} from '@labyrinth-life/ui';
import { createDeferred, createMemo, createSignal, For, onSettled, Show } from 'solid-js';
import * as v from 'valibot';
import { useConfigDetails } from '~/lib/client/configDetails';
import { readStorage } from '~/lib/client/persisted';
import { getOverviewQuery } from '~/lib/client/queries';
import { PlayerCountStrip } from '~/lib/components/PlayerCountStrip';
import { parseRecordArray, parseStringRecord } from '~/lib/domain/narrow';
import { formatAxisValue } from '~/lib/domain/ruleset';
import { computeSweepStats, resolveTargetRange } from '~/lib/domain/sweep';
import { formatTargetVector, stripTrailingTargetsFromLabel } from '~/lib/domain/targetOverrides';
import { paths } from '~/router';
import styles from './OverviewPage.module.css';

const FRONTIER_STORAGE_KEY = 'lllab-frontier-state-v1';
const TUNER_STORAGE_KEY = 'lllab-tuner-state-v1';
const ROLES_STORAGE_KEY = 'lllab-role-explorer-state-v1';
const ICONS_STORAGE_KEY = 'lllab-icon-explorer-state-v1';

const SavedKeySchema = v.object({
  selectedKey: v.optional(v.string()),
  key: v.optional(v.string()),
});

const SavedRolesSchema = v.object({
  chosenOption: v.optional(v.record(v.string(), v.number())),
  customPrint: v.optional(v.record(v.string(), v.string())),
  queuedMap: v.optional(v.record(v.string(), v.boolean())),
});

const SavedIconsSchema = v.object({
  activeSetId: v.optional(v.string()),
  selectedByPower: v.optional(v.record(v.string(), v.string())),
});

interface OverviewIconCandidate {
  id: string;
  power: string;
  svgPathD: string;
  balancedSvgPathD?: string;
  totalScore100: number;
  rankWithinPower: number;
}

interface OverviewRankedSet {
  setId: string;
  name: string;
  iconsByPower: Record<string, string>;
  totalSetScore100?: number;
}

const PREVIEW_CARDS = EIGHT_SHOWCASE_PAIRS.slice(0, 4);

export default function OverviewPage() {
  const data = createDeferred(() => getOverviewQuery());

  const [savedRulesetKey, setSavedRulesetKey] = createSignal<string | null>(null);
  const [savedRoles, setSavedRoles] = createSignal<v.InferOutput<typeof SavedRolesSchema> | null>(
    null,
  );
  const [savedIcons, setSavedIcons] = createSignal<v.InferOutput<typeof SavedIconsSchema> | null>(
    null,
  );

  onSettled(() => {
    const frontierSaved = readStorage(FRONTIER_STORAGE_KEY, v.nullable(SavedKeySchema), null);
    const tunerSaved = readStorage(TUNER_STORAGE_KEY, v.nullable(SavedKeySchema), null);
    setSavedRulesetKey(
      frontierSaved?.selectedKey || tunerSaved?.selectedKey || tunerSaved?.key || null,
    );
    setSavedRoles(readStorage(ROLES_STORAGE_KEY, v.nullable(SavedRolesSchema), null));
    setSavedIcons(readStorage(ICONS_STORAGE_KEY, v.nullable(SavedIconsSchema), null));
  });

  const selectedRecord = createMemo(() => {
    const rs = data().ruleset;
    if (!rs.ready || rs.candidates.length === 0) return null;
    const savedKey = savedRulesetKey();
    if (savedKey) {
      const hit = rs.candidates.find((r) => r.key === savedKey);
      if (hit) return hit;
    }
    if (rs.defaultKey) {
      const def = rs.candidates.find((r) => r.key === rs.defaultKey);
      if (def) return def;
    }
    return rs.candidates[0] ?? null;
  });

  const detailFor = useConfigDetails(
    () => data().ruleset.initialDetails,
    () => [selectedRecord()?.key],
    () => data().ruleset.epoch,
    () => data().ruleset.generatedAt,
  );

  const selectedDetail = createMemo(() => {
    const rec = selectedRecord();
    return rec ? detailFor(rec.key) : undefined;
  });

  const sweepStats = createMemo(() => computeSweepStats(data().sweep.config));
  const targetRange = createMemo(() => resolveTargetRange(data().sweep.config));

  const roleStats = createMemo(() => {
    const srv = data().audience.roles;
    const loc = savedRoles();
    const locEdited = loc?.chosenOption
      ? Object.values(loc.chosenOption).filter((n) => n > 0).length
      : null;
    const locCustom = loc?.customPrint ? Object.keys(loc.customPrint).length : null;
    const locQueued = loc?.queuedMap
      ? Object.values(loc.queuedMap).filter((flag) => flag).length
      : null;

    return {
      totalCards: srv.totalCards,
      meanScore: srv.meanScore,
      workingBaselineObjective: srv.workingBaselineObjective,
      tierCounts: srv.tierCounts,
      editedCount: locEdited !== null ? locEdited : srv.backupEditedCount,
      customCount: locCustom !== null ? locCustom : srv.backupCustomCount,
      queuedCount: locQueued !== null ? locQueued : srv.backupQueuedCount,
    };
  });

  const iconOverview = createMemo(() => {
    const icons = data().audience.icons;
    if (!icons) return null;
    const rankedSets = parseRecordArray<OverviewRankedSet>(icons.rankedSets);
    const working = parseStringRecord(icons.mikeWorkingSelection);
    const candidates = parseRecordArray<OverviewIconCandidate>(icons.setReferenced);
    const byId = new Map(candidates.map((c) => [c.id, c]));

    const loc = savedIcons();
    const activeSetId = loc?.activeSetId ?? 'mike-working';
    const setObj = rankedSets.find((s) => s.setId === activeSetId);
    const activeSetName =
      activeSetId === 'mike-working'
        ? 'Production Default'
        : activeSetId === 'custom'
          ? 'Custom Mix'
          : (setObj?.name ?? activeSetId);

    const selectedByPower: Record<string, string> = {
      ...working,
      ...loc?.selectedByPower,
    };

    const customOverrides: Record<string, string> = {};
    let scoreSum = 0;
    let scoreCount = 0;
    let changedFromWorking = 0;

    for (const p of HUE_PAIRED_ORDER) {
      const id = selectedByPower[p];
      if (id && working[p] && id !== working[p]) changedFromWorking += 1;
      const cand = id ? byId.get(id) : undefined;
      if (cand) {
        customOverrides[p] = cand.balancedSvgPathD ?? cand.svgPathD;
        scoreSum += cand.totalScore100;
        scoreCount += 1;
      }
    }

    return {
      activeSetName,
      changedFromWorking,
      meanIconScore: scoreCount > 0 ? scoreSum / scoreCount : null,
      totalCandidates: icons.totalCandidates,
      customOverrides,
    };
  });

  return (
    <div class={`container ${styles.page}`}>
      <header class={styles.pageHead}>
        <div>
          <h1>Overview</h1>
          <p class="prose-muted">
            Currently selected configuration across Rules, Sweep, Roles, and Style.
          </p>
        </div>
        <div class={styles.headActions}>
          <a href={paths.rules.top()} class="btn btn-active">
            Top Rulesets <ArrowRight size={13} strokeWidth={1.8} />
          </a>
          <a href={paths.rules.tuner()} class="btn">
            Rule Tuner
          </a>
        </div>
      </header>

      <div class={styles.grid}>
        {/* 1. Selected Ruleset */}
        <section class={`plate ${styles.card} ${styles.wideCard}`}>
          <div class={styles.cardHead}>
            <div>
              <span class="eyebrow">Selected Ruleset</span>
              <h2>
                {(() => {
                  const rec = selectedRecord();
                  if (!rec) return 'No active ruleset loaded';
                  return rec.bayes?.targetOpt
                    ? stripTrailingTargetsFromLabel(rec.label)
                    : rec.label;
                })()}
              </h2>
            </div>
            <div class={styles.cardLinks}>
              <a
                href={
                  selectedRecord()
                    ? paths.rules.top({ key: selectedRecord()!.key })
                    : paths.rules.top()
                }
                class="btn btn-quiet"
              >
                Top Rulesets
              </a>
              <a
                href={
                  selectedRecord()
                    ? paths.rules.tuner({ key: selectedRecord()!.key })
                    : paths.rules.tuner()
                }
                class="btn"
              >
                Open in Tuner <ArrowRight size={12} strokeWidth={1.8} />
              </a>
            </div>
          </div>

          <Show when={selectedRecord()}>
            {(rec) => {
              const bayes = () => rec().bayes;
              const targetOpt = () => selectedDetail()?.targetOpt ?? bayes()?.targetOpt;
              const cells = () => selectedDetail()?.cells ?? rec().cells;
              const aiScore = () => rec().ai.eb5 ?? rec().ai.eb246;
              return (
                <>
                  <div class={styles.kpiGrid}>
                    <div class={styles.kpi}>
                      <span class="eyebrow">Joint 5P</span>
                      <strong class="mono">
                        {(bayes()?.joint5Mean ?? rec().jointScore5p ?? rec().jointScore).toFixed(2)}
                      </strong>
                      <Show when={bayes()}>
                        {(b) => (
                          <span class={`${styles.kpiNote} mono`}>
                            90% CI [{b().joint5Ci90[0].toFixed(1)}, {b().joint5Ci90[1].toFixed(1)}]
                          </span>
                        )}
                      </Show>
                    </div>
                    <div class={styles.kpi}>
                      <span class="eyebrow">AI (2–6P)</span>
                      <strong class="mono">{aiScore().toFixed(2)}</strong>
                      <span class={`${styles.kpiNote} mono`}>
                        {rec().ai.avgN} games avg ·{' '}
                        {bayes()
                          ? `${(bayes()!.pGatePass * 100).toFixed(0)}% gate`
                          : rec().okAll
                            ? 'passes gates'
                            : 'gate warning'}
                      </span>
                    </div>
                    <div class={styles.kpi}>
                      <span class="eyebrow">BGG Rating (CQR)</span>
                      <strong class="mono">
                        {rec().audience.cqrBgg !== undefined
                          ? rec().audience.cqrBgg!.toFixed(2)
                          : rec().audience.coalition.toFixed(2)}
                      </strong>
                      <span class={`${styles.kpiNote} mono`}>
                        {rec().audience.probBgg750 !== undefined
                          ? `P(≥7.5) ${(rec().audience.probBgg750! * 100).toFixed(0)}%`
                          : '—'}
                        {rec().audience.cqr80
                          ? ` · 80% [${rec().audience.cqr80![0].toFixed(2)}, ${rec().audience.cqr80![1].toFixed(2)}]`
                          : ''}
                      </span>
                    </div>
                    <div class={styles.kpi}>
                      <span class="eyebrow">Optimal Targets (2P–6P)</span>
                      <strong class="mono">
                        {targetOpt() ? formatTargetVector(targetOpt()!.optimal) : '—'}
                      </strong>
                      <span class={`${styles.kpiNote} mono`}>
                        {targetOpt()
                          ? `Monotonic ${formatTargetVector(targetOpt()!.monotonic)}`
                          : `${rec().audience.teachMin.toFixed(1)}m teach`}
                      </span>
                    </div>
                  </div>

                  <Show when={cells().length > 0}>
                    <div class={styles.stripWrap}>
                      <PlayerCountStrip record={rec()} detail={selectedDetail() ?? null} />
                    </div>
                  </Show>
                </>
              );
            }}
          </Show>
        </section>

        {/* 2. Active GPU Sweep */}
        <section class={`plate ${styles.card}`}>
          <div class={styles.cardHead}>
            <div>
              <span class="eyebrow">Live GPU Search</span>
              <h2>Active Sweep</h2>
            </div>
            <div class={styles.cardLinks}>
              <a href={paths.rules.progress()} class="btn btn-quiet">
                Progress
              </a>
              <a href={paths.rules.sweep()} class="btn">
                Configure <ArrowRight size={12} strokeWidth={1.8} />
              </a>
            </div>
          </div>

          <div class={styles.kpiGridCompact}>
            <div class={styles.kpi}>
              <span class="eyebrow">Status</span>
              <strong class="mono">
                {data().sweep.status?.status ?? data().ruleset.bayesianRun?.status ?? 'idle'}
              </strong>
              <Show when={data().sweep.status?.evalsPerSec}>
                {(eps) => (
                  <span class={`${styles.kpiNote} mono`}>
                    {Math.round(eps()).toLocaleString()} evals/s
                  </span>
                )}
              </Show>
            </div>
            <div class={styles.kpi}>
              <span class="eyebrow">Search Space</span>
              <strong class="mono">{sweepStats().totalConfigs.toLocaleString()}</strong>
              <span class={`${styles.kpiNote} mono`}>
                {(
                  data().sweep.status?.measuredConfigs ??
                  data().ruleset.bayesianRun?.measuredConfigs ??
                  0
                ).toLocaleString()}{' '}
                measured
              </span>
            </div>
            <div class={styles.kpi}>
              <span class="eyebrow">Point Targets</span>
              <strong class="mono">
                {targetRange().min}–{targetRange().max} pts
              </strong>
              <span class={`${styles.kpiNote} mono`}>step {targetRange().coarseStep}</span>
            </div>
            <div class={styles.kpi}>
              <span class="eyebrow">GPU Queue</span>
              <strong class="mono">{data().sweep.pendingPriorityCount}</strong>
              <span class={`${styles.kpiNote} mono`}>
                {(
                  data().sweep.status?.totalGames ??
                  data().ruleset.bayesianRun?.totalGames ??
                  0
                ).toLocaleString()}{' '}
                games total
              </span>
            </div>
          </div>

          <dl class={styles.specList}>
            <div>
              <dt>Boards</dt>
              <dd>
                {data()
                  .sweep.config.axes.board.map((b) => formatAxisValue('board', b))
                  .join(' · ')}
              </dd>
            </div>
            <div>
              <dt>Turn Order</dt>
              <dd>
                {data()
                  .sweep.config.axes.turn_order.map((t) => formatAxisValue('turn_order', t))
                  .join(' · ')}
              </dd>
            </div>
            <div>
              <dt>Hazards</dt>
              <dd>
                {data()
                  .sweep.config.axes.hazards.map((h) => formatAxisValue('hazards', h))
                  .join(' · ')}
              </dd>
            </div>
            <Show when={data().ruleset.model}>
              {(model) => (
                <div>
                  <dt>AI Model</dt>
                  <dd class="mono">{model()}</dd>
                </div>
              )}
            </Show>
          </dl>
        </section>

        {/* 3. Selected 120 Roles & Human Calibration */}
        <section class={`plate ${styles.card}`}>
          <div class={styles.cardHead}>
            <div>
              <span class="eyebrow">Deck Copy &amp; Human Calibration</span>
              <h2>Roles (120)</h2>
            </div>
            <div class={styles.cardLinks}>
              <a href={paths.roles.health()} class="btn btn-quiet">
                Deck Health
              </a>
              <a href={paths.roles.rater()} class="btn btn-quiet">
                Role Rater
              </a>
              <a href={paths.roles.cards()} class="btn">
                Cards <ArrowRight size={12} strokeWidth={1.8} />
              </a>
            </div>
          </div>

          <div class={styles.kpiGridCompact}>
            <div class={styles.kpi}>
              <span class="eyebrow">Working Deck</span>
              <strong class="mono">
                {roleStats().workingBaselineObjective !== null
                  ? roleStats().workingBaselineObjective!.toFixed(1)
                  : roleStats().meanScore !== null
                    ? roleStats().meanScore!.toFixed(1)
                    : '—'}
              </strong>
              <span class={`${styles.kpiNote} mono`}>{roleStats().totalCards} cards</span>
            </div>
            <div class={styles.kpi}>
              <span class="eyebrow">Edited / Custom</span>
              <strong class="mono">
                {roleStats().editedCount} / {roleStats().customCount}
              </strong>
              <span class={`${styles.kpiNote} mono`}>{roleStats().queuedCount} queued</span>
            </div>
            <div class={styles.kpi}>
              <span class="eyebrow">Human Ratings</span>
              <strong class="mono">{data().rater.totalRatings}</strong>
              <span class={`${styles.kpiNote} mono`}>
                pool {data().rater.poolSize} · {data().rater.ratersCount} raters
              </span>
            </div>
            <div class={styles.kpi}>
              <span class="eyebrow">Reports</span>
              <strong class="mono">
                {data().reports.rulesCount + data().reports.audienceCount}
              </strong>
              <span class={`${styles.kpiNote} mono`}>
                {data().reports.rulesCount} rules · {data().reports.audienceCount} audience
              </span>
            </div>
          </div>

          <Show when={roleStats().tierCounts}>
            {(tiers) => (
              <div class={styles.tierRow}>
                <span class="mark-tag mark-tag-select">
                  Top Classic: {tiers().top_classic ?? 0}
                </span>
                <span class="mark-tag">Solid Keeper: {tiers().solid_keeper ?? 0}</span>
                <span class="mark-tag">Borderline: {tiers().borderline ?? 0}</span>
                <span class="mark-tag mark-tag-caution">Iterate: {tiers().iterate ?? 0}</span>
              </div>
            )}
          </Show>
        </section>

        {/* 4. Selected 16 Icons & Card Preview */}
        <section class={`plate ${styles.card} ${styles.wideCard}`}>
          <div class={styles.cardHead}>
            <div>
              <span class="eyebrow">Card_N · Rounded Corners · Balanced Weight</span>
              <h2>
                Icons &amp; Cards
                <Show when={iconOverview()}>
                  {(io) => <span class={styles.subTitle}> · {io().activeSetName}</span>}
                </Show>
              </h2>
            </div>
            <div class={styles.cardLinks}>
              <a href={paths.style.overview()} class="btn btn-quiet">
                Style Overview
              </a>
              <a href={paths.style.icons()} class="btn">
                Icon Config <ArrowRight size={12} strokeWidth={1.8} />
              </a>
            </div>
          </div>

          <Show when={iconOverview()} fallback={<p class="prose-muted">Icon study not loaded.</p>}>
            {(io) => (
              <>
                <div class={styles.iconMetaRow}>
                  <span class="mono">
                    Mean icon score{' '}
                    <strong>
                      {io().meanIconScore !== null ? io().meanIconScore!.toFixed(1) : '—'}
                    </strong>
                  </span>
                  <span class="mono">
                    Custom overrides <strong>{io().changedFromWorking} / 16</strong>
                  </span>
                  <Show when={io().totalCandidates}>
                    {(n) => (
                      <span class="mono">
                        Catalog <strong>{n()}</strong> glyphs
                      </span>
                    )}
                  </Show>
                </div>

                <div class={styles.cardPreviewGrid}>
                  <For each={PREVIEW_CARDS}>
                    {(pair, idx) => (
                      <div class={styles.previewCardCell}>
                        <CardSvg
                          roleText={`${CANONICAL_POWER_META[pair[0]]?.displayName ?? pair[0]}\n&\n${CANONICAL_POWER_META[pair[1]]?.displayName ?? pair[1]}`}
                          powers={pair}
                          clipId={`ov-card-${idx()}`}
                          microRoundScale={1}
                          corridorFill={CARD_N_CORRIDOR_COLOR}
                          iconOverrides={io().customOverrides}
                        />
                      </div>
                    )}
                  </For>
                </div>
              </>
            )}
          </Show>
        </section>
      </div>
    </div>
  );
}
