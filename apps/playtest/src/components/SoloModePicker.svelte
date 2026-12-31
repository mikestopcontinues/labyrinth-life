<script lang="ts">
  import { SOLO_MODE_PRESETS, type SoloModePreset, type SoloPresetId } from '@lablife/engine';
  import styles from './SoloModePicker.module.css';

  const ACTIVE_SOLO_ORDER: readonly string[] = [
    'shadow-hunt',
    'patron-tour',
    'usurpers-wake',
    'the-other-you',
  ];

  const ACTIVE_SOLO_PRESETS: readonly SoloModePreset[] = ACTIVE_SOLO_ORDER.map((archetype) =>
    SOLO_MODE_PRESETS.find((p) => p.variant === 'wave1' && p.archetype === archetype),
  ).filter((p): p is SoloModePreset => p !== undefined);
  const DEFAULT_SOLO_ARCHETYPE = ACTIVE_SOLO_ORDER[0];

  interface Props {
    readonly value: SoloPresetId;
    readonly onChange: (presetId: SoloPresetId) => void;
    readonly compact?: boolean;
  }

  let { value, onChange, compact = false }: Props = $props();

  const activeArchetype = $derived(
    SOLO_MODE_PRESETS.find((p) => p.id === value)?.archetype ?? DEFAULT_SOLO_ARCHETYPE,
  );
</script>

<div
  class={[styles.grid, { [styles.isCompact ?? '']: compact }]}
  role="group"
  aria-label="Solo game mode"
>
  {#each ACTIVE_SOLO_PRESETS as preset (preset.id)}
    <button
      type="button"
      class={[
        styles.card,
        { [styles.isSelected ?? '']: value === preset.id || activeArchetype === preset.archetype },
      ]}
      aria-pressed={value === preset.id || activeArchetype === preset.archetype ? 'true' : 'false'}
      onclick={() => onChange(preset.id)}
    >
      <div class={styles.head}>
        <strong class={styles.title}>{preset.title}</strong>
        <span class={styles.badges}>
          <span class={styles.badge}>Goal {preset.targetPoints}</span>
          <span class={styles.badge}>{preset.resourceCount} {preset.resourceLabel}</span>
        </span>
      </div>
      <p class={styles.desc}>{preset.description}</p>
    </button>
  {/each}
</div>
