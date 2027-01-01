<script lang="ts">
  import type { RulesCalibrationStudiesData } from '~/lib/domain/apiSchemas';
  import {
    Badge,
    DataTable,
    MetricGrid,
    MetricTile,
    Plate,
    PlateBody,
    PlateHeader,
    TableScroll,
  } from '~/ui/svelte';
  import styles from './RulesCalibrationStudies.module.css';

  interface Props {
    readonly plateStartNumber: number;
    readonly modelName: string | null;
    readonly cqrSummary: {
      readonly corpusSize: number;
      readonly transferCatalogSize?: number;
      readonly reviewsCount: number;
      readonly ratingsDemeaned?: number;
      readonly cvPearsonR: number;
      readonly cvRSquared: number;
      readonly oofCoverage80Pct: number;
      readonly oofCoverage90Pct: number;
      readonly reviewBetas?: {
        readonly apDowntime: number;
        readonly chaosRandom: number;
        readonly ruleClutter: number;
        readonly flatToothless: number;
        readonly takeThatMean: number;
        readonly visualPraise: number;
        readonly agencyCombo: number;
        readonly goodChaosFun: number;
      };
    } | null;
    readonly studies: RulesCalibrationStudiesData;
  }

  let { plateStartNumber, modelName, cqrSummary, studies }: Props = $props();

  const MODEL_SHORT_LABEL: Readonly<Record<string, string>> = {
    M0_Null_GrandMean: 'M0 · Grand Mean Baseline',
    M1_Legacy_HandTuned50: 'M1 · Legacy 50-Game Formula',
    M1_CQR_v3_SignConstrained_Ridge_NoHalo: 'M1 · CQR v3 Sign-Constrained Ridge',
    M2_CQR_v3_SignConstrained_Ridge_With_LOFO_Halo: 'M2 · CQR v3 Ridge + LOFO Creator Halo',
    M3_CQR_v3_Full_MonotoneGBDT_Stack: 'M3 · CQR v3 Monotone GBDT Stack (Active)',
    M3_CQR_v3_Full_FlatResidualGBDT_Stack: 'M3 · CQR v3 Flat Residual GBDT Stack',
    Oracle_PostLaunch_Residual_Reviews: 'Oracle · Post-Launch Review Ceiling',
    M4_CQR_v2_Transfer_Taxonomy_Seat_Arrival_NoHalo: 'M4 · CQR v2 Transfer Ridge',
    M6_CQR_v2_Full_ResidualGBDT_Stack: 'M6 · CQR v2 Residual GBDT Stack',
  };

  const FEATURED_MODEL_IDS = new Set(Object.keys(MODEL_SHORT_LABEL));
  const ACTIVE_PROD_MODEL_IDS = new Set([
    'M3_CQR_v3_Full_MonotoneGBDT_Stack',
    'M3_CQR_v3_Full_FlatResidualGBDT_Stack',
    'M6_CQR_v2_Full_ResidualGBDT_Stack',
  ]);

  const ROLE_LABELS: Readonly<Record<string, string>> = {
    core_target: 'Core target',
    swing_persuadable: 'Swing',
    anti_avatar_guardrail: 'Guardrail',
  };

  function asNum(v: number | null | undefined): number | null {
    return typeof v === 'number' && Number.isFinite(v) ? v : null;
  }

  const benchmarks = $derived.by(() => {
    const all = studies.groupedCvBenchmarks;
    const picked = all.filter((r) => FEATURED_MODEL_IDS.has(r.modelId));
    return picked.length >= 2 ? picked : all;
  });

  const allGamesCoverage = $derived.by(() => {
    const rows = studies.conformalCoverageAudit;
    return rows.find((r) => r.sliceId === 'All_Calibration_Games') ?? rows[0] ?? null;
  });

  const cohorts = $derived.by(() => {
    const weights = studies.coalitionWeights;
    const buyer = weights?.realizedBoxBuyerWeights ?? {};
    const table4p = weights?.live4PlayerTableSeatWeights ?? {};
    const expected = weights?.cohortExpectedRatings ?? {};
    return studies.cohorts
      .map((c) => ({
        ...c,
        buyerShare: buyer[c.cohortId] ?? null,
        tableShare: table4p[c.cohortId] ?? null,
        expectedBgg: expected[c.cohortId] ?? null,
      }))
      .toSorted(
        (a, b) =>
          (b.tableShare ?? b.populationShare ?? 0) - (a.tableShare ?? a.populationShare ?? 0),
      );
  });

  const comparables = $derived(studies.corpusSummary?.standaloneInteractiveTop10 ?? []);
  const transferGames = $derived(
    asNum(studies.corpusSummary?.transferCatalogGames) ?? cqrSummary?.transferCatalogSize ?? null,
  );
  const calibrationGames = $derived(
    asNum(studies.corpusSummary?.calibrationGamesSelected) ?? cqrSummary?.corpusSize ?? null,
  );
  const clusteredUsers = $derived(asNum(studies.corpusSummary?.clusteredLongitudinalUsers));
  const rankRho = $derived(asNum(studies.rankStability?.meanWorldToNominalSpearmanRho));
  const plateA = $derived(`#0${plateStartNumber}`);
  const plateB = $derived(`#0${plateStartNumber + 1}`);
  const hasAny = $derived(
    Boolean(cqrSummary) || benchmarks.length > 0 || cohorts.length > 0 || comparables.length > 0,
  );
