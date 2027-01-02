<script lang="ts">
  import type { RulesetSpec } from '@lablife/contract';
  import type { CoordKey, GameAction, GameState, PlayerState, StepOutcome } from '@lablife/engine';
  import { SeatDot } from '@lablife/ui';
  import type { PlayInteractionMode } from '../controllers/playSessionHelpers';
  import type { AiSpeed } from '../search';
  import CardChoiceOption from './CardChoiceOption.svelte';
  import CharmSwapPanel from './CharmSwapPanel.svelte';
  import ChoosePowerPanel from './ChoosePowerPanel.svelte';
  import ResolvePowerPanel from './ResolvePowerPanel.svelte';
  import styles from './TurnPromptPill.module.css';
  import ui from './ui.module.css';

  const pluralSteps = (n: number): string => `${String(n)} ${n === 1 ? 'step' : 'steps'}`;

  const voidGoalPromptCopy = (
    mode: RulesetSpec['goalSwap'],
  ): { readonly prompt: string; readonly swapLabel: string } => {
    switch (mode) {
      case 'blind-top':
        return {
          prompt: 'keep your Goal or draw the top card blindly?',
          swapLabel: 'Swap Goal',
        };
      case 'draw2-pick1':
        return {
          prompt: 'keep your Goal or draw 2 cards and pick 1?',
          swapLabel: 'Swap Goal',
        };
      case 'draw1-pick-hand':
        return {
          prompt: 'keep your Goal or draw 1 into hand and pick?',
          swapLabel: 'Swap Goal',
        };
      case 'keep-goal-hand':
        return {
          prompt: 'keep your Goal or move it to hand and pick another?',
          swapLabel: 'Swap via Hand',
        };
    }
    return mode satisfies never;
  };

  interface Props {
    readonly state: GameState;
    readonly interactionMode: PlayInteractionMode;
    readonly actingPlayer: PlayerState | null;
    readonly errorMsg: string | null;
    readonly aiSpeed: AiSpeed;
    readonly aiThinking: boolean;
    readonly historyLength: number;
    readonly legalActions: readonly GameAction[];
    readonly currentMoveStep: {
      readonly mover: PlayerState;
      readonly step: StepOutcome;
    } | null;
    readonly selectedHandCardId: number | null;
    readonly selectedBoardKey1: CoordKey | null;
    readonly selectedBoardKey2: CoordKey | null;
    readonly handElevated?: boolean;
    readonly blurbOverrides: Readonly<Record<string, string>>;
    readonly onDispatch: (action: GameAction) => void;
    readonly onPlayAgain: () => void;
    readonly savedReplayId?: string | null;
    readonly onSaveReplay?: () => void;
    readonly onOpenFeedback?: () => void;
    readonly onStepAi: () => void;
    readonly onCancelAndPauseAi: () => void;
    readonly onExitReplay: () => void;
    readonly onBranchFromReplay: () => void;
  }

  let {
    state: gameState,
    interactionMode,
    actingPlayer,
    errorMsg,
    aiSpeed,
    aiThinking,
    historyLength,
    legalActions,
    currentMoveStep,
    selectedHandCardId,
    selectedBoardKey1,
    selectedBoardKey2,
    handElevated = false,
    blurbOverrides,
    onDispatch,
    onPlayAgain,
    savedReplayId = null,
    onSaveReplay,
    onOpenFeedback,
    onStepAi,
    onCancelAndPauseAi,
    onExitReplay,
    onBranchFromReplay,
  }: Props = $props();

  const isLiveHuman = $derived(interactionMode.kind === 'live-human');
  const activeReplayIndex = $derived(
    interactionMode.kind === 'replay' ? interactionMode.replayIndex : null,
  );
  const phase = $derived(gameState.phase);

  const stepMoveActions = $derived(
    legalActions.filter(
      (a): a is Extract<GameAction, { type: 'step-move' }> => a.type === 'step-move',
    ),
  );
  const selectSwappedGoalItems = $derived(
    legalActions
      .filter(
        (a): a is Extract<GameAction, { type: 'select-swapped-goal' }> =>
          a.type === 'select-swapped-goal',
      )
      .flatMap((act) => {
        const card = gameState.cardsById[act.cardId];
        return card ? [{ act, card }] : [];
      }),
  );
  const trimHandItems = $derived(
    legalActions
      .filter(
        (a): a is Extract<GameAction, { type: 'discard-hand-card' }> =>
          a.type === 'discard-hand-card',
      )
      .map((act) => ({
        act,
        label:
          gameState.cardsById[act.cardId]?.roleName.replace(/\s+/g, ' ').trim() ??
          `#${String(act.cardId)}`,
      })),
  );
  const greedReinventAction = $derived.by(() => {
    const acts = legalActions.filter(
      (a): a is Extract<GameAction, { type: 'greed-reinvent-goal' }> =>
        a.type === 'greed-reinvent-goal',
    );
    if (acts.length === 0) return null;
    if (selectedHandCardId !== null) {
      return acts.find((a) => a.cardId === selectedHandCardId) ?? acts[0]!;
    }
    return acts[0]!;
  });
  const greedReinventLabel = $derived(
    greedReinventAction
      ? (gameState.cardsById[greedReinventAction.cardId]?.roleName.replace(/\s+/g, ' ').trim() ??
          `#${String(greedReinventAction.cardId)}`)
      : '',
  );

  const showSelectSwappedGoalDialog = $derived(
    isLiveHuman && phase.kind === 'select-swapped-goal' && selectSwappedGoalItems.length > 0,
  );
  const showCharmSwapDialog = $derived(isLiveHuman && phase.kind === 'charm-swap');
  const voidSwapCopy = $derived(voidGoalPromptCopy(gameState.ruleset.goalSwap));
