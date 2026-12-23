import { createMemo, For, Show } from 'solid-js';
import { PlateHeader } from '~/lib/components/PlateHeader';
import { isRecord, parseRecordArray } from '~/lib/domain/narrow';
import styles from './RulesCalibrationStudies.module.css';

interface BenchmarkRow {
  readonly modelId: string;
  readonly description?: string;
  readonly pearsonR: number;
  readonly rSquared: number;
  readonly mae: number;
  readonly pairwiseAccuracyPct: number;
}

interface CoverageRow {
  readonly sliceId: string;
  readonly conditioningBasis?: string;
  readonly nGames: number;
  readonly target80CoveragePct: number;
  readonly mean80WidthPts: number;
  readonly target90CoveragePct: number;
  readonly mean90WidthPts: number;
}

interface CohortRow {
  readonly cohortId: string;
  readonly label: string;
  readonly marketRole: string;
  readonly userCount?: number;
  readonly populationShare?: number;
}

interface ComparableGameRow {
  readonly name: string;
  readonly year?: number;
  readonly weight?: number;
  readonly minutes?: number;
  readonly actualBgg: number;
  readonly voterStddev?: number;
  readonly outOfFoldPredBgg: number;
}

export interface RulesCalibrationStudiesProps {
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
  readonly studies: {
    readonly corpusSummary: Record<string, unknown> | null;
    readonly groupedCvBenchmarks: readonly Record<string, unknown>[];
    readonly conformalCoverageAudit: readonly Record<string, unknown>[];
    readonly rankStability: Record<string, unknown> | null;
    readonly cohorts: readonly Record<string, unknown>[];
    readonly coalitionWeights: Record<string, unknown> | null;
    readonly bggEmpiricalCorpus: Record<string, unknown> | null;
  };
}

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

function asNum(v: unknown): number | null {
  return typeof v === 'number' && Number.isFinite(v) ? v : null;
}

function asNumRecord(v: unknown): Record<string, number> {
  if (!isRecord(v)) return {};
  const out: Record<string, number> = {};
  for (const [k, val] of Object.entries(v)) {
    if (typeof val === 'number' && Number.isFinite(val)) out[k] = val;
  }
  return out;
}

