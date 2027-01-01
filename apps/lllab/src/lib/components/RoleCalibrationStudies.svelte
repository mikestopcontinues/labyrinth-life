<script lang="ts">
  import type { RoleStudies } from '~/lib/domain/apiSchemas';
  import { Badge, DataTable, Plate, PlateHeader, TableScroll } from '~/ui/svelte';
  import styles from './RoleCalibrationStudies.module.css';

  interface Props {
    readonly roleStudies: RoleStudies;
  }

  let { roleStudies }: Props = $props();

  function asNum(v: number | null | undefined): number | null {
    return typeof v === 'number' && Number.isFinite(v) ? v : null;
  }

  const logoRows = $derived.by(() => {
    const cmp = roleStudies.externalBacktest?.logoAblationComparison;
    if (!cmp) return [];
    const defs = [
      ['E0_mechanicsOnly_WeightAndPlaytime', 'E0 · Mechanics Only (Weight + Time)'],
      ['E1_mechanicsPlusRawPointwiseWit', 'E1 · Mechanics + Raw Pointwise Wit'],
      ['E2_mechanicsPlusFullCalibratedDeckObjective', 'E2 · Mechanics + Calibrated Deck Objective'],
    ] as const;
    return defs
      .map(([key, label]) => {
        const rec = cmp[key];
        if (!rec) return null;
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

  const partialCorrs = $derived.by(() => {
    const partial =
      roleStudies.externalBacktest?.externalConstructValidityTests
        ?.partialCorrelationWithMechanicsResidualizedBggRating ?? null;
    return {
      rawWit: asNum(partial?.rawPointwiseWitOnly_r),
      fullObj: asNum(partial?.fullCalibratedDeckObjective_r),
    };
  });

  const samplePublishedGames = $derived.by(() => {
    const all = roleStudies.externalBacktest?.perGameLogoResults ?? [];
    const sorted = all.toSorted((a, b) => b.actualBayesBgg10 - a.actualBayesBgg10);
    if (sorted.length <= 8) return sorted;
    return [...sorted.slice(0, 4), ...sorted.slice(-4)];
  });

  const fatigueRows = $derived(roleStudies.longitudinalFatigue?.rankedRegimesByGame5Bgg10 ?? []);

  const criticLiftRows = $derived.by(() => {
    const raw = roleStudies.cardRanking?.perCriticPointwiseVsTournamentPairwisePct;
    if (!raw?.pointwise1To10 || !raw.plackettLuceTournament) return [];
    const pw = raw.pointwise1To10;
    const pl = raw.plackettLuceTournament;
    return (['astra', 'fable', 'carbon', 'grok'] as const).map((critic) => {
      const a = asNum(pw[critic]);
      const b = asNum(pl[critic]);
      return {
        critic: critic === 'carbon' ? 'Helium' : critic[0]!.toUpperCase() + critic.slice(1),
        pointwise: a,
        tournament: b,
        delta: a !== null && b !== null ? b - a : null,
      };
    });
  });

  const locoRows = $derived.by(() => {
    const ladder = roleStudies.cardRanking?.ablationLadderLoco;
    if (!ladder) return [];
    const defs = [
      ['B0_equalPointwiseBaseline', 'B0 · Equal Pointwise'],
      ['A2_locoPointwisePlusSyntacticCompression', 'A2 · Pointwise + Syntactic'],
      ['A3_zeroTrainingPurePlackettLuceTournament', 'A3 · Plackett-Luce Tournament'],
    ] as const;
    return defs
      .map(([key, label]) => {
        const rec = ladder[key];
        if (!rec) return null;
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

  const sycophancy = $derived(roleStudies.categoryCalibration?.backtestAndSycophancyAudit ?? null);
  const reliability = $derived(roleStudies.categoryCalibration?.reliability ?? null);
  const doseRows = $derived(roleStudies.categoryCalibration?.slyMischievousCrnDoseResponse ?? []);
  const hasAny = $derived(
    logoRows.length > 0 ||
      fatigueRows.length > 0 ||
      criticLiftRows.length > 0 ||
      doseRows.length > 0,
  );
  const totalAnchored = $derived(
    asNum(
      roleStudies.externalBacktest?.corpusSummary?.totalRealBggUserRatingsAnchored,
    )?.toLocaleString() ?? '549k',
  );
</script>

{#if hasAny}
  <Plate>
    <PlateHeader title="Role Calibration Studies" />

    <div class={styles.studyGrid}>
      {#if logoRows.length > 0}
        <article class={styles.studyCard}>
          <div class={styles.studyHead}>
            <span class="eyebrow">External 20-Game Published BGG Backtest</span>
            <span class={['mono', styles.studyMeta]}>
              400 blind verbatim cards · {totalAnchored} BGG ratings
            </span>
          </div>

          <TableScroll>
            <DataTable>
              <thead>
                <tr>
                  <th>LOGO Model</th>
                  <th class="num">ρ</th>
                  <th class="num">RMSE</th>
                  <th class="num">90% Cov</th>
                </tr>
              </thead>
              <tbody>
                {#each logoRows as row (row.key)}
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
                {/each}
              </tbody>
            </DataTable>
          </TableScroll>

          {#if partialCorrs.fullObj !== null}
            <p class={[styles.studyNote, 'mono']}>
              Partial correlation with mechanics-residualized BGG: Calibrated Objective
              <strong class="delta-pos">+{partialCorrs.fullObj.toFixed(3)}</strong> vs. raw
              pointwise wit
              <strong class="delta-neg">
                {partialCorrs.rawWit !== null ? partialCorrs.rawWit.toFixed(3) : '—'}
              </strong>.
            </p>
          {/if}

          {#if samplePublishedGames.length > 0}
            <div class={styles.miniChips}>
              {#each samplePublishedGames as g (g.name)}
                <Badge>
                  {g.name}: {g.actualBayesBgg10.toFixed(2)} (pred {g.fullObjLogoPred.toFixed(2)})
                </Badge>
              {/each}
            </div>
          {/if}
        </article>
      {/if}

      {#if fatigueRows.length > 0}
        <article class={styles.studyCard}>
          <div class={styles.studyHead}>
            <span class="eyebrow">5-Game Longitudinal Replay-Fatigue Study</span>
            <span class={['mono', styles.studyMeta]}>
              80 unique / 32 recurring cards · CRN paired
            </span>
          </div>

          <TableScroll>
            <DataTable>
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
                {#each fatigueRows as row (row.regimeId)}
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
                      class={[
                        'num',
                        'mono',
                        row.fatigueSlopeGame5MinusGame1 < -0.5 ? 'delta-neg' : 'delta-pos',
                      ]}
                    >
                      {row.fatigueSlopeGame5MinusGame1 >= 0
                        ? '+'
                        : ''}{row.fatigueSlopeGame5MinusGame1.toFixed(2)}
                    </td>
                    <td class="num mono">{(row.tableGame5BounceProb * 100).toFixed(1)}%</td>
                    <td class="num mono">{(row.tableGame5EvergreenProb * 100).toFixed(1)}%</td>
                  </tr>
                {/each}
              </tbody>
            </DataTable>
          </TableScroll>
        </article>
      {/if}

      {#if criticLiftRows.length > 0 || locoRows.length > 0}
        <article class={styles.studyCard}>
          <div class={styles.studyHead}>
            <span class="eyebrow">Plackett-Luce Tournament &amp; LOCO Card-Ranker</span>
            <span class={['mono', styles.studyMeta]}>
              Leave-One-Card-Out · random Top-3 = 13.5%
            </span>
          </div>

          {#if criticLiftRows.length > 0}
            <TableScroll>
              <DataTable>
                <thead>
                  <tr>
                    <th>Critic</th>
                    <th class="num">1–10 Pointwise</th>
                    <th class="num">Plackett-Luce</th>
                    <th class="num">Lift</th>
                  </tr>
                </thead>
                <tbody>
                  {#each criticLiftRows as c (c.critic)}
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
                  {/each}
                </tbody>
              </DataTable>
            </TableScroll>
          {/if}

          {#if locoRows.length > 0}
            <TableScroll>
              <DataTable>
                <thead>
                  <tr>
                    <th>LOCO Ranker</th>
                    <th class="num">Pairwise</th>
                    <th class="num">Top-1</th>
                    <th class="num">Top-3</th>
                  </tr>
                </thead>
                <tbody>
                  {#each locoRows as row (row.key)}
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
                  {/each}
                </tbody>
              </DataTable>
            </TableScroll>
          {/if}
        </article>
      {/if}

      {#if sycophancy || doseRows.length > 0}
        <article class={styles.studyCard}>
          <div class={styles.studyHead}>
            <span class="eyebrow">7-Tone CRN Table-Spread Conjoint</span>
            {#if reliability}
              <span class={['mono', styles.studyMeta]}>
                {asNum(reliability.totalUniqueRolesClassified)?.toLocaleString() ?? '1,247'} roles ·
                Fleiss' κ = {asNum(reliability.fleissKappa)?.toFixed(3) ?? '—'} ({asNum(
                  reliability.pairwiseAgreementPct,
                )?.toFixed(1) ?? '—'}% agree)
              </span>
            {/if}
          </div>

          {#if sycophancy}
            <div class={styles.controlStrip}>
              <Badge tone="accent">
                Positive Control {asNum(sycophancy.positiveControlTableBgg10)?.toFixed(2) ?? '—'}
              </Badge>
              <Badge tone="caution">
                Weak Placeholders
                {asNum(sycophancy.negWeakPlaceholdersTableBgg10)?.toFixed(2) ?? '—'}
              </Badge>
              <Badge tone="caution">
                Low-Agency Oddities
                {asNum(sycophancy.negLowAgencyOddityFloodTableBgg10)?.toFixed(2) ?? '—'}
              </Badge>
              <Badge tone="caution">
                CAH Shock {asNum(sycophancy.negCahShockMonocultureTableBgg10)?.toFixed(2) ?? '—'}
              </Badge>
            </div>
          {/if}

          {#if doseRows.length > 0}
            <TableScroll>
              <DataTable>
                <thead>
                  <tr>
                    <th>Sly &amp; Mischievous CRN Dose</th>
                    <th class="num">Table BGG</th>
                    <th class="num">Bounce</th>
                  </tr>
                </thead>
                <tbody>
                  {#each doseRows as row (row.spreadId)}
                    <tr class={row.spreadId === 'S30_sly12' ? 'is-selected' : undefined}>
                      <td>{row.designNote}</td>
                      <td class="num mono"><strong>{row.tableWeightedBgg10.toFixed(2)}</strong></td>
                      <td class="num mono">{(row.tableBounceProb * 100).toFixed(1)}%</td>
                    </tr>
                  {/each}
                </tbody>
              </DataTable>
            </TableScroll>
          {/if}
        </article>
      {/if}
    </div>
  </Plate>
{/if}
