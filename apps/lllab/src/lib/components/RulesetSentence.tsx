import * as Popover from '@kobalte/core/popover';
import { ChevronDown, GitCommitHorizontal, Heart, Pin, PinOff, Star, Undo2 } from '@lucide/solid';
import { createMemo, createSignal, For, Show } from 'solid-js';
import { cx } from '~/lib/client/cx';
import {
  formatSigned,
  type DeltaMetricKey,
  type DialLadderRow,
  type LandscapeIndex,
} from '~/lib/domain/landscape';
import {
  EDITABLE_AXES,
  formatAxisValue,
  formatCompactAxisValue,
  readRecordAxisValue,
  type EditableAxisKey,
} from '~/lib/domain/ruleset';
import type { DatasetEpoch, JointConfigDetail, JointRecord } from '~/lib/domain/schemas';
import {
  formatTargetVector,
  getRecordTargetOpt,
  hasActiveTargetAtBound,
  isDecoupledTargetRecord,
  monotonicDirectionLabel,
  targetsEqual,
  type TargetOverrideMap,
} from '~/lib/domain/targetOverrides';
import { Badge, Button, LowConfMark, Plate, PowerSwatch } from '~/ui';
import styles from './RulesetSentence.module.css';

const PLAYERS = [2, 3, 4, 5] as const;

export interface JumpTargetMeta {
  readonly key: string | null;
  readonly scoreText: string | null;
  readonly label?: string;
  readonly title?: string;
}

export interface RulesetSentenceProps {
  record: JointRecord;
  effectiveRecord?: JointRecord | null;
  previousRecord?: JointRecord | null;
  baseline: JointRecord | null;
  detail?: JointConfigDetail | null;
  targetOverrideActive?: boolean;
  ladder: readonly DialLadderRow[];
  index: LandscapeIndex;
  metric: DeltaMetricKey;
  epoch?: DatasetEpoch;
  canGoBack: boolean;
  targetOverrides?: TargetOverrideMap;
  onChangeTarget?: (players: number, target: number) => void;
  onApplyMonotonic?: () => void;
  onResetTargets?: () => void;
  onFocusTargetCurves?: () => void;
  onSelect: (key: string) => void;
  onBack: () => void;
  onTogglePin: () => void;
  bestAiTarget?: JumpTargetMeta;
  bestAudienceTarget?: JumpTargetMeta;
  bestTradeoffTarget?: JumpTargetMeta;
  onJumpGlobalBest: () => void;
  onJumpBestAudience: () => void;
  onJumpPareto: () => void;
}

