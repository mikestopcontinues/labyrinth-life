export type BadgeTone = 'neutral' | 'accent' | 'baseline' | 'caution' | 'danger';
export type ButtonVariant = 'default' | 'primary' | 'quiet' | 'baseline' | 'danger';
export type ButtonSize = 'sm' | 'md';
export type PlateVariant = 'default' | 'soft' | 'danger';
export type MetricTileTone = 'default' | 'accent' | 'caution' | 'danger';

export interface SegmentedOption<T extends string = string> {
  readonly value: T;
  readonly label: string;
  readonly title?: string;
}
