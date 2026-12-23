import { createMemo, For, Show } from 'solid-js';
import { PlateHeader } from '~/lib/components/PlateHeader';
import { isRecord, parseRecordArray } from '~/lib/domain/narrow';
import styles from './RoleCalibrationStudies.module.css';

interface FatigueRegimeRow {
  readonly regimeId: string;
  readonly label: string;
  readonly tableWeightedGame1Bgg10: number;
  readonly tableWeightedGame5Bgg10: number;
  readonly fatigueSlopeGame5MinusGame1: number;
  readonly tableGame5BounceProb: number;
  readonly tableGame5EvergreenProb: number;
}

interface PublishedGameRow {
  readonly name: string;
  readonly actualBayesBgg10: number;
  readonly fullObjLogoPred: number;
  readonly deckObjective100: number;
}

interface DoseResponseRow {
  readonly spreadId: string;
  readonly designNote: string;
  readonly tableWeightedBgg10: number;
  readonly tableBounceProb: number;
}

export interface RoleCalibrationStudiesProps {
  readonly roleStudies: {
    readonly externalBacktest: {
      readonly corpusSummary: Record<string, unknown> | null;
      readonly logoAblationComparison: Record<string, unknown> | null;
      readonly externalConstructValidityTests: Record<string, unknown> | null;
      readonly perGameLogoResults: readonly Record<string, unknown>[];
    } | null;
    readonly longitudinalFatigue: {
      readonly campaignDesign: Record<string, unknown> | null;
      readonly rankedRegimesByGame5Bgg10: readonly Record<string, unknown>[];
    } | null;
    readonly cardRanking: {
      readonly splitHygieneAudit: Record<string, unknown> | null;
      readonly ablationLadderLoco: Record<string, unknown> | null;
      readonly perCriticPointwiseVsTournamentPairwisePct: Record<string, unknown> | null;
    } | null;
    readonly categoryCalibration: {
      readonly backtestAndSycophancyAudit: Record<string, unknown> | null;
      readonly reliability: Record<string, unknown> | undefined;
      readonly slyMischievousCrnDoseResponse: readonly Record<string, unknown>[];
    } | null;
  };
}

function asNum(v: unknown): number | null {
  return typeof v === 'number' && Number.isFinite(v) ? v : null;
}

