import { ArrowRight, Pin } from '@lucide/solid';
import { createMemo, For, Show } from 'solid-js';
import { cx } from '~/lib/client/cx';
import { COHORT_ORDER, getCohortMeta } from '~/lib/domain/cohorts';
import {
  classifyConfidence,
  diffAxes,
  formatSigned,
  hasFull5PlayerCounts,
} from '~/lib/domain/landscape';
import {
  formatAxisValue,
  formatCompactAxisValue,
  isZeroTensionHazard,
  POWER_HUES,
  readRecordAxisValue,
} from '~/lib/domain/ruleset';
import type { JointConfigDetail, JointRecord } from '~/lib/domain/schemas';
import {
  formatTargetVector,
  getRecordTargetOpt,
  targetsEqual,
  type TargetOverrideMap,
  type TargetOverrideSummary,
} from '~/lib/domain/targetOverrides';
import { PlayerCountStrip } from './PlayerCountStrip';
import styles from './ConfigDossier.module.css';

export interface ConfigDossierProps {
  record: JointRecord;
  baseline?: JointRecord | null;
  detail?: JointConfigDetail | null;
  baselineDetail?: JointConfigDetail | null;
  targetOverrideSummary?: TargetOverrideSummary | null;
  targetOverrides?: TargetOverrideMap;
  onResetTargets?: () => void;
  exploreHref?: string;
  onPin?: () => void;
  compact?: boolean;
  wide?: boolean;
}

function bucketLabel(bucket: string): string {
  switch (bucket) {
    case 'lucb':
      return 'Top Contender';
    case 'coverage':
      return 'Exploring';
    case 'pruned':
      return 'Ruled Out';
    case 'verified':
      return 'Verified';
    case 'surrogate':
      return 'Predicted';
    default:
      return bucket;
  }
}

