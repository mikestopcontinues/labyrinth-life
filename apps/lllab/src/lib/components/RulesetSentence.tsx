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
  isDecoupledTargetRecord,
  monotonicDirectionLabel,
  targetsEqual,
  type TargetOverrideMap,
} from '~/lib/domain/targetOverrides';
import styles from './RulesetSentence.module.css';

const PLAYERS = [2, 3, 4, 5, 6] as const;

export interface JumpTargetMeta {
  readonly key: string | null;
  readonly scoreText: string | null;
  readonly label?: string;
  readonly title?: string;
}

export interface RulesetSentenceProps {
  record: JointRecord;
  baseline: JointRecord | null;
  detail?: JointConfigDetail | null;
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
    props.metric === 'coalition' || props.metric === 'cqrBgg'
      ? 3
      : props.metric === 'teachMin'
        ? 2
        : 1,
  );
  const rowByAxis = createMemo(() => new Map(props.ladder.map((r) => [r.axis, r])));
  const targetOpt = createMemo(() => getRecordTargetOpt(props.record, props.detail));
  const decoupledTargets = createMemo(() => isDecoupledTargetRecord(props.record, props.detail));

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
      if (cells.length >= 5) {
        return PLAYERS.map((p) => ov[p] ?? cells.find((c) => c.p === p)?.t ?? 18);
      }
      return [24, 20, 18, 16, 15];
    });

    const isOverridden = createMemo(() => {
      const opt = targetOpt();
      if (!opt) return false;
      return !targetsEqual(activeVec(), opt.optimal);
    });

    const anyAtBound = createMemo(() => Boolean(targetOpt()?.atBounds.some(Boolean)));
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
          title="Per-player-count point targets (2P–6P) — click to inspect or override independently"
        >
          <span class={styles.clausePre}>Targets</span>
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
              <span class="eyebrow">Point Targets (2P–6P Independent)</span>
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
                          <span class="mark-tag mark-tag-caution">bound</span>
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
                <button
                  type="button"
                  class="btn"
                  onClick={() => {
                    props.onApplyMonotonic?.();
                  }}
                >
                  Monotonic ({monotonicDirectionLabel(targetOpt()!.monotonic)})
                </button>
              </Show>
              <Show when={isOverridden() && props.onResetTargets}>
                <button
                  type="button"
                  class="btn"
                  onClick={() => {
                    props.onResetTargets?.();
                  }}
                >
                  Reset to T*
                </button>
              </Show>
              <Show when={props.onFocusTargetCurves}>
                <button
                  type="button"
                  class="btn btn-active"
                  onClick={() => {
                    setOpen(false);
                    props.onFocusTargetCurves?.();
                  }}
                >
                  View curves ↓
                </button>
              </Show>
            </div>
          </Popover.Content>
        </Popover.Portal>
      </Popover.Root>
    );
  }

  function ClauseEditor(clauseProps: {
    axis: EditableAxisKey;
    prefix?: string;
    compact?: boolean;
  }) {
    const [open, setOpen] = createSignal(false);
    const row = () => rowByAxis().get(clauseProps.axis);
    const val = () => readRecordAxisValue(props.record, clauseProps.axis);
    const descriptor = EDITABLE_AXES.find((a) => a.key === clauseProps.axis);
    const swatch = () => descriptor?.powerSwatch?.(val()) ?? null;

    return (
      <Popover.Root open={open()} onOpenChange={setOpen} placement="bottom-start" gutter={6}>
        <Popover.Trigger class={styles.clauseBtn} title={descriptor?.description}>
          <Show when={clauseProps.prefix}>
            {(pre) => <span class={styles.clausePre}>{pre()}</span>}
          </Show>
          <Show when={swatch()}>
            {(sw) => <i class="power-swatch" style={{ background: sw() }} />}
          </Show>
          <span>
            {clauseProps.compact
              ? formatCompactAxisValue(clauseProps.axis, val())
              : formatAxisValue(clauseProps.axis, val())}
          </span>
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
                          props.epoch === 'v9'
                            ? 'Not included in the v9 search grid (switch to v7/v8 Archive to inspect earlier runs)'
                            : 'Not tested from this ruleset'
                        }
                      >
                        <span>{formatAxisValue(clauseProps.axis, item.value)}</span>
                        <span class="mono">
                          {props.epoch === 'v9' ? 'not in v9' : 'not tested'}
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
                                  <span
                                    class="low-conf-mark"
                                    title={tooltip()}
                                    aria-label="Low confidence"
                                  >
                                    ◌
                                  </span>{' '}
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
    <section class={`${styles.sentenceBar} plate`} aria-label="Active ruleset controls">
      <div class={styles.clauseGrid}>
        <div class={styles.clauseRow}>
          <span class={`eyebrow ${styles.rowTag}`}>Structure</span>
          <ClauseEditor axis="board" prefix="Board" />
          <ClauseEditor axis="turn_order" prefix="Turn" />
          <ClauseEditor axis="move_steps" prefix="Steps" compact />
          <ClauseEditor axis="power_use" prefix="Power" compact />
          <ClauseEditor axis="hazards" prefix="Hazards" compact />
          <ClauseEditor axis="void_rule" prefix="Void" />
          <ClauseEditor axis="goal_swap" prefix="Swap" compact />
          <ClauseEditor axis="fresh_hex" prefix="Fresh hex" compact />
          <ClauseEditor axis="hazard_move" prefix="Hit" />
        </div>
        <div class={styles.clauseRow}>
          <span class={`eyebrow ${styles.rowTag}`}>Powers</span>
          <ClauseEditor axis="luck" prefix="Luck" />
          <ClauseEditor axis="sanctuary_slot" prefix="Sanctuary" />
          <ClauseEditor axis="sanctuary_mode" prefix="Scope" />
          <ClauseEditor axis="command" prefix="Command" />
          <ClauseEditor axis="know_how_override" prefix="Know-How" />
          <ClauseEditor axis="deck_exhaustion" prefix="Deck" />
          <Show
            when={decoupledTargets()}
            fallback={<ClauseEditor axis="target_offset" prefix="Target" compact />}
          >
            <TargetChipEditor />
          </Show>
        </div>
      </div>

      <div class={styles.commandRow}>
        <div class={styles.cmdGroup}>
          <button
            type="button"
            class={cx('btn', props.bestAiTarget?.key === props.record.key && 'btn-active')}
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
          </button>
          <button
            type="button"
            class={cx('btn', props.bestAudienceTarget?.key === props.record.key && 'btn-active')}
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
          </button>
          <button
            type="button"
            class={cx('btn', props.bestTradeoffTarget?.key === props.record.key && 'btn-active')}
            disabled={!props.bestTradeoffTarget?.key}
            aria-pressed={props.bestTradeoffTarget?.key === props.record.key ? 'true' : 'false'}
            title={
              props.bestTradeoffTarget?.key === props.record.key
                ? 'Already viewing the best combined (2P–6P) trade-off in active filters'
                : (props.bestTradeoffTarget?.title ??
                  'Jump to best combined (2P–6P) AI + player appeal trade-off in active filters')
            }
            onClick={props.onJumpPareto}
          >
            <GitCommitHorizontal size={12} strokeWidth={1.8} />
            <span>{props.bestTradeoffTarget?.label ?? 'Best overall trade-off'}</span>
            <Show when={props.bestTradeoffTarget?.scoreText}>
              {(s) => <span class={`mono ${styles.cmdScore}`}>{s()}</span>}
            </Show>
          </button>
        </div>

        <div class={styles.cmdGroup}>
          <button
            type="button"
            class={cx('btn', isPinned() && 'btn-baseline')}
            onClick={props.onTogglePin}
          >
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
          </button>

          <button
            type="button"
            class="btn"
            disabled={!props.canGoBack}
            onClick={props.onBack}
            title="Step back (Backspace)"
          >
            <Undo2 size={12} strokeWidth={1.8} />
            <span>Back</span>
          </button>
        </div>
      </div>
    </section>
  );
}