export function RulesetSentence(props: RulesetSentenceProps) {
  const isPinned = createMemo(() => props.baseline?.key === props.record.key);
  const higherIsBetter = createMemo(
    () => props.metric !== 'lossPct' && props.metric !== 'teachMin',
  );
  const decimals = createMemo(() =>
    props.metric === 'cqrBgg' ? 3 : props.metric === 'teachMin' ? 2 : 1,
  );
  const rowByAxis = createMemo(() => new Map(props.ladder.map((r) => [r.axis, r])));
  const targetOpt = createMemo(() => getRecordTargetOpt(props.record, props.detail));
  const decoupledTargets = createMemo(() => isDecoupledTargetRecord(props.record, props.detail));

  const outcomeRec = createMemo(() => props.effectiveRecord ?? props.record);
  const compareRef = createMemo<{ label: string; record: JointRecord } | null>(() => {
    const base = props.baseline;
    if (base && base.key !== props.record.key) {
      return { label: 'vs baseline', record: base };
    }
    const prev = props.previousRecord;
    if (prev && prev.key !== props.record.key) {
      return { label: 'vs prev', record: prev };
    }
    if (props.targetOverrideActive && props.effectiveRecord) {
      return { label: 'vs T*', record: props.record };
    }
    return null;
  });
  const outcomeEb5 = createMemo(() => outcomeRec().ai.eb5 ?? outcomeRec().ai.eb246);
  const outcomeAiCiHalf = createMemo(() => {
    const { ci90Lo, ci90Hi } = outcomeRec().ai;
    return ci90Lo !== undefined && ci90Hi !== undefined ? (ci90Hi - ci90Lo) / 2 : null;
  });
  const outcomeBgg = createMemo(
    () => outcomeRec().audience.cqrBgg ?? outcomeRec().audience.coalition,
  );
  const outcomeBggCiHalf = createMemo(() => {
    const ci = outcomeRec().audience.cqr90;
    return ci ? (ci[1] - ci[0]) / 2 : null;
  });
  const outcomeJoint = createMemo(() => outcomeRec().jointScore5p ?? outcomeRec().jointScore);
  const isSurrogateOutcome = createMemo(() => outcomeRec().bayes?.source === 'surrogate');
  const outcomeDeltas = createMemo(() => {
    const ref = compareRef();
    if (!ref) return null;
    const refEb5 = ref.record.ai.eb5 ?? ref.record.ai.eb246;
    const refBgg = ref.record.audience.cqrBgg ?? ref.record.audience.coalition;
    const refJoint = ref.record.jointScore5p ?? ref.record.jointScore;
    return {
      label: ref.label,
      dEb5: outcomeEb5() - refEb5,
      dBgg: outcomeBgg() - refBgg,
      dJoint: outcomeJoint() - refJoint,
    };
  });

  function TargetChipEditor() {
    const [open, setOpen] = createSignal(false);
    const curves = () => props.detail?.targetCurves ?? [];

    const activeVec = createMemo<readonly number[]>(() => {
      const opt = targetOpt();
      const ov = props.targetOverrides ?? {};
      if (opt) {
        return PLAYERS.map((p, i) => ov[p] ?? opt.optimal[i]!);
      }
      const cells = props.detail?.cells ?? props.record.cells;
      if (cells.length >= PLAYERS.length) {
        return PLAYERS.map((p) => ov[p] ?? cells.find((c) => c.p === p)?.t ?? 18);
      }
      return [24, 20, 18, 16];
    });

    const isOverridden = createMemo(() => {
      const opt = targetOpt();
      if (!opt) return false;
      return !targetsEqual(activeVec(), opt.optimal);
    });

    const anyAtBound = createMemo(() => hasActiveTargetAtBound(targetOpt()));
    const monotonicDiffers = createMemo(() => {
      const opt = targetOpt();
      return Boolean(opt && !targetsEqual(opt.optimal, opt.monotonic));
    });

    const targetsForPlayer = (p: number): readonly number[] => {
      const list = curves()
        .filter((pt) => pt.players === p)
        .map((pt) => pt.target)
        .toSorted((a, b) => a - b);
      if (list.length > 0) return list;
      const range = targetOpt()?.range ?? [10, 30];
      const out: number[] = [];
      for (let t = range[0]; t <= range[1]; t++) out.push(t);
      return out;
    };

    const stepPlayer = (p: number, delta: number) => {
      const avail = targetsForPlayer(p);
      if (avail.length === 0) return;
      const cur = activeVec()[p - 2] ?? avail[0]!;
      const idx = avail.indexOf(cur);
      const nextIdx = Math.max(0, Math.min(avail.length - 1, (idx >= 0 ? idx : 0) + delta));
      const nextT = avail[nextIdx];
      if (nextT !== undefined) props.onChangeTarget?.(p, nextT);
    };

    return (
      <Popover.Root open={open()} onOpenChange={setOpen} placement="bottom-start" gutter={6}>
        <Popover.Trigger
          class={cx(styles.clauseBtn, isOverridden() && styles.clauseBtnOverridden)}
          aria-label={`Point targets: ${formatTargetVector(activeVec())}`}
          title="Per-player-count point targets (2P–5P) — click to inspect or override independently"
        >
          <span class="mono">{formatTargetVector(activeVec())}</span>
          <Show when={anyAtBound()}>
            <span
              class={styles.boundDot}
              title="One or more optimal targets hit a search range bound"
            />
          </Show>
          <ChevronDown size={11} strokeWidth={1.9} />
        </Popover.Trigger>
        <Popover.Portal>
          <Popover.Content class="ll-popover">
            <div class={styles.popHead}>
              <span class="eyebrow">Point Targets (2P–5P Independent)</span>
              <span class={styles.popDesc}>
                {targetOpt()
                  ? `Continuous optimization over ${targetOpt()!.range[0]}–${targetOpt()!.range[1]} pts. Step any player count to preview live dossier impact.`
                  : 'Independent point target per player count.'}
              </span>
            </div>

            <div class={styles.targetPopList}>
              <For each={PLAYERS}>
                {(p, idx) => {
                  const curT = () => activeVec()[idx()]!;
                  const optT = () => targetOpt()?.optimal[idx()];
                  const avail = () => targetsForPlayer(p);
                  const atMin = () => curT() <= (avail()[0] ?? curT());
                  const atMax = () => curT() >= (avail().at(-1) ?? curT());
                  const diff = () => (optT() !== undefined ? curT() - optT()! : 0);
                  const atBound = () => Boolean(targetOpt()?.atBounds[idx()]);
                  return (
                    <div class={styles.targetPopRow}>
                      <span class={`mono ${styles.targetPopP}`}>
                        <strong>{p}P</strong>
                        <Show when={atBound()}>
                          <Badge tone="caution">bound</Badge>
                        </Show>
                      </span>
                      <div class={styles.miniStepper}>
                        <button
                          type="button"
                          class={styles.miniStepBtn}
                          disabled={atMin() || !props.onChangeTarget}
                          onClick={() => stepPlayer(p, -1)}
                          aria-label={`Decrease ${p}P target`}
                        >
                          −
                        </button>
                        <span class={`mono ${styles.miniStepVal}`}>{curT()}</span>
                        <button
                          type="button"
                          class={styles.miniStepBtn}
                          disabled={atMax() || !props.onChangeTarget}
                          onClick={() => stepPlayer(p, 1)}
                          aria-label={`Increase ${p}P target`}
                        >
                          +
                        </button>
                      </div>
                      <span class={`mono ${styles.targetPopMeta}`}>
                        <Show when={diff() !== 0} fallback="T*">
                          {diff() > 0 ? `+${diff()}` : `−${Math.abs(diff())}`} vs T*
                        </Show>
                      </span>
                    </div>
                  );
                }}
              </For>
            </div>

            <div class={styles.targetPopActions}>
              <Show when={monotonicDiffers() && props.onApplyMonotonic && targetOpt()}>
                <Button
                  onClick={() => {
                    props.onApplyMonotonic?.();
                  }}
                >
                  Monotonic ({monotonicDirectionLabel(targetOpt()!.monotonic)})
                </Button>
              </Show>
              <Show when={isOverridden() && props.onResetTargets}>
                <Button
                  onClick={() => {
                    props.onResetTargets?.();
                  }}
                >
                  Reset to T*
                </Button>
              </Show>
              <Show when={props.onFocusTargetCurves}>
                <Button
                  variant="primary"
                  onClick={() => {
                    setOpen(false);
                    props.onFocusTargetCurves?.();
                  }}
                >
                  View curves ↓
                </Button>
              </Show>
            </div>
          </Popover.Content>
        </Popover.Portal>
      </Popover.Root>
    );
  }

  function ClauseEditor(clauseProps: { axis: EditableAxisKey; compact?: boolean }) {
    const [open, setOpen] = createSignal(false);
    const row = () => rowByAxis().get(clauseProps.axis);
    const val = () => readRecordAxisValue(props.record, clauseProps.axis);
    const descriptor = EDITABLE_AXES.find((a) => a.key === clauseProps.axis);
    const swatch = () => descriptor?.powerSwatch?.(val()) ?? null;
    const displayText = () =>
      clauseProps.compact
        ? formatCompactAxisValue(clauseProps.axis, val())
        : formatAxisValue(clauseProps.axis, val());

    return (
      <Popover.Root open={open()} onOpenChange={setOpen} placement="bottom-start" gutter={6}>
        <Popover.Trigger
          class={styles.clauseBtn}
          aria-label={`${descriptor?.label ?? clauseProps.axis}: ${displayText()}`}
          title={`${descriptor?.label ?? clauseProps.axis} — ${descriptor?.description ?? ''}`}
        >
          <Show when={swatch()}>{(sw) => <PowerSwatch color={sw()} />}</Show>
          <span>{displayText()}</span>
          <ChevronDown size={11} strokeWidth={1.9} />
        </Popover.Trigger>
        <Popover.Portal>
          <Popover.Content class="ll-popover">
            <div class={styles.popHead}>
              <span class="eyebrow">{descriptor?.label ?? clauseProps.axis}</span>
              <span class={styles.popDesc}>{descriptor?.description}</span>
            </div>
            <div class={styles.popList}>
              <For each={row()?.values ?? []}>
                {(item) => (
                  <Show
                    when={item.observed && item.record}
                    fallback={
                      <div
                        class={`${styles.popItem} ${styles.isUnsim}`}
                        title={
                          props.epoch === 'mp'
                            ? 'Not included in the active search grid'
                            : 'Not tested from this ruleset'
                        }
                      >
                        <span>{formatAxisValue(clauseProps.axis, item.value)}</span>
                        <span class="mono">
                          {props.epoch === 'mp' ? 'not in grid' : 'not tested'}
                        </span>
                      </div>
                    }
                  >
                    {(rec) => {
                      const isEstimated = () => item.confidence === 'estimated';
                      const isLowConf = () => item.confidence === 'low' || isEstimated();
                      const good = () =>
                        item.delta !== null &&
                        Math.abs(item.delta) > 0.001 &&
                        (higherIsBetter() ? item.delta > 0 : item.delta < 0);
                      const bad = () =>
                        item.delta !== null &&
                        Math.abs(item.delta) > 0.001 &&
                        (higherIsBetter() ? item.delta < 0 : item.delta > 0);
                      const tooltip = () => {
                        if (isEstimated()) {
                          return 'Low confidence — predicted from similar rulesets (0 games played yet). Click to preview or wait for more games.';
                        }
                        if (item.confidence === 'low') {
                          return `Low confidence — only ${rec().ai.avgN} games tested so far. Wait for more games before locking.`;
                        }
                        return undefined;
                      };
                      return (
                        <button
                          type="button"
                          class={cx(styles.popItem, item.isCurrent && styles.isCur)}
                          title={tooltip()}
                          onClick={() => {
                            props.onSelect(rec().key);
                            setOpen(false);
                          }}
                        >
                          <span class={styles.popName}>
                            {formatAxisValue(clauseProps.axis, item.value)}
                            <Show when={!rec().coherent || !rec().okAll}>
                              <span class={styles.popFlag}>filtered</span>
                            </Show>
                          </span>
                          <span class={`${styles.popMeta} mono`}>
                            <Show when={!item.isCurrent} fallback="current">
                              <Show when={item.delta !== null}>
                                <Show when={isLowConf()}>
                                  <LowConfMark title={tooltip()} />{' '}
                                </Show>
                                <span class={cx(good() && 'delta-pos', bad() && 'delta-neg')}>
                                  {formatSigned(item.delta!, decimals())}
                                </span>
                                {isEstimated() ? ' · 0g' : ` · ${rec().ai.avgN}g`}
                              </Show>
                            </Show>
                          </span>
                        </button>
                      );
                    }}
                  </Show>
                )}
              </For>
            </div>
          </Popover.Content>
        </Popover.Portal>
      </Popover.Root>
    );
  }

  return (
    <Plate class={styles.sentenceBar} aria-label="Active ruleset controls">
      <div class={styles.categoryRows}>
        <div class={styles.categoryRow}>
          <div class={styles.catGroup}>
            <span class={`eyebrow ${styles.catLabel}`} data-cat-label="">
              Board &amp; Turn
            </span>
            <div class={styles.catChips}>
              <ClauseEditor axis="board" />
              <ClauseEditor axis="turn_order" />
              <ClauseEditor axis="power_use" />
              <ClauseEditor axis="fresh_hex" />
              <ClauseEditor axis="mid_stride_play" />
              <ClauseEditor axis="two_player_mode" />
            </div>
          </div>

          <div class={styles.catGroup}>
            <span class={`eyebrow ${styles.catLabel}`} data-cat-label="">
              Hazards
            </span>
            <div class={styles.catChips}>
              <ClauseEditor axis="hazards" compact />
              <ClauseEditor axis="hazard_move" compact />
            </div>
          </div>
        </div>

        <div class={styles.categoryRow}>
          <div class={styles.catGroup}>
            <span class={`eyebrow ${styles.catLabel}`} data-cat-label="">
              Void &amp; Market
            </span>
            <div class={styles.catChips}>
              <ClauseEditor axis="void_rule" />
              <Show when={props.record.axes.void_rule === 'optional-swap'}>
                <ClauseEditor axis="goal_swap" />
              </Show>
              <ClauseEditor axis="market_mode" />
            </div>
          </div>

          <div class={styles.catGroup}>
            <span class={`eyebrow ${styles.catLabel}`} data-cat-label="">
              Endgame
            </span>
            <div class={styles.catChips}>
              <ClauseEditor axis="deck_exhaustion" />
              <ClauseEditor axis="chapters_mode" />
              <ClauseEditor axis="last_lap_finale" />
              <Show
                when={decoupledTargets()}
                fallback={<ClauseEditor axis="target_offset" compact />}
              >
                <TargetChipEditor />
              </Show>
            </div>
          </div>
        </div>

        <div class={styles.categoryRow}>
          <div class={styles.catGroup}>
            <span class={`eyebrow ${styles.catLabel}`} data-cat-label="">
              Powers
            </span>
            <div class={styles.catChips}>
              <Show when={props.record.axes.sanctuary_slot !== 'luck'}>
                <ClauseEditor axis="luck" />
              </Show>
              <ClauseEditor axis="command" />
              <ClauseEditor axis="sanctuary_slot" />
              <Show when={props.record.axes.sanctuary_slot !== 'none'}>
                <ClauseEditor axis="sanctuary_mode" />
              </Show>
              <Show when={props.record.axes.sanctuary_slot !== 'know-how'}>
                <ClauseEditor axis="know_how_override" />
              </Show>
              <ClauseEditor axis="side_hustle_mode" />
              <ClauseEditor axis="greed_reinvention" />
              <Show
                when={
                  props.record.axes.market_mode && props.record.axes.market_mode !== 'blind-deck'
                }
              >
                <ClauseEditor axis="creativity_mode" />
              </Show>
              <ClauseEditor axis="faith_mode" />
            </div>
          </div>
        </div>
      </div>

      <div class={styles.outcomeStrip} aria-label="Live ruleset outcome preview">
        <div class={styles.outcomeMetric}>
          <span class="eyebrow">AI Balance (eb5)</span>
          <div class={`${styles.outcomeValue} mono`}>
            <strong>{outcomeEb5().toFixed(1)}</strong>
            <Show when={outcomeAiCiHalf() !== null}>
              <span class={styles.outcomeCi}>±{outcomeAiCiHalf()!.toFixed(1)}</span>
            </Show>
            <Show when={outcomeDeltas()}>
              {(d) => (
                <span class={cx(d().dEb5 >= 0 ? 'delta-pos' : 'delta-neg', styles.outcomeDelta)}>
                  {formatSigned(d().dEb5, 1)}
                </span>
              )}
            </Show>
          </div>
        </div>

        <div class={styles.outcomeMetric}>
          <span class="eyebrow">Player Appeal (BGG v3)</span>
          <div class={`${styles.outcomeValue} mono`}>
            <strong>{outcomeBgg().toFixed(2)}</strong>
            <Show when={outcomeBggCiHalf() !== null}>
              <span class={styles.outcomeCi}>±{outcomeBggCiHalf()!.toFixed(2)}</span>
            </Show>
            <Show when={outcomeDeltas()}>
              {(d) => (
                <span class={cx(d().dBgg >= 0 ? 'delta-pos' : 'delta-neg', styles.outcomeDelta)}>
                  {formatSigned(d().dBgg, 2)}
                </span>
              )}
            </Show>
          </div>
        </div>

        <div class={styles.outcomeMetric}>
          <span class="eyebrow">Overall (Joint 5P)</span>
          <div class={`${styles.outcomeValue} mono`}>
            <strong>{outcomeJoint().toFixed(1)}</strong>
            <Show when={outcomeDeltas()}>
              {(d) => (
                <span class={cx(d().dJoint >= 0 ? 'delta-pos' : 'delta-neg', styles.outcomeDelta)}>
                  {formatSigned(d().dJoint, 1)}
                </span>
              )}
            </Show>
          </div>
        </div>

        <div class={styles.outcomeBadges}>
          <Show when={outcomeDeltas()}>
            {(d) => <span class={`${styles.outcomeRef} mono`}>{d().label}</span>}
          </Show>
          <Show
            when={isSurrogateOutcome()}
            fallback={<Badge>Measured · {outcomeRec().ai.avgN}g</Badge>}
          >
            <Badge tone="caution">Surrogate estimate · 0g</Badge>
          </Show>
          <Badge tone={outcomeRec().okAll && outcomeRec().coherent ? 'accent' : 'caution'}>
            {outcomeRec().okAll && outcomeRec().coherent ? 'Pass' : 'Fails checks'}
          </Badge>
          <Show when={props.targetOverrideActive}>
            <Badge tone="baseline">Target override</Badge>
          </Show>
        </div>
      </div>

      <div class={styles.commandRow}>
        <div class={styles.cmdGroup}>
          <Button
            active={props.bestAiTarget?.key === props.record.key}
            disabled={!props.bestAiTarget?.key}
            aria-pressed={props.bestAiTarget?.key === props.record.key ? 'true' : 'false'}
            title={
              props.bestAiTarget?.key === props.record.key
                ? 'Already viewing the top AI score in active filters'
                : (props.bestAiTarget?.title ?? 'Jump to highest AI score in active filters')
            }
            onClick={props.onJumpGlobalBest}
          >
            <Star size={12} strokeWidth={1.8} />
            <span>{props.bestAiTarget?.label ?? 'Best AI score'}</span>
            <Show when={props.bestAiTarget?.scoreText}>
              {(s) => <span class={`mono ${styles.cmdScore}`}>{s()}</span>}
            </Show>
          </Button>
          <Button
            active={props.bestAudienceTarget?.key === props.record.key}
            disabled={!props.bestAudienceTarget?.key}
            aria-pressed={props.bestAudienceTarget?.key === props.record.key ? 'true' : 'false'}
            title={
              props.bestAudienceTarget?.key === props.record.key
                ? 'Already viewing the top player appeal ruleset in active filters'
                : (props.bestAudienceTarget?.title ??
                  'Jump to highest player appeal ruleset in active filters')
            }
            onClick={props.onJumpBestAudience}
          >
            <Heart size={12} strokeWidth={1.8} />
            <span>{props.bestAudienceTarget?.label ?? 'Best player appeal'}</span>
            <Show when={props.bestAudienceTarget?.scoreText}>
              {(s) => <span class={`mono ${styles.cmdScore}`}>{s()}</span>}
            </Show>
          </Button>
          <Button
            active={props.bestTradeoffTarget?.key === props.record.key}
            disabled={!props.bestTradeoffTarget?.key}
            aria-pressed={props.bestTradeoffTarget?.key === props.record.key ? 'true' : 'false'}
            title={
              props.bestTradeoffTarget?.key === props.record.key
                ? 'Already viewing the best combined (2P–5P) trade-off in active filters'
                : (props.bestTradeoffTarget?.title ??
                  'Jump to best combined (2P–5P) AI + player appeal trade-off in active filters')
            }
            onClick={props.onJumpPareto}
          >
            <GitCommitHorizontal size={12} strokeWidth={1.8} />
            <span>{props.bestTradeoffTarget?.label ?? 'Best overall trade-off'}</span>
            <Show when={props.bestTradeoffTarget?.scoreText}>
              {(s) => <span class={`mono ${styles.cmdScore}`}>{s()}</span>}
            </Show>
          </Button>
        </div>

        <div class={styles.cmdGroup}>
          <Button variant={isPinned() ? 'baseline' : 'default'} onClick={props.onTogglePin}>
            <Show
              when={isPinned()}
              fallback={
                <>
                  <Pin size={12} strokeWidth={1.8} />
                  <span>{props.baseline ? 'Replace baseline' : 'Pin as baseline'}</span>
                </>
              }
            >
              <PinOff size={12} strokeWidth={1.8} />
              <span>Unpin baseline</span>
            </Show>
          </Button>

          <Button disabled={!props.canGoBack} onClick={props.onBack} title="Step back (Backspace)">
            <Undo2 size={12} strokeWidth={1.8} />
            <span>Back</span>
          </Button>
        </div>
      </div>
    </Plate>
  );
}
