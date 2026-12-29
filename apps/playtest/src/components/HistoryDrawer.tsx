import { ChevronLeft, ChevronRight, SkipBack, X } from '@lucide/solid';
import { For, Show } from 'solid-js';
import type { TableHistoryViewState } from '../controllers/tableSessionAdapter';
import styles from './HistoryDrawer.module.css';

export type HistoryDrawerProps = {
  readonly open: boolean;
  readonly state: TableHistoryViewState;
  readonly historyLength: number;
  readonly replayIndex: number | null;
  readonly onSetReplayIndex?: (index: number | null) => void;
  readonly onClose: () => void;
};

export function HistoryDrawer(props: HistoryDrawerProps) {
  const currentStep = () => (props.replayIndex === null ? props.historyLength : props.replayIndex);

  const stepTo = (next: number) => {
    if (!props.onSetReplayIndex) return;
    const clamped = Math.max(0, Math.min(props.historyLength, next));
    props.onSetReplayIndex(clamped >= props.historyLength ? null : clamped);
  };

  return (
    <Show when={props.open}>
      <aside class={styles.drawer} aria-label="Turn history and replay">
        <header class={styles.drawerHeader}>
          <div>
            <h2>Turn Log</h2>
            <span class={styles.meta}>{props.state.rulesetName}</span>
          </div>
          <button
            type="button"
            class={styles.closeBtn}
            aria-label="Close turn log"
            onClick={props.onClose}
          >
            <X size={16} />
          </button>
        </header>

        <Show when={props.historyLength > 0 && props.onSetReplayIndex}>
          <div class={styles.replayBar} aria-label="Turn history replay">
            <div class={styles.replayControls}>
              <button
                type="button"
                class={styles.replayBtn}
                title="First recorded step"
                aria-label="First recorded step"
                disabled={currentStep() <= 0}
                onClick={() => stepTo(0)}
              >
                <SkipBack size={13} />
              </button>
              <button
                type="button"
                class={styles.replayBtn}
                title="Previous step"
                aria-label="Previous step"
                disabled={currentStep() <= 0}
                onClick={() => stepTo(currentStep() - 1)}
              >
                <ChevronLeft size={14} />
              </button>
              <input
                type="range"
                class={styles.replaySlider}
                min="0"
                max={props.historyLength}
                value={currentStep()}
                aria-label="Replay step scrubber"
                onInput={(e) => stepTo(Number(e.currentTarget.value))}
              />
              <button
                type="button"
                class={styles.replayBtn}
                title="Next step"
                aria-label="Next step"
                disabled={props.replayIndex === null}
                onClick={() => stepTo(currentStep() + 1)}
              >
                <ChevronRight size={14} />
              </button>
              <button
                type="button"
                class={`${styles.replayLiveBtn}${props.replayIndex !== null ? ` ${styles.isScrubbing}` : ''}`}
                disabled={props.replayIndex === null}
                onClick={() => props.onSetReplayIndex?.(null)}
              >
                Live
              </button>
            </div>
            <div class={styles.replayMeta}>
              {props.replayIndex === null
                ? `Live · ${props.historyLength} steps recorded`
                : `Step ${props.replayIndex + 1} / ${props.historyLength + 1} · Turn ${props.state.turn}`}
            </div>
          </div>
        </Show>

        <ol class={styles.eventLog}>
          <For each={props.state.events.slice(-60).toReversed()}>
            {(ev) => (
              <li class={`${styles.logItem}${ev.fizzled ? ` ${styles.isFizzle}` : ''}`}>
                <span class={styles.logTurn}>T{ev.turn}</span>
                <span>{ev.summary}</span>
              </li>
            )}
          </For>
        </ol>
      </aside>
    </Show>
  );
}
