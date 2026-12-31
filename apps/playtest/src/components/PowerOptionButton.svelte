<script lang="ts">
  import { getPowerThemeMeta, type RulesetSpec } from '@lablife/contract';
  import type { PowerName } from '@lablife/engine';
  import { getActivePowerCopy } from '../rulesetCardCopy';
  import styles from './TurnPromptPill.module.css';

  interface Props {
    readonly power: PowerName;
    readonly ruleset: RulesetSpec;
    readonly onSelect: () => void;
  }

  let { power, ruleset, onSelect }: Props = $props();

  const copy = $derived(getActivePowerCopy(power, ruleset));
  const bg = $derived(getPowerThemeMeta(power)?.hex ?? '#dddddd');
</script>

<button
  type="button"
  class={styles.powerBtn}
  style:background={bg}
  title={copy.description}
  onclick={onSelect}
>
  <strong>{copy.label}</strong>
  <span>{copy.blurb}</span>
</button>
