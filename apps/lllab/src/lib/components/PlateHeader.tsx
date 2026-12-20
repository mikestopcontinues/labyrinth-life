import { Show } from 'solid-js';
import type { JSX } from '@solidjs/web';
import styles from './PlateHeader.module.css';

export interface PlateHeaderProps {
  number?: string;
  title: string;
  caption?: string;
  controls?: JSX.Element;
}

export function PlateHeader(props: PlateHeaderProps) {
  return (
    <header class={styles.plateHead}>
      <div class={styles.plateCopy}>
        <h2 class={styles.plateTitle}>
          <Show when={props.number}>
            {(num) => (
              <>
                <span class={`${styles.plateNum} mono`}>{num()}</span>
                <span class={styles.plateSep}>·</span>
              </>
            )}
          </Show>
          {props.title}
        </h2>
        <Show when={props.caption}>
          {(cap) => <p class={styles.plateCaption}>{cap()}</p>}
        </Show>
      </div>
      <Show when={props.controls}>
        {(ctrl) => <div class={styles.plateControls}>{ctrl()}</div>}
      </Show>
    </header>
  );
}
