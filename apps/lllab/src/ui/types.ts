import type { Snippet } from 'svelte';

export type BadgeTone = 'neutral' | 'accent' | 'baseline' | 'caution' | 'danger';
export type ButtonVariant = 'default' | 'primary' | 'quiet' | 'baseline' | 'danger';
export type ButtonSize = 'sm' | 'md';
export type PlateVariant = 'default' | 'soft' | 'danger';
export type MetricTileTone = 'default' | 'accent' | 'caution' | 'danger';

export interface SelectOption<T extends string = string> {
  readonly value: T;
  readonly label: string;
  readonly disabled?: boolean;
}

export interface SegmentedOption<T extends string = string> {
  readonly value: T;
  readonly label: string;
  readonly title?: string;
}

export interface DataTableColumn<T> {
  readonly key: string;
  readonly label: string;
  readonly numeric?: boolean;
  readonly title?: string;
  readonly cell?: (row: T, index: number) => string;
  readonly header?: Snippet;
}
