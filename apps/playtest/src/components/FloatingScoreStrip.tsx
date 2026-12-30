import { getPowerThemeMeta } from '@lablife/contract';
import type { GameState, PowerName, RulesetConfig } from '@lablife/engine';
import { SeatDot } from '@lablife/ui';
import { Shield } from '@lucide/solid';
import { createMemo, For, Show } from 'solid-js';
import { getEffectiveTargetPoints, getTwinTeamSummaries } from '../playHelpers';
import { getActivePowerCopy, isSanctuarySlot } from '../rulesetCardCopy';
import { computeShieldVisuals } from '../shieldVisuals';
import styles from './FloatingScoreStrip.module.css';

export type FloatingScoreStripProps = {
  readonly state: GameState;
  readonly aiThinking: boolean;
  readonly isReplayMode: boolean;
  readonly activeGoalPlayerId?: number | null;
  readonly onSelectPlayerGoal: (playerId: number) => void;
};

const getGoalPowerCode = (power: PowerName, ruleset: RulesetConfig): string => {
  if (isSanctuarySlot(power, ruleset)) return 'SAN';
  return power.slice(0, 3).toUpperCase();
};

function GoalPowerChip(props: { readonly power: PowerName; readonly ruleset: RulesetConfig }) {
  const meta = createMemo(() => getPowerThemeMeta(props.power));
  const code = createMemo(() => getGoalPowerCode(props.power, props.ruleset));
  const copy = createMemo(() => getActivePowerCopy(props.power, props.ruleset));

  return (
    <span
      class={styles.goalPowerChip}
      style={{ background: meta()?.hex ?? '#e5e7eb' }}
      title={copy().label}
      data-goal-power={props.power}
    >
      <Show when={meta()?.iconPath}>
        {(d) => (
          <svg class={styles.goalPowerIcon} viewBox="-1.05 -1.05 2.1 2.1" aria-hidden="true">
            <path d={d()} fill="#0e0e11" />
          </svg>
        )}
      </Show>
      <span class={styles.goalCodeText}>{code()}</span>
    </span>
  );
}

export function FloatingScoreStrip(props: FloatingScoreStripProps) {
  const shieldVisuals = createMemo(() => computeShieldVisuals(props.state));
  const effectiveTarget = createMemo(() => getEffectiveTargetPoints(props.state));
  const isOverdriveTargetLowered = createMemo(() => effectiveTarget() !== props.state.targetPoints);
  const twinTeams = createMemo(() => getTwinTeamSummaries(props.state));

  return (
    <div
      class={styles.scoreHud}
      aria-label="Players, scores, and goals"
      data-player-count={props.state.players.length}
    >
      <div class={styles.scoreBar}>
        <div class={styles.seatPills}>
          <For each={props.state.players.map((p) => p.id)}>
            {(playerId) => {
              const p = () => props.state.players[playerId]!;
              const isActive = () => playerId === props.state.activePlayerIndex;
              const isThinkingHere = () =>
                !props.isReplayMode && props.aiThinking && isActive() && p().control !== 'human';
              const shield = () => shieldVisuals().playerBadges.get(playerId) ?? null;
              const goalCard = () =>
                p().goalCardId !== null ? (props.state.cardsById[p().goalCardId!] ?? null) : null;
              const isGoalOpen = () => props.activeGoalPlayerId === playerId;
              const ariaLabel = () => {
                const g = goalCard();
                const goalPart = g
                  ? `, goal ${getGoalPowerCode(g.powers[0], props.state.ruleset)} and ${getGoalPowerCode(g.powers[1], props.state.ruleset)}`
                  : ', no goal yet';
                return `${p().name}: ${String(p().score)} points${goalPart}${g ? '. Tap to view goal card.' : ''}`;
              };

              return (
                <button
                  type="button"
                  class={`${styles.seatPillBtn}${isActive() ? ` ${styles.isActive}` : ''}${isThinkingHere() ? ` ${styles.isThinking}` : ''}${isGoalOpen() ? ` ${styles.isGoalOpen}` : ''}`}
                  style={isActive() || isGoalOpen() ? { 'border-color': p().color } : undefined}
                  aria-label={ariaLabel()}
                  aria-pressed={goalCard() ? (isGoalOpen() ? 'true' : 'false') : undefined}
                  disabled={goalCard() === null}
                  onClick={() => props.onSelectPlayerGoal(playerId)}
                >
                  <SeatDot color={p().color} />
                  <span class={styles.seatName}>{p().name}</span>
                  <Show when={shield()}>
                    {(sh) => (
                      <span
                        class={styles.shieldIcon}
                        title={sh().tooltip}
                        data-player-shield-badge={playerId}
                      >
                        <Shield size={11} />
                      </span>
                    )}
                  </Show>
                  <strong class={styles.seatScore}>{p().score}</strong>
                  <Show when={goalCard()}>
                    {(g) => (
                      <span class={styles.goalChipsPair}>
                        <GoalPowerChip power={g().powers[0]} ruleset={props.state.ruleset} />
                        <GoalPowerChip power={g().powers[1]} ruleset={props.state.ruleset} />
                      </span>
                    )}
                  </Show>
                </button>
              );
            }}
          </For>
        </div>

        <Show when={twinTeams()}>
          {(teams) => (
            <span
              class={styles.twinSummaryChip}
              title={`Twin Explorers (${teams()[0].mode}) team scores`}
              data-twin-team-summary={teams()[0].mode}
            >
              T1 {teams()[0].aggregateScore} · T2 {teams()[1].aggregateScore}
            </span>
          )}
        </Show>

        <span
          class={styles.targetChip}
          title={
            isOverdriveTargetLowered()
              ? `Overdrive active: winning target lowered from ${props.state.targetPoints} to ${effectiveTarget()}`
              : 'Winning target score'
          }
          data-effective-target={effectiveTarget()}
        >
          /{effectiveTarget()}
        </span>
      </div>

      <Show when={isOverdriveTargetLowered()}>
        <span class={styles.statusTag}>Overdrive</span>
      </Show>
      <Show when={props.state.suddenDeath}>
        <span class={styles.statusTag}>Sudden Death</span>
      </Show>
      <Show when={props.isReplayMode}>
        <span class={styles.statusTag}>Replay</span>
      </Show>
    </div>
  );
}
