import { SOLO_MODE_PRESETS, type SoloModePreset, type SoloPresetId } from '@lablife/engine';
import { createMemo, For } from 'solid-js';
import styles from './SoloModePicker.module.css';

export type SoloModePickerProps = {
  readonly value: SoloPresetId;
  readonly onChange: (presetId: SoloPresetId) => void;
  readonly compact?: boolean;
};

const ACTIVE_SOLO_ORDER: readonly string[] = [
  'shadow-hunt',
  'patron-tour',
  'usurpers-wake',
  'the-other-you',
];

const ACTIVE_SOLO_PRESETS: readonly SoloModePreset[] = ACTIVE_SOLO_ORDER.map((archetype) =>
  SOLO_MODE_PRESETS.find((p) => p.variant === 'wave1' && p.archetype === archetype),
).filter((p): p is SoloModePreset => p !== undefined);

export function SoloModePicker(props: SoloModePickerProps) {
  const activeArchetype = createMemo(
    () =>
      SOLO_MODE_PRESETS.find((p) => p.id === props.value)?.archetype ??
      ACTIVE_SOLO_PRESETS[0]?.archetype,
  );

  return (
    <div
      class={`${styles.grid}${props.compact ? ` ${styles.isCompact}` : ''}`}
      role="group"
      aria-label="Solo game mode"
    >
      <For each={ACTIVE_SOLO_PRESETS}>
        {(preset) => {
          const isActive = () =>
            props.value === preset.id || activeArchetype() === preset.archetype;
          return (
            <button
              type="button"
              class={`${styles.card}${isActive() ? ` ${styles.isSelected}` : ''}`}
              aria-pressed={isActive() ? 'true' : 'false'}
              onClick={() => props.onChange(preset.id)}
            >
              <div class={styles.head}>
                <strong class={styles.title}>{preset.title}</strong>
                <span class={styles.badges}>
                  <span class={styles.badge}>Goal {preset.targetPoints}</span>
                  <span class={styles.badge}>
                    {preset.resourceCount} {preset.resourceLabel}
                  </span>
                </span>
              </div>
              <p class={styles.desc}>{preset.description}</p>
            </button>
          );
        }}
      </For>
    </div>
  );
}
