<script lang="ts">
  import { goto } from '$app/navigation';
  import { Tabs } from 'bits-ui';
  import type { EChartsCoreOption } from 'echarts';
  import EChart from '$lib/components/EChart.svelte';
  import PlateHeader from '$lib/components/PlateHeader.svelte';
  import SimsSubnav from '$lib/components/SimsSubnav.svelte';
  import { POWER_HUES } from '$lib/domain/ruleset';
  import type { PageData } from './$types';

  let { data }: { data: PageData } = $props();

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
    fable?: { populationBorda100?: number; harmonyRubric1To5?: number };
    carbon?: { populationBorda100?: number; harmonyRubric1To5?: number };
    astra?: { populationBorda100?: number; harmonyRubric1To5?: number };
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
    consensus_iterate: 'Iterate',
  };

  const bt = $derived(
    (data.bundle.backtest?.cohortMatrixValidation ?? {}) as Record<string, number>,
  );
  const twin = $derived(
    (data.bundle.backtest?.twinHoldoutValidation ?? {}) as Record<string, unknown>,
  );
  const benchmarks = $derived((twin.benchmarks ?? []) as BenchmarkRow[]);

  const cohorts = $derived(
    ((data.bundle.avatarCohorts?.cohorts ?? []) as CohortRow[]),
  );
  const top50 = $derived(((data.bundle.bggTop50?.games ?? []) as Top50Game[]));
  const glyphs = $derived(((data.bundle.iconAudit?.glyphs ?? []) as IconGlyph[]));
  const iconSummary = $derived((data.bundle.iconAudit ?? {}) as Record<string, unknown>);
  const microArms = $derived(
    ((data.bundle.microRounding?.rankedCardAndSetArms ?? []) as MicroArm[]),
  );
  const roleSummary = $derived((data.bundle.roleDeckAudit?.summary ?? {}) as Record<string, number>);
  const ranked120 = $derived(
    ((data.bundle.roleDeckAudit?.ranked120 ?? []) as RoleEntry[]),
  );
  const cvdAudits = $derived(
    ((data.bundle.legibilityAudit?.cvdAudits ?? []) as {
      mode: string;
      minDeltaE2000: number;
      pairsUnder10SmallPatchRisk: number;
      pairsUnder6Indistinguishable: number;
    }[]),
  );

  let roleFilter = $state('all');
  const filteredRoles = $derived(
    roleFilter === 'all'
      ? ranked120
      : ranked120.filter((r) => (r.tier ?? '').toLowerCase().includes(roleFilter)),
  );

  function humanModelName(id: string): string {
    const names: Record<string, string> = {
      Null0_GrandMean: 'Null 0 · Grand Mean',
      Null1_UserTrainMean: 'Null 1 · User Train Mean',
      Null2_HomogeneousExAnteFeatures: 'Null 2 · Homogeneous Ex-Ante',
      DualProcessAvatarEngine_6Cohorts_ExAnte: 'Dual-Process 6-Cohort Engine (Prod)',
      ReferenceCeiling_ExPostOracleBggConsensus: 'Oracle Ceiling (Ex-Post Consensus)',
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

  const cohortBarOption = $derived.by<EChartsCoreOption>(() => ({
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
        formatter: (v: number) => `${v}%`,
      },
    },
    yAxis: {
      type: 'category',
      data: cohorts.map((c) => shortCohortTitle(c)),
      axisLabel: { fontFamily: 'Avenir, sans-serif', fontSize: 11.5, color: '#1a1e1d' },
    },
    series: [
      {
        type: 'bar',
        barMaxWidth: 18,
        label: {
          show: true,
          position: 'right',
          formatter: (p: unknown) => `${Number((p as { value: number }).value).toFixed(1)}%`,
          fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace',
          fontSize: 10.5,
          color: '#1a1e1d',
        },
        data: cohorts.map((c) => ({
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

  const microBarOption = $derived.by<EChartsCoreOption>(() => ({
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
      data: microArms.map((a) => a.shortLabel),
      axisLabel: { fontFamily: 'Avenir, sans-serif', fontSize: 11.5, color: '#1a1e1d' },
    },
    series: [
      {
        type: 'bar',
        barMaxWidth: 16,
        data: microArms.map((a, i) => ({
          value: Number(a.composite100.toFixed(2)),
          itemStyle: { color: i === 0 ? '#1b5e7a' : '#859195' },
        })),
      },
    ],
  }));
</script>

<div class="sims-page">
  <header class="page-head">
    <span class="eyebrow">Audience &amp; Market Simulations · Cohort-matrix r={Number(bt.unseenCohortRatingPearsonR ?? 0).toFixed(3)} · Twin holdout r=0.512 (oracle 0.515)</span>
    <h1 class="page-title">
      Six BGG cohorts anchor rules, Card_N geometry, and 120 roles
    </h1>
  </header>

  <SimsSubnav />

  <Tabs.Root value="cohorts" class="tabs-shell">
    <Tabs.List class="tabs-list" aria-label="Audience study sections">
      <Tabs.Trigger value="cohorts" class="tab-btn">Calibration &amp; Cohorts</Tabs.Trigger>
      <Tabs.Trigger value="top50" class="tab-btn">BGG Top-50 Comps</Tabs.Trigger>
      <Tabs.Trigger value="icons" class="tab-btn">Card_N &amp; 16 Icons</Tabs.Trigger>
      <Tabs.Trigger value="roles" class="tab-btn">120-Role Satire Audit</Tabs.Trigger>
    </Tabs.List>

    <Tabs.Content value="cohorts" class="tab-panel">
      <div class="two-col">
        <section class="plate">
          <PlateHeader
            figure="FIG. 01 · Longitudinal BGG Cohorts"
            title="Core target accounts for {((Number(data.bundle.avatarCohorts?.coreTargetShare ?? 0)) * 100).toFixed(1)}%, addressable coalition {((Number(data.bundle.avatarCohorts?.addressableCoalitionShare ?? 0)) * 100).toFixed(1)}%"
            caption="{Number(data.bundle.avatarCohorts?.totalLongitudinalUsers ?? 0).toLocaleString()} clustered users · {Number(data.bundle.avatarCohorts?.totalRatingsGrounded ?? 0).toLocaleString()} ratings · dark = core, slate = swing, muted = guardrail"
          />
          <div class="chart-pad">
            <EChart option={cohortBarOption} height="280px" ariaLabel="Six BGG cohort population shares" />
          </div>
        </section>

        <section class="plate">
          <PlateHeader
            figure="TABLE 01 · Zero-Leakage Twin Backtest"
            title="Holdout validation across {String(twin.twinsEvaluated ?? 120)} longitudinal twins"
            caption="Test-game ratings and cohort labels masked at inference time · {String(twin.heldOutRatingsEvaluated ?? 0)} held-out ratings"
          />
          <div class="tbl-scroll">
            <table class="ledger">
              <thead>
                <tr>
                  <th>Model</th>
                  <th class="num">Pearson r</th>
                  <th class="num">MAE</th>
                  <th class="num">Pairwise</th>
                </tr>
              </thead>
              <tbody>
                {#each benchmarks as b (b.modelId)}
                  <tr class:is-selected={b.modelId.includes('DualProcess')}>
                    <td>{humanModelName(b.modelId)}</td>
                    <td class="num">
                      {#if b.modelId.includes('DualProcess')}
                        <strong>{b.pearsonR.toFixed(3)}</strong>
                      {:else}
                        {b.pearsonR.toFixed(3)}
                      {/if}
                    </td>
                    <td class="num">{b.mae.toFixed(3)}</td>
                    <td class="num">{b.pairwiseAccuracyPct !== undefined ? `${b.pairwiseAccuracyPct.toFixed(1)}%` : '—'}</td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
        </section>
      </div>

      <section class="plate">
        <PlateHeader
          figure="TABLE 02 · Cohort Definitions"
          title="Functional table roles and BGG rating baselines"
          caption="Derived from two-way fixed-effects residual clustering"
        />
        <div class="tbl-scroll">
          <table class="ledger">
            <thead>
              <tr>
                <th>Cohort</th>
                <th>Market Role</th>
                <th class="num">Users</th>
                <th class="num">Share</th>
                <th class="num">Base BGG</th>
                <th>Functional Role</th>
              </tr>
            </thead>
            <tbody>
              {#each cohorts as c (c.cohortId)}
                <tr>
                  <td><strong>{c.title}</strong></td>
                  <td class="mono">{c.marketRole}</td>
                  <td class="num">{c.sampleSize.toLocaleString()}</td>
                  <td class="num">{(c.weight * 100).toFixed(1)}%</td>
                  <td class="num">{c.meanBggBaseline.toFixed(2)}</td>
                  <td class="role-desc">{c.functionalRole}</td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
      </section>
    </Tabs.Content>

    <Tabs.Content value="top50" class="tab-panel">
      <section class="plate">
        <PlateHeader
          figure="TABLE 03 · BGG Calibration Universe"
          title="Top 50 comparable games anchoring audience scoring"
          caption="{Number(data.bundle.bggTop50?.totalWrittenComments ?? 0).toLocaleString()} written comments analyzed across {Number(data.bundle.bggTop50?.catalogRowsEvaluated ?? 0).toLocaleString()} catalog rows"
        />
        <div class="tbl-scroll">
          <table class="ledger">
            <thead>
              <tr>
                <th>Game</th>
                <th class="num">Year</th>
                <th>Players / Best</th>
                <th class="num">Time</th>
                <th class="num">Weight</th>
                <th class="num">Rating</th>
                <th class="num">Churn</th>
                <th class="num">Raters</th>
              </tr>
            </thead>
            <tbody>
              {#each top50 as g (g.id)}
                <tr>
                  <td><strong>{g.name}</strong></td>
                  <td class="num">{g.yearPublished}</td>
                  <td class="mono">{g.minPlayers}–{g.maxPlayers}P · {g.bestPlayerCounts}</td>
                  <td class="num">{g.playingTime}m</td>
                  <td class="num">{g.averageWeight.toFixed(2)}</td>
                  <td class="num"><strong>{g.averageRating.toFixed(2)}</strong></td>
                  <td class="num">{(g.churnRate * 100).toFixed(2)}%</td>
                  <td class="num">{g.usersRated.toLocaleString()}</td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
      </section>
    </Tabs.Content>

    <Tabs.Content value="icons" class="tab-panel">
      <div class="two-col">
        <section class="plate">
          <PlateHeader
            figure="FIG. 02 · Card_N Micro-Rounding Arms"
            title="Ranked blind card-geometry & corner-fillet studies"
            caption="Rounded card win share holding icons constant: {String(data.bundle.microRounding?.roundedCardWinShareHoldingIconsConstantPct ?? '—')}%"
          >
            {#snippet controls()}
              <a href="/sims/icons" class="btn btn-active">Open 745-Icon Explorer →</a>
            {/snippet}
          </PlateHeader>
          <div class="chart-pad">
            <EChart option={microBarOption} height="280px" ariaLabel="Card_N micro-rounding study composite scores" />
          </div>
        </section>

        <section class="plate">
          <PlateHeader
            figure="TABLE 04 · Color-Vision Legibility (OKLCH)"
            title="Zero indistinguishable pairs across CVD modes"
            caption="16 canonical corner power fills evaluated in ΔE2000"
          />
          <div class="tbl-scroll">
            <table class="ledger">
              <thead>
                <tr>
                  <th>Vision Mode</th>
                  <th class="num">Min ΔE2000</th>
                  <th class="num">Pairs &lt; 10</th>
                  <th class="num">Pairs &lt; 6</th>
                </tr>
              </thead>
              <tbody>
                {#each cvdAudits as a (a.mode)}
                  <tr>
                    <td class="mono">{a.mode}</td>
                    <td class="num">{a.minDeltaE2000.toFixed(2)}</td>
                    <td class="num">{a.pairsUnder10SmallPatchRisk}</td>
                    <td class="num"><strong>{a.pairsUnder6Indistinguishable}</strong></td>
                  </tr>
                {/each}
              </tbody>
            </table>
          </div>
        </section>
      </div>

      <section class="plate">
        <PlateHeader
          figure="TABLE 05 · Locked 16-Glyph Pre-Attentive Audit"
          title="Max rotational IoU {Number(iconSummary.maxPairwiseRotationalIou ?? 0).toFixed(3)} · min WCAG black contrast {Number(iconSummary.minWcagBlackContrastAcross16Colors ?? 0).toFixed(2)}:1"
          caption="{String(iconSummary.totalRotatedComparisons ?? 720)} rotated pairwise comparisons · power hues shown solely as swatches beside power names"
        />
        <div class="tbl-scroll">
          <table class="ledger">
            <thead>
              <tr>
                <th>Power</th>
                <th>Metaphor</th>
                <th class="num">Ink Ratio</th>
                <th class="num">Black Contrast</th>
              </tr>
            </thead>
            <tbody>
              {#each glyphs as g (g.power)}
                <tr>
                  <td>
                    <span class="pow-cell">
                      <i class="power-swatch" style:background={POWER_HUES[g.power]}></i>
                      <strong class="mono">{g.power}</strong>
                    </span>
                  </td>
                  <td>{g.metaphor}</td>
                  <td class="num">{(g.inkCoverageRatio * 100).toFixed(1)}%</td>
                  <td class="num">{g.blackOnFillWcagContrast.toFixed(2)}:1</td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
      </section>
    </Tabs.Content>

    <Tabs.Content value="roles" class="tab-panel">
      <section class="plate">
        <PlateHeader
          figure="TABLE 06 · Zero-Priming 120-Role Deck Audit"
          title="{roleSummary.topClassicsCount ?? 0} top classics · {roleSummary.solidKeepersCount ?? 0} solid keepers · {roleSummary.consensusIterateCount ?? 0} consensus iterate"
          caption="Evaluated by Grok 4.7, Fable 5.2, Astra 6.3, Carbon, and gemini-decision-2 with full 120-card context · click any role to open in Card_N Explorer"
        >
          {#snippet controls()}
            <select id="sims-role-filter" name="roleFilter" class="sel" aria-label="Filter role tier" bind:value={roleFilter}>
              <option value="all">All 120 roles</option>
              <option value="top_classic">Top classics</option>
              <option value="solid_keeper">Solid keepers</option>
              <option value="borderline">Borderline</option>
              <option value="iterate">Consensus iterate</option>
            </select>
            <a href="/sims/roles" class="btn btn-active">Open Card_N Role Explorer →</a>
          {/snippet}
        </PlateHeader>
        <div class="tbl-scroll">
          <table class="ledger">
            <thead>
              <tr>
                <th class="num">#</th>
                <th>Role</th>
                <th>Powers</th>
                <th>Tier</th>
                <th class="num">Comp</th>
                <th class="num">Grok</th>
                <th class="num">Fable</th>
                <th class="num">Astra</th>
                <th class="num">Carbon</th>
                <th class="num">Dec2</th>
                <th class="num">Punch</th>
                <th class="num">Appeal</th>
                <th class="num">Votes</th>
                <th class="num">Clr</th>
              </tr>
            </thead>
            <tbody>
              {#each filteredRoles as r (r.id)}
                <tr onclick={() => goto(`/sims/roles?focus=${encodeURIComponent(r.id)}`)}>
                  <td class="num mono">{r.deckRank}</td>
                  <td>
                    <a href="/sims/roles?focus={encodeURIComponent(r.id)}" class="role-link">
                      <strong>{r.flatName}</strong>
                    </a>
                    {#if r.wasInInitial18Clinic}
                      <span class="mark-tag tiny-tag">clinic 18</span>
                    {/if}
                  </td>
                  <td>
                    <span class="pows-inline">
                      {#each r.powers as p (p)}
                        <span class="pow-cell">
                          <i class="power-swatch" style:background={POWER_HUES[p.toLowerCase()] ?? 'var(--board-bg)'}></i>
                          <span class="mono">{p}</span>
                        </span>
                      {/each}
                    </span>
                  </td>
                  <td class="mono">{TIER_LABELS[r.tier] ?? r.tier}</td>
                  <td class="num"><strong>{r.deckComposite100.toFixed(1)}</strong></td>
                  <td class="num">{r.raw10.grok.toFixed(1)}</td>
                  <td class="num">{r.raw10.fable.toFixed(1)}</td>
                  <td class="num">{r.raw10.astra.toFixed(1)}</td>
                  <td class="num">{r.raw10.carbon.toFixed(1)}</td>
                  <td class="num">{r.raw10.decision2.toFixed(1)}</td>
                  <td class="num">{r.meanPunch10.toFixed(1)}</td>
                  <td class="num">{r.meanAppeal10.toFixed(1)}</td>
                  <td class="num">
                    <span class={{ 'mark-tag': true, 'mark-tag-caution': r.iterateVotesOutOf4 >= 2 }}>
                      {r.iterateVotesOutOf4}/4
                    </span>
                  </td>
                  <td class="num">{r.minClearanceMm.toFixed(2)}mm</td>
                </tr>
              {/each}
            </tbody>
          </table>
        </div>
      </section>
    </Tabs.Content>
  </Tabs.Root>

  <section class="plate source-strip">
    <span class="eyebrow">Dataset provenance</span>
    <div class="source-list">
      {#each data.bundle.sources as s (s.file)}
        <span class="mono src-item">
          {s.file} · <strong>{s.source}</strong>
        </span>
      {/each}
    </div>
  </section>
</div>

<style>
  .sims-page {
    display: grid;
    gap: 16px;
  }

  .page-head {
    display: grid;
    gap: 6px;
    padding-bottom: 10px;
    border-bottom: 1px solid var(--border-strong);
  }

  .page-title {
    font-size: 22px;
    font-weight: 600;
    letter-spacing: -0.02em;
  }

  :global(.tabs-shell) {
    display: grid;
    gap: 14px;
  }

  :global(.tabs-list) {
    display: flex;
    gap: 4px;
    border-bottom: 1px solid var(--border-strong);
    overflow-x: auto;
  }

  :global(.tab-btn) {
    padding: 8px 14px;
    border: 0;
    border-bottom: 2px solid transparent;
    background: transparent;
    font-size: 13px;
    font-weight: 500;
    color: var(--ink-muted);
    cursor: pointer;
    white-space: nowrap;
  }

  :global(.tab-btn:hover) {
    color: var(--ink-primary);
  }

  :global(.tab-btn[data-state='active']) {
    color: var(--ink-primary);
    border-bottom-color: var(--accent-select);
    font-weight: 600;
  }

  :global(.tab-panel) {
    display: grid;
    gap: 14px;
  }

  :global(.tab-panel[hidden]) {
    display: none;
  }

  .two-col {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 14px;
    align-items: start;
  }

  .chart-pad {
    padding: 8px 12px;
  }

  .tbl-scroll {
    overflow-x: auto;
    max-height: 520px;
  }

  .role-desc {
    font-size: 12px;
    color: var(--ink-muted);
    max-width: 340px;
  }

  .role-link:hover {
    text-decoration: underline;
    color: var(--accent-select);
  }

  .tiny-tag {
    margin-left: 6px;
    font-size: 9.5px;
    vertical-align: middle;
  }

  .pow-cell {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 11.5px;
  }

  .pows-inline {
    display: inline-flex;
    gap: 10px;
  }

  .sel {
    padding: 4px 8px;
    border: 1px solid var(--border-strong);
    border-radius: var(--radius);
    background: var(--surface);
    font-size: 12px;
  }

  .source-strip {
    padding: 10px 14px;
    display: grid;
    gap: 6px;
    background: var(--surface-soft);
  }

  .source-list {
    display: flex;
    flex-wrap: wrap;
    gap: 8px 16px;
    font-size: 10.5px;
    color: var(--ink-muted);
  }

  @media (max-width: 980px) {
    .two-col {
      grid-template-columns: 1fr;
    }
  }
</style>
