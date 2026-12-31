import { Check } from '@lucide/solid';
import { For, Show } from 'solid-js';
import { cx } from '~/lib/client/cx';
import type {
  SoloSweepConfig,
  SoloSweepStats,
  SoloWave6ModeMeta,
  SoloWave6SpaceMeta,
} from '~/lib/domain/soloTunerSchemas';
import { Badge, Button, Plate } from '~/ui';
import styles from '../ProgressPage.module.css';

const SCREEN_BUDGET_PRESETS = [6, 12, 18, 24] as const;
const PROMOTE_BUDGET_PRESETS = [2, 4, 6, 8] as const;

export interface SoloSweepGridEditorPlateProps {
  readonly draft: SoloSweepConfig;
  readonly spaceMeta: SoloWave6SpaceMeta;
  readonly stats: SoloSweepStats;
  readonly disabled?: boolean;
  readonly onToggleMode: (modeId: string) => void;
  readonly onToggleAxisOption: (modeId: string, axisName: string, value: string) => void;
  readonly onUpdateSampler: (patch: Partial<SoloSweepConfig['sampler']>) => void;
}

function ModeSweepSection(props: {
  readonly mode: SoloWave6ModeMeta;
  readonly draft: SoloSweepConfig;
  readonly activeCells: number;
  readonly disabled?: boolean;
  readonly onToggleMode: (modeId: string) => void;
  readonly onToggleAxisOption: (modeId: string, axisName: string, value: string) => void;
}) {
  const isEnabled = () => props.draft.enabledModes.includes(props.mode.modeId);

  return (
    <section
      class={styles.groupSection}
      aria-label={`${props.mode.label} continuous testing rules`}
    >
      <div class={styles.groupHead} style={{ 'justify-content': 'space-between' }}>
        <div style={{ display: 'flex', 'align-items': 'center', gap: '10px', 'flex-wrap': 'wrap' }}>
          <label
            style={{
              display: 'inline-flex',
              'align-items': 'center',
              gap: '8px',
              cursor: 'pointer',
              'font-weight': 600,
            }}
          >
            <input
              type="checkbox"
              role="switch"
              aria-checked={isEnabled() ? 'true' : 'false'}
              aria-label={`Enable ${props.mode.label} in continuous testing`}
              disabled={props.disabled}
              checked={isEnabled()}
              onChange={() => props.onToggleMode(props.mode.modeId)}
            />
            <h2 style={{ margin: 0 }}>{props.mode.label}</h2>
          </label>
          <Badge tone={isEnabled() ? 'accent' : 'caution'}>
            {isEnabled() ? `${props.activeCells.toLocaleString()} cells` : 'Paused'}
          </Badge>
          <span class="mono" style={{ 'font-size': '11px', color: 'var(--ink-subtle)' }}>
            / {props.mode.totalCoherentCells.toLocaleString()} max
          </span>
        </div>
        <span style={{ 'font-size': '12px', color: 'var(--ink-muted)' }}>
          {props.mode.shortDescription}
        </span>
      </div>

      <div class={styles.axisGrid}>
        <For each={props.mode.axes} keyed={(ax) => ax.name}>
          {(ax) => {
            const selectedValues = () => props.draft.modes[props.mode.modeId]?.[ax().name] ?? [];
            return (
              <Plate class={cx(styles.axisCard, !isEnabled() && styles.isDimmed)}>
                <header class={styles.axisHead}>
                  <h3>{ax().label}</h3>
                </header>
                <div class={styles.optGrid}>
                  <For each={ax().options} keyed={(opt) => opt.value}>
                    {(opt) => {
                      const checked = () => selectedValues().includes(opt().value);
                      return (
                        <button
                          type="button"
                          role="checkbox"
                          aria-checked={checked() ? 'true' : 'false'}
                          disabled={props.disabled}
                          class={cx(styles.optTile, checked() && styles.isChecked)}
                          onClick={() =>
                            props.onToggleAxisOption(props.mode.modeId, ax().name, opt().value)
                          }
                        >
                          <span class={styles.optCheck} aria-hidden="true">
                            <Show when={checked()}>
                              <Check size={11} strokeWidth={2.4} />
                            </Show>
                          </span>
                          <span class={styles.optLabel}>
                            <span>{opt().label}</span>
                          </span>
                          <span class={`${styles.optHint} mono`}>{opt().hint}</span>
                        </button>
                      );
                    }}
                  </For>
                </div>
              </Plate>
            );
          }}
        </For>
      </div>
    </section>
  );
}

export function SoloSweepGridEditorPlate(props: SoloSweepGridEditorPlateProps) {
  return (
    <>
      <For each={props.spaceMeta.modes} keyed={(m) => m.modeId}>
        {(mode) => (
          <ModeSweepSection
            mode={mode()}
            draft={props.draft}
            activeCells={props.stats.modeActiveCells[mode().modeId] ?? 0}
            disabled={props.disabled}
            onToggleMode={props.onToggleMode}
            onToggleAxisOption={props.onToggleAxisOption}
          />
        )}
      </For>

      <section class={styles.groupSection} aria-label="Explorer budget and balance">
        <div class={styles.groupHead}>
          <h2>Explorer Budget &amp; Balance</h2>
        </div>

        <div class={styles.samplerGrid}>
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
              id="solo-sweep-frontier-alpha"
              type="range"
              min={0}
              max={1}
              step={0.05}
              disabled={props.disabled}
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
              <h3>Screen Batch Size</h3>
              <span class="mono">
                <strong>{props.draft.sampler.screenBudget}</strong> cells / batch
              </span>
            </div>
            <div class={styles.capRow}>
              <For each={SCREEN_BUDGET_PRESETS}>
                {(n) => (
                  <Button
                    active={props.draft.sampler.screenBudget === n}
                    disabled={props.disabled}
                    onClick={() => props.onUpdateSampler({ screenBudget: n })}
                  >
                    {n}
                  </Button>
                )}
              </For>
            </div>
          </Plate>

          <Plate class={styles.axisCard}>
            <div class={styles.samplerRowHead}>
              <h3>Promote Batch Size</h3>
              <span class="mono">
                <strong>{props.draft.sampler.promoteBudget}</strong> high-fidelity / batch
              </span>
            </div>
            <div class={styles.capRow}>
              <For each={PROMOTE_BUDGET_PRESETS}>
                {(n) => (
                  <Button
                    active={props.draft.sampler.promoteBudget === n}
                    disabled={props.disabled}
                    onClick={() => props.onUpdateSampler({ promoteBudget: n })}
                  >
                    {n}
                  </Button>
                )}
              </For>
            </div>
          </Plate>
        </div>
      </section>
    </>
  );
}
