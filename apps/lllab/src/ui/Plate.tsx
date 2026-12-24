import { Show } from 'solid-js';
import type { JSX } from '@solidjs/web';
import { cx } from '~/lib/client/cx';
import styles from './Plate.module.css';

export type PlateVariant = 'default' | 'soft' | 'danger';

export interface PlateProps {
  id?: string;
  role?: JSX.AriaAttributes['role'];
  'aria-label'?: string;
  variant?: PlateVariant;
  class?: string;
  children: JSX.Element;
}

const VARIANT_CLASS: Record<PlateVariant, string | undefined> = {
  default: undefined,
  soft: styles.soft,
  danger: styles.danger,
};

export function Plate(props: PlateProps) {
  return (
    <section
      id={props.id}
      role={props.role}
      aria-label={props['aria-label']}
      class={cx(styles.plate, VARIANT_CLASS[props.variant ?? 'default'], props.class)}
    >
      {props.children}
    </section>
  );
}

export interface PlateHeaderProps {
  number?: string;
  title: JSX.Element;
  caption?: JSX.Element;
  controls?: JSX.Element;
  stacked?: boolean;
  class?: string;
}

export function PlateHeader(props: PlateHeaderProps) {
  return (
    <header class={cx(styles.header, props.stacked && styles.headerStacked, props.class)}>
      <div class={styles.headerCopy}>
        <h2 class={styles.headerTitle}>
          <Show when={props.number}>
            {(num) => (
              <>
                <span class={styles.headerNum}>{num()}</span>
                <span class={styles.headerSep}>·</span>
              </>
            )}
          </Show>
          {props.title}
        </h2>
        <Show when={props.caption}>{(cap) => <p class={styles.headerCaption}>{cap()}</p>}</Show>
      </div>
      <Show when={props.controls}>
        {(ctrl) => <div class={styles.headerControls}>{ctrl()}</div>}
      </Show>
    </header>
  );
}

export interface PlateBodyProps {
  flush?: boolean;
  dense?: boolean;
  class?: string;
  children: JSX.Element;
}

export function PlateBody(props: PlateBodyProps) {
  return (
    <div
      class={cx(
        styles.body,
        props.dense && styles.bodyDense,
        props.flush && styles.bodyFlush,
        props.class,
      )}
    >
      {props.children}
    </div>
  );
}

export interface PlateFooterProps {
  class?: string;
  children: JSX.Element;
}

export function PlateFooter(props: PlateFooterProps) {
  return <footer class={cx(styles.footer, props.class)}>{props.children}</footer>;
}