export function RoleCalibrationStudies(props: RoleCalibrationStudiesProps) {
  const logoRows = createMemo(() => {
    const cmp = props.roleStudies.externalBacktest?.logoAblationComparison;
    if (!cmp) return [];
    const defs = [
      ['E0_mechanicsOnly_WeightAndPlaytime', 'E0 · Mechanics Only (Weight + Time)'],
      ['E1_mechanicsPlusRawPointwiseWit', 'E1 · Mechanics + Raw Pointwise Wit'],
      ['E2_mechanicsPlusFullCalibratedDeckObjective', 'E2 · Mechanics + Calibrated Deck Objective'],
    ] as const;
    return defs
      .map(([key, label]) => {
        const rec = cmp[key];
        if (!isRecord(rec)) return null;
        return {
          key,
          label,
          rho: asNum(rec.logoSpearmanRho),
          r: asNum(rec.logoPearsonR),
          rmse: asNum(rec.logoRmseBggPts),
          cov90: asNum(rec.jackknifePlus90CoveragePct),
        };
      })
      .filter((x): x is NonNullable<typeof x> => x !== null);
  });

  const partialCorrs = createMemo(() => {
    const tests = props.roleStudies.externalBacktest?.externalConstructValidityTests;
    const partial =
      tests && isRecord(tests.partialCorrelationWithMechanicsResidualizedBggRating)
        ? tests.partialCorrelationWithMechanicsResidualizedBggRating
        : null;
    return {
      rawWit: asNum(partial?.rawPointwiseWitOnly_r),
      fullObj: asNum(partial?.fullCalibratedDeckObjective_r),
    };
  });

  const samplePublishedGames = createMemo(() => {
    const all = parseRecordArray<PublishedGameRow>(
      props.roleStudies.externalBacktest?.perGameLogoResults,
    );
    const sorted = all.toSorted((a, b) => b.actualBayesBgg10 - a.actualBayesBgg10);
    if (sorted.length <= 8) return sorted;
    return [...sorted.slice(0, 4), ...sorted.slice(-4)];
  });

  const fatigueRows = createMemo(() =>
    parseRecordArray<FatigueRegimeRow>(
      props.roleStudies.longitudinalFatigue?.rankedRegimesByGame5Bgg10,
    ),
  );

  const criticLiftRows = createMemo(() => {
    const raw = props.roleStudies.cardRanking?.perCriticPointwiseVsTournamentPairwisePct;
    if (!raw || !isRecord(raw.pointwise1To10) || !isRecord(raw.plackettLuceTournament)) return [];
    const pw = raw.pointwise1To10;
    const pl = raw.plackettLuceTournament;
    return (['astra', 'fable', 'carbon', 'grok'] as const).map((critic) => {
      const a = asNum(pw[critic]);
      const b = asNum(pl[critic]);
      return {
        critic: critic[0]!.toUpperCase() + critic.slice(1),
        pointwise: a,
        tournament: b,
        delta: a !== null && b !== null ? b - a : null,
      };
    });
  });

  const locoRows = createMemo(() => {
    const ladder = props.roleStudies.cardRanking?.ablationLadderLoco;
    if (!ladder) return [];
    const defs = [
      ['B0_equalPointwiseBaseline', 'B0 · Equal Pointwise'],
      ['A2_locoPointwisePlusSyntacticCompression', 'A2 · Pointwise + Syntactic'],
      ['A3_zeroTrainingPurePlackettLuceTournament', 'A3 · Plackett-Luce Tournament'],
    ] as const;
    return defs
      .map(([key, label]) => {
        const rec = ladder[key];
        if (!isRecord(rec)) return null;
        return {
          key,
          label,
          pairwise: asNum(rec.pairwiseConcordancePct),
          top1: asNum(rec.top1HitPct),
          top3: asNum(rec.top3HitPct),
        };
      })
      .filter((x): x is NonNullable<typeof x> => x !== null);
  });

  const sycophancy = () =>
    props.roleStudies.categoryCalibration?.backtestAndSycophancyAudit ?? null;
  const reliability = () => props.roleStudies.categoryCalibration?.reliability ?? null;
  const doseRows = createMemo(() =>
    parseRecordArray<DoseResponseRow>(
      props.roleStudies.categoryCalibration?.slyMischievousCrnDoseResponse,
    ),
  );

  const hasAny = () =>
    logoRows().length > 0 ||
    fatigueRows().length > 0 ||
    criticLiftRows().length > 0 ||
    doseRows().length > 0;

  return (
    <Show when={hasAny()}>
      <section class="plate">
        <PlateHeader
          title="Role Calibration, External Deck Backtest & 5-Game Replay Studies"
          caption="Empirical validation across 20 published BGG card games, 5-game replay campaigns, Plackett-Luce tournaments, and 7-tone CRN spreads"
        />

        <div class={styles.studyGrid}>
          {/* 1. External 20-Game Published BGG Backtest */}
          <Show when={logoRows().length > 0}>
            <article class={styles.studyCard}>
              <div class={styles.studyHead}>
                <span class="eyebrow">External 20-Game Published BGG Backtest</span>
                <span class={`mono ${styles.studyMeta}`}>
                  400 blind verbatim cards ·{' '}
                  {asNum(
                    props.roleStudies.externalBacktest?.corpusSummary
                      ?.totalRealBggUserRatingsAnchored,
                  )?.toLocaleString() ?? '549k'}{' '}
                  BGG ratings
                </span>
              </div>

              <div class={styles.tblScroll}>
                <table class="ledger">
                  <thead>
                    <tr>
                      <th>LOGO Model</th>
                      <th class="num">ρ</th>
                      <th class="num">RMSE</th>
                      <th class="num">90% Cov</th>
                    </tr>
                  </thead>
                  <tbody>
                    <For each={logoRows()}>
                      {(row) => (
                        <tr
                          class={
                            row.key === 'E2_mechanicsPlusFullCalibratedDeckObjective'
                              ? 'is-selected'
                              : undefined
                          }
                        >
                          <td>{row.label}</td>
                          <td class="num mono">{row.rho !== null ? row.rho.toFixed(3) : '—'}</td>
                          <td class="num mono">{row.rmse !== null ? row.rmse.toFixed(3) : '—'}</td>
                          <td class="num mono">
                            {row.cov90 !== null ? `${row.cov90.toFixed(0)}%` : '—'}
                          </td>
                        </tr>
                      )}
                    </For>
                  </tbody>
                </table>
              </div>

              <Show when={partialCorrs().fullObj !== null}>
                <p class={`${styles.studyNote} mono`}>
                  Partial correlation with mechanics-residualized BGG: Calibrated Objective{' '}
                  <strong class="delta-pos">+{partialCorrs().fullObj!.toFixed(3)}</strong> vs. raw
                  pointwise wit{' '}
                  <strong class="delta-neg">
                    {partialCorrs().rawWit !== null ? partialCorrs().rawWit!.toFixed(3) : '—'}
                  </strong>
                  .
                </p>
              </Show>

              <Show when={samplePublishedGames().length > 0}>
                <div class={styles.miniChips}>
                  <For each={samplePublishedGames()}>
                    {(g) => (
                      <span class="mark-tag mono">
                        {g.name}: {g.actualBayesBgg10.toFixed(2)} (pred{' '}
                        {g.fullObjLogoPred.toFixed(2)})
                      </span>
                    )}
                  </For>
                </div>
              </Show>
            </article>
          </Show>

          {/* 2. 5-Game Longitudinal Replay-Fatigue */}
          <Show when={fatigueRows().length > 0}>
            <article class={styles.studyCard}>
              <div class={styles.studyHead}>
                <span class="eyebrow">5-Game Longitudinal Replay-Fatigue Study</span>
                <span class={`mono ${styles.studyMeta}`}>
                  80 unique / 32 recurring cards · CRN paired
                </span>
              </div>

              <div class={styles.tblScroll}>
                <table class="ledger">
                  <thead>
                    <tr>
                      <th>Deck Regime</th>
                      <th class="num">G1</th>
                      <th class="num">G5</th>
                      <th class="num">Δ</th>
                      <th class="num">Bounce</th>
                      <th class="num">Evergreen</th>
                    </tr>
                  </thead>
                  <tbody>
                    <For each={fatigueRows()}>
                      {(row) => (
                        <tr
                          class={
                            row.regimeId === 'D3_PlackettSyntacticOptimal120' ||
                            row.regimeId === 'D2_WorkingBaseline120'
                              ? 'is-selected'
                              : undefined
                          }
                        >
                          <td>{row.label}</td>
                          <td class="num mono">{row.tableWeightedGame1Bgg10.toFixed(2)}</td>
                          <td class="num mono">
                            <strong>{row.tableWeightedGame5Bgg10.toFixed(2)}</strong>
                          </td>
                          <td
                            class={`num mono ${row.fatigueSlopeGame5MinusGame1 < -0.5 ? 'delta-neg' : 'delta-pos'}`}
                          >
                            {row.fatigueSlopeGame5MinusGame1 >= 0 ? '+' : ''}
                            {row.fatigueSlopeGame5MinusGame1.toFixed(2)}
                          </td>
                          <td class="num mono">{(row.tableGame5BounceProb * 100).toFixed(1)}%</td>
                          <td class="num mono">
                            {(row.tableGame5EvergreenProb * 100).toFixed(1)}%
                          </td>
                        </tr>
                      )}
                    </For>
                  </tbody>
                </table>
              </div>
            </article>
          </Show>

          {/* 3. Plackett-Luce Tournament & LOCO Calibration */}
          <Show when={criticLiftRows().length > 0 || locoRows().length > 0}>
            <article class={styles.studyCard}>
              <div class={styles.studyHead}>
                <span class="eyebrow">Plackett-Luce Tournament &amp; LOCO Card-Ranker</span>
                <span class={`mono ${styles.studyMeta}`}>
                  Leave-One-Card-Out · random Top-3 = 13.5%
                </span>
              </div>

              <Show when={criticLiftRows().length > 0}>
                <div class={styles.tblScroll}>
                  <table class="ledger">
                    <thead>
                      <tr>
                        <th>Critic</th>
                        <th class="num">1–10 Pointwise</th>
                        <th class="num">Plackett-Luce</th>
                        <th class="num">Lift</th>
                      </tr>
                    </thead>
                    <tbody>
                      <For each={criticLiftRows()}>
                        {(c) => (
                          <tr>
                            <td>{c.critic}</td>
                            <td class="num mono">
                              {c.pointwise !== null ? `${c.pointwise.toFixed(1)}%` : '—'}
                            </td>
                            <td class="num mono">
                              <strong>
                                {c.tournament !== null ? `${c.tournament.toFixed(1)}%` : '—'}
                              </strong>
                            </td>
                            <td class="num mono delta-pos">
                              {c.delta !== null ? `+${c.delta.toFixed(1)}pp` : '—'}
                            </td>
                          </tr>
                        )}
                      </For>
                    </tbody>
                  </table>
                </div>
              </Show>

              <Show when={locoRows().length > 0}>
                <div class={styles.tblScroll}>
                  <table class="ledger">
                    <thead>
                      <tr>
                        <th>LOCO Ranker</th>
                        <th class="num">Pairwise</th>
                        <th class="num">Top-1</th>
                        <th class="num">Top-3</th>
                      </tr>
                    </thead>
                    <tbody>
                      <For each={locoRows()}>
                        {(row) => (
                          <tr
                            class={
                              row.key === 'A3_zeroTrainingPurePlackettLuceTournament'
                                ? 'is-selected'
                                : undefined
                            }
                          >
                            <td>{row.label}</td>
                            <td class="num mono">
                              {row.pairwise !== null ? `${row.pairwise.toFixed(1)}%` : '—'}
                            </td>
                            <td class="num mono">
                              {row.top1 !== null ? `${row.top1.toFixed(1)}%` : '—'}
                            </td>
                            <td class="num mono">
                              <strong>{row.top3 !== null ? `${row.top3.toFixed(1)}%` : '—'}</strong>
                            </td>
                          </tr>
                        )}
                      </For>
                    </tbody>
                  </table>
                </div>
              </Show>
            </article>
          </Show>

          {/* 4. 7-Tone CRN Conjoint & Sycophancy Controls */}
          <Show when={sycophancy() || doseRows().length > 0}>
            <article class={styles.studyCard}>
              <div class={styles.studyHead}>
                <span class="eyebrow">7-Tone CRN Table-Spread Conjoint</span>
                <Show when={reliability()}>
                  {(rel) => (
                    <span class={`mono ${styles.studyMeta}`}>
                      {asNum(rel().totalUniqueRolesClassified)?.toLocaleString() ?? '1,247'} roles ·
                      Fleiss&apos; κ = {asNum(rel().fleissKappa)?.toFixed(3) ?? '—'} (
                      {asNum(rel().pairwiseAgreementPct)?.toFixed(1) ?? '—'}% agree)
                    </span>
                  )}
                </Show>
              </div>

              <Show when={sycophancy()}>
                {(syc) => (
                  <div class={styles.controlStrip}>
                    <span class="mark-tag mark-tag-select mono">
                      Positive Control {asNum(syc().positiveControlTableBgg10)?.toFixed(2) ?? '—'}
                    </span>
                    <span class="mark-tag mark-tag-caution mono">
                      Weak Placeholders{' '}
                      {asNum(syc().negWeakPlaceholdersTableBgg10)?.toFixed(2) ?? '—'}
                    </span>
                    <span class="mark-tag mark-tag-caution mono">
                      Low-Agency Oddities{' '}
                      {asNum(syc().negLowAgencyOddityFloodTableBgg10)?.toFixed(2) ?? '—'}
                    </span>
                    <span class="mark-tag mark-tag-caution mono">
                      CAH Shock {asNum(syc().negCahShockMonocultureTableBgg10)?.toFixed(2) ?? '—'}
                    </span>
                  </div>
                )}
              </Show>

              <Show when={doseRows().length > 0}>
                <div class={styles.tblScroll}>
                  <table class="ledger">
                    <thead>
                      <tr>
                        <th>Sly &amp; Mischievous CRN Dose</th>
                        <th class="num">Table BGG</th>
                        <th class="num">Bounce</th>
                      </tr>
                    </thead>
                    <tbody>
                      <For each={doseRows()}>
                        {(row) => (
                          <tr class={row.spreadId === 'S30_sly12' ? 'is-selected' : undefined}>
                            <td>{row.designNote}</td>
                            <td class="num mono">
                              <strong>{row.tableWeightedBgg10.toFixed(2)}</strong>
                            </td>
                            <td class="num mono">{(row.tableBounceProb * 100).toFixed(1)}%</td>
                          </tr>
                        )}
                      </For>
                    </tbody>
                  </table>
                </div>
              </Show>
            </article>
          </Show>
        </div>
      </section>
    </Show>
  );
}
