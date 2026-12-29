import { SOLO_MODE_PRESETS, type SoloPresetId } from '@lablife/engine';
import { For } from 'solid-js';
import styles from './SoloModePicker.module.css';

export type SoloModePickerProps = {
  readonly value: SoloPresetId;
  readonly onChange: (presetId: SoloPresetId) => void;
  readonly compact?: boolean;
};

export function SoloModePicker(props: SoloModePickerProps) {
  return (
    <div
      class={`${styles.grid}${props.compact ? ` ${styles.isCompact}` : ''}`}
      role="group"
      aria-label="Solo game mode"
    >
      <For each={SOLO_MODE_PRESETS}>
        {(preset) => {
          const isActive = () => props.value === preset.id;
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
