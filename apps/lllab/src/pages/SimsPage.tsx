import * as Tabs from '@kobalte/core/tabs';
import { useSearchParams } from '@solidjs/router';
import type { EChartsCoreOption } from 'echarts/core';
import { createDeferred, createMemo, For, onSettled, Show } from 'solid-js';
import * as v from 'valibot';
import { cx } from '~/lib/client/cx';
import { readStorage, writeStorage } from '~/lib/client/persisted';
import { getSimsQuery } from '~/lib/client/queries';
import { EChart } from '~/lib/components/EChart';
import { PlateHeader } from '~/lib/components/PlateHeader';
import {
  formatScalar,
  parseNumberRecord,
  parseRecordArray,
  parseRecordObject,
} from '~/lib/domain/narrow';
import { POWER_HUES } from '~/lib/domain/ruleset';
import { paths } from '../router';
import styles from './SimsPage.module.css';

interface CohortRow {
  cohortId: string;
  title: string;
  marketRole: string;
  weight: number;
  sampleSize: number;
  meanBggBaseline: number;
  functionalRole: string;
}

interface BenchmarkRow {
  modelId: string;
  pearsonR: number;
  mae: number;
  pairwiseAccuracyPct?: number;
  consensusReversalAccuracyPct?: number;
  usesCohortHeterogeneity?: boolean;
}

interface Top50Game {
  id: number;
  name: string;
  yearPublished: number;
  minPlayers: number;
  maxPlayers: number;
  bestPlayerCounts: string;
  playingTime: number;
  averageWeight: number;
  averageRating: number;
  churnRate: number;
  usersRated: number;
}

interface IconGlyph {
  power: string;
  metaphor: string;
  inkCoverageRatio: number;
  blackOnFillWcagContrast: number;
}

interface MicroArm {
  armId: string;
  shortLabel: string;
  composite100: number;
}

interface RoleEntry {
  deckRank: number;
  id: string;
  flatName: string;
  printName: string;
  powers: string[];
  tier: string;
  minClearanceMm: number;
  wasInInitial18Clinic: boolean;
  iterateVotesOutOf4: number;
  iterateVoters: string[];
  deckComposite100: number;
  meanPunch10: number;
  meanAppeal10: number;
  raw10: {
    grok: number;
    fable: number;
    astra: number;
    carbon: number;
    decision2: number;
  };
}

const TIER_LABELS: Record<string, string> = {
  top_classic: 'Top classic',
  solid_keeper: 'Solid keeper',
  borderline_polish: 'Borderline',
  consensus_iterate: 'Needs rewrite',
};

const STORAGE_KEY = 'lllab-sims-state-v1';

function formatMarketRole(role: string): string {
  const map: Record<string, string> = {
    core_target: 'Core target',
    swing_persuadable: 'Swing audience',
    guardrail: 'Guardrail',
    anti_avatar_guardrail: 'Guardrail',
  };
  return map[role] ?? role.replaceAll('_', ' ');
}

function humanModelName(id: string): string {
  const names: Record<string, string> = {
    Null0_GrandMean: 'Baseline 0 · Overall Average',
    Null1_UserTrainMean: 'Baseline 1 · Rater Average',
    Null2_HomogeneousExAnteFeatures: 'Baseline 2 · Single-Group Features',
    DualProcessAvatarEngine_6Cohorts_ExAnte: '6-Group Player Model (Active)',
    ReferenceCeiling_ExPostOracleBggConsensus: 'Ceiling (Actual BGG Consensus)',
  };
  return names[id] ?? id.replaceAll('_', ' ');
}

function shortCohortTitle(c: CohortRow): string {
  const map: Record<string, string> = {
    C1_combinatorial_power_tacticians: 'C1 Power Tacticians',
    C2_spatial_mischief_racers: 'C2 Mischief Racers',
    C3_theme_seeking_card_comboists: 'C3 Card Comboists',
    C4_design_spatial_strategists: 'C4 Design Strategists',
    C5_chaos_allergic_euro_purists: 'C5 Euro Purists',
    C6_cozy_gateway_tile_layers: 'C6 Cozy Tile-Layers',
  };
  return map[c.cohortId] ?? c.cohortId.replace(/^C\d+_/, '').replaceAll('_', ' ');
}

