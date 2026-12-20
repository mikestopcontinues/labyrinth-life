import * as Popover from '@kobalte/core/popover';
import {
  ChevronDown,
  Compass,
  GitCommitHorizontal,
  Pin,
  PinOff,
  Star,
  Undo2,
} from '@lucide/solid';
import { createMemo, createSignal, For, Show } from 'solid-js';
import { cx } from '$lib/client/cx';
import {
  formatSigned,
  type DeltaMetricKey,
  type DialLadderRow,
  type LandscapeIndex,
} from '$lib/domain/landscape';
import {
  EDITABLE_AXES,
  formatAxisValue,
  formatCompactAxisValue,
  readRecordAxisValue,
  type EditableAxisKey,
} from '$lib/domain/ruleset';
import type { JointRecord } from '$lib/domain/schemas';
import styles from './RulesetSentence.module.css';

export interface RulesetSentenceProps {
  record: JointRecord;
  baseline: JointRecord | null;
  ladder: readonly DialLadderRow[];
  index: LandscapeIndex;
  metric: DeltaMetricKey;
  canGoBack: boolean;
  onSelect: (key: string) => void;
  onBack: () => void;
  onTogglePin: () => void;
  onJumpGlobalBest: () => void;
  onJumpPareto: () => void;
  onJumpTopPeak: () => void;
}

export function RulesetSentence(props: RulesetSentenceProps) {
  const isPinned = createMemo(() => props.baseline?.key === props.record.key);
  const higherIsBetter = createMemo(
    () => props.metric !== 'lossPct' && props.metric !== 'teachMin',
  );
  const decimals = createMemo(() =>
    props.metric === 'coalition' ? 3 : props.metric === 'teachMin' ? 2 : 1,
  );
  const rowByAxis = createMemo(() => new Map(props.ladder.map((r) => [r.axis, r])));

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
                      <div class={`${styles.popItem} ${styles.isUnsim}`}>
                        <span>{formatAxisValue(clauseProps.axis, item.value)}</span>
                        <span class="mono">unsimulated</span>
                      </div>
                    }
                  >
                    {(rec) => {
                      const good = () =>
                        item.delta !== null &&
                        Math.abs(item.delta) > 0.001 &&
                        (higherIsBetter() ? item.delta > 0 : item.delta < 0);
                      const bad = () =>
                        item.delta !== null &&
                        Math.abs(item.delta) > 0.001 &&
                        (higherIsBetter() ? item.delta < 0 : item.delta > 0);
                      return (
                        <button
                          type="button"
                          class={cx(styles.popItem, item.isCurrent && styles.isCur)}
                          onClick={() => {
                            props.onSelect(rec().key);
                            setOpen(false);
                          }}
                        >
                          <span class={styles.popName}>
                            {formatAxisValue(clauseProps.axis, item.value)}
                            <Show when={!rec().coherent || !rec().okAll}>
                              <span class={styles.popFlag}>excl</span>
                            </Show>
                          </span>
                          <span class={`${styles.popMeta} mono`}>
                            <Show
                              when={!item.isCurrent}
                              fallback="current"
                            >
                              <Show when={item.delta !== null}>
                                <span
                                  class={cx(good() && 'delta-pos', bad() && 'delta-neg')}
                                >
                                  {formatSigned(item.delta!, decimals())}
                                </span>
                                {` · N=${rec().ai.avgN}`}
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
          <ClauseEditor axis="hazards" prefix="Hazards" compact />
          <ClauseEditor axis="void_rule" prefix="Void" />
          <ClauseEditor axis="hazard_move" prefix="Hit" />
        </div>
        <div class={styles.clauseRow}>
          <span class={`eyebrow ${styles.rowTag}`}>Powers</span>
          <ClauseEditor axis="luck" prefix="Luck" />
          <ClauseEditor axis="sanctuary_slot" prefix="Sanc" />
          <ClauseEditor axis="sanctuary_mode" prefix="Scope" />
          <ClauseEditor axis="command" prefix="Cmd" />
          <ClauseEditor axis="know_how_override" prefix="KH" />
          <ClauseEditor axis="deck_exhaustion" prefix="Deck" />
          <ClauseEditor axis="target_offset" prefix="Target" compact />
        </div>
      </div>

      <div class={styles.commandRow}>
        <div class={styles.cmdGroup}>
          <button type="button" class="btn" onClick={props.onJumpGlobalBest}>
            <Star size={12} strokeWidth={1.8} />
            <span>Global best</span>
          </button>
          <button type="button" class="btn" onClick={props.onJumpTopPeak}>
            <Compass size={12} strokeWidth={1.8} />
            <span>Top local peak</span>
          </button>
          <button type="button" class="btn" onClick={props.onJumpPareto}>
            <GitCommitHorizontal size={12} strokeWidth={1.8} />
            <span>Best joint Pareto</span>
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