export function RulesCalibrationStudies(props: RulesCalibrationStudiesProps) {
  const benchmarks = createMemo(() => {
    const all = parseRecordArray<BenchmarkRow>(props.studies.groupedCvBenchmarks);
    const picked = all.filter((r) => FEATURED_MODEL_IDS.has(r.modelId));
    return picked.length >= 2 ? picked : all;
  });

  const allGamesCoverage = createMemo(() => {
    const rows = parseRecordArray<CoverageRow>(props.studies.conformalCoverageAudit);
    return rows.find((r) => r.sliceId === 'All_Calibration_Games') ?? rows[0] ?? null;
  });

  const cohorts = createMemo(() => {
    const raw = parseRecordArray<CohortRow>(props.studies.cohorts);
    const weights = props.studies.coalitionWeights;
    const buyer = asNumRecord(weights?.realizedBoxBuyerWeights);
    const table4p = asNumRecord(weights?.live4PlayerTableSeatWeights);
    const expected = asNumRecord(weights?.cohortExpectedRatings);
    return raw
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

  const comparables = createMemo(() =>
    parseRecordArray<ComparableGameRow>(props.studies.corpusSummary?.standaloneInteractiveTop10),
  );

  const transferGames = () =>
    asNum(props.studies.corpusSummary?.transferCatalogGames) ??
    props.cqrSummary?.transferCatalogSize ??
    null;
  const calibrationGames = () =>
    asNum(props.studies.corpusSummary?.calibrationGamesSelected) ??
    props.cqrSummary?.corpusSize ??
    null;
  const clusteredUsers = () => asNum(props.studies.corpusSummary?.clusteredLongitudinalUsers);
  const rankRho = () => asNum(props.studies.rankStability?.meanWorldToNominalSpearmanRho);

  const plateA = () => `#0${props.plateStartNumber}`;
  const plateB = () => `#0${props.plateStartNumber + 1}`;

  const hasAny = () =>
    Boolean(props.cqrSummary) ||
    benchmarks().length > 0 ||
    cohorts().length > 0 ||
    comparables().length > 0;

  return (
    <Show when={hasAny()}>
      <section class="plate">
        <PlateHeader
          number={plateA()}
          title="Engine, Surrogate & BGG Audience Calibration (CQR v3)"
          caption="Hermetically grouped out-of-fold BGG validation, FWL within-game review effects, and 6-cohort table weights"
        />

        <div class={styles.body}>
          <div class={styles.kpiGrid}>
            <div class={styles.kpi}>
              <span class="eyebrow">BGG Calibration Corpus</span>
              <strong class="mono">
                {calibrationGames() !== null ? calibrationGames()!.toLocaleString() : '—'} games
              </strong>
              <span class={`${styles.kpiSub} mono`}>
                {transferGames() !== null ? `${transferGames()!.toLocaleString()} catalog · ` : ''}
                {clusteredUsers() !== null
                  ? `${clusteredUsers()!.toLocaleString()} users`
                  : props.cqrSummary
                    ? `${props.cqrSummary.reviewsCount.toLocaleString()} reviews`
                    : ''}
              </span>
            </div>

            <div class={styles.kpi}>
              <span class="eyebrow">CQR v3 Out-of-Fold Accuracy</span>
              <strong class="mono">
                {props.cqrSummary ? `r = ${props.cqrSummary.cvPearsonR.toFixed(3)}` : '—'}
              </strong>
              <span class={`${styles.kpiSub} mono`}>
                {props.cqrSummary ? `R² ${(props.cqrSummary.cvRSquared * 100).toFixed(1)}% · ` : ''}
                {rankRho() !== null ? `rank stability ρ = ${rankRho()!.toFixed(3)}` : ''}
              </span>
            </div>

            <div class={styles.kpi}>
              <span class="eyebrow">Conformal Interval Coverage</span>
              <strong class="mono">
                {allGamesCoverage()
                  ? `${allGamesCoverage()!.target80CoveragePct.toFixed(1)}% / ${allGamesCoverage()!.target90CoveragePct.toFixed(1)}%`
                  : props.cqrSummary
                    ? `${props.cqrSummary.oofCoverage80Pct.toFixed(1)}% / ${props.cqrSummary.oofCoverage90Pct.toFixed(1)}%`
                    : '—'}
              </strong>
              <span class={`${styles.kpiSub} mono`}>
                {allGamesCoverage()
                  ? `widths ${allGamesCoverage()!.mean80WidthPts.toFixed(2)} / ${allGamesCoverage()!.mean90WidthPts.toFixed(2)} BGG pts`
                  : 'nominal 80% / 90% CQR intervals'}
              </span>
            </div>

            <div class={styles.kpi}>
              <span class="eyebrow">Active AI &amp; Surrogate Bridge</span>
              <strong class={`mono ${styles.modelText}`}>
                {props.modelName ?? 'AlphaZero SWA FiLM'}
              </strong>
              <span class={`${styles.kpiSub} mono`}>
                CRN Sym 32 · Exp/Club 112/32 · 1D RBF (l=4.5) targets
              </span>
            </div>
          </div>

          <Show when={props.cqrSummary?.reviewBetas}>
            {(b) => (
              <div class={styles.betaStrip}>
                <span class="eyebrow">Within-Game Review Effects (BGG pts)</span>
                <div class={`${styles.betaPills} mono`}>
                  <span class="mark-tag mark-tag-caution">
                    Flat/Toothless {b().flatToothless.toFixed(2)}
                  </span>
                  <span class="mark-tag mark-tag-caution">
                    Chaos/Random {b().chaosRandom.toFixed(2)}
                  </span>
                  <span class="mark-tag mark-tag-caution">
                    Rule Clutter {b().ruleClutter.toFixed(2)}
                  </span>
                  <span class="mark-tag mark-tag-caution">
                    AP/Downtime {b().apDowntime.toFixed(2)}
                  </span>
                  <span class="mark-tag mark-tag-select">
                    Good Chaos +{b().goodChaosFun.toFixed(2)}
                  </span>
                  <span class="mark-tag mark-tag-select">
                    Visual Praise +{b().visualPraise.toFixed(2)}
                  </span>
                </div>
              </div>
            )}
          </Show>

          <div class={styles.splitGrid}>
            <Show when={benchmarks().length > 0}>
              <div class={styles.subTable}>
                <span class="eyebrow">
                  Out-of-Sample Market Predictor Progression (
                  {calibrationGames() !== null
                    ? `${calibrationGames()!.toLocaleString()} games`
                    : 'BGG corpus'}
                  )
                </span>
                <div class={styles.tblScroll}>
                  <table class="ledger">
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
                      <For each={benchmarks()}>
                        {(row) => (
                          <tr
                            class={
                              ACTIVE_PROD_MODEL_IDS.has(row.modelId) ? 'is-selected' : undefined
                            }
                          >
                            <td>{MODEL_SHORT_LABEL[row.modelId] ?? row.modelId}</td>
                            <td class="num mono">{row.pearsonR.toFixed(3)}</td>
                            <td class="num mono">{(row.rSquared * 100).toFixed(1)}%</td>
                            <td class="num mono">{row.mae.toFixed(3)}</td>
                            <td class="num mono">{row.pairwiseAccuracyPct.toFixed(1)}%</td>
                          </tr>
                        )}
                      </For>
                    </tbody>
                  </table>
                </div>
              </div>
            </Show>

            <Show when={cohorts().length > 0}>
              <div class={styles.subTable}>
                <span class="eyebrow">
                  6 Empirical BGG Cohorts · Box-Buyer vs. 4-Player Table Share
                </span>
                <div class={styles.tblScroll}>
                  <table class="ledger">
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
                      <For each={cohorts()}>
                        {(c) => (
                          <tr>
                            <td>{c.label}</td>
                            <td>
                              <span class="mark-tag">
                                {ROLE_LABELS[c.marketRole] ?? c.marketRole}
                              </span>
                            </td>
                            <td class="num mono">
                              {c.buyerShare !== null ? `${(c.buyerShare * 100).toFixed(1)}%` : '—'}
                            </td>
                            <td class="num mono">
                              <strong>
                                {c.tableShare !== null
                                  ? `${(c.tableShare * 100).toFixed(1)}%`
                                  : '—'}
                              </strong>
                            </td>
                            <td class="num mono">
                              {c.expectedBgg !== null ? c.expectedBgg.toFixed(2) : '—'}
                            </td>
                          </tr>
                        )}
                      </For>
                    </tbody>
                  </table>
                </div>
              </div>
            </Show>
          </div>
        </div>
      </section>

      <Show when={comparables().length > 0}>
        <section class="plate">
          <PlateHeader
            number={plateB()}
            title="Interactive-Conflict Market Comparables (Top 10 Benchmarks)"
            caption={`Standalone competitive interactive games from the ${calibrationGames() !== null ? `${calibrationGames()!.toLocaleString()}-game ` : ''}CQR v3 calibration corpus`}
          />
          <div class={styles.tblScrollPad}>
            <table class="ledger">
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
                <For each={comparables()}>
                  {(g, idx) => (
                    <tr>
                      <td class="mono">{idx() + 1}</td>
                      <td>
                        <strong>{g.name}</strong>
                      </td>
                      <td class="num mono">{g.year ?? '—'}</td>
                      <td class="num mono">{g.weight !== undefined ? g.weight.toFixed(2) : '—'}</td>
                      <td class="num mono">{g.minutes !== undefined ? `${g.minutes}m` : '—'}</td>
                      <td class="num mono">
                        <strong>{g.actualBgg.toFixed(2)}</strong>
                      </td>
                      <td class="num mono">{g.outOfFoldPredBgg.toFixed(2)}</td>
                      <td class="num mono">
                        {g.voterStddev !== undefined ? g.voterStddev.toFixed(2) : '—'}
                      </td>
                    </tr>
                  )}
                </For>
              </tbody>
            </table>
          </div>
        </section>
      </Show>
    </Show>
  );
}