</script>

{#if hasAny}
  <Plate>
    <PlateHeader number={plateA} title="Audience Calibration" />

    <PlateBody>
      <MetricGrid columns={4}>
        <MetricTile
          label="BGG Calibration Corpus"
          value={`${calibrationGames !== null ? calibrationGames.toLocaleString() : '—'} games`}
          note={`${transferGames !== null ? `${transferGames.toLocaleString()} catalog · ` : ''}${
            clusteredUsers !== null
              ? `${clusteredUsers.toLocaleString()} users`
              : cqrSummary
                ? `${cqrSummary.reviewsCount.toLocaleString()} reviews`
                : ''
          }`}
        />
        <MetricTile
          label="CQR v3 Out-of-Fold Accuracy"
          value={cqrSummary ? `r = ${cqrSummary.cvPearsonR.toFixed(3)}` : '—'}
          note={`${cqrSummary ? `R² ${(cqrSummary.cvRSquared * 100).toFixed(1)}% · ` : ''}${
            rankRho !== null ? `rank stability ρ = ${rankRho.toFixed(3)}` : ''
          }`}
        />
        <MetricTile
          label="Conformal Interval Coverage"
          value={
            allGamesCoverage
              ? `${allGamesCoverage.target80CoveragePct.toFixed(1)}% / ${allGamesCoverage.target90CoveragePct.toFixed(1)}%`
              : cqrSummary
                ? `${cqrSummary.oofCoverage80Pct.toFixed(1)}% / ${cqrSummary.oofCoverage90Pct.toFixed(1)}%`
                : '—'
          }
          note={
            allGamesCoverage
              ? `widths ${allGamesCoverage.mean80WidthPts.toFixed(2)} / ${allGamesCoverage.mean90WidthPts.toFixed(2)} BGG pts`
              : 'nominal 80% / 90% CQR intervals'
          }
        />
        <MetricTile
          label="Active AI & Surrogate Bridge"
          note="CRN Sym 32 · Exp/Club 112/32 · 1D RBF (l=4.5) targets"
        >
          {#snippet value()}
            <span class={styles.modelText}>{modelName ?? 'AlphaZero SWA FiLM'}</span>
          {/snippet}
        </MetricTile>
      </MetricGrid>

      {#if cqrSummary?.reviewBetas}
        <div class={styles.betaStrip}>
          <span class="eyebrow">Within-Game Review Effects (BGG pts)</span>
          <div class={[styles.betaPills, 'mono']}>
            <Badge tone="caution">
              Flat/Toothless {cqrSummary.reviewBetas.flatToothless.toFixed(2)}
            </Badge>
            <Badge tone="caution">
              Chaos/Random {cqrSummary.reviewBetas.chaosRandom.toFixed(2)}
            </Badge>
            <Badge tone="caution">
              Rule Clutter {cqrSummary.reviewBetas.ruleClutter.toFixed(2)}
            </Badge>
            <Badge tone="caution">AP/Downtime {cqrSummary.reviewBetas.apDowntime.toFixed(2)}</Badge>
            <Badge tone="accent">
              Good Chaos +{cqrSummary.reviewBetas.goodChaosFun.toFixed(2)}
            </Badge>
            <Badge tone="accent">
              Visual Praise +{cqrSummary.reviewBetas.visualPraise.toFixed(2)}
            </Badge>
          </div>
        </div>
      {/if}

      <div class={styles.splitGrid}>
        {#if benchmarks.length > 0}
          <div class={styles.subTable}>
            <span class="eyebrow">
              Out-of-Sample Market Predictor Progression ({calibrationGames !== null
                ? `${calibrationGames.toLocaleString()} games`
                : 'BGG corpus'})
            </span>
            <TableScroll>
              <DataTable>
                <thead>
                  <tr>
                    <th>Model</th>
                    <th class="num">r</th>
                    <th class="num">R²</th>
                    <th class="num">MAE</th>
                    <th class="num">Pairwise</th>
                  </tr>
                </thead>
                <tbody>
                  {#each benchmarks as row (row.modelId)}
                    <tr class={ACTIVE_PROD_MODEL_IDS.has(row.modelId) ? 'is-selected' : undefined}>
                      <td>{MODEL_SHORT_LABEL[row.modelId] ?? row.modelId}</td>
                      <td class="num mono">{row.pearsonR.toFixed(3)}</td>
                      <td class="num mono">{(row.rSquared * 100).toFixed(1)}%</td>
                      <td class="num mono">{row.mae.toFixed(3)}</td>
                      <td class="num mono">{row.pairwiseAccuracyPct.toFixed(1)}%</td>
                    </tr>
                  {/each}
                </tbody>
              </DataTable>
            </TableScroll>
          </div>
        {/if}

        {#if cohorts.length > 0}
          <div class={styles.subTable}>
            <span class="eyebrow">
              6 Empirical BGG Cohorts · Box-Buyer vs. 4-Player Table Share
            </span>
            <TableScroll>
              <DataTable>
                <thead>
                  <tr>
                    <th>Cohort</th>
                    <th>Role</th>
                    <th class="num">Buyer</th>
                    <th class="num">4P Table</th>
                    <th class="num">Exp. BGG</th>
                  </tr>
                </thead>
                <tbody>
                  {#each cohorts as c (c.cohortId)}
                    <tr>
                      <td>{c.label}</td>
                      <td><Badge>{ROLE_LABELS[c.marketRole] ?? c.marketRole}</Badge></td>
                      <td class="num mono">
                        {c.buyerShare !== null ? `${(c.buyerShare * 100).toFixed(1)}%` : '—'}
                      </td>
                      <td class="num mono">
                        <strong>
                          {c.tableShare !== null ? `${(c.tableShare * 100).toFixed(1)}%` : '—'}
                        </strong>
                      </td>
                      <td class="num mono">
                        {c.expectedBgg !== null ? c.expectedBgg.toFixed(2) : '—'}
                      </td>
                    </tr>
                  {/each}
                </tbody>
              </DataTable>
            </TableScroll>
          </div>
        {/if}
      </div>
    </PlateBody>
  </Plate>

  {#if comparables.length > 0}
    <Plate>
      <PlateHeader number={plateB} title="Market Comparables" />
      <TableScroll>
        <DataTable>
          <thead>
            <tr>
              <th>#</th>
              <th>Game</th>
              <th class="num">Year</th>
              <th class="num">Weight</th>
              <th class="num">Time</th>
              <th class="num">Actual BGG</th>
              <th class="num">OOF CQR Pred</th>
              <th class="num">Voter SD</th>
            </tr>
          </thead>
          <tbody>
            {#each comparables as g, idx (g.name)}
              <tr>
                <td class="mono">{idx + 1}</td>
                <td><strong>{g.name}</strong></td>
                <td class="num mono">{g.year ?? '—'}</td>
                <td class="num mono">{g.weight !== undefined ? g.weight.toFixed(2) : '—'}</td>
                <td class="num mono">{g.minutes !== undefined ? `${g.minutes}m` : '—'}</td>
                <td class="num mono"><strong>{g.actualBgg.toFixed(2)}</strong></td>
                <td class="num mono">{g.outOfFoldPredBgg.toFixed(2)}</td>
                <td class="num mono">
                  {g.voterStddev !== undefined ? g.voterStddev.toFixed(2) : '—'}
                </td>
              </tr>
            {/each}
          </tbody>
        </DataTable>
      </TableScroll>
    </Plate>
  {/if}
{/if}
