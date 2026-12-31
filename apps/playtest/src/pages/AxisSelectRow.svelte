<script lang="ts">
  import {
    AXIS_BY_ID,
    CANONICAL_RULESET_SPEC,
    extractRulesetAxisValues,
    type AxisId,
  } from '@lablife/contract';
  import RotateCcw from '@lucide/svelte/icons/rotate-ccw';
  import styles from './SettingsPage.module.css';

  const CANONICAL_AXES = extractRulesetAxisValues(CANONICAL_RULESET_SPEC);

  interface Props {
    readonly axisId: AxisId;
    readonly value: string;
    readonly onChange: (value: string) => void;
    readonly onReset: () => void;
    readonly hideWhenValue?: string;
  }

  let { axisId, value, onChange, onReset, hideWhenValue }: Props = $props();

  const axis = $derived(AXIS_BY_ID[axisId]!);
  const isModified = $derived(value !== CANONICAL_AXES[axisId]);
  const visibleOptions = $derived(
    hideWhenValue ? axis.options.filter((opt) => opt.value !== hideWhenValue) : axis.options,
  );
  const activeOption = $derived(axis.options.find((opt) => opt.value === value));
</script>

<div class={[styles.ruleRow, { [styles.isModified ?? '']: isModified }]}>
  <div class={styles.ruleInfo}>
    <div class={styles.ruleNameRow}>
      <strong>{axis.label}</strong>
      {#if isModified}
        <button
          type="button"
          class={styles.modifiedPill}
          title={`Reset ${axis.label} to Canonical`}
          onclick={onReset}
        >
          <span>Modified</span>
          <RotateCcw size={11} />
        </button>
      {/if}
    </div>
    <p>{axis.description}</p>
  </div>
  <div class={styles.ruleControl}>
    <div class={styles.selectControl}>
      <select aria-label={axis.label} {value} onchange={(e) => onChange(e.currentTarget.value)}>
        {#each visibleOptions as opt (opt.value)}
          <option value={opt.value}>{opt.label}</option>
        {/each}
      </select>
      {#if activeOption}
        <span class={styles.optionDesc}>{activeOption.description}</span>
      {/if}
    </div>
  </div>
</div>
