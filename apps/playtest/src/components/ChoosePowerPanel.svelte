<script lang="ts">
  import type { RulesetSpec } from '@lablife/contract';
  import type { GameAction } from '@lablife/engine';
  import PowerOptionButton from './PowerOptionButton.svelte';
  import styles from './TurnPromptPill.module.css';

  interface Props {
    readonly ruleset: RulesetSpec;
    readonly legalActions: readonly GameAction[];
    readonly onDispatch: (action: GameAction) => void;
  }

  let { ruleset, legalActions, onDispatch }: Props = $props();

  const choosePowerActions = $derived(
    legalActions.filter(
      (a): a is Extract<GameAction, { type: 'choose-power' }> => a.type === 'choose-power',
    ),
  );
  const canDecline = $derived(legalActions.some((a) => a.type === 'decline-power'));
</script>

<div class={styles.btnRow}>
  <span>Choose a power:</span>
  {#each choosePowerActions as act (act.power)}
    <PowerOptionButton power={act.power} {ruleset} onSelect={() => onDispatch(act)} />
  {/each}
  {#if canDecline}
    <button
      type="button"
      class={styles.pillBtn}
      onclick={() => onDispatch({ type: 'decline-power' })}
    >
      Skip
    </button>
  {/if}
</div>
