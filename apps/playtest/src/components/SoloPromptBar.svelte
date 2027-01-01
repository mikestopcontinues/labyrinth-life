<script lang="ts">
  import { getPowerThemeMeta } from '@lablife/contract';
  import type { WireSoloAction, WireSoloState } from '@lablife/contract';
  import Lightbulb from '@lucide/svelte/icons/lightbulb';
  import { formatSoloOutcomeLabel } from '../controllers/soloAdapters';
  import {
    formatSoloCharmHunterDirLabel,
    formatSoloCommandRivalPlaceLabel,
    formatSoloPhilosophySlotLabel,
    formatSoloTargetActorName,
  } from '../controllers/soloPowerHelpers';
  import type { TableCardView } from '../controllers/tableSessionAdapter';
  import { SOLO_CARD_BLURB_OVERRIDES } from '../soloRulesCopy';
  import CardChoiceOption from './CardChoiceOption.svelte';
  import styles from './TurnPromptPill.module.css';

  const displayPowerName = (power: string): string =>
    getPowerThemeMeta(power)?.displayName ?? power;

  const labelForSoloAction = (state: WireSoloState, a: WireSoloAction): string => {
    switch (a.type) {
      case 'power-fizzle':
        return 'Continue';
      case 'power-gusto':
        return 'Move +5';
      case 'power-sanctuary':
        return 'Shield 1 Turn';
      case 'power-luck':
        return 'Draw 2, Keep 3';
      case 'power-greed':
        return 'Draw & Play';
      case 'power-curiosity':
        return `Face ${a.facing}`;
      case 'power-faith':
      case 'power-wit':
      case 'power-lust':
        return displayPowerName(a.power);
      case 'power-charm-pawn':
        return `Charm ${formatSoloTargetActorName(state, a.target)} (${a.facing})`;
      case 'power-charm-hunter-dir':
        return formatSoloCharmHunterDirLabel(state, a.hunterIdx, a.edge);
      case 'power-charm-rival-bounce':
        return 'Bounce Auditor';
      case 'power-command-pawn':
        return `Command ${formatSoloTargetActorName(state, a.target)}`;
      case 'power-command-sprint':
        return 'Sprint';
      case 'power-command-rival-place':
        return formatSoloCommandRivalPlaceLabel(a.slot, a.swapOthers);
      case 'choose-lead':
      case 'choose-power':
      case 'choose-swap-goal':
      case 'choose-turn-order':
      case 'decline-power':
      case 'discard-luck-card':
      case 'pass-sealed-placement':
      case 'play-card':
      case 'power-brawn':
      case 'power-creativity':
      case 'power-deviance':
      case 'power-know-how':
      case 'power-logic':
      case 'power-philosophy':
      case 'power-stealth':
      case 'step-move':
        return a.type;
    }
    return a satisfies never;
  };

  const getTargetedPowerInstruction = (
    state: WireSoloState,
    legalActions: readonly WireSoloAction[],
  ): string | null => {
    if (state.phase.kind !== 'resolve-power') return null;
    switch (state.phase.power) {
      case 'brawn':
        return '— pick a board card, then a + hex.';
      case 'logic':
        return '— tap a board card to rotate.';
      case 'deviance':
        return '— pick two board cards to swap.';
      case 'know-how':
        return legalActions.some((a) => a.type === 'power-sanctuary')
          ? null
          : '— tap an uninhabited board card to remove.';
      case 'creativity':
        return '— pick a hand card, then a board card.';
      case 'stealth':
        return '— tap a highlighted corridor tile.';
      case 'philosophy':
        return '— pick a card from your hand.';
      case 'lust':
        return '— pick a card in hand, then choose its power.';
      case 'charm':
      case 'command':
      case 'curiosity':
      case 'faith':
      case 'greed':
      case 'gusto':
      case 'luck':
      case 'wit':
        return null;
    }
    return state.phase.power satisfies never;
  };

  interface Props {
    readonly state: WireSoloState;
    readonly cardsById: Readonly<Record<number, TableCardView>>;
    readonly legalActions: readonly WireSoloAction[];
    readonly selectedHandCardId: number | null;
    readonly philosophySlots: readonly number[];
    readonly selectedPhilosophySlot: number;
    readonly onSelectPhilosophySlot: (slot: number) => void;
    readonly errorMsg: string | null;
    readonly hintLabel: string | null;
    readonly hintEngine?: 'az' | 'ismcts32' | null;
    readonly hintLoading: boolean;
    readonly onDispatch: (action: WireSoloAction) => void;
    readonly onHint: () => void;
    readonly onRestart: () => void;
    readonly onNewSeed: () => void;
    readonly onExportReplay: () => void;
    readonly onOpenFeedback: () => void;
  }

  let {
    state: soloState,
    cardsById,
    legalActions,
    selectedHandCardId,
    philosophySlots,
    selectedPhilosophySlot,
    onSelectPhilosophySlot,
    errorMsg,
    hintLabel,
    hintEngine,
    hintLoading,
    onDispatch,
    onHint,
    onRestart,
    onNewSeed,
    onExportReplay,
    onOpenFeedback,
  }: Props = $props();

  const stepActs = $derived(
    legalActions.filter(
      (a): a is Extract<WireSoloAction, { type: 'step-move' }> => a.type === 'step-move',
    ),
  );
  const powerChoices = $derived(
    legalActions.filter(
      (a): a is Extract<WireSoloAction, { type: 'choose-power' }> => a.type === 'choose-power',
    ),
  );
  const canDecline = $derived(legalActions.some((a) => a.type === 'decline-power'));
  const canPassSealed = $derived(legalActions.some((a) => a.type === 'pass-sealed-placement'));
  const swapActs = $derived(
    legalActions.filter(
      (a): a is Extract<WireSoloAction, { type: 'choose-swap-goal' }> =>
        a.type === 'choose-swap-goal',
    ),
  );
  const keepSwapActs = $derived(swapActs.filter((a) => !a.swap));
  const blindSwapAct = $derived(swapActs.find((a) => a.swap && a.cardId === undefined));
  const crossroadsSwapItems = $derived(
    swapActs
      .filter(
        (a): a is Extract<WireSoloAction, { type: 'choose-swap-goal' }> & { cardId: number } =>
          a.swap && a.cardId !== undefined,
      )
      .flatMap((act) => {
        const card = cardsById[act.cardId];
        return card ? [{ act, card }] : [];
      }),
  );
  const simpleResolveActs = $derived(
    legalActions.filter((a) => {
      if (
        a.type === 'power-fizzle' ||
        a.type === 'power-curiosity' ||
        a.type === 'power-gusto' ||
        a.type === 'power-sanctuary' ||
        a.type === 'power-luck' ||
        a.type === 'power-greed' ||
        a.type === 'power-faith' ||
        a.type === 'power-wit' ||
        a.type === 'power-charm-pawn' ||
        a.type === 'power-charm-hunter-dir' ||
        a.type === 'power-charm-rival-bounce' ||
        a.type === 'power-command-pawn' ||
        a.type === 'power-command-sprint' ||
        a.type === 'power-command-rival-place'
      ) {
        return true;
      }
      if (a.type === 'power-lust') return a.handCardId === selectedHandCardId;
      return false;
    }),
  );
  const targetInstruction = $derived(getTargetedPowerInstruction(soloState, legalActions));
