import { ArrowRight, Pin } from '@lucide/solid';
import { createMemo, For, Show } from 'solid-js';
import { isDossierDetailPending, resolveDossierDisplayDetail } from '~/lib/client/configDetails';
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
  formatRulesetLines,
  readRecordAxisValue,
} from '~/lib/domain/ruleset';
import type { JointConfigDetail, JointRecord } from '~/lib/domain/schemas';
import {
  formatTargetVector,
  getRecordTargetOpt,
  hasActiveTargetAtBound,
  targetsEqual,
  type TargetOverrideMap,
  type TargetOverrideSummary,
} from '~/lib/domain/targetOverrides';
import { Badge, Button, LinkButton, LowConfMark, Plate, PowerSwatch } from '~/ui';
import { ConfigDossierMetricsColumn, dossierDeltaClass } from './ConfigDossierMetricsColumn';
import { PlayerCountStrip } from './PlayerCountStrip';
import styles from './ConfigDossier.module.css';

export interface ConfigDossierProps {
  record: JointRecord;
  baseline?: JointRecord | null;
  detail?: JointConfigDetail | null;
  detailPending?: boolean;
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

export function ConfigDossier(props: ConfigDossierProps) {
  const isBaseline = createMemo(() => props.baseline?.key === props.record.key);
  // Retain the last loaded detail ONLY while the newly selected config's detail is actively
  // fetching so page height doesn't collapse mid-click; clear immediately once settled missing/error.
  const displayDetail = createMemo<JointConfigDetail | null>((prev) =>
    resolveDossierDisplayDetail(props.detail, prev, props.record.key, props.detailPending),
  );
  const isDetailPending = createMemo(() =>
    isDossierDetailPending(displayDetail(), props.record.key, props.detailPending),
  );
  const has5p = createMemo(() => hasFull5PlayerCounts(props.record));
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
  const ruleLines = createMemo(() => formatRulesetLines(props.record.axes));
  const extraTurnTokens = createMemo(() => ruleLines().turn.slice(2));

  const actionControls = () => (
    <div class={styles.dosActions}>
      <Show when={props.onPin}>
        <Button variant={isBaseline() ? 'baseline' : 'default'} onClick={() => props.onPin?.()}>
          <Pin size={12} strokeWidth={1.8} />
          <span>{isBaseline() ? 'Pinned baseline' : 'Pin baseline'}</span>
        </Button>
      </Show>
      <Show when={props.exploreHref}>
        {(href) => (
          <LinkButton href={href()} variant="primary">
            <span>Test rule swaps</span>
            <ArrowRight size={13} strokeWidth={1.9} />
          </LinkButton>
        )}
      </Show>
    </div>
  );

  return (
    <Plate
      class={cx(styles.dossier, props.wide && styles.isWide)}
      aria-label="Selected ruleset details"
    >
      <header class={styles.dosHead}>
        <div class={styles.dosHeadTop}>
          <div class={styles.dosEyebrowRow}>
            <span class="eyebrow">Selected Ruleset</span>
            <div class={styles.dosTags}>
              <Show when={props.record.jointParetoStd}>
                <Badge tone="accent">Top Trade-Off</Badge>
              </Show>
              <Show when={has5p()}>
                <Badge tone="accent">2P–5P</Badge>
              </Show>
              <Show when={props.record.bayes}>
                {(b) => <Badge>{bucketLabel(b().acquisitionBucket)}</Badge>}
              </Show>
              <Badge
                title={
                  confidence() === 'estimated'
                    ? 'Low confidence (predicted, 0 games tested)'
                    : confidence() === 'low'
                      ? `Low confidence (${props.record.ai.avgN} games tested)`
                      : `${props.record.ai.avgN} games tested`
                }
              >
                <Show when={isLowConf()}>
                  <LowConfMark />{' '}
                </Show>
                {props.record.ai.avgN} games
              </Badge>
              <Show
                when={!props.record.coherent}
                fallback={
                  <Show when={!props.record.okAll}>
                    <Badge tone="caution">Failed check</Badge>
                  </Show>
                }
              >
                <Badge tone="caution">Invalid rules</Badge>
              </Show>
            </div>
          </div>

          <Show when={props.wide && (props.exploreHref || props.onPin)}>{actionControls()}</Show>
        </div>

        <div class={styles.dosIdentity}>
          <div class={styles.dosHeadlineRow}>
            <h3 class={styles.dosTitle}>
              {formatAxisValue('board', props.record.axes.board)} ·{' '}
              {formatAxisValue('hazard_move', props.record.axes.hazard_move)}
            </h3>
            <Show when={extraTurnTokens().length > 0}>
              <span class={`${styles.dosInlineTokens} mono`}>
                <For each={extraTurnTokens()} keyed={(t) => `${t.text}:${t.swatch ?? ''}`}>
                  {(tok) => (
                    <>
                      <span class={styles.dosSep} aria-hidden="true">
                        ·
                      </span>
                      <span>{tok().text}</span>
                    </>
                  )}
                </For>
              </span>
            </Show>
          </div>
          <div class={`${styles.dosRuleSummary} mono`}>
            <For each={ruleLines().hazardsVoid} keyed={(t) => `${t.text}:${t.swatch ?? ''}`}>
              {(tok, idx) => (
                <>
                  <Show when={idx() > 0}>
                    <span class={styles.dosSep} aria-hidden="true">
                      ·
                    </span>
                  </Show>
                  <span>{tok().text}</span>
                </>
              )}
            </For>
          </div>

          <div class={styles.dosPowers}>
            <For each={ruleLines().powersEndgame} keyed={(t) => `${t.text}:${t.swatch ?? ''}`}>
              {(tok, idx) => (
                <>
                  <Show when={idx() > 0}>
                    <span class={styles.dosSep} aria-hidden="true">
                      ·
                    </span>
                  </Show>
                  <span class={styles.powItem}>
                    <Show when={tok().swatch}>{(sw) => <PowerSwatch color={sw()} />}</Show>
                    <span>{tok().text}</span>
                  </span>
                </>
              )}
            </For>
            <Show
              when={targetOpt()}
              fallback={
                <Show when={targetVal() !== '0'}>
                  <span class={styles.dosSep} aria-hidden="true">
                    ·
                  </span>
                  <span class="mono">{formatCompactAxisValue('target_offset', targetVal())}</span>
                </Show>
              }
            >
              {(opt) => (
                <>
                  <span class={styles.dosSep} aria-hidden="true">
                    ·
                  </span>
                  <span
                    class="mono"
                    title={`Per-player-count point targets (2P–5P) over ${opt().range[0]}–${opt().range[1]} pts`}
                  >
                    {props.targetOverrideSummary
                      ? `Custom T ${formatTargetVector(props.targetOverrideSummary.activeTargets)}`
                      : `T* ${formatTargetVector(opt().optimal)}`}
                    <Show when={!props.targetOverrideSummary && hasActiveTargetAtBound(opt())}>
                      {' '}
                      <Badge tone="caution">bound</Badge>
                    </Show>
                  </span>
                </>
              )}
            </Show>
          </div>
        </div>

        <Show when={props.targetOverrideSummary}>
          {(ov) => (
            <div class={styles.overrideStrip} role="status">
              <span class="mono">
                <strong>Custom targets ({formatTargetVector(ov().activeTargets)})</strong> · Δ AI{' '}
                <span class={dossierDeltaClass(ov().dAi5)}>{formatSigned(ov().dAi5, 2)}</span> · Δ
                BGG <span class={dossierDeltaClass(ov().dBgg)}>{formatSigned(ov().dBgg, 3)}</span> ·
                Δ Combined{' '}
                <span class={dossierDeltaClass(ov().dJoint5)}>{formatSigned(ov().dJoint5, 2)}</span>{' '}
                · Δ Turns <span class="delta-flat">{formatSigned(ov().dTurns, 1)}</span>
              </span>
              <Show when={props.onResetTargets}>
                <Button onClick={() => props.onResetTargets?.()}>Reset to T*</Button>
              </Show>
            </div>
          )}
        </Show>
      </header>

      <div class={cx(styles.dosBody, props.wide && styles.dosBodyWide)}>
        <ConfigDossierMetricsColumn
          record={props.record}
          baseline={props.baseline}
          isBaseline={isBaseline()}
        />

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
                      <span class={styles.diffAxis}>Targets (2P–5P)</span>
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
              <span class="eyebrow">Player Count Breakdown (2P–5P)</span>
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
                                  <span class={dossierDeltaClass(c().delta)}>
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
    </Plate>
  );
}