</script>

{#if showSelectSwappedGoalDialog}
  <div class={styles.cardChoicePanel} role="dialog" aria-label="Choose replacement Goal">
    <div class={styles.cardChoiceHeader}>
      <strong>Choose your new Goal card</strong>
      <span>Click one of the revealed cards to become your Goal (the other is discarded).</span>
    </div>
    <div class={styles.cardChoiceGrid}>
      {#each selectSwappedGoalItems as item (item.act.cardId)}
        <CardChoiceOption
          card={item.card}
          clipId={`swap-goal-${String(item.act.cardId)}`}
          {blurbOverrides}
          onSelect={() => onDispatch(item.act)}
        />
      {/each}
    </div>
  </div>
{/if}

{#if showCharmSwapDialog && phase.kind === 'charm-swap'}
  <CharmSwapPanel
    state={gameState}
    targetPlayerId={phase.targetPlayerId}
    {legalActions}
    {blurbOverrides}
    {onDispatch}
  />
{/if}

<div
  class={[styles.promptStack, { [styles.isHandElevated ?? '']: handElevated }]}
  aria-live="polite"
>
  {#if errorMsg}
    <div class={styles.errorToast}>{errorMsg}</div>
  {/if}

  {#if interactionMode.kind === 'config-loading'}
    <div class={styles.pill} role="status">
      <span>Loading game configuration…</span>
    </div>
  {/if}

  {#if activeReplayIndex !== null}
    <div class={`${styles.pill ?? ''} ${styles.isReplay ?? ''}`}>
      <span>
        <strong>Replay</strong> · Step {activeReplayIndex + 1} / {historyLength + 1} (T{
          gameState.turn
        })
      </span>
      <div class={styles.btnRow}>
        <button type="button" class={styles.pillPrimaryBtn} onclick={onExitReplay}>
          Return to Live
        </button>
        <button type="button" class={styles.pillBtn} onclick={onBranchFromReplay}>
          Branch From Here
        </button>
      </div>
    </div>
  {:else}
    {#if interactionMode.kind === 'game-over' && phase.kind === 'game-over'}
      <div class={`${styles.pill ?? ''} ${styles.isVictory ?? ''}`}>
        <strong>{phase.reason}</strong>
        {#if onSaveReplay}
          <button type="button" class={ui.btnSecondary} onclick={() => onSaveReplay()}>
            {savedReplayId ? `Saved (${savedReplayId})` : 'Save Replay'}
          </button>
        {/if}
        {#if onOpenFeedback}
          <button type="button" class={ui.btnSecondary} onclick={() => onOpenFeedback()}>
            Rate Match
          </button>
        {/if}
        <button type="button" class={ui.btnPrimary} onclick={onPlayAgain}>Play Again</button>
      </div>
    {/if}

    {#if interactionMode.kind === 'live-ai'}
      <div class={styles.pill}>
        <SeatDot color={actingPlayer?.color} />
        {#if aiThinking}
          <span class={styles.thinkingDot} aria-hidden="true"></span>
        {/if}
        <span>
          <strong>{actingPlayer?.name}</strong>{' '}
          {aiThinking ? 'is thinking…' : aiSpeed === 'paused' ? 'is paused' : 'is up next'}
        </span>
        {#if aiThinking}
          <button type="button" class={styles.pillBtn} onclick={onCancelAndPauseAi}>Pause</button>
        {:else}
          <button type="button" class={styles.pillBtn} onclick={onStepAi}>Step</button>
        {/if}
      </div>
    {/if}

    {#if
      isLiveHuman && legalActions.length > 0 && !showSelectSwappedGoalDialog && !showCharmSwapDialog
    }
      <div class={styles.pill}>
        <SeatDot color={actingPlayer?.color} />

        {#if phase.kind === 'setup-goal'}
          <span><strong>Choose your Goal</strong> — pick a card from your hand above.</span>
        {:else if phase.kind === 'setup-place'}
          <span><strong>Place starting card</strong> — tap a <code>+</code> hex on the table.</span>
        {:else if phase.kind === 'setup-explorer'}
          <span><strong>Place your explorer</strong> — tap any path tile on the maze.</span>
        {:else if phase.kind === 'choose-turn-order'}
          <span><strong>Your turn</strong> — move 5 steps or place a card.</span>
          <div class={styles.btnRow}>
            <button
              type="button"
              class={styles.pillPrimaryBtn}
              onclick={() => onDispatch({ type: 'choose-turn-order', order: 'move-first' })}
            >
              Move First
            </button>
            <button
              type="button"
              class={styles.pillBtn}
              onclick={() => onDispatch({ type: 'choose-turn-order', order: 'play-first' })}
            >
              Play Card First
            </button>
          </div>
        {:else if phase.kind === 'pick-goal-from-hand'}
          <span>
            <strong>Pick a new Goal</strong> from your hand above{phase.disallowCardId !== undefined
              ? ' (your previous Goal is disabled).'
              : '.'}
          </span>
        {:else if phase.kind === 'play-card'}
          <div class={styles.btnRow}>
            <span>
              <strong>{phase.isGreedBonus ? 'Greed bonus play' : 'Play a card'}</strong> — pick from
              hand and tap a <code>+</code> hex{greedReinventAction
                ? ' or reinvent your Goal.'
                : '.'}
            </span>
            {#if greedReinventAction}
              <button
                type="button"
                class={styles.pillBtn}
                onclick={() => onDispatch(greedReinventAction)}
              >
                Swap {greedReinventLabel} into Goal
              </button>
            {/if}
          </div>
        {:else if phase.kind === 'move'}
          {#if stepMoveActions.length > 1}
            <div class={styles.btnRow}>
              <span>Pick fork ({pluralSteps(phase.move.stepsRemaining)} left):</span>
              {#each stepMoveActions as act, idx (act.branch ?? String(idx))}
                <button type="button" class={styles.pillPrimaryBtn} onclick={() => onDispatch(act)}>
                  Branch {idx === 0 ? 'A' : 'B'}
                </button>
              {/each}
            </div>
          {:else}
            <div class={styles.btnRow}>
              <span>
                {currentMoveStep?.step.kind === 'void'
                  ? `Void ahead (${pluralSteps(phase.move.stepsRemaining)} left)`
                  : currentMoveStep?.step.kind === 'dead-end'
                    ? `Dead-end ahead (${pluralSteps(phase.move.stepsRemaining)} left)`
                    : `Move ${pluralSteps(phase.move.stepsRemaining)}`}
              </span>
              <button
                type="button"
                class={styles.pillPrimaryBtn}
                onclick={() => onDispatch({ type: 'step-move' })}
              >
                {currentMoveStep?.step.kind === 'void'
                  ? 'Enter Void (Space)'
                  : currentMoveStep?.step.kind === 'dead-end'
                    ? 'Reverse (Space)'
                    : 'Step Forward (Space)'}
              </button>
            </div>
          {/if}
        {:else if phase.kind === 'choose-void-goal'}
          <div class={styles.btnRow}>
            <span><strong>Void</strong> — {voidSwapCopy.prompt}</span>
            <button
              type="button"
              class={styles.pillPrimaryBtn}
              onclick={() => onDispatch({ type: 'choose-void-goal', swapGoal: false })}
            >
              Keep Goal
            </button>
            <button
              type="button"
              class={styles.pillBtn}
              onclick={() => onDispatch({ type: 'choose-void-goal', swapGoal: true })}
            >
              {voidSwapCopy.swapLabel}
            </button>
          </div>
        {:else if phase.kind === 'trim-hand'}
          <div class={styles.btnRow}>
            <span>
              <strong>Trim hand</strong> — click a card to discard down to {phase.maxHand}:
            </span>
            {#each trimHandItems as item (item.act.cardId)}
              <button type="button" class={styles.pillBtn} onclick={() => onDispatch(item.act)}>
                Discard {item.label}
              </button>
            {/each}
          </div>
        {:else if phase.kind === 'choose-power'}
          <ChoosePowerPanel ruleset={gameState.ruleset} {legalActions} {onDispatch} />
        {:else if phase.kind === 'resolve-power'}
          <ResolvePowerPanel
            power={phase.pending.power}
            state={gameState}
            {legalActions}
            {selectedHandCardId}
            {selectedBoardKey1}
            {selectedBoardKey2}
            {onDispatch}
          />
        {/if}
      </div>
    {/if}
  {/if}
</div>
