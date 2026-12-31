<script lang="ts">
  import Check from '@lucide/svelte/icons/check';
  import FlipHorizontal2 from '@lucide/svelte/icons/flip-horizontal-2';
  import RotateCcw from '@lucide/svelte/icons/rotate-ccw';
  import RotateCw from '@lucide/svelte/icons/rotate-cw';
  import X from '@lucide/svelte/icons/x';
  import styles from './HexBoard.module.css';
  import type { StagedHexOverlay } from './stagedOverlayTypes';

  interface Props {
    readonly overlay: StagedHexOverlay | null | undefined;
    readonly anchor: { readonly x: number; readonly y: number } | null;
  }

  let { overlay, anchor }: Props = $props();
</script>

{#if anchor && overlay}
  <div
    class={styles.onBoardActionPill}
    style:left={`${anchor.x.toFixed(1)}px`}
    style:top={`${anchor.y.toFixed(1)}px`}
    role="toolbar"
    aria-label="Staged action controls"
  >
    {#if overlay.kind === 'card'}
      {#if overlay.canRotate}
        <button
          type="button"
          class={styles.onBoardIconBtn}
          title="Rotate counter-clockwise (Q)"
          aria-label="Rotate counter-clockwise"
          onclick={() => overlay.onRotateLeft?.()}
        >
          <RotateCcw size={15} />
        </button>
        <button
          type="button"
          class={styles.onBoardIconBtn}
          title="Rotate clockwise (E)"
          aria-label="Rotate clockwise"
          onclick={() => overlay.onRotateRight?.()}
        >
          <RotateCw size={15} />
        </button>
      {/if}
      <button type="button" class={styles.onBoardConfirmBtn} onclick={() => overlay.onConfirm()}>
        <Check size={15} />
        <span>{overlay.confirmLabel}</span>
      </button>
      <button
        type="button"
        class={styles.onBoardIconBtn}
        title="Cancel (Esc)"
        aria-label="Cancel staged action"
        onclick={() => overlay.onCancel()}
      >
        <X size={15} />
      </button>
    {:else if overlay.kind === 'deviance'}
      {#if overlay.canRotateA ?? true}
        <button type="button" class={styles.onBoardTextBtn} onclick={() => overlay.onRotateA()}>
          ↻ A
        </button>
      {/if}
      {#if overlay.canRotateB ?? true}
        <button type="button" class={styles.onBoardTextBtn} onclick={() => overlay.onRotateB()}>
          ↻ B
        </button>
      {/if}
      <button type="button" class={styles.onBoardConfirmBtn} onclick={() => overlay.onConfirm()}>
        <Check size={15} />
        <span>Confirm Swap</span>
      </button>
      <button
        type="button"
        class={styles.onBoardIconBtn}
        aria-label="Cancel swap"
        onclick={() => overlay.onCancel()}
      >
        <X size={15} />
      </button>
    {:else}
      {#if overlay.canFlip ?? true}
        <button type="button" class={styles.onBoardTextBtn} onclick={() => overlay.onFlip()}>
          <FlipHorizontal2 size={14} />
          <span>Flip ({overlay.facing})</span>
        </button>
      {/if}
      <button type="button" class={styles.onBoardConfirmBtn} onclick={() => overlay.onConfirm()}>
        <Check size={15} />
        <span>{overlay.confirmLabel}</span>
      </button>
      <button
        type="button"
        class={styles.onBoardIconBtn}
        aria-label="Cancel explorer placement"
        onclick={() => overlay.onCancel()}
      >
        <X size={15} />
      </button>
    {/if}
  </div>
{/if}
