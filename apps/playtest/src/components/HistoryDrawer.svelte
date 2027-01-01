<script lang="ts">
  import ChevronLeft from '@lucide/svelte/icons/chevron-left';
  import ChevronRight from '@lucide/svelte/icons/chevron-right';
  import SkipBack from '@lucide/svelte/icons/skip-back';
  import X from '@lucide/svelte/icons/x';
  import type { TableHistoryViewState } from '../controllers/tableSessionAdapter';
  import styles from './HistoryDrawer.module.css';

  interface Props {
    readonly open: boolean;
    readonly state: TableHistoryViewState;
    readonly historyLength: number;
    readonly replayIndex: number | null;
    readonly onSetReplayIndex?: (index: number | null) => void;
    readonly onClose: () => void;
  }

  let {
    open,
    state: historyState,
    historyLength,
    replayIndex,
    onSetReplayIndex,
    onClose,
  }: Props = $props();

  const currentStep = $derived(replayIndex === null ? historyLength : replayIndex);
  const recentEvents = $derived(historyState.events.slice(-60).toReversed());

  function stepTo(next: number): void {
    if (!onSetReplayIndex) return;
    const clamped = Math.max(0, Math.min(historyLength, next));
    onSetReplayIndex(clamped >= historyLength ? null : clamped);
  }
</script>

{#if open}
  <aside class={styles.drawer} aria-label="Turn history and replay" data-playtest-overlay="true">
    <header class={styles.drawerHeader}>
      <div>
        <h2>Turn Log</h2>
        <span class={styles.meta}>{historyState.rulesetName}</span>
      </div>
      <button type="button" class={styles.closeBtn} aria-label="Close turn log" onclick={onClose}>
        <X size={16} />
      </button>
    </header>

    {#if historyLength > 0 && onSetReplayIndex}
      <div class={styles.replayBar} aria-label="Turn history replay">
        <div class={styles.replayControls}>
          <button
            type="button"
            class={styles.replayBtn}
            title="First recorded step"
            aria-label="First recorded step"
            disabled={currentStep <= 0}
            onclick={() => stepTo(0)}
          >
            <SkipBack size={13} />
          </button>
          <button
            type="button"
            class={styles.replayBtn}
            title="Previous step"
            aria-label="Previous step"
            disabled={currentStep <= 0}
            onclick={() => stepTo(currentStep - 1)}
          >
            <ChevronLeft size={14} />
          </button>
          <input
            type="range"
            class={styles.replaySlider}
            min="0"
            max={historyLength}
            value={currentStep}
            aria-label="Replay step scrubber"
            oninput={(e) => stepTo(Number(e.currentTarget.value))}
          />
          <button
            type="button"
            class={styles.replayBtn}
            title="Next step"
            aria-label="Next step"
            disabled={replayIndex === null}
            onclick={() => stepTo(currentStep + 1)}
          >
            <ChevronRight size={14} />
          </button>
          <button
            type="button"
            class={[styles.replayLiveBtn, { [styles.isScrubbing ?? '']: replayIndex !== null }]}
            disabled={replayIndex === null}
            onclick={() => onSetReplayIndex(null)}
          >
            Live
          </button>
        </div>
        <div class={styles.replayMeta}>
          {replayIndex === null
            ? `Live · ${String(historyLength)} steps recorded`
            : `Step ${String(replayIndex + 1)} / ${String(historyLength + 1)} · Turn ${String(historyState.turn)}`}
        </div>
      </div>
    {/if}

    <ol class={styles.eventLog}>
      {#each recentEvents as ev (ev.seq)}
        <li class={[styles.logItem, { [styles.isFizzle ?? '']: Boolean(ev.fizzled) }]}>
          <span class={styles.logTurn}>T{ev.turn}</span>
          <span>{ev.summary}</span>
        </li>
      {/each}
    </ol>
  </aside>
{/if}
