<script lang="ts">
  import { aiMetricValue, formatSigned, jointScoreValue } from '~/lib/domain/landscape';
  import type { JointRecord } from '~/lib/domain/schemas';
  import styles from './ConfigDossier.module.css';
  import { dossierDeltaClass } from './dossierHelpers';

  interface Props {
    readonly record: JointRecord;
    readonly baseline?: JointRecord | null;
    readonly isBaseline: boolean;
  }

  let { record, baseline, isBaseline }: Props = $props();

  function cqrScalePct(val: number): string {
    return `${Math.max(0, Math.min(100, ((val - 5.5) / 3.0) * 100)).toFixed(2)}%`;
  }

  function cqrWidthPct(lo: number, hi: number): string {
    return `${Math.max(1, ((hi - lo) / 3.0) * 100).toFixed(2)}%`;
  }

  const showBaselineDelta = $derived(Boolean(baseline && !isBaseline));
</script>

<div class={styles.dosCol}>
  <section class={styles.dosSection}>
    <div class={styles.metricTable}>
      <div class={styles.mtRow}>
        <span title="Sample-size-adjusted AI balance across all four box player counts (2P–5P)">
          AI Score (2P–5P){' '}
          <em class={styles.mtSub}>
            {record.ai.ci90Lo !== undefined && record.ai.ci90Hi !== undefined
              ? `90% range ${record.ai.ci90Lo.toFixed(1)}–${record.ai.ci90Hi.toFixed(1)}`
              : `unadj ${record.ai.raw.toFixed(1)}`}
          </em>
        </span>
        <span class="num mono">
          <strong>{aiMetricValue(record).toFixed(2)}</strong>
          {#if showBaselineDelta && baseline}
            {' '}
            <span class={dossierDeltaClass(aiMetricValue(record) - aiMetricValue(baseline))}>
              {formatSigned(aiMetricValue(record) - aiMetricValue(baseline), 2)}
            </span>
          {/if}
        </span>
      </div>
      <div class={styles.mtRow}>
        <span title="Single headline score blending 2P–5P AI balance and expected player rating">
          Combined Score <em class={styles.mtSub}>2P–5P joint</em>
        </span>
        <span class="num mono">
          <strong>{jointScoreValue(record).toFixed(2)}</strong>
          {#if showBaselineDelta && baseline}
            {' '}
            <span class={dossierDeltaClass(jointScoreValue(record) - jointScoreValue(baseline))}>
              {formatSigned(jointScoreValue(record) - jointScoreValue(baseline), 2)}
            </span>
          {/if}
        </span>
      </div>
      <div class={styles.mtRow}>
        <span
          title="De-confounded mature standalone BGG forecast (CQR sign-constrained Ridge + monotone residual GBDT + within-game review model)"
        >
          BGG Rating{' '}
          <em class={styles.mtSub}>
            {record.audience.cqr80
              ? `80% [${record.audience.cqr80[0].toFixed(2)}, ${record.audience.cqr80[1].toFixed(2)}]`
              : 'CQR'}
          </em>
        </span>
        <span class="num mono">
          <strong>{(record.audience.cqrBgg ?? record.audience.coalition).toFixed(3)}</strong>
          {#if showBaselineDelta && baseline}
            {' '}
            <span
              class={dossierDeltaClass(
                (record.audience.cqrBgg ?? record.audience.coalition) -
                  (baseline.audience.cqrBgg ?? baseline.audience.coalition),
              )}
            >
              {formatSigned(
                (record.audience.cqrBgg ?? record.audience.coalition) -
                  (baseline.audience.cqrBgg ?? baseline.audience.coalition),
                3,
              )}
            </span>
          {/if}
        </span>
      </div>
      <div class={styles.mtRow}>
        <span title="Share of turns with a setback and modeled emotional sting">
          Turn Setbacks{' '}
          <em class={styles.mtSub}>sting {record.audience.lossAversion.toFixed(3)}</em>
        </span>
        <span class="num mono">
          {record.ai.lossPct.toFixed(1)}%
          {#if showBaselineDelta && baseline}
            {' '}
            <span class={dossierDeltaClass(record.ai.lossPct - baseline.ai.lossPct, true)}>
              {formatSigned(record.ai.lossPct - baseline.ai.lossPct, 1)}
            </span>
          {/if}
        </span>
      </div>
      <div class={styles.mtRow}>
        <span>
          Teach &amp; Play Time{' '}
          <em class={styles.mtSub}>complexity {record.audience.weight.toFixed(2)}</em>
        </span>
        <span class="num mono">
          {record.audience.teachMin.toFixed(1)}m · {record.audience.playTimeMin}m
        </span>
      </div>
      <div class={styles.mtRow}>
        <span title="Average turns, 95th-percentile long game, and tiebreak rate">
          Turns / 95th / Tiebreak
        </span>
        <span class="num mono">
          {record.ai.turns.toFixed(1)} / {record.ai.p95.toFixed(0)} / {record.ai.sdPct.toFixed(1)}%
        </span>
      </div>
      <div class={styles.mtRow}>
        <span title="Exploit watch: dead-end wall dodges and live void-loop cycling per game">
          Dead-End Dodges / Void Loops
        </span>
        <span class="num mono">{record.ai.ded.toFixed(2)} / {record.ai.vl.toFixed(2)}</span>
      </div>
    </div>

    <div class={styles.pillarsBar}>
      <div class={styles.pillar}>
        <span class="eyebrow">Skill</span>
        <span class="mono">{record.ai.skill.toFixed(1)}</span>
      </div>
      <div class={styles.pillar}>
        <span class="eyebrow">Pacing</span>
        <span class="mono">{record.ai.pacing.toFixed(1)}</span>
      </div>
      <div class={styles.pillar}>
        <span class="eyebrow">Drama</span>
        <span class="mono">{record.ai.arc.toFixed(1)}</span>
      </div>
      <div class={styles.pillar}>
        <span class="eyebrow">Fairness</span>
        <span class="mono">{record.ai.fairness.toFixed(1)}</span>
      </div>
    </div>
  </section>

  {#if record.bayes}
    <section class={styles.dosSection}>
      <div class={styles.secHead}>
        <span class="eyebrow">Confidence &amp; Next Sample</span>
        <span class={['mono', styles.secSub]}>
          {record.bayes.minCellN}–{record.bayes.maxCellN} games{record.bayes.nextTargetP
            ? ` · next ${record.bayes.nextTargetP}P`
            : ''}
        </span>
      </div>
      <div class={styles.metricTable}>
        <div class={styles.mtRow}>
          <span>
            Combined Estimate{' '}
            <em class={styles.mtSub}>
              90% range [{record.bayes.joint5Ci90[0].toFixed(2)},{' '}
              {record.bayes.joint5Ci90[1].toFixed(2)}]
            </em>
          </span>
          <span class="num mono">
            <strong>{record.bayes.joint5Mean.toFixed(2)}</strong> ±{record.bayes.joint5Sd.toFixed(
              2,
            )}
          </span>
        </div>
        <div class={styles.mtRow}>
          <span>Surrogate BGG Range <em class={styles.mtSub}>simulation noise only</em></span>
          <span class="num mono">
            [{record.bayes.bggCi90[0].toFixed(3)}, {record.bayes.bggCi90[1].toFixed(3)}]
          </span>
        </div>
        {#if
          record.audience.cqrBgg !== undefined &&
          record.audience.cqr80 !== undefined &&
          record.audience.cqr90 !== undefined
        }
          <div
            class={styles.cqrBandCard}
            title={`Out-of-Fold CQR + Bridge Uncertainty: 80% [${record.audience.cqr80[0].toFixed(2)}, ${record.audience.cqr80[1].toFixed(2)}] · 90% [${record.audience.cqr90[0].toFixed(2)}, ${record.audience.cqr90[1].toFixed(2)}]`}
          >
            <div class={styles.cqrBandLabels}>
              <span class="eyebrow">CQR Epistemic Band (5.5–8.5)</span>
              <span class="mono">
                80% [{record.audience.cqr80[0].toFixed(2)}, {record.audience.cqr80[1].toFixed(2)}]
              </span>
            </div>
            <div class={styles.cqrTrack}>
              <i
                class={styles.cqrRef750}
                style:left={cqrScalePct(7.5)}
                title="7.50 breakout threshold"
              ></i>
              <i
                class={styles.cqrSpan90}
                style:left={cqrScalePct(record.audience.cqr90[0])}
                style:width={cqrWidthPct(record.audience.cqr90[0], record.audience.cqr90[1])}
              ></i>
              <i
                class={styles.cqrSpan80}
                style:left={cqrScalePct(record.audience.cqr80[0])}
                style:width={cqrWidthPct(record.audience.cqr80[0], record.audience.cqr80[1])}
              ></i>
              <i class={styles.cqrMeanTick} style:left={cqrScalePct(record.audience.cqrBgg)}></i>
            </div>
          </div>
        {/if}
        <div class={styles.mtRow}>
          <span>Top Trade-Off · Top-4 · Pass</span>
          <span class="num mono">
            <strong>{(record.bayes.pPareto * 100).toFixed(0)}%</strong> ·{' '}
            <strong>{(record.bayes.pTopK * 100).toFixed(0)}%</strong> ·{' '}
            {(record.bayes.pGatePass * 100).toFixed(0)}%
          </span>
        </div>
      </div>
    </section>
  {/if}
</div>
