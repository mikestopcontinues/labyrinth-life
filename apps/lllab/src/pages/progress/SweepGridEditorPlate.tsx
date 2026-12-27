import { Check } from '@lucide/solid';
import { For, Show } from 'solid-js';
import { cx } from '~/lib/client/cx';
import { formatCompactAxisValue } from '~/lib/domain/ruleset';
import {
  SWEEP_AXIS_META,
  TARGET_RANGE_MAX_BOUND,
  TARGET_RANGE_MIN_BOUND,
  type computeBoardWeightSplit,
  type computeSweepStats,
  type NonTargetSweepAxisKey,
  type SweepAxisMeta,
  type SweepConfig,
  type TargetRange,
} from '~/lib/domain/sweep';
import { Button, Plate, PowerSwatch } from '~/ui';
import styles from '../ProgressPage.module.css';
import { readAxisValues } from './progressCharts';

const AXIS_GROUPS: readonly {
  readonly key: SweepAxisMeta['group'];
  readonly num: string;
  readonly title: string;
}[] = [
  { key: 'turn', num: '#02', title: 'Board & Turn' },
  { key: 'hazards', num: '#03', title: 'Hazards' },
  { key: 'void', num: '#04', title: 'Void & Market' },
  { key: 'powers', num: '#05', title: 'Powers' },
];

const CAP_PRESETS = [36, 60, 120, 180, 240] as const;

interface AxisCardProps {
  meta: SweepAxisMeta;
  draft: SweepConfig;
  stats: ReturnType<typeof computeSweepStats>;
  onToggleAxisOption: (axis: NonTargetSweepAxisKey, value: string) => void;
}

function AxisCard(props: AxisCardProps) {
  const selected = () => readAxisValues(props.draft.axes, props.meta.key);
  const isDimmed = () =>
    (props.meta.key === 'sanctuary_mode' && !props.stats.usesSanctuaryMode) ||
    (props.meta.key === 'know_how_override' && !props.stats.usesKnowHow) ||
    (props.meta.key === 'goal_swap' && !props.stats.usesGoalSwap) ||
    (props.meta.key === 'luck' && !props.stats.usesLuck) ||
    (props.meta.key === 'creativity_mode' && !props.stats.usesCreativityMode);

  return (
    <Plate class={cx(styles.axisCard, isDimmed() && styles.isDimmed)}>
      <header class={styles.axisHead}>
        <h3>{props.meta.label}</h3>
      </header>

      <Show when={isDimmed()}>
        <div class={styles.dimBanner}>
          {props.meta.key === 'sanctuary_mode'
            ? 'Applies when Sanctuary replaces Know-How, Luck, or Deviance.'
            : props.meta.key === 'goal_swap'
              ? 'Applies when Void = Optional goal swap.'
              : props.meta.key === 'luck'
                ? 'Applies when Sanctuary does not replace Luck.'
                : props.meta.key === 'creativity_mode'
                  ? 'Applies when Open Market (2 or 3) is active.'
                  : 'Applies when Know-How remains in the deck.'}
        </div>
      </Show>

      <div class={styles.optGrid}>
        <For each={props.meta.options}>
          {(opt) => {
            const checked = () => selected().includes(opt.value);
            return (
              <button
                type="button"
                role="checkbox"
                aria-checked={checked() ? 'true' : 'false'}
                class={cx(styles.optTile, checked() && styles.isChecked)}
                onClick={() => props.onToggleAxisOption(props.meta.key, opt.value)}
              >
                <span class={styles.optCheck} aria-hidden="true">
                  <Show when={checked()}>
                    <Check size={11} strokeWidth={2.4} />
                  </Show>
                </span>
                <span class={styles.optLabel}>
                  <Show when={opt.swatch}>{(sw) => <PowerSwatch color={sw()} />}</Show>
                  <span>{opt.label}</span>
                </span>
                <span class={`${styles.optHint} mono`}>{opt.hint}</span>
              </button>
            );
          }}
        </For>
      </div>
    </Plate>
  );
}

