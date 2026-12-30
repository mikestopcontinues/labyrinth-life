import { SOLO_MODE_PRESETS, type SoloPresetId, type SoloPresetVariant } from '@lablife/engine';
import { createMemo, For } from 'solid-js';
import styles from './SoloModePicker.module.css';

export type SoloModePickerProps = {
  readonly value: SoloPresetId;
  readonly onChange: (presetId: SoloPresetId) => void;
  readonly compact?: boolean;
};

const VARIANT_OPTIONS: readonly { readonly id: SoloPresetVariant; readonly label: string }[] = [
  { id: 'wave1', label: 'Wave 1 Simpler' },
  { id: 'v7', label: 'v7 Classic' },
];

export function SoloModePicker(props: SoloModePickerProps) {
  const activePreset = createMemo(
    () => SOLO_MODE_PRESETS.find((p) => p.id === props.value) ?? SOLO_MODE_PRESETS[0]!,
  );
  const activeVariant = createMemo<SoloPresetVariant>(() => activePreset().variant);
  const visiblePresets = createMemo(() =>
    SOLO_MODE_PRESETS.filter((p) => p.variant === activeVariant()),
  );

  const selectVariant = (variant: SoloPresetVariant) => {
    if (variant === activeVariant()) return;
    const sibling =
      SOLO_MODE_PRESETS.find(
        (p) => p.variant === variant && p.archetype === activePreset().archetype,
      ) ?? SOLO_MODE_PRESETS.find((p) => p.variant === variant);
    if (sibling) props.onChange(sibling.id);
  };

  return (
    <div class={styles.picker}>
      <div class={styles.variantBar} role="group" aria-label="Solo rules variant">
        <For each={VARIANT_OPTIONS}>
          {(opt) => {
            const isSelected = () => activeVariant() === opt.id;
            return (
              <button
                type="button"
                class={`${styles.variantBtn}${isSelected() ? ` ${styles.isSelected}` : ''}`}
                aria-pressed={isSelected() ? 'true' : 'false'}
                onClick={() => selectVariant(opt.id)}
              >
                {opt.label}
              </button>
            );
          }}
        </For>
      </div>

      <div
        class={`${styles.grid}${props.compact ? ` ${styles.isCompact}` : ''}`}
        role="group"
        aria-label="Solo game mode"
      >
        <For each={visiblePresets()}>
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
    </div>
  );
}