function dClass(val: number | null, lowerGood = false): string {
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

export function ConfigDossier(props: ConfigDossierProps) {
  const isBaseline = createMemo(() => props.baseline?.key === props.record.key);
  // Retain the last loaded detail while the newly selected config's detail fetches so the
  // 2P-6P breakdown and cohort sections never collapse the page height mid-click.
  const displayDetail = createMemo<JointConfigDetail | null>((prev) => {
    if (props.detail) return props.detail;
    return prev ?? null;
  });
  const isDetailPending = createMemo(
    () => Boolean(displayDetail()) && props.detail?.key !== props.record.key,
  );
  const has5p = createMemo(() => hasFull5PlayerCounts(props.record));
  const baseHas5p = createMemo(() =>
    Boolean(props.baseline && hasFull5PlayerCounts(props.baseline)),
  );
  const targetVal = createMemo(() => readRecordAxisValue(props.record, 'target_offset'));
  const targetOpt = createMemo(() => getRecordTargetOpt(props.record, props.detail));
  const baseTargetOpt = createMemo(() =>
    props.baseline ? getRecordTargetOpt(props.baseline, props.baselineDetail) : null,
  );
  const diff = createMemo(() =>
    props.baseline && !isBaseline() ? diffAxes(props.baseline, props.record) : [],
  );
  const targetScheduleDiff = createMemo(() => {
    if (!props.baseline || isBaseline()) return null;
    const baseOpt = baseTargetOpt();
    const curOpt = targetOpt();
    if (!baseOpt || !curOpt) return null;
    const curActive = props.targetOverrideSummary?.activeTargets ?? curOpt.optimal;
    if (targetsEqual(baseOpt.optimal, curActive)) return null;
    return {
      baseStr: formatTargetVector(baseOpt.optimal),
      candStr: formatTargetVector(curActive),
    };
  });

  const orderedCohorts = createMemo(() => {
    const cohorts = displayDetail()?.cohorts ?? props.record.audience.cohorts;
    const baseCohorts = props.baselineDetail?.cohorts ?? props.baseline?.audience.cohorts ?? [];
    const map = new Map(cohorts.map((c) => [c.id, c]));
    const baseMap = new Map(baseCohorts.map((c) => [c.id, c]));
    return COHORT_ORDER.map((id) => {
      const c = map.get(id);
      if (!c) return null;
      const b = baseMap.get(id);
      return {
        ...c,
        meta: getCohortMeta(id),
        delta: b && !isBaseline() ? c.bgg - b.bgg : null,
      };
    }).filter((x): x is NonNullable<typeof x> => x !== null);
  });
  const cohortById = createMemo(() => new Map(orderedCohorts().map((c) => [c.id, c])));
  const orderedCohortIds = createMemo(() => orderedCohorts().map((c) => c.id));
  const confidence = createMemo(() => classifyConfidence(props.record));
  const isLowConf = createMemo(() => confidence() !== 'confident');
  const frictions = createMemo(() => displayDetail()?.frictions ?? props.record.audience.frictions);

  const actionControls = () => (
    <div class={styles.dosActions}>
      <Show when={props.onPin}>
        <button
          type="button"
          class={cx('btn', isBaseline() && 'btn-baseline')}
          onClick={() => props.onPin?.()}
        >
          <Pin size={12} strokeWidth={1.8} />
          <span>{isBaseline() ? 'Pinned baseline' : 'Pin baseline'}</span>
        </button>
      </Show>
      <Show when={props.exploreHref}>
        {(href) => (
          <a href={href()} class="btn btn-active">
            <span>Test rule swaps</span>
            <ArrowRight size={13} strokeWidth={1.9} />
          </a>
        )}
      </Show>
    </div>
  );

  return (
    <aside
      class={cx(styles.dossier, props.wide && styles.isWide, 'plate')}
      aria-label="Selected ruleset details"
    >
      <header class={styles.dosHead}>
        <div class={styles.dosHeadTop}>
          <div class={styles.dosEyebrowRow}>
            <span class="eyebrow">Selected Ruleset</span>
            <div class={styles.dosTags}>
              <Show when={props.record.jointParetoStd}>
                <span class="mark-tag mark-tag-select">Top Trade-Off</span>
              </Show>
              <Show when={has5p()}>
                <span class="mark-tag mark-tag-select">2P–6P</span>
              </Show>
              <Show when={props.record.bayes}>
                {(b) => <span class="mark-tag">{bucketLabel(b().acquisitionBucket)}</span>}
              </Show>
              <Show when={isZeroTensionHazard(props.record.axes.hazards)}>
                <span class="mark-tag mark-tag-caution">No hazard stakes</span>
              </Show>
              <span
                class="mark-tag"
                title={
                  confidence() === 'estimated'
                    ? 'Low confidence (predicted, 0 games tested)'
                    : confidence() === 'low'
                      ? `Low confidence (${props.record.ai.avgN} games tested)`
                      : `${props.record.ai.avgN} games tested`
                }
              >
                <Show when={isLowConf()}>
                  <span class="low-conf-mark" aria-label="Low confidence">
                    ◌
                  </span>{' '}
                </Show>
                {props.record.ai.avgN} games
              </span>
              <Show
                when={!props.record.coherent}
                fallback={
                  <Show when={!props.record.okAll}>
                    <span class="mark-tag mark-tag-caution">Failed check</span>
                  </Show>
                }
              >
                <span class="mark-tag mark-tag-caution">Invalid rules</span>
              </Show>
            </div>
          </div>

          <Show when={props.wide && (props.exploreHref || props.onPin)}>{actionControls()}</Show>
        </div>

        <div class={styles.dosIdentity}>
          <h3 class={styles.dosTitle}>
            {formatAxisValue('board', props.record.axes.board)} ·{' '}
            {formatAxisValue('turn_order', props.record.axes.turn_order)}
          </h3>
          <div class={`${styles.dosRuleSummary} mono`}>
            <span>{formatCompactAxisValue('hazards', props.record.axes.hazards)}</span>
            <span>{props.record.axes.void_rule}</span>
            <span>{formatCompactAxisValue('hazard_move', props.record.axes.hazard_move)}</span>
            <Show when={readRecordAxisValue(props.record, 'move_steps') !== '5'}>
              <span>
                {formatCompactAxisValue(
                  'move_steps',
                  readRecordAxisValue(props.record, 'move_steps'),
                )}
              </span>
            </Show>
            <Show when={readRecordAxisValue(props.record, 'power_use') === 'optional'}>
              <span>opt-power</span>
            </Show>
            <Show when={readRecordAxisValue(props.record, 'fresh_hex') !== 'off'}>
              <span>
                {formatCompactAxisValue(
                  'fresh_hex',
                  readRecordAxisValue(props.record, 'fresh_hex'),
                )}
              </span>
            </Show>
            <Show
              when={
                props.record.axes.void_rule === 'optional-swap' &&
                readRecordAxisValue(props.record, 'goal_swap') !== 'blind-top'
              }
            >
              <span>
                {formatCompactAxisValue(
                  'goal_swap',
                  readRecordAxisValue(props.record, 'goal_swap'),
                )}
              </span>
            </Show>
            <Show
              when={targetOpt()}
              fallback={
                <Show when={targetVal() !== '0'}>
                  <span>{formatCompactAxisValue('target_offset', targetVal())}</span>
                </Show>
              }
            >
              {(opt) => (
                <span
                  title={`Per-player-count point targets (2P–6P) over ${opt().range[0]}–${opt().range[1]} pts`}
                >
                  {props.targetOverrideSummary
                    ? `Custom T ${formatTargetVector(props.targetOverrideSummary.activeTargets)}`
                    : `T* ${formatTargetVector(opt().optimal)}`}
                  <Show when={!props.targetOverrideSummary && opt().atBounds.some(Boolean)}>
                    {' '}
                    <span class="mark-tag mark-tag-caution">bound</span>
                  </Show>
                </span>
              )}
            </Show>
            <Show when={props.record.axes.know_how_override}>{(kh) => <span>KH:{kh()}</span>}</Show>
          </div>

          <div class={styles.dosPowers}>
            <Show when={props.record.axes.sanctuary_slot !== 'none'}>
              <span class={styles.powItem}>
                <i
                  class="power-swatch"
                  style={{ background: POWER_HUES[props.record.axes.sanctuary_slot] }}
                />
                <span>
                  Sanctuary: {formatAxisValue('sanctuary_slot', props.record.axes.sanctuary_slot)}
                </span>
              </span>
            </Show>
            <span class={styles.powItem}>
              <i class="power-swatch" style={{ background: POWER_HUES.luck }} />
              <span>Luck: {formatAxisValue('luck', props.record.axes.luck)}</span>
            </span>
            <span class={styles.powItem}>
              <i class="power-swatch" style={{ background: POWER_HUES.command }} />
              <span>Command: {formatAxisValue('command', props.record.axes.command)}</span>
            </span>
          </div>
        </div>

        <Show when={props.targetOverrideSummary}>
          {(ov) => (
            <div class={styles.overrideStrip} role="status">
              <span class="mono">
                <strong>Custom targets ({formatTargetVector(ov().activeTargets)})</strong> · Δ AI{' '}
                <span class={dClass(ov().dAi5)}>{formatSigned(ov().dAi5, 2)}</span> · Δ BGG{' '}
                <span class={dClass(ov().dBgg)}>{formatSigned(ov().dBgg, 3)}</span> · Δ Combined{' '}
                <span class={dClass(ov().dJoint5)}>{formatSigned(ov().dJoint5, 2)}</span> · Δ Turns{' '}
                <span class="delta-flat">{formatSigned(ov().dTurns, 1)}</span>
              </span>
              <Show when={props.onResetTargets}>
                <button type="button" class="btn" onClick={() => props.onResetTargets?.()}>
                  Reset to T*
                </button>
              </Show>
            </div>
          )}
        </Show>
      </header>

      <div class={cx(styles.dosBody, props.wide && styles.dosBodyWide)}>
        <div class={styles.dosCol}>
          <section class={styles.dosSection}>
            <div class={styles.metricTable}>
              <div class={styles.mtRow}>
                <span title="Sample-size-adjusted AI balance across 2, 4, and 6 players">
                  AI Score (2·4·6P){' '}
                  <em class={styles.mtSub}>unadj {props.record.ai.raw.toFixed(1)}</em>
                </span>
                <span class="num mono">
                  <strong>{props.record.ai.eb246.toFixed(2)}</strong>
                  <Show when={props.baseline && !isBaseline()}>
                    {' '}
                    <span class={dClass(props.record.ai.eb246 - props.baseline!.ai.eb246)}>
                      {formatSigned(props.record.ai.eb246 - props.baseline!.ai.eb246, 2)}
                    </span>
                  </Show>
                </span>
              </div>
              <Show when={has5p()}>
                <div class={styles.mtRow}>
                  <span title="Sample-size-adjusted AI balance across all five player counts (2P–6P)">
                    AI Score (2–6P){' '}
                    <em class={styles.mtSub}>
                      {props.record.ai.ci90Lo !== undefined && props.record.ai.ci90Hi !== undefined
                        ? `90% range ${props.record.ai.ci90Lo.toFixed(1)}–${props.record.ai.ci90Hi.toFixed(1)}`
                        : props.record.ai.se !== undefined
                          ? `±${props.record.ai.se.toFixed(2)} margin`
                          : 'all 5 player counts'}
                    </em>
                  </span>
                  <span class="num mono">
                    <strong>{props.record.ai.eb5!.toFixed(2)}</strong>
                    <Show when={props.baseline && !isBaseline() && baseHas5p()}>
                      {' '}
                      <span class={dClass(props.record.ai.eb5! - props.baseline!.ai.eb5!)}>
                        {formatSigned(props.record.ai.eb5! - props.baseline!.ai.eb5!, 2)}
                      </span>
                    </Show>
                  </span>
                </div>
                <Show when={props.record.jointScore5p !== undefined}>
                  <div class={styles.mtRow}>
                    <span title="Single headline score blending 2P–6P AI balance and expected player rating">
                      Combined Score{' '}
                      <em class={styles.mtSub}>2·4·6P: {props.record.jointScore.toFixed(2)}</em>
                    </span>
                    <span class="num mono">
                      <strong>{props.record.jointScore5p!.toFixed(2)}</strong>
                      <Show
                        when={
                          props.baseline &&
                          !isBaseline() &&
                          baseHas5p() &&
                          props.baseline.jointScore5p !== undefined
                        }
                      >
                        {' '}
                        <span
                          class={dClass(props.record.jointScore5p! - props.baseline!.jointScore5p!)}
                        >
                          {formatSigned(
                            props.record.jointScore5p! - props.baseline!.jointScore5p!,
                            2,
                          )}
                        </span>
                      </Show>
                    </span>
                  </div>
                </Show>
              </Show>
              <div class={styles.mtRow}>
                <span title="Legacy 50-game coalition BGG predictor across target player groups">
                  Expected BGG{' '}
                  <em class={styles.mtSub}>
                    legacy · core {props.record.audience.coreBgg.toFixed(2)}
                  </em>
                </span>
                <span class="num mono">
                  <strong>{props.record.audience.coalition.toFixed(3)}</strong>
                  <Show when={props.baseline && !isBaseline()}>
                    {' '}
                    <span
                      class={dClass(
                        props.record.audience.coalition - props.baseline!.audience.coalition,
                      )}
                    >
                      {formatSigned(
                        props.record.audience.coalition - props.baseline!.audience.coalition,
                        3,
                      )}
                    </span>
                  </Show>
                </span>
              </div>
              <Show when={props.record.audience.cqrBgg !== undefined}>
                <div class={styles.mtRow}>
                  <span title="De-confounded mature standalone BGG forecast (CQR v3 sign-constrained Ridge + monotone residual GBDT + FWL within-game review model)">
                    Recalibrated BGG{' '}
                    <em class={styles.mtSub}>
                      {props.record.audience.cqr80
                        ? `80% [${props.record.audience.cqr80[0].toFixed(2)}, ${props.record.audience.cqr80[1].toFixed(2)}]`
                        : 'CQR v3'}
                    </em>
                  </span>
                  <span class="num mono">
                    <strong>{props.record.audience.cqrBgg!.toFixed(3)}</strong>
                    <Show
                      when={
                        props.baseline &&
                        !isBaseline() &&
                        props.baseline.audience.cqrBgg !== undefined
                      }
                    >
                      {' '}
                      <span
                        class={dClass(
                          props.record.audience.cqrBgg! - props.baseline!.audience.cqrBgg!,
                        )}
                      >
                        {formatSigned(
                          props.record.audience.cqrBgg! - props.baseline!.audience.cqrBgg!,
                          3,
                        )}
                      </span>
                    </Show>
                  </span>
                </div>
                <Show
                  when={
                    props.record.audience.cqr90 !== undefined &&
                    props.record.audience.probBgg750 !== undefined
                  }
                >
                  <div class={styles.mtRow}>
                    <span title="Conformalized Quantile Regression 90% interval (combined with bridge + sample uncertainty) and breakout probability P(BGG ≥ 7.50)">
                      CQR 90% · P(≥7.50){' '}
                      <em class={styles.mtSub}>
                        {props.record.audience.probBgg785 !== undefined
                          ? `P(≥7.85) ${(props.record.audience.probBgg785 * 100).toFixed(0)}%`
                          : 'tail odds'}
                      </em>
                    </span>
                    <span class="num mono">
                      [{props.record.audience.cqr90![0].toFixed(2)},{' '}
                      {props.record.audience.cqr90![1].toFixed(2)}] ·{' '}
                      <strong>{(props.record.audience.probBgg750! * 100).toFixed(0)}%</strong>
                    </span>
                  </div>
                </Show>
              </Show>
              <div class={styles.mtRow}>
                <span title="Share of turns with a setback and modeled emotional sting">
                  Turn Setbacks{' '}
                  <em class={styles.mtSub}>
                    sting {props.record.audience.lossAversion.toFixed(3)}
                  </em>
                </span>
                <span class="num mono">
                  {props.record.ai.lossPct.toFixed(1)}%
                  <Show when={props.baseline && !isBaseline()}>
                    {' '}
                    <span
                      class={dClass(props.record.ai.lossPct - props.baseline!.ai.lossPct, true)}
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
                  {props.record.audience.teachMin.toFixed(1)}m · {props.record.audience.playTimeMin}
                  m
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

        <div class={styles.dosCol}>
          <Show when={(diff().length > 0 || targetScheduleDiff()) && props.baseline}>
            <section class={`${styles.dosSection} ${styles.diffBox}`}>
              <span class="eyebrow">
                Changes vs. pinned baseline ({diff().length + (targetScheduleDiff() ? 1 : 0)})
              </span>
              <ul class={styles.diffList}>
                <For each={diff()}>
                  {(d) => (
                    <li>
                      <span class={styles.diffAxis}>{d.label}</span>
                      <span class={`mono ${styles.diffVals}`}>
                        {formatCompactAxisValue(d.axis, d.baseVal)} →{' '}
                        <strong>{formatCompactAxisValue(d.axis, d.candVal)}</strong>
                      </span>
                    </li>
                  )}
                </For>
                <Show when={targetScheduleDiff()}>
                  {(td) => (
                    <li>
                      <span class={styles.diffAxis}>Targets (2P–6P)</span>
                      <span class={`mono ${styles.diffVals}`}>
                        {td().baseStr} → <strong>{td().candStr}</strong>
                      </span>
                    </li>
                  )}
                </Show>
              </ul>
            </section>
          </Show>

          <section
            class={cx(styles.dosSection, isDetailPending() && styles.isPendingSection)}
            aria-busy={isDetailPending() ? 'true' : undefined}
          >
            <div class={styles.secHead}>
              <span class="eyebrow">Player Count Breakdown (2P–6P)</span>
              <span class={`mono ${styles.secSub}`}>{props.record.audience.bestAt}</span>
            </div>
            <PlayerCountStrip
              record={props.record}
              baseline={props.baseline}
              detail={displayDetail()}
              baselineDetail={props.baselineDetail}
              targetOverrides={props.targetOverrides}
            />
          </section>

          <Show when={!props.compact}>
            <section
              class={cx(styles.dosSection, isDetailPending() && styles.isPendingSection)}
              aria-busy={isDetailPending() ? 'true' : undefined}
            >
              <div class={styles.secHead}>
                <span class="eyebrow">Rating by Player Group</span>
                <span class={`mono ${styles.secSub}`}>
                  quit risk {props.record.audience.churnPct.toFixed(1)}%
                </span>
              </div>
              <div class={styles.cohorts}>
                <For each={orderedCohortIds()}>
                  {(cohortId) => {
                    const entry = createMemo(() => cohortById().get(cohortId));
                    return (
                      <Show when={entry()}>
                        {(c) => {
                          const w = () => Math.max(4, Math.min(100, ((c().bgg - 4.5) / 4.2) * 100));
                          return (
                            <div class={styles.cohortRow}>
                              <span class={styles.cohortName} title={c().meta.roleLabel}>
                                {c().meta.shortName}
                              </span>
                              <div class={styles.cohortTrack}>
                                <span
                                  class={cx(
                                    styles.cohortFill,
                                    c().meta.role === 'guardrail' && styles.isGuard,
                                  )}
                                  style={{ width: `${w()}%` }}
                                />
                              </div>
                              <span class={`num mono ${styles.cohortVal}`}>
                                {c().bgg.toFixed(2)}
                                <Show when={c().delta !== null && Math.abs(c().delta!) >= 0.01}>
                                  {' '}
                                  <span class={dClass(c().delta)}>
                                    {formatSigned(c().delta!, 2)}
                                  </span>
                                </Show>
                              </span>
                            </div>
                          );
                        }}
                      </Show>
                    );
                  }}
                </For>
              </div>
            </section>
          </Show>

          <Show when={frictions().length > 0}>
            <section class={`${styles.dosSection} ${styles.frictionBox}`}>
              <span class="eyebrow">Player Friction Notes</span>
              <ul class={styles.frictionList}>
                <For each={frictions()}>{(f) => <li>{f}</li>}</For>
              </ul>
            </section>
          </Show>
        </div>
      </div>

      <Show when={!props.wide && (props.exploreHref || props.onPin)}>
        <footer class={styles.dosFoot}>{actionControls()}</footer>
      </Show>
    </aside>
  );
}