export interface SweepGridEditorPlateProps {
  draft: SweepConfig;
  stats: ReturnType<typeof computeSweepStats>;
  targetRange: TargetRange;
  boardWeights: ReturnType<typeof computeBoardWeightSplit>;
  onToggleAxisOption: (axis: NonTargetSweepAxisKey, value: string) => void;
  onUpdateTargetRange: (patch: Partial<{ min: number; max: number; coarseStep: number }>) => void;
  onUpdateSampler: (patch: Partial<SweepConfig['sampler']>) => void;
}

export function SweepGridEditorPlate(props: SweepGridEditorPlateProps) {
  return (
    <>
      <For each={AXIS_GROUPS}>
        {(group) => {
          const axesInGroup = () => SWEEP_AXIS_META.filter((m) => m.group === group.key);
          return (
            <section class={styles.groupSection}>
              <div class={styles.groupHead}>
                <span class={`mono ${styles.groupNum}`}>{group.num}</span>
                <h2>{group.title}</h2>
              </div>
              <div class={styles.axisGrid}>
                <For each={axesInGroup()}>
                  {(meta) => (
                    <AxisCard
                      meta={meta}
                      draft={props.draft}
                      stats={props.stats}
                      onToggleAxisOption={props.onToggleAxisOption}
                    />
                  )}
                </For>
              </div>
            </section>
          );
        }}
      </For>

      <section class={styles.groupSection}>
        <div class={styles.groupHead}>
          <span class={`mono ${styles.groupNum}`}>#06</span>
          <h2>Endgame</h2>
        </div>

        <div class={styles.pacingGrid}>
          <For each={SWEEP_AXIS_META.filter((m) => m.group === 'endgame')}>
            {(meta) => (
              <AxisCard
                meta={meta}
                draft={props.draft}
                stats={props.stats}
                onToggleAxisOption={props.onToggleAxisOption}
              />
            )}
          </For>

          <Plate class={styles.axisCard}>
            <header class={styles.axisHead}>
              <h3>Point Target Search</h3>
            </header>

            <div class={styles.targetRangeBody}>
              <div class={styles.targetRangeInputs}>
                <label class={styles.rangeField}>
                  <span class="mono">
                    Min ({TARGET_RANGE_MIN_BOUND}–{TARGET_RANGE_MAX_BOUND})
                  </span>
                  <input
                    id="sweep-target-min"
                    name="targetRangeMin"
                    type="number"
                    min={TARGET_RANGE_MIN_BOUND}
                    max={TARGET_RANGE_MAX_BOUND}
                    value={props.targetRange.min}
                    onInput={(e) =>
                      props.onUpdateTargetRange({ min: Number(e.currentTarget.value) })
                    }
                  />
                </label>

                <label class={styles.rangeField}>
                  <span class="mono">
                    Max ({TARGET_RANGE_MIN_BOUND}–{TARGET_RANGE_MAX_BOUND})
                  </span>
                  <input
                    id="sweep-target-max"
                    name="targetRangeMax"
                    type="number"
                    min={TARGET_RANGE_MIN_BOUND}
                    max={TARGET_RANGE_MAX_BOUND}
                    value={props.targetRange.max}
                    onInput={(e) =>
                      props.onUpdateTargetRange({ max: Number(e.currentTarget.value) })
                    }
                  />
                </label>

                <label class={styles.rangeField}>
                  <span class="mono">Step</span>
                  <input
                    id="sweep-target-step"
                    name="targetRangeCoarseStep"
                    type="number"
                    min={1}
                    max={10}
                    value={props.targetRange.coarseStep}
                    onInput={(e) =>
                      props.onUpdateTargetRange({ coarseStep: Number(e.currentTarget.value) })
                    }
                  />
                </label>
              </div>

              <div class={styles.rangeTrackWrap} aria-hidden="true">
                <div class={styles.rangeTrack}>
                  <span
                    class={styles.rangeSpan}
                    style={{
                      left: `${Math.max(0, Math.min(100, ((props.targetRange.min - TARGET_RANGE_MIN_BOUND) / (TARGET_RANGE_MAX_BOUND - TARGET_RANGE_MIN_BOUND)) * 100))}%`,
                      width: `${Math.max(0, Math.min(100, ((Math.max(props.targetRange.min, props.targetRange.max) - props.targetRange.min) / (TARGET_RANGE_MAX_BOUND - TARGET_RANGE_MIN_BOUND)) * 100))}%`,
                    }}
                  />
                </div>
                <div class={`${styles.rangeTicks} mono`}>
                  <span>{TARGET_RANGE_MIN_BOUND}</span>
                  <span>15</span>
                  <span>25</span>
                  <span>35</span>
                  <span>{TARGET_RANGE_MAX_BOUND}</span>
                </div>
              </div>
            </div>
          </Plate>
        </div>
      </section>

      <section class={styles.groupSection}>
        <div class={styles.groupHead}>
          <span class={`mono ${styles.groupNum}`}>#07</span>
          <h2>Sampler &amp; GPU Budget</h2>
        </div>

        <div class={styles.samplerGrid}>
          <Plate class={styles.axisCard}>
            <div class={styles.samplerRowHead}>
              <h3>Sample Cap per Player Count</h3>
              <span class="mono">
                <strong>{props.draft.sampler.maxCellN}</strong> games
              </span>
            </div>
            <div class={styles.capRow}>
              <For each={CAP_PRESETS}>
                {(cap) => (
                  <Button
                    active={props.draft.sampler.maxCellN === cap}
                    onClick={() => props.onUpdateSampler({ maxCellN: cap })}
                  >
                    {cap}g
                  </Button>
                )}
              </For>
              <input
                id="sweep-max-cell-n"
                type="number"
                min={12}
                max={360}
                step={6}
                class={styles.smallNum}
                aria-label="Custom sample cap per player count"
                value={props.draft.sampler.maxCellN}
                onInput={(e) => {
                  const val = Math.max(
                    12,
                    Math.min(360, Math.round(Number(e.currentTarget.value) || 12)),
                  );
                  props.onUpdateSampler({ maxCellN: val });
                }}
              />
            </div>
          </Plate>

          <Plate class={styles.axisCard}>
            <div class={styles.samplerRowHead}>
              <h3>Frontier vs. Uniform Coverage</h3>
              <span class="mono">
                <strong>{Math.round(props.draft.sampler.frontierAlpha * 100)}%</strong> frontier ·{' '}
                <strong>{Math.round((1 - props.draft.sampler.frontierAlpha) * 100)}%</strong>{' '}
                uniform
              </span>
            </div>
            <input
              id="sweep-frontier-alpha"
              type="range"
              min={0}
              max={1}
              step={0.05}
              class={styles.slider}
              value={props.draft.sampler.frontierAlpha}
              onInput={(e) => {
                const val = Number(e.currentTarget.value);
                props.onUpdateSampler({ frontierAlpha: Number(val.toFixed(2)) });
              }}
            />
          </Plate>

          <Plate class={styles.axisCard}>
            <div class={styles.samplerRowHead}>
              <h3>Open Table vs. Play Mats Share</h3>
              <span class="mono">
                {props.boardWeights
                  .map((w) => `${formatCompactAxisValue('board', w.board)} ${Math.round(w.pct)}%`)
                  .join(' · ')}
              </span>
            </div>
            <input
              id="sweep-open-weight"
              type="range"
              min={0.1}
              max={0.9}
              step={0.02}
              class={styles.slider}
              disabled={
                !props.draft.axes.board.includes('open') || props.draft.axes.board.length <= 1
              }
              value={props.draft.sampler.openWeight}
              onInput={(e) => {
                const val = Number(e.currentTarget.value);
                props.onUpdateSampler({ openWeight: Number(val.toFixed(2)) });
              }}
            />
          </Plate>
        </div>
      </section>
    </>
  );
}
