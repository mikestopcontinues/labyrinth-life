import { ChevronRight } from '@lucide/solid';
import { Show } from 'solid-js';
import type { JSX } from '@solidjs/web';
import { cx } from '~/lib/client/cx';
import styles from './Disclosure.module.css';

export interface DisclosureProps {
  readonly id?: string;
  readonly title: JSX.Element;
  readonly summary?: JSX.Element;
  readonly open?: boolean;
  readonly defaultOpen?: boolean;
  readonly class?: string;
  readonly onToggle?: (open: boolean) => void;
  readonly children: JSX.Element;
}

/**
 * Calm editorial progressive-disclosure section backed by native `<details>`/`<summary>`.
 * Supports both uncontrolled (`defaultOpen`) and controlled (`open` + `onToggle`) usage.
 */
export function Disclosure(props: DisclosureProps) {
  return (
    <details
      id={props.id}
      class={cx(styles.details, props.class)}
      open={props.open !== undefined ? props.open : props.defaultOpen}
      onToggle={(e) => props.onToggle?.(e.currentTarget.open)}
    >
      <summary class={styles.summary}>
        <ChevronRight size={14} strokeWidth={1.9} class={styles.chevron} aria-hidden="true" />
        <span class={styles.title}>{props.title}</span>
        <Show when={props.summary}>{(sub) => <span class={styles.meta}>{sub()}</span>}</Show>
      </summary>
      <div class={styles.content}>{props.children}</div>
    </details>
  );
}
