<script lang="ts">
  import { getPowerThemeMeta, type RulesetSpec } from '@lablife/contract';
  import type { GameState, PowerName } from '@lablife/engine';
  import { SeatDot } from '@lablife/ui/svelte';
  import Shield from '@lucide/svelte/icons/shield';
  import { isCardKnownToPlayer } from '../playHelpers';
  import { getActivePowerCopy, isSanctuarySlot } from '../rulesetCardCopy';
  import { computeShieldVisuals } from '../shieldVisuals';
  import styles from './FloatingScoreStrip.module.css';

  const getGoalPowerCode = (power: PowerName, ruleset: RulesetSpec): string =>
    isSanctuarySlot(power, ruleset) ? 'SAN' : power.slice(0, 3).toUpperCase();

  interface Props {
    readonly state: GameState;
    readonly viewerPlayerId?: number | null;
    readonly aiThinking: boolean;
    readonly isReplayMode: boolean;
    readonly activeGoalPlayerId?: number | null;
    readonly onSelectPlayerGoal: (playerId: number) => void;
  }

  let {
    state: gameState,
    viewerPlayerId = null,
    aiThinking,
    isReplayMode,
    activeGoalPlayerId = null,
    onSelectPlayerGoal,
  }: Props = $props();

  const shieldVisuals = $derived(computeShieldVisuals(gameState));

  const seatItems = $derived.by(() =>
    gameState.players.map((p) => {
      const isActive = p.id === gameState.activePlayerIndex;
      const isThinkingHere = !isReplayMode && aiThinking && isActive && p.control !== 'human';
      const shield = shieldVisuals.playerBadges.get(p.id) ?? null;
      let knownCount = 0;
      if (viewerPlayerId !== null && viewerPlayerId !== p.id) {
        for (let i = 0; i < p.hand.length; i++) {
          if (isCardKnownToPlayer(p.handKnownBy, i, viewerPlayerId)) knownCount += 1;
        }
      }
      const goalCard = p.goalCardId !== null ? (gameState.cardsById[p.goalCardId] ?? null) : null;
      const isGoalOpen = activeGoalPlayerId === p.id;
      const chips = goalCard
        ? goalCard.powers.map((pw) => {
            const meta = getPowerThemeMeta(pw);
            return {
              power: pw,
              hex: meta?.hex ?? '#e5e7eb',
              iconPath: meta?.iconPath,
              code: getGoalPowerCode(pw, gameState.ruleset),
              label: getActivePowerCopy(pw, gameState.ruleset).label,
            };
          })
        : null;
      return {
        id: p.id,
        name: p.name,
        color: p.color,
        score: p.score,
        isActive,
        isThinkingHere,
        isGoalOpen,
        shield,
        chips,
        knownCount,
        hasGoal: goalCard !== null,
      };
    }),
  );
</script>

<div
  class={styles.scoreHud}
  aria-label="Players, scores, and goals"
  data-player-count={gameState.players.length}
>
  <div class={styles.scoreBar}>
    <div class={styles.seatPills}>
      {#each seatItems as seat (seat.id)}
        <button
          type="button"
          class={[
            styles.seatPillBtn,
            {
              [styles.isActive ?? '']: seat.isActive,
              [styles.isThinking ?? '']: seat.isThinkingHere,
              [styles.isGoalOpen ?? '']: seat.isGoalOpen,
            },
          ]}
          style:border-color={seat.isActive || seat.isGoalOpen ? seat.color : undefined}
          title={
            seat.knownCount > 0
              ? `${seat.name} · ${String(seat.knownCount)} peeked card(s)`
              : undefined
          }
          aria-pressed={seat.hasGoal ? (seat.isGoalOpen ? 'true' : 'false') : undefined}
          disabled={!seat.hasGoal}
          onclick={() => onSelectPlayerGoal(seat.id)}
        >
          <SeatDot color={seat.color} />
          <span class={styles.seatName}>{seat.name}</span>
          {#if seat.shield}
            <span
              class={styles.shieldIcon}
              title={seat.shield.tooltip}
              aria-hidden="true"
              data-player-shield-badge={seat.id}
            >
              <Shield size={11} />
            </span>
          {/if}
          <strong class={styles.seatScore}>{seat.score}</strong>
          {#if seat.chips}
            <span class={styles.goalChipsPair}>
              {#each seat.chips as chip (`${seat.id}-${chip.power}`)}
                <span
                  class={styles.goalPowerChip}
                  style:background={chip.hex}
                  title={chip.label}
                  data-goal-power={chip.power}
                >
                  {#if chip.iconPath}
                    <svg
                      class={styles.goalPowerIcon}
                      viewBox="-1.05 -1.05 2.1 2.1"
                      aria-hidden="true"
                    >
                      <path d={chip.iconPath} fill="#0e0e11" />
                    </svg>
                  {/if}
                  <span class={styles.goalCodeText}>{chip.code}</span>
                </span>
              {/each}
            </span>
          {/if}
        </button>
      {/each}
    </div>

    <span
      class={styles.targetChip}
      title="Winning target score"
      data-effective-target={gameState.targetPoints}
    >
      /{gameState.targetPoints}
    </span>
  </div>

  {#if isReplayMode}
    <span class={styles.statusTag}>Replay</span>
  {/if}
</div>
