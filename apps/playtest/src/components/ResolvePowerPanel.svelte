<script lang="ts">
  import type { RulesetSpec } from '@lablife/contract';
  import type { CoordKey, GameAction, GameState, PowerName } from '@lablife/engine';
  import { PowerPill } from '@lablife/ui/svelte';
  import { getActivePowerCopy } from '../rulesetCardCopy';
  import PowerOptionButton from './PowerOptionButton.svelte';
  import styles from './TurnPromptPill.module.css';

  const formatSanctuaryButtonLabel = (
    act: Extract<GameAction, { type: 'power-sanctuary' }>,
  ): string => {
    if (act.target.kind === 'perimeter') {
      return act.protectSelf ? 'Shield Self + 7-Card Ring' : 'Shield 7-Card Ring';
    }
    if (act.target.kind === 'none') {
      return 'Shield Self';
    }
    return act.protectSelf
      ? `Shield Self + Card #${String(act.target.cardId)}`
      : `Shield Card #${String(act.target.cardId)}`;
  };

  const formatLuckLabel = (ruleset: RulesetSpec): string => {
    if (ruleset.defense.slot === 'luck') return 'Luck';
    switch (ruleset.defense.luck) {
      case 'draw2-keep3':
        return 'Draw 2 (Keep 3)';
      case 'draw3-keep3':
        return 'Draw 3 (Keep 3)';
      case 'replace-hand':
        return 'Replace Hand (Draw 3)';
    }
    return ruleset.defense.luck satisfies never;
  };

  const stealthPromptText = (stealth: RulesetSpec['stealth']): string => {
    switch (stealth) {
      case 'white-only':
        return 'Click a highlighted tile across white space, then confirm.';
      case 'white-or-same-card':
        return 'Click a whitespace shortcut or same-card tile, then confirm.';
      case 'same-card-only':
        return 'Click a highlighted tile on your current card, then confirm.';
      case 'local-teleport':
        return 'Click any highlighted tile on your card or an adjacent card, then confirm.';
    }
    return stealth satisfies never;
  };

  interface Props {
    readonly power: PowerName;
    readonly state: GameState;
    readonly legalActions: readonly GameAction[];
    readonly selectedHandCardId: number | null;
    readonly selectedBoardKey1: CoordKey | null;
    readonly selectedBoardKey2: CoordKey | null;
    readonly onDispatch: (action: GameAction) => void;
  }

  let {
    power,
    state: gameState,
    legalActions,
    selectedHandCardId,
    selectedBoardKey1,
    selectedBoardKey2,
    onDispatch,
  }: Props = $props();

  const curiosityActions = $derived(
    legalActions.filter(
      (a): a is Extract<GameAction, { type: 'power-curiosity' }> => a.type === 'power-curiosity',
    ),
  );
  const charmOrCommandActions = $derived(
    legalActions.filter(
      (a): a is Extract<GameAction, { type: 'power-charm' | 'power-command' }> =>
        a.type === 'power-charm' || a.type === 'power-command',
    ),
  );
  const faithOrWitActions = $derived(
    legalActions.filter(
      (a): a is Extract<GameAction, { type: 'power-faith' | 'power-wit' }> =>
        a.type === 'power-faith' || a.type === 'power-wit',
    ),
  );
  const sanctuaryActions = $derived(
    legalActions.filter(
      (a): a is Extract<GameAction, { type: 'power-sanctuary' }> => a.type === 'power-sanctuary',
    ),
  );
  const nonCardSanctuaryActions = $derived(
    sanctuaryActions.filter((a) => a.target.kind !== 'card'),
  );
  const hasCardSanctuaryActions = $derived(sanctuaryActions.some((a) => a.target.kind === 'card'));
  const lustActions = $derived(
    legalActions.filter(
      (a): a is Extract<GameAction, { type: 'power-lust' }> =>
        a.type === 'power-lust' && a.handCardId === selectedHandCardId,
    ),
  );

  const hasSanctuaryActions = $derived(sanctuaryActions.length > 0);
  const hasGustoAction = $derived(legalActions.some((a) => a.type === 'power-gusto'));
  const hasGreedAction = $derived(legalActions.some((a) => a.type === 'power-greed'));
  const hasLuckAction = $derived(legalActions.some((a) => a.type === 'power-luck'));
  const hasPhilosophyAction = $derived(legalActions.some((a) => a.type === 'power-philosophy'));
  const onlyFizzle = $derived(
    legalActions.length === 1 && legalActions[0]?.type === 'power-fizzle',
  );

  const charmHasMultipleFacings = $derived.by(() => {
    const seen = new Set<number>();
    for (const a of legalActions) {
      if (a.type === 'power-charm') {
        if (seen.has(a.targetPlayerId)) return true;
        seen.add(a.targetPlayerId);
      }
    }
    return false;
  });

  const targetButtonItems = $derived(
    charmOrCommandActions.map((act, idx) => {
      const target = gameState.players[act.targetPlayerId];
      const suffix =
        act.type === 'power-charm' && charmHasMultipleFacings && act.facing
          ? ` (${act.facing})`
          : '';
      return {
        key: `${act.type}-${String(act.targetPlayerId)}-${String(idx)}`,
        label: `${target?.name ?? `#${String(act.targetPlayerId)}`}${suffix}`,
        act,
      };
    }),
  );

  const activePowerCopy = $derived(getActivePowerCopy(power, gameState.ruleset));
