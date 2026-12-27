import { Show } from 'solid-js';
import { aiMetricValue, formatSigned, jointScoreValue } from '~/lib/domain/landscape';
import type { JointRecord } from '~/lib/domain/schemas';
import styles from './ConfigDossier.module.css';

export function dossierDeltaClass(val: number | null, lowerGood = false): string {
  if (val === null || Math.abs(val) < 0.005) return 'delta-flat';
  const good = lowerGood ? val < 0 : val > 0;
  return good ? 'delta-pos' : 'delta-neg';
}

function cqrScalePct(val: number): string {
  return `${Math.max(0, Math.min(100, ((val - 5.5) / 3.0) * 100)).toFixed(2)}%`;
}

function cqrWidthPct(lo: number, hi: number): string {
  return `${Math.max(1, ((hi - lo) / 3.0) * 100).toFixed(2)}%`;
}

export interface ConfigDossierMetricsColumnProps {
  record: JointRecord;
  baseline?: JointRecord | null;
  isBaseline: boolean;
}

export function ConfigDossierMetricsColumn(props: ConfigDossierMetricsColumnProps) {
  return (
    <div class={styles.dosCol}>
      <section class={styles.dosSection}>
        <div class={styles.metricTable}>
          <div class={styles.mtRow}>
            <span title="Sample-size-adjusted AI balance across all four box player counts (2P–5P)">
              AI Score (2P–5P){' '}
              <em class={styles.mtSub}>
                {props.record.ai.ci90Lo !== undefined && props.record.ai.ci90Hi !== undefined
                  ? `90% range ${props.record.ai.ci90Lo.toFixed(1)}–${props.record.ai.ci90Hi.toFixed(1)}`
                  : `unadj ${props.record.ai.raw.toFixed(1)}`}
              </em>
            </span>
            <span class="num mono">
              <strong>{aiMetricValue(props.record).toFixed(2)}</strong>
              <Show when={props.baseline && !props.isBaseline}>
                {' '}
                <span
                  class={dossierDeltaClass(
                    aiMetricValue(props.record) - aiMetricValue(props.baseline!),
                  )}
                >
                  {formatSigned(aiMetricValue(props.record) - aiMetricValue(props.baseline!), 2)}
                </span>
              </Show>
            </span>
          </div>
          <div class={styles.mtRow}>
            <span title="Single headline score blending 2P–5P AI balance and expected player rating">
              Combined Score <em class={styles.mtSub}>2P–5P joint</em>
            </span>
            <span class="num mono">
              <strong>{jointScoreValue(props.record).toFixed(2)}</strong>
              <Show when={props.baseline && !props.isBaseline}>
                {' '}
                <span
                  class={dossierDeltaClass(
                    jointScoreValue(props.record) - jointScoreValue(props.baseline!),
                  )}
                >
                  {formatSigned(
                    jointScoreValue(props.record) - jointScoreValue(props.baseline!),
                    2,
                  )}
                </span>
              </Show>
            </span>
          </div>
          <div class={styles.mtRow}>
            <span title="De-confounded mature standalone BGG forecast (CQR sign-constrained Ridge + monotone residual GBDT + within-game review model)">
              BGG Rating{' '}
              <em class={styles.mtSub}>
                {props.record.audience.cqr80
                  ? `80% [${props.record.audience.cqr80[0].toFixed(2)}, ${props.record.audience.cqr80[1].toFixed(2)}]`
                  : 'CQR'}
              </em>
            </span>
            <span class="num mono">
              <strong>
                {(props.record.audience.cqrBgg ?? props.record.audience.coalition).toFixed(3)}
              </strong>
              <Show when={props.baseline && !props.isBaseline}>
                {' '}
                <span
                  class={dossierDeltaClass(
                    (props.record.audience.cqrBgg ?? props.record.audience.coalition) -
                      (props.baseline!.audience.cqrBgg ?? props.baseline!.audience.coalition),
                  )}
                >
                  {formatSigned(
                    (props.record.audience.cqrBgg ?? props.record.audience.coalition) -
                      (props.baseline!.audience.cqrBgg ?? props.baseline!.audience.coalition),
                    3,
                  )}
                </span>
              </Show>
            </span>
          </div>
          <div class={styles.mtRow}>
            <span title="Share of turns with a setback and modeled emotional sting">
              Turn Setbacks{' '}
              <em class={styles.mtSub}>sting {props.record.audience.lossAversion.toFixed(3)}</em>
            </span>
            <span class="num mono">
              {props.record.ai.lossPct.toFixed(1)}%
              <Show when={props.baseline && !props.isBaseline}>
                {' '}
                <span
                  class={dossierDeltaClass(
                    props.record.ai.lossPct - props.baseline!.ai.lossPct,
                    true,
                  )}
                >
                  {formatSigned(props.record.ai.lossPct - props.baseline!.ai.lossPct, 1)}
                </span>
              </Show>
            </span>
          </div>
          <div class={styles.mtRow}>
            <span>
              Teach &amp; Play Time{' '}
              <em class={styles.mtSub}>complexity {props.record.audience.weight.toFixed(2)}</em>
            </span>
            <span class="num mono">
              {props.record.audience.teachMin.toFixed(1)}m · {props.record.audience.playTimeMin}m
            </span>
          </div>
          <div class={styles.mtRow}>
            <span title="Average turns, 95th-percentile long game, and tiebreak rate">
              Turns / 95th / Tiebreak
            </span>
            <span class="num mono">
              {props.record.ai.turns.toFixed(1)} / {props.record.ai.p95.toFixed(0)} /{' '}
              {props.record.ai.sdPct.toFixed(1)}%
            </span>
          </div>
          <div class={styles.mtRow}>
            <span title="Exploit watch: dead-end wall dodges and live void-loop cycling per game">
              Dead-End Dodges / Void Loops
            </span>
            <span class="num mono">
              {props.record.ai.ded.toFixed(2)} / {props.record.ai.vl.toFixed(2)}
            </span>
          </div>
        </div>

        <div class={styles.pillarsBar}>
          <div class={styles.pillar}>
            <span class="eyebrow">Skill</span>
            <span class="mono">{props.record.ai.skill.toFixed(1)}</span>
          </div>
          <div class={styles.pillar}>
            <span class="eyebrow">Pacing</span>
            <span class="mono">{props.record.ai.pacing.toFixed(1)}</span>
          </div>
          <div class={styles.pillar}>
            <span class="eyebrow">Drama</span>
            <span class="mono">{props.record.ai.arc.toFixed(1)}</span>
          </div>
          <div class={styles.pillar}>
            <span class="eyebrow">Fairness</span>
            <span class="mono">{props.record.ai.fairness.toFixed(1)}</span>
          </div>
        </div>
      </section>

      <Show when={props.record.bayes}>
        {(b) => (
          <section class={styles.dosSection}>
            <div class={styles.secHead}>
              <span class="eyebrow">Confidence &amp; Next Sample</span>
              <span class={`mono ${styles.secSub}`}>
                {b().minCellN}–{b().maxCellN} games
                {b().nextTargetP ? ` · next ${b().nextTargetP}P` : ''}
              </span>
            </div>
            <div class={styles.metricTable}>
              <div class={styles.mtRow}>
                <span>
                  Combined Estimate{' '}
                  <em class={styles.mtSub}>
                    90% range [{b().joint5Ci90[0].toFixed(2)}, {b().joint5Ci90[1].toFixed(2)}]
                  </em>
                </span>
                <span class="num mono">
                  <strong>{b().joint5Mean.toFixed(2)}</strong> ±{b().joint5Sd.toFixed(2)}
                </span>
              </div>
              <div class={styles.mtRow}>
                <span>
                  Surrogate BGG Range <em class={styles.mtSub}>simulation noise only</em>
                </span>
                <span class="num mono">
                  [{b().bggCi90[0].toFixed(3)}, {b().bggCi90[1].toFixed(3)}]
                </span>
              </div>
              <Show
                when={
                  props.record.audience.cqrBgg !== undefined &&
                  props.record.audience.cqr80 !== undefined &&
                  props.record.audience.cqr90 !== undefined
                }
              >
                <div
                  class={styles.cqrBandCard}
                  title={`Out-of-Fold CQR + Bridge Uncertainty: 80% [${props.record.audience.cqr80![0].toFixed(2)}, ${props.record.audience.cqr80![1].toFixed(2)}] · 90% [${props.record.audience.cqr90![0].toFixed(2)}, ${props.record.audience.cqr90![1].toFixed(2)}]`}
                >
                  <div class={styles.cqrBandLabels}>
                    <span class="eyebrow">CQR Epistemic Band (5.5–8.5)</span>
                    <span class="mono">
                      80% [{props.record.audience.cqr80![0].toFixed(2)},{' '}
                      {props.record.audience.cqr80![1].toFixed(2)}]
                    </span>
                  </div>
                  <div class={styles.cqrTrack}>
                    <i
                      class={styles.cqrRef750}
                      style={{ left: cqrScalePct(7.5) }}
                      title="7.50 breakout threshold"
                    />
                    <i
                      class={styles.cqrSpan90}
                      style={{
                        left: cqrScalePct(props.record.audience.cqr90![0]),
                        width: cqrWidthPct(
                          props.record.audience.cqr90![0],
                          props.record.audience.cqr90![1],
                        ),
                      }}
                    />
                    <i
                      class={styles.cqrSpan80}
                      style={{
                        left: cqrScalePct(props.record.audience.cqr80![0]),
                        width: cqrWidthPct(
                          props.record.audience.cqr80![0],
                          props.record.audience.cqr80![1],
                        ),
                      }}
                    />
                    <i
                      class={styles.cqrMeanTick}
                      style={{ left: cqrScalePct(props.record.audience.cqrBgg!) }}
                    />
                  </div>
                </div>
              </Show>
              <div class={styles.mtRow}>
                <span>Top Trade-Off · Top-4 · Pass</span>
                <span class="num mono">
                  <strong>{(b().pPareto * 100).toFixed(0)}%</strong> ·{' '}
                  <strong>{(b().pTopK * 100).toFixed(0)}%</strong> ·{' '}
                  {(b().pGatePass * 100).toFixed(0)}%
                </span>
              </div>
            </div>
          </section>
        )}
      </Show>
    </div>
  );
}