</script>

<div class={styles.promptStack} aria-live="polite">
  {#if errorMsg}
    <div class={styles.errorToast}>{errorMsg}</div>
  {/if}
  {#if hintLabel}
    <div class={styles.pill} data-hint-engine={hintEngine ?? undefined}>{hintLabel}</div>
  {/if}

  {#if soloState.phase.kind === 'game-over'}
    <div class={`${styles.pill ?? ''} ${styles.isVictory ?? ''}`}>
      <strong>{formatSoloOutcomeLabel(soloState)}</strong>
      <button type="button" class={styles.pillBtn} onclick={onExportReplay}>Export Replay</button>
      <button type="button" class={styles.pillBtn} onclick={onOpenFeedback}>Rate Match</button>
      <button type="button" class={styles.pillBtn} onclick={onNewSeed}>New Seed</button>
      <button type="button" class={styles.pillPrimaryBtn} onclick={onRestart}>Play Again</button>
    </div>
  {:else}
    <div class={styles.pill}>
      {#if soloState.phase.kind === 'choose-lead'}
        <span><strong>Choose lead twin</strong></span>
        <button
          type="button"
          class={styles.pillPrimaryBtn}
          onclick={() => onDispatch({ type: 'choose-lead', primary: true })}
        >
          Twin A
        </button>
        <button
          type="button"
          class={styles.pillBtn}
          onclick={() => onDispatch({ type: 'choose-lead', primary: false })}
        >
          Twin B
        </button>
      {:else if soloState.phase.kind === 'choose-turn-order'}
        <span><strong>Turn {soloState.turn}</strong></span>
        <button
          type="button"
          class={styles.pillPrimaryBtn}
          onclick={() => onDispatch({ type: 'choose-turn-order', playFirst: false })}
        >
          Move First
        </button>
        <button
          type="button"
          class={styles.pillBtn}
          onclick={() => onDispatch({ type: 'choose-turn-order', playFirst: true })}
        >
          Play Card First
        </button>
      {:else if soloState.phase.kind === 'play-card'}
        <span><strong>Play a card</strong> — tap a <code>+</code> hex.</span>
        {#if canPassSealed}
          <button
            type="button"
            class={styles.pillBtn}
            onclick={() => onDispatch({ type: 'pass-sealed-placement' })}
          >
            Pass (Sealed)
          </button>
        {/if}
      {:else if soloState.phase.kind === 'move'}
        <span>Move {soloState.phase.stepsRemaining} left</span>
        {#if stepActs.length > 1}
          {#each stepActs as act, idx (act.branch ?? String(idx))}
            <button type="button" class={styles.pillPrimaryBtn} onclick={() => onDispatch(act)}>
              Branch {idx === 0 ? 'A' : 'B'}
            </button>
          {/each}
        {:else if stepActs[0]}
          <button
            type="button"
            class={styles.pillPrimaryBtn}
            onclick={() => onDispatch(stepActs[0]!)}
          >
            Step Forward
          </button>
        {/if}
      {:else if soloState.phase.kind === 'choose-power'}
        <span>Power:</span>
        {#each powerChoices as act (act.power)}
          <button
            type="button"
            class={styles.powerBtn}
            style:background={getPowerThemeMeta(act.power)?.hex ?? '#dddddd'}
            onclick={() => onDispatch(act)}
          >
            <strong>{displayPowerName(act.power)}</strong>
          </button>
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
      {:else if soloState.phase.kind === 'choose-swap-goal'}
        <span>Swap Goal?</span>
        {#each keepSwapActs as act, idx (`keep-${String(idx)}`)}
          <button type="button" class={styles.pillPrimaryBtn} onclick={() => onDispatch(act)}>
            Keep
          </button>
        {/each}
        {#if blindSwapAct}
          <button type="button" class={styles.pillBtn} onclick={() => onDispatch(blindSwapAct)}>
            Swap Goal
          </button>
        {/if}
        {#if crossroadsSwapItems.length > 0}
          <span>or pick a replacement below.</span>
        {/if}
      {:else if soloState.phase.kind === 'choose-luck-discard'}
        <span><strong>Discard</strong> — click a card in hand.</span>
      {:else if soloState.phase.kind === 'resolve-power'}
        <span><strong>{displayPowerName(soloState.phase.power)}</strong></span>
        {#if targetInstruction}
          <span>{targetInstruction}</span>
        {/if}
        {#if soloState.phase.power === 'philosophy' && philosophySlots.length > 1}
          <div class={styles.btnRow} role="group" aria-label="Target goal slot">
            {#each philosophySlots as slot (slot)}
              <button
                type="button"
                class={selectedPhilosophySlot === slot ? styles.pillPrimaryBtn : styles.pillBtn}
                aria-pressed={selectedPhilosophySlot === slot ? 'true' : 'false'}
                onclick={() => onSelectPhilosophySlot(slot)}
              >
                {formatSoloPhilosophySlotLabel(soloState, slot)}
              </button>
            {/each}
          </div>
        {/if}
        <div class={styles.btnRow}>
          {#each simpleResolveActs as act, idx (`${act.type}-${String(idx)}`)}
            <button type="button" class={styles.pillPrimaryBtn} onclick={() => onDispatch(act)}>
              {labelForSoloAction(soloState, act)}
            </button>
          {/each}
        </div>
      {/if}

      <button
        type="button"
        class={styles.pillBtn}
        title="Ask AI for a hint"
        disabled={hintLoading}
        onclick={onHint}
      >
        <Lightbulb size={13} />
        <span>{hintLoading ? '…' : 'Hint'}</span>
      </button>
    </div>

    {#if soloState.phase.kind === 'choose-swap-goal' && crossroadsSwapItems.length > 0}
      <div class={styles.cardChoicePanel} role="region" aria-label="Crossroads goal options">
        <div class={styles.cardChoiceHeader}>
          <strong>Choose a Replacement Goal</strong>
          <span>Select one of the revealed cards, or keep your current Goal.</span>
        </div>
        <div class={styles.cardChoiceGrid}>
          {#each crossroadsSwapItems as item (item.act.cardId)}
            <CardChoiceOption
              card={item.card}
              clipId={`solo-crossroads-${String(item.act.cardId)}`}
              ariaLabel={`Swap goal to ${item.card.roleName}`}
              blurbOverrides={SOLO_CARD_BLURB_OVERRIDES}
              onSelect={() => onDispatch(item.act)}
            />
          {/each}
        </div>
      </div>
    {/if}
  {/if}
</div>
