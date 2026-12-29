import type { Facing, HexCoord, TilePos } from '@lablife/engine';
import { Check, FlipHorizontal2, RotateCcw, RotateCw, X } from '@lucide/solid';
import { createMemo, Show } from 'solid-js';
import styles from './HexBoard.module.css';

export type StagedHexOverlay =
  | {
      readonly kind: 'card';
      readonly coord: HexCoord;
      readonly confirmLabel: string;
      readonly canRotate: boolean;
      readonly onRotateLeft?: () => void;
      readonly onRotateRight?: () => void;
      readonly onConfirm: () => void;
      readonly onCancel: () => void;
    }
  | {
      readonly kind: 'deviance';
      readonly coord: HexCoord;
      readonly canRotateA?: boolean;
      readonly canRotateB?: boolean;
      readonly onRotateA: () => void;
      readonly onRotateB: () => void;
      readonly onConfirm: () => void;
      readonly onCancel: () => void;
    }
  | {
      readonly kind: 'tile';
      readonly pos: TilePos;
      readonly facing: Facing;
      readonly confirmLabel: string;
      readonly canFlip?: boolean;
      readonly onFlip: () => void;
      readonly onConfirm: () => void;
      readonly onCancel: () => void;
    };

export interface StagedActionToolbarProps {
  readonly overlay: StagedHexOverlay | null | undefined;
  readonly anchor: { readonly x: number; readonly y: number } | null;
}

export function StagedActionToolbar(props: StagedActionToolbarProps) {
  const stagedCardOverlay = createMemo(() =>
    props.overlay?.kind === 'card' ? props.overlay : null,
  );
  const stagedDevianceOverlay = createMemo(() =>
    props.overlay?.kind === 'deviance' ? props.overlay : null,
  );
  const stagedTileOverlay = createMemo(() =>
    props.overlay?.kind === 'tile' ? props.overlay : null,
  );

  return (
    <Show when={props.anchor}>
      {(anchor) => (
        <div
          class={styles.onBoardActionPill}
          style={{
            left: `${anchor().x.toFixed(1)}px`,
            top: `${anchor().y.toFixed(1)}px`,
          }}
          role="toolbar"
          aria-label="Staged action controls"
        >
          <Show when={stagedCardOverlay()}>
            {(cardOv) => (
              <>
                <Show when={cardOv().canRotate}>
                  <button
                    type="button"
                    class={styles.onBoardIconBtn}
                    title="Rotate counter-clockwise (Q)"
                    aria-label="Rotate counter-clockwise"
                    onClick={() => cardOv().onRotateLeft?.()}
                  >
                    <RotateCcw size={15} />
                  </button>
                  <button
                    type="button"
                    class={styles.onBoardIconBtn}
                    title="Rotate clockwise (E)"
                    aria-label="Rotate clockwise"
                    onClick={() => cardOv().onRotateRight?.()}
                  >
                    <RotateCw size={15} />
                  </button>
                </Show>
                <button
                  type="button"
                  class={styles.onBoardConfirmBtn}
                  onClick={() => cardOv().onConfirm()}
                >
                  <Check size={15} />
                  <span>{cardOv().confirmLabel}</span>
                </button>
                <button
                  type="button"
                  class={styles.onBoardIconBtn}
                  title="Cancel (Esc)"
                  aria-label="Cancel staged action"
                  onClick={() => cardOv().onCancel()}
                >
                  <X size={15} />
                </button>
              </>
            )}
          </Show>

          <Show when={stagedDevianceOverlay()}>
            {(devOv) => (
              <>
                <Show when={devOv().canRotateA ?? true}>
                  <button
                    type="button"
                    class={styles.onBoardTextBtn}
                    onClick={() => devOv().onRotateA()}
                  >
                    ↻ A
                  </button>
                </Show>
                <Show when={devOv().canRotateB ?? true}>
                  <button
                    type="button"
                    class={styles.onBoardTextBtn}
                    onClick={() => devOv().onRotateB()}
                  >
                    ↻ B
                  </button>
                </Show>
                <button
                  type="button"
                  class={styles.onBoardConfirmBtn}
                  onClick={() => devOv().onConfirm()}
                >
                  <Check size={15} />
                  <span>Confirm Swap</span>
                </button>
                <button
                  type="button"
                  class={styles.onBoardIconBtn}
                  aria-label="Cancel swap"
                  onClick={() => devOv().onCancel()}
                >
                  <X size={15} />
                </button>
              </>
            )}
          </Show>

          <Show when={stagedTileOverlay()}>
            {(tileOv) => (
              <>
                <Show when={tileOv().canFlip ?? true}>
                  <button
                    type="button"
                    class={styles.onBoardTextBtn}
                    onClick={() => tileOv().onFlip()}
                  >
                    <FlipHorizontal2 size={14} />
                    <span>Flip ({tileOv().facing})</span>
                  </button>
                </Show>
                <button
                  type="button"
                  class={styles.onBoardConfirmBtn}
                  onClick={() => tileOv().onConfirm()}
                >
                  <Check size={15} />
                  <span>{tileOv().confirmLabel}</span>
                </button>
                <button
                  type="button"
                  class={styles.onBoardIconBtn}
                  aria-label="Cancel explorer placement"
                  onClick={() => tileOv().onCancel()}
                >
                  <X size={15} />
                </button>
              </>
            )}
          </Show>
        </div>
      )}
    </Show>
  );
}
