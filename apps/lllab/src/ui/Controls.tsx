import { For, Show } from 'solid-js';
import type { JSX } from '@solidjs/web';
import { cx } from '~/lib/client/cx';
import styles from './Controls.module.css';

export interface SelectProps {
  id?: string;
  name?: string;
  value?: string;
  disabled?: boolean;
  title?: string;
  'aria-label'?: string;
  class?: string;
  onChange?: JSX.EventHandlerUnion<HTMLSelectElement, Event>;
  children: JSX.Element;
}

export function Select(props: SelectProps) {
  return (
    <select
      id={props.id}
      name={props.name}
      value={props.value}
      disabled={props.disabled}
      title={props.title}
      aria-label={props['aria-label']}
      class={cx(styles.select, props.class)}
      onChange={props.onChange}
    >
      {props.children}
    </select>
  );
}

export interface TextInputProps {
  id?: string;
  name?: string;
  type?: 'text' | 'search' | 'number';
  value?: string | number;
  placeholder?: string;
  min?: number | string;
  max?: number | string;
  step?: number | string;
  disabled?: boolean;
  title?: string;
  'aria-label'?: string;
  class?: string;
  onInput?: JSX.EventHandlerUnion<HTMLInputElement, InputEvent>;
  onChange?: JSX.EventHandlerUnion<HTMLInputElement, Event>;
  onKeyDown?: JSX.EventHandlerUnion<HTMLInputElement, KeyboardEvent>;
}

export function TextInput(props: TextInputProps) {
  return (
    <input
      id={props.id}
      name={props.name}
      type={props.type ?? 'text'}
      value={props.value}
      placeholder={props.placeholder}
      min={props.min}
      max={props.max}
      step={props.step}
      disabled={props.disabled}
      title={props.title}
      aria-label={props['aria-label']}
      class={cx(styles.input, props.class)}
      onInput={props.onInput}
      onChange={props.onChange}
      onKeyDown={props.onKeyDown}
    />
  );
}

export interface FilterBarProps {
  'aria-label'?: string;
  meta?: JSX.Element;
  class?: string;
  children: JSX.Element;
}

export function FilterBar(props: FilterBarProps) {
  return (
    <div class={cx(styles.filterBar, props.class)} aria-label={props['aria-label']}>
      {props.children}
      <Show when={props.meta}>{(m) => <span class={styles.filterMeta}>{m()}</span>}</Show>
    </div>
  );
}

export interface SegmentedOption<T extends string> {
  readonly value: T;
  readonly label: string;
  readonly title?: string;
}

export interface SegmentedControlProps<T extends string> {
  'aria-label': string;
  value: T;
  options: readonly SegmentedOption<T>[];
  onChange: (value: T) => void;
  class?: string;
}

export function SegmentedControl<T extends string>(props: SegmentedControlProps<T>) {
  return (
    <div class={cx(styles.segmented, props.class)} role="group" aria-label={props['aria-label']}>
      <For each={props.options}>
        {(opt) => (
          <button
            type="button"
            class={cx(styles.segOption, props.value === opt.value && styles.segActive)}
            aria-pressed={props.value === opt.value ? 'true' : 'false'}
            title={opt.title}
            onClick={() => props.onChange(opt.value)}
          >
            {opt.label}
          </button>
        )}
      </For>
    </div>
  );
}
