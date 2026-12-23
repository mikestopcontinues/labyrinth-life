import { Popover } from '@kobalte/core/popover';
import type { GameState } from '@labyrinth-life/engine';
import { PowerPill, SeatDot } from '@labyrinth-life/ui';
import { Shield } from '@lucide/solid';
import { createMemo, For, Show } from 'solid-js';
import { getPowerPillLabel } from '../rulesetCardCopy';
import { computeShieldVisuals } from '../shieldVisuals';
import styles from './FloatingScoreStrip.module.css';

export type FloatingScoreStripProps = {
  readonly state: GameState;
  readonly aiThinking: boolean;
  readonly isReplayMode: boolean;
  readonly onInspectGoalCard: (cardId: number, ownerName: string) => void;
};

export function FloatingScoreStrip(props: FloatingScoreStripProps) {
  const shieldVisuals = createMemo(() => computeShieldVisuals(props.state));

  return (
    <div class={styles.scoreHud} aria-label="Players and scores">
      <Popover>
        <Popover.Trigger class={styles.stripTrigger} aria-label="View player scores and goals">
          <div class={styles.seatPills}>
            <For each={props.state.players.map((p) => p.id)}>
              {(playerId) => {
                const p = () => props.state.players[playerId]!;
                const isActive = () => playerId === props.state.activePlayerIndex;
                const isThinkingHere = () =>
                  !props.isReplayMode && props.aiThinking && isActive() && p().control !== 'human';
                const shield = () => shieldVisuals().playerBadges.get(playerId) ?? null;

                return (
                  <span
                    class={`${styles.seatChip}${isActive() ? ` ${styles.isActive}` : ''}${isThinkingHere() ? ` ${styles.isThinking}` : ''}`}
                    style={isActive() ? { 'border-color': p().color } : undefined}
                  >
                    <SeatDot color={p().color} />
                    <span class={styles.seatName}>{p().name}</span>
                    <Show when={shield()}>
                      {(sh) => (
                        <span class={styles.shieldIcon} title={sh().tooltip}>
                          <Shield size={11} />
                        </span>
                      )}
                    </Show>
                    <strong class={styles.seatScore}>{p().score}</strong>
                  </span>
                );
              }}
            </For>
          </div>
          <span class={styles.targetChip} title="Winning target score">
            /{props.state.targetPoints}
          </span>
        </Popover.Trigger>

        <Popover.Portal>
          <Popover.Content class={styles.popoverCard}>
            <div class={styles.popoverHeader}>
              <div>
                <strong>Table Overview</strong>
                <span class={styles.popoverMeta}>
                  Turn {props.state.turn} · Target {props.state.targetPoints} pts
                </span>
              </div>
              <span class={styles.deckMeta}>
                Deck {props.state.drawPile.length} · Board {Object.keys(props.state.board).length} ·
                Discard {props.state.discardPile.length}
              </span>
            </div>

            <div class={styles.detailList}>
              <For each={props.state.players.map((p) => p.id)}>
                {(playerId) => {
                  const p = () => props.state.players[playerId]!;
                  const isActive = () => playerId === props.state.activePlayerIndex;
                  const pct = () =>
                    Math.max(0, Math.min(100, (p().score / props.state.targetPoints) * 100));
                  const goalCard = () =>
                    p().goalCardId !== null ? props.state.cardsById[p().goalCardId!]! : null;
                  const shield = () => shieldVisuals().playerBadges.get(playerId) ?? null;

                  return (
                    <div class={`${styles.detailRow}${isActive() ? ` ${styles.isActive}` : ''}`}>
                      <div class={styles.detailTop}>
                        <div class={styles.detailIdentity}>
                          <SeatDot color={p().color} />
                          <strong>{p().name}</strong>
                          <span class={styles.controlTag}>{p().control}</span>
                        </div>
                        <span class={styles.detailScore}>
                          {p().score} / {props.state.targetPoints}
                        </span>
                      </div>
                      <div class={styles.progressTrack}>
                        <div
                          class={styles.progressFill}
                          style={{ width: `${pct()}%`, background: p().color }}
                        />
                      </div>
                      <Show when={shield()}>
                        {(sh) => (
                          <div
                            class={styles.shieldNote}
                            style={{ 'border-color': p().color }}
                            title={sh().tooltip}
                            data-player-shield-badge={playerId}
                          >
                            <Shield size={11} />
                            <span>{sh().label}</span>
                          </div>
                        )}
                      </Show>
                      <Show when={goalCard()}>
                        {(g) => (
                          <button
                            type="button"
                            class={styles.goalInspectBtn}
                            onClick={() => props.onInspectGoalCard(g().id, p().name)}
                          >
                            <PowerPill
                              power={g().powers[0]}
                              size="sm"
                              label={getPowerPillLabel(g().powers[0], props.state.ruleset)}
                            />
                            <PowerPill
                              power={g().powers[1]}
                              size="sm"
                              label={getPowerPillLabel(g().powers[1], props.state.ruleset)}
                            />
                            <span class={styles.goalTitle}>
                              {g().roleName.replace(/\s+/g, ' ').trim()}
                            </span>
                          </button>
                        )}
                      </Show>
                    </div>
                  );
                }}
              </For>
            </div>
          </Popover.Content>
        </Popover.Portal>
      </Popover>

      <Show when={props.state.suddenDeath}>
        <span class={styles.statusTag}>Sudden Death</span>
      </Show>
      <Show when={props.isReplayMode}>
        <span class={styles.statusTag}>Replay</span>
      </Show>
    </div>
  );
}