const SimsTabSchema = v.picklist(['cohorts', 'top50', 'icons', 'roles']);
const SimsRoleFilterSchema = v.picklist([
  'all',
  'top_classic',
  'solid_keeper',
  'borderline',
  'iterate',
]);
const SimsStorageSchema = v.object({
  activeTab: v.optional(SimsTabSchema),
  roleFilter: v.optional(SimsRoleFilterSchema),
});

export default function SimsPage() {
  const data = createDeferred(() => getSimsQuery());
  const [searchParams, setSearchParams] = useSearchParams(paths.sims);

  const bt = createMemo(() => parseNumberRecord(data().bundle.backtest?.cohortMatrixValidation));
  const twin = createMemo(
    () =>
      parseRecordObject<Record<string, unknown>>(data().bundle.backtest?.twinHoldoutValidation) ??
      {},
  );
  const benchmarks = createMemo(() => parseRecordArray<BenchmarkRow>(twin().benchmarks));
  const cohorts = createMemo(() =>
    parseRecordArray<CohortRow>(data().bundle.avatarCohorts?.cohorts),
  );
  const top50 = createMemo(() => parseRecordArray<Top50Game>(data().bundle.bggTop50?.games));
  const glyphs = createMemo(() => parseRecordArray<IconGlyph>(data().bundle.iconAudit?.glyphs));
  const iconSummary = createMemo(() => data().bundle.iconAudit ?? {});
  const microArms = createMemo(() =>
    parseRecordArray<MicroArm>(data().bundle.microRounding?.rankedCardAndSetArms),
  );
  const roleSummary = createMemo(() => parseNumberRecord(data().bundle.roleDeckAudit?.summary));
  const ranked120 = createMemo(() =>
    parseRecordArray<RoleEntry>(data().bundle.roleDeckAudit?.ranked120),
  );
  const cvdAudits = createMemo(() =>
    parseRecordArray<{
      mode: string;
      minDeltaE2000: number;
      pairsUnder10SmallPatchRisk: number;
      pairsUnder6Indistinguishable: number;
    }>(data().bundle.legibilityAudit?.cvdAudits),
  );

  const activeTab = createMemo<v.InferOutput<typeof SimsTabSchema>>(
    () => searchParams.tab ?? 'cohorts',
  );
  const roleFilter = createMemo<v.InferOutput<typeof SimsRoleFilterSchema>>(
    () => searchParams.roleFilter ?? 'all',
  );

  function setActiveTab(next: string) {
    const parsed = v.safeParse(SimsTabSchema, next);
    const val = parsed.success ? parsed.output : 'cohorts';
    writeStorage(STORAGE_KEY, { activeTab: val, roleFilter: roleFilter() });
    setSearchParams(
      { tab: val === 'cohorts' ? undefined : val },
      { replace: false, scroll: false },
    );
  }

  function setRoleFilter(next: string) {
    const parsed = v.safeParse(SimsRoleFilterSchema, next);
    const val = parsed.success ? parsed.output : 'all';
    writeStorage(STORAGE_KEY, { activeTab: activeTab(), roleFilter: val });
    setSearchParams(
      { roleFilter: val === 'all' ? undefined : val },
      { replace: true, scroll: false },
    );
  }

  onSettled(() => {
    const saved = readStorage(STORAGE_KEY, v.nullable(SimsStorageSchema), null);
    if (!saved) return;
    const patch: {
      tab?: v.InferOutput<typeof SimsTabSchema>;
      roleFilter?: v.InferOutput<typeof SimsRoleFilterSchema>;
    } = {};
    if (!searchParams.tab && saved.activeTab && saved.activeTab !== 'cohorts') {
      patch.tab = saved.activeTab;
    }
    if (!searchParams.roleFilter && saved.roleFilter && saved.roleFilter !== 'all') {
      patch.roleFilter = saved.roleFilter;
    }
    if (patch.tab !== undefined || patch.roleFilter !== undefined) {
      setSearchParams(patch, { replace: true, scroll: false });
    }
  });

  const filteredRoles = createMemo(() => {
    const rf = roleFilter();
    const list = ranked120();
    return rf === 'all' ? list : list.filter((r) => (r.tier ?? '').toLowerCase().includes(rf));
  });

  const cohortBarOption = createMemo<EChartsCoreOption>(() => ({
    animation: false,
    grid: { left: 148, right: 48, top: 14, bottom: 28 },
    tooltip: {
      trigger: 'axis',
      axisPointer: { type: 'shadow' },
      backgroundColor: '#fff',
      borderColor: '#1a1e1d',
      borderWidth: 1,
      textStyle: { color: '#1a1e1d', fontFamily: 'ui-monospace, monospace', fontSize: 11 },
    },
    xAxis: {
      type: 'value',
      max: 29,
      splitLine: { lineStyle: { color: '#ecefed' } },
      axisLabel: {
        fontFamily: 'ui-monospace, monospace',
        fontSize: 10.5,
        color: '#5a605e',
        formatter: (val: number) => `${val}%`,
      },
    },
    yAxis: {
      type: 'category',
      data: cohorts().map((c) => shortCohortTitle(c)),
      axisLabel: { fontFamily: 'Avenir, sans-serif', fontSize: 11.5, color: '#1a1e1d' },
    },
    series: [
      {
        type: 'bar',
        barMaxWidth: 18,
        label: {
          show: true,
          position: 'right',
          formatter: (p: unknown) => {
            const val =
              p !== null && typeof p === 'object' && 'value' in p && typeof p.value === 'number'
                ? p.value
                : 0;
            return `${val.toFixed(1)}%`;
          },
          fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace',
          fontSize: 10.5,
          color: '#1a1e1d',
        },
        data: cohorts().map((c) => ({
          value: Number((c.weight * 100).toFixed(2)),
          itemStyle: {
            color:
              c.marketRole === 'core_target'
                ? '#1b5e7a'
                : c.marketRole === 'swing_persuadable'
                  ? '#738993'
                  : '#cfd6d8',
          },
        })),
      },
    ],
  }));

  const microBarOption = createMemo<EChartsCoreOption>(() => ({
    animation: false,
    grid: { left: 210, right: 28, top: 16, bottom: 30 },
    tooltip: {
      trigger: 'axis',
      backgroundColor: '#fff',
      borderColor: '#1a1e1d',
      borderWidth: 1,
      textStyle: { color: '#1a1e1d', fontFamily: 'ui-monospace, monospace', fontSize: 11 },
    },
    xAxis: {
      type: 'value',
      min: 0,
      max: 100,
      splitLine: { lineStyle: { color: '#ecefed' } },
      axisLabel: { fontFamily: 'ui-monospace, monospace', fontSize: 10.5, color: '#5a605e' },
    },
    yAxis: {
      type: 'category',
      data: microArms().map((a) => a.shortLabel),
      axisLabel: { fontFamily: 'Avenir, sans-serif', fontSize: 11.5, color: '#1a1e1d' },
    },
    series: [
      {
        type: 'bar',
        barMaxWidth: 16,
        data: microArms().map((a, i) => ({
          value: Number(a.composite100.toFixed(2)),
          itemStyle: { color: i === 0 ? '#1b5e7a' : '#859195' },
        })),
      },
    ],
  }));

  return (
    <div class={styles.simsPage}>
      <header class={styles.pageHead}>
        <h1 class={styles.pageTitle}>
          Six player groups (r={(bt().unseenCohortRatingPearsonR ?? 0).toFixed(3)} holdout accuracy)
          anchor rules, card design, and all 120 roles
        </h1>
      </header>

      <Tabs.Root value={activeTab()} onChange={setActiveTab} class={styles.tabsShell}>
        <Tabs.List class={styles.tabsList} aria-label="Player study sections">
          <Tabs.Trigger value="cohorts" class={styles.tabBtn}>
            Player Groups &amp; Accuracy
          </Tabs.Trigger>
          <Tabs.Trigger value="top50" class={styles.tabBtn}>
            50 Comparable Games
          </Tabs.Trigger>
          <Tabs.Trigger value="icons" class={styles.tabBtn}>
            Card &amp; Icon Studies
          </Tabs.Trigger>
          <Tabs.Trigger value="roles" class={styles.tabBtn}>
            All 120 Roles
          </Tabs.Trigger>
        </Tabs.List>

        <Tabs.Content value="cohorts" class={styles.tabPanel}>
          <div class={styles.twoCol}>
            <section class="plate">
              <PlateHeader
                number="#01"
                title={`Core players make up ${(Number(data().bundle.avatarCohorts?.coreTargetShare ?? 0) * 100).toFixed(1)}% of the market; total target audience is ${(Number(data().bundle.avatarCohorts?.addressableCoalitionShare ?? 0) * 100).toFixed(1)}%`}
                caption={`${Number(data().bundle.avatarCohorts?.totalLongitudinalUsers ?? 0).toLocaleString()} real players · ${Number(data().bundle.avatarCohorts?.totalRatingsGrounded ?? 0).toLocaleString()} ratings · dark = core, slate = swing, muted = guardrail`}
              />
              <div class={styles.chartPad}>
                <EChart
                  option={cohortBarOption()}
                  height="280px"
                  ariaLabel="Six player group population shares"
                />
              </div>
            </section>

            <section class="plate">
              <PlateHeader
                number="#02"
                title={`Blind accuracy test across ${formatScalar(twin().twinsEvaluated, '120')} held-out games`}
                caption={`Game ratings and player groups hidden during testing · ${formatScalar(twin().heldOutRatingsEvaluated, '0')} held-out ratings`}
              />
              <div class={styles.tblScroll}>
                <table class="ledger">
                  <thead>
                    <tr>
                      <th>Model</th>
                      <th
                        class="num"
                        title="Pearson correlation between predicted and real ratings (higher is better)"
                      >
                        Correlation (r)
                      </th>
                      <th
                        class="num"
                        title="Mean absolute error in BGG rating points (lower is better)"
                      >
                        Avg Error
                      </th>
                      <th
                        class="num"
                        title="How often the model ranks the better-liked game higher"
                      >
                        Pairwise Acc.
                      </th>
                    </tr>
                  </thead>
                  <tbody>
                    <For each={benchmarks()}>
                      {(b) => (
                        <tr class={cx(b.modelId.includes('DualProcess') && 'is-selected')}>
                          <td>{humanModelName(b.modelId)}</td>
                          <td class="num">
                            <Show
                              when={b.modelId.includes('DualProcess')}
                              fallback={b.pearsonR.toFixed(3)}
                            >
                              <strong>{b.pearsonR.toFixed(3)}</strong>
                            </Show>
                          </td>
                          <td class="num">{b.mae.toFixed(3)}</td>
                          <td class="num">
                            {b.pairwiseAccuracyPct !== undefined
                              ? `${b.pairwiseAccuracyPct.toFixed(1)}%`
                              : '—'}
                          </td>
                        </tr>
                      )}
                    </For>
                  </tbody>
                </table>
              </div>
            </section>
          </div>

          <section class="plate">
            <PlateHeader
              number="#03"
              title="Player group profiles and baseline BGG ratings"
              caption="Grouped by real rating patterns across comparable tabletop games"
            />
            <div class={styles.tblScroll}>
              <table class="ledger">
                <thead>
                  <tr>
                    <th>Player Group</th>
                    <th>Market Role</th>
                    <th class="num">Players</th>
                    <th class="num">Share</th>
                    <th class="num">Base BGG</th>
                    <th>What They Look For</th>
                  </tr>
                </thead>
                <tbody>
                  <For each={cohorts()}>
                    {(c) => (
                      <tr>
                        <td>
                          <strong>{c.title}</strong>
                        </td>
                        <td class="mono">{formatMarketRole(c.marketRole)}</td>
                        <td class="num">{c.sampleSize.toLocaleString()}</td>
                        <td class="num">{(c.weight * 100).toFixed(1)}%</td>
                        <td class="num">{c.meanBggBaseline.toFixed(2)}</td>
                        <td class={styles.roleDesc}>{c.functionalRole}</td>
                      </tr>
                    )}
                  </For>
                </tbody>
              </table>
            </div>
          </section>
        </Tabs.Content>

        <Tabs.Content value="top50" class={styles.tabPanel}>
          <section class="plate">
            <PlateHeader
              number="#01"
              title="Top 50 comparable tabletop games anchoring player scoring"
              caption={`${Number(data().bundle.bggTop50?.totalWrittenComments ?? 0).toLocaleString()} written reviews analyzed across ${Number(data().bundle.bggTop50?.catalogRowsEvaluated ?? 0).toLocaleString()} catalog entries`}
            />
            <div class={styles.tblScroll}>
              <table class="ledger">
                <thead>
                  <tr>
                    <th>Game</th>
                    <th class="num">Year</th>
                    <th>Players / Best</th>
                    <th class="num">Time</th>
                    <th class="num">Complexity</th>
                    <th class="num">Rating</th>
                    <th class="num">Quit Risk</th>
                    <th class="num">Raters</th>
                  </tr>
                </thead>
                <tbody>
                  <For each={top50()}>
                    {(g) => (
                      <tr>
                        <td>
                          <strong>{g.name}</strong>
                        </td>
                        <td class="num">{g.yearPublished}</td>
                        <td class="mono">
                          {g.minPlayers}–{g.maxPlayers}P · {g.bestPlayerCounts}
                        </td>
                        <td class="num">{g.playingTime}m</td>
                        <td class="num">{g.averageWeight.toFixed(2)}</td>
                        <td class="num">
                          <strong>{g.averageRating.toFixed(2)}</strong>
                        </td>
                        <td class="num">{(g.churnRate * 100).toFixed(2)}%</td>
                        <td class="num">{g.usersRated.toLocaleString()}</td>
                      </tr>
                    )}
                  </For>
                </tbody>
              </table>
            </div>
          </section>
        </Tabs.Content>

        <Tabs.Content value="icons" class={styles.tabPanel}>
          <div class={styles.twoCol}>
            <section class="plate">
              <PlateHeader
                number="#01"
                title="Blind card-shape & rounded-corner preference tests"
                caption={`Rounded corners win share (same icons): ${formatScalar(data().bundle.microRounding?.roundedCardWinShareHoldingIconsConstantPct, '—')}%`}
                controls={
                  <a href={paths.sims.icons()} class="btn btn-active">
                    Open Icon Explorer →
                  </a>
                }
              />
              <div class={styles.chartPad}>
                <EChart
                  option={microBarOption()}
                  height="280px"
                  ariaLabel="Card rounded-corner study scores"
                />
              </div>
            </section>

            <section class="plate">
              <PlateHeader
                number="#02"
                title="Color-blind readability check (zero indistinguishable pairs)"
                caption="All 16 power colors tested across color-vision modes (ΔE2000 color distance)"
              />
              <div class={styles.tblScroll}>
                <table class="ledger">
                  <thead>
                    <tr>
                      <th>Vision Mode</th>
                      <th
                        class="num"
                        title="Smallest perceptual color gap between any two powers (higher is easier to tell apart)"
                      >
                        Min Color Gap
                      </th>
                      <th class="num">Tight (&lt; 10)</th>
                      <th class="num">Too Close (&lt; 6)</th>
                    </tr>
                  </thead>
                  <tbody>
                    <For each={cvdAudits()}>
                      {(a) => (
                        <tr>
                          <td class="mono">{a.mode}</td>
                          <td class="num">{a.minDeltaE2000.toFixed(2)}</td>
                          <td class="num">{a.pairsUnder10SmallPatchRisk}</td>
                          <td class="num">
                            <strong>{a.pairsUnder6Indistinguishable}</strong>
                          </td>
                        </tr>
                      )}
                    </For>
                  </tbody>
                </table>
              </div>
            </section>
          </div>

          <section class="plate">
            <PlateHeader
              number="#03"
              title={`Locked 16-icon audit · max rotated overlap ${Number(iconSummary().maxPairwiseRotationalIou ?? 0).toFixed(3)} · min black contrast ${Number(iconSummary().minWcagBlackContrastAcross16Colors ?? 0).toFixed(2)}:1`}
              caption={`${formatScalar(iconSummary().totalRotatedComparisons, '720')} rotated pairwise comparisons`}
            />
            <div class={styles.tblScroll}>
              <table class="ledger">
                <thead>
                  <tr>
                    <th>Power</th>
                    <th>Visual Metaphor</th>
                    <th class="num">Ink Coverage</th>
                    <th class="num">Black Contrast</th>
                  </tr>
                </thead>
                <tbody>
                  <For each={glyphs()}>
                    {(g) => (
                      <tr>
                        <td>
                          <span class={styles.powCell}>
                            <i class="power-swatch" style={{ background: POWER_HUES[g.power] }} />
                            <strong class="mono">{g.power}</strong>
                          </span>
                        </td>
                        <td>{g.metaphor}</td>
                        <td class="num">{(g.inkCoverageRatio * 100).toFixed(1)}%</td>
                        <td class="num">{g.blackOnFillWcagContrast.toFixed(2)}:1</td>
                      </tr>
                    )}
                  </For>
                </tbody>
              </table>
            </div>
          </section>
        </Tabs.Content>

        <Tabs.Content value="roles" class={styles.tabPanel}>
          <section class="plate">
            <PlateHeader
              number="#01"
              title={`${roleSummary().topClassicsCount ?? 0} top classics · ${roleSummary().solidKeepersCount ?? 0} solid keepers · ${roleSummary().consensusIterateCount ?? 0} need rewrite`}
              caption="Full 120-card blind audit · click any role to open in Role Explorer"
              controls={
                <>
                  <select
                    id="sims-role-filter"
                    name="roleFilter"
                    class={styles.sel}
                    aria-label="Filter role tier"
                    value={roleFilter()}
                    onChange={(e) => setRoleFilter(e.currentTarget.value)}
                  >
                    <option value="all">All 120 roles</option>
                    <option value="top_classic">Top classics</option>
                    <option value="solid_keeper">Solid keepers</option>
                    <option value="borderline">Borderline</option>
                    <option value="iterate">Needs rewrite</option>
                  </select>
                  <a href={paths.sims.roles()} class="btn btn-active">
                    Open Role Explorer →
                  </a>
                </>
              }
            />
            <div class={styles.tblScroll}>
              <table class="ledger">
                <thead>
                  <tr>
                    <th class="num">#</th>
                    <th>Role</th>
                    <th>Powers</th>
                    <th>Tier</th>
                    <th class="num">Score</th>
                    <th class="num">Grok</th>
                    <th class="num">Fable</th>
                    <th class="num">Astra</th>
                    <th class="num">Carbon</th>
                    <th class="num" title="Playtest / player-appeal decision model score">
                      Playtest
                    </th>
                    <th class="num">Punch</th>
                    <th class="num">Appeal</th>
                    <th class="num" title="How many of 4 reviewers flagged this role for rewrite">
                      Flagged
                    </th>
                    <th class="num" title="Minimum text clearance from card borders">
                      Margin
                    </th>
                  </tr>
                </thead>
                <tbody>
                  <For each={filteredRoles()}>
                    {(r) => (
                      <tr>
                        <td class="num mono">{r.deckRank}</td>
                        <td>
                          <a href={paths.sims.roles({ focus: r.id })} class={styles.roleLink}>
                            <strong>{r.flatName}</strong>
                          </a>
                          <Show when={r.wasInInitial18Clinic}>
                            <span class={`mark-tag ${styles.tinyTag}`}>original 18</span>
                          </Show>
                        </td>
                        <td>
                          <span class={styles.powsInline}>
                            <For each={r.powers}>
                              {(p) => (
                                <span class={styles.powCell}>
                                  <i
                                    class="power-swatch"
                                    style={{
                                      background: POWER_HUES[p.toLowerCase()] ?? 'var(--board-bg)',
                                    }}
                                  />
                                  <span class="mono">{p}</span>
                                </span>
                              )}
                            </For>
                          </span>
                        </td>
                        <td class="mono">{TIER_LABELS[r.tier] ?? r.tier}</td>
                        <td class="num">
                          <strong>{r.deckComposite100.toFixed(1)}</strong>
                        </td>
                        <td class="num">{r.raw10.grok.toFixed(1)}</td>
                        <td class="num">{r.raw10.fable.toFixed(1)}</td>
                        <td class="num">{r.raw10.astra.toFixed(1)}</td>
                        <td class="num">{r.raw10.carbon.toFixed(1)}</td>
                        <td class="num">{r.raw10.decision2.toFixed(1)}</td>
                        <td class="num">{r.meanPunch10.toFixed(1)}</td>
                        <td class="num">{r.meanAppeal10.toFixed(1)}</td>
                        <td class="num">
                          <span
                            class={cx('mark-tag', r.iterateVotesOutOf4 >= 2 && 'mark-tag-caution')}
                          >
                            {r.iterateVotesOutOf4}/4
                          </span>
                        </td>
                        <td class="num">{r.minClearanceMm.toFixed(2)}mm</td>
                      </tr>
                    )}
                  </For>
                </tbody>
              </table>
            </div>
          </section>
        </Tabs.Content>
      </Tabs.Root>
    </div>
  );
}
