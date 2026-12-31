<script lang="ts">
  import type { GameAction, GameState } from '@lablife/engine';
  import CardChoiceOption from './CardChoiceOption.svelte';
  import styles from './TurnPromptPill.module.css';

  interface Props {
    readonly state: GameState;
    readonly targetPlayerId: number;
    readonly legalActions: readonly GameAction[];
    readonly titleOverrides: Readonly<Record<string, string>>;
    readonly blurbOverrides: Readonly<Record<string, string>>;
    readonly onDispatch: (action: GameAction) => void;
  }

  let {
    state: gameState,
    targetPlayerId,
    legalActions,
    titleOverrides,
    blurbOverrides,
    onDispatch,
  }: Props = $props();

  let pickedOwnId = $state<number | null>(null);
  let pickedOppId = $state<number | null>(null);

  const actor = $derived(gameState.players[gameState.activePlayerIndex]);
  const target = $derived(gameState.players[targetPlayerId]);

  const canSkip = $derived(
    legalActions.some(
      (a) =>
        a.type === 'charm-swap-cards' &&
        (a.ownCardId === undefined || a.ownCardId === null) &&
        (a.targetCardId === undefined || a.targetCardId === null),
    ),
  );

  const matchingSwapAction = $derived.by(() => {
    if (pickedOwnId === null || pickedOppId === null) return null;
    return (
      legalActions.find(
        (a): a is Extract<GameAction, { type: 'charm-swap-cards' }> =>
          a.type === 'charm-swap-cards' &&
          a.ownCardId === pickedOwnId &&
          a.targetCardId === pickedOppId,
      ) ?? null
    );
  });

  const ownHandItems = $derived(
    (actor?.hand ?? []).map((cardId) => ({
      cardId,
      label:
        gameState.cardsById[cardId]?.roleName.replace(/\s+/g, ' ').trim() ?? `#${String(cardId)}`,
    })),
  );

  const oppHandItems = $derived(
    (target?.hand ?? []).flatMap((cardId) => {
      const card = gameState.cardsById[cardId];
      if (!card) return [];
      return [
        {
          cardId,
          card,
          ariaLabel: `Take ${card.roleName.replace(/\s+/g, ' ').trim()}`,
        },
      ];
    }),
  );
</script>

<div
  class={styles.cardChoicePanel}
  role="dialog"
  aria-label={`Charm Peek & Swap with ${target?.name ?? 'opponent'}`}
>
  <div class={styles.cardChoiceHeader}>
    <strong>Charm — Peek &amp; Swap with {target?.name ?? 'opponent'}</strong>
    <span>
      Their hand is revealed below. Select one card from theirs and one from yours to trade, or
      skip.
    </span>
  </div>
  <div class={styles.cardChoiceGrid} aria-label="Opponent hand">
    {#each oppHandItems as item (item.cardId)}
      <CardChoiceOption
        card={item.card}
        clipId={`charm-opp-${String(item.cardId)}`}
        selected={pickedOppId === item.cardId}
        ariaLabel={item.ariaLabel}
        {titleOverrides}
        {blurbOverrides}
        onSelect={() => {
          pickedOppId = pickedOppId === item.cardId ? null : item.cardId;
        }}
      />
    {/each}
  </div>
  {#if ownHandItems.length > 0}
    <div class={styles.btnRow} aria-label="Your card to give">
      <span>Give:</span>
      {#each ownHandItems as item (item.cardId)}
        <button
          type="button"
          class={pickedOwnId === item.cardId ? styles.pillPrimaryBtn : styles.pillBtn}
          aria-pressed={pickedOwnId === item.cardId ? 'true' : 'false'}
          onclick={() => {
            pickedOwnId = pickedOwnId === item.cardId ? null : item.cardId;
          }}
        >
          {item.label}
        </button>
      {/each}
    </div>
  {/if}
  <div class={styles.btnRow}>
    {#if matchingSwapAction}
      <button
        type="button"
        class={styles.pillPrimaryBtn}
        onclick={() => onDispatch(matchingSwapAction)}
      >
        Confirm Swap
      </button>
    {/if}
    {#if canSkip}
      <button
        type="button"
        class={styles.pillBtn}
        onclick={() => onDispatch({ type: 'charm-swap-cards' })}
      >
        Skip Swap
      </button>
    {/if}
  </div>
</div>