</script>

<div class={styles.btnRow}>
  <PowerPill {power} label={activePowerCopy.label} title={activePowerCopy.description} />

  {#if legalActions.length > 0}
    {#if onlyFizzle}
      <span>No legal targets.</span>
      <button
        type="button"
        class={styles.pillBtn}
        onclick={() => onDispatch({ type: 'power-fizzle' })}
      >
        Continue
      </button>
    {:else}
      {#if power === 'gusto' && hasGustoAction}
        <button
          type="button"
          class={styles.pillPrimaryBtn}
          onclick={() => onDispatch({ type: 'power-gusto' })}
        >
          Move +5
        </button>
      {/if}

      {#if hasSanctuaryActions}
        {#each nonCardSanctuaryActions as act (`${act.target.kind}-${String(act.protectSelf)}`)}
          <button type="button" class={styles.pillPrimaryBtn} onclick={() => onDispatch(act)}>
            {formatSanctuaryButtonLabel(act)}
          </button>
        {/each}
        {#if hasCardSanctuaryActions}
          <span>
            {nonCardSanctuaryActions.length > 0
              ? 'or click an unshielded card on the board to shield it.'
              : gameState.ruleset.defense.slot !== 'none' &&
                  gameState.ruleset.defense.sanctuary === 'self-and-card'
                ? 'Click an unshielded card on the board to shield self + that card.'
                : 'Click an unshielded card on the board to shield it.'}
          </span>
        {/if}
      {/if}

      {#if power === 'luck' && hasLuckAction}
        <button
          type="button"
          class={styles.pillPrimaryBtn}
          onclick={() => onDispatch({ type: 'power-luck' })}
        >
          {formatLuckLabel(gameState.ruleset)}
        </button>
      {/if}

      {#if power === 'greed' && hasGreedAction}
        <button
          type="button"
          class={styles.pillPrimaryBtn}
          onclick={() => onDispatch({ type: 'power-greed' })}
        >
          Draw &amp; Play Another
        </button>
      {/if}

      {#if power === 'philosophy' && hasPhilosophyAction && !hasSanctuaryActions}
        <button
          type="button"
          class={styles.pillPrimaryBtn}
          onclick={() => onDispatch({ type: 'power-philosophy' })}
        >
          Swap Goal ({activePowerCopy.blurb})
        </button>
      {/if}

      {#if power === 'curiosity'}
        {#each curiosityActions as act (act.facing)}
          <button type="button" class={styles.pillPrimaryBtn} onclick={() => onDispatch(act)}>
            Face {act.facing}
          </button>
        {/each}
      {/if}

      {#if power === 'charm' || power === 'command'}
        <span>Choose target:</span>
        {#each targetButtonItems as item (item.key)}
          <button type="button" class={styles.pillPrimaryBtn} onclick={() => onDispatch(item.act)}>
            {item.label}
          </button>
        {/each}
      {/if}

      {#if power === 'faith' || power === 'wit'}
        {#each faithOrWitActions as act (`${act.type}-${act.power}`)}
          <PowerOptionButton
            power={act.power}
            ruleset={gameState.ruleset}
            onSelect={() => onDispatch(act)}
          />
        {/each}
      {/if}

      {#if power === 'lust'}
        <span>Pick a hand card &amp; power:</span>
        {#each lustActions as act (`${String(act.handCardId)}-${act.power}`)}
          <PowerOptionButton
            power={act.power}
            ruleset={gameState.ruleset}
            onSelect={() => onDispatch(act)}
          />
        {/each}
      {/if}

      {#if power === 'know-how' && !hasSanctuaryActions}
        <span>Click an uninhabited board card to remove it.</span>
      {/if}

      {#if power === 'stealth'}
        <span>{stealthPromptText(gameState.ruleset.stealth)}</span>
      {/if}

      {#if power === 'logic'}
        <span>
          {selectedBoardKey1
            ? 'Rotate on the card and confirm.'
            : 'Click an uninhabited card to rotate.'}
        </span>
      {/if}

      {#if power === 'brawn'}
        <span>
          {selectedBoardKey1
            ? 'Click a + slot to move the card.'
            : 'Click an uninhabited card to move.'}
        </span>
      {/if}

      {#if power === 'deviance'}
        <span>
          {selectedBoardKey1 && selectedBoardKey2
            ? 'Adjust rotations on the board and confirm swap.'
            : selectedBoardKey1
              ? 'Click a second uninhabited card to swap.'
              : 'Click two uninhabited cards to swap.'}
        </span>
      {/if}

      {#if power === 'creativity'}
        <span>
          {selectedBoardKey1
            ? 'Rotate on the card and confirm exchange.'
            : 'Pick a hand card, then click an uninhabited maze card.'}
        </span>
      {/if}
    {/if}
  {/if}
</div>
