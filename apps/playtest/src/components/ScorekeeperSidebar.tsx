import type { GameState } from '@labyrinth-life/engine';
import { PowerPill, SeatDot } from '@labyrinth-life/ui';
import { createMemo, For, Show } from 'solid-js';
import { getPowerPillLabel } from '../rulesetCardCopy';
import { computeShieldVisuals } from '../shieldVisuals';
import styles from './ScorekeeperSidebar.module.css';

export type ScorekeeperSidebarProps = {
  readonly state: GameState;
  readonly historyLength: number;
  readonly replayIndex: number | null;
  readonly onSetReplayIndex: (index: number | null) => void;
  readonly onInspectGoalCard: (cardId: number, ownerName: string) => void;
};

export function ScorekeeperSidebar(props: ScorekeeperSidebarProps) {
  const shieldVisuals = createMemo(() => computeShieldVisuals(props.state));

  const currentStep = () => (props.replayIndex === null ? props.historyLength : props.replayIndex);

  const stepTo = (next: number) => {
    const clamped = Math.max(0, Math.min(props.historyLength, next));
    props.onSetReplayIndex(clamped >= props.historyLength ? null : clamped);
  };

  return (
    <aside class={styles.sidebar}>
      <section class={styles.scorekeeperPanel}>
        <div class={styles.panelHeading}>
          <h2>Scorekeeper</h2>
          <span class={styles.targetBadge}>Target {props.state.targetPoints}</span>
        </div>

        <div class={styles.scoreList}>
          <For each={props.state.players.map((p) => p.id)}>
            {(playerId) => {
              const p = () => props.state.players[playerId]!;
              const pct = () =>
                Math.max(0, Math.min(100, (p().score / props.state.targetPoints) * 100));
              const isActive = () => playerId === props.state.activePlayerIndex;
              const goalCard = () =>
                p().goalCardId !== null ? props.state.cardsById[p().goalCardId!]! : null;
              const shield = () => shieldVisuals().playerBadges.get(playerId) ?? null;

              return (
                <div class={`${styles.scoreRow}${isActive() ? ` ${styles.isActive}` : ''}`}>
                  <div class={styles.scoreRowTop}>
                    <div class={styles.playerId}>
                      <SeatDot color={p().color} />
                      <strong>{p().name}</strong>
                      <span class={styles.roleBadge}>{p().control}</span>
                    </div>
                    <span
                      class={`${styles.scoreValue}${p().score < 0 ? ` ${styles.isNegative}` : ''}`}
                    >
                      {p().score}
                    </span>
                  </div>
                  <div class={styles.scoreBarTrack}>
                    <div
                      class={styles.scoreBarFill}
                      style={{ width: `${pct()}%`, background: p().color }}
                    />
                  </div>
                  <Show when={shield()}>
                    {(sh) => (
                      <div
                        class={styles.shieldBadge}
                        style={{ 'border-color': p().color }}
                        title={sh().tooltip}
                        data-player-shield-badge={playerId}
                      >
                        <span class={styles.shieldGlyph} aria-hidden="true">
                          🛡
                        </span>
                        <span>{sh().label}</span>
                      </div>
                    )}
                  </Show>
                  <Show when={goalCard()}>
                    {(g) => (
                      <button
                        type="button"
                        class={styles.goalStrip}
                        title="Click to inspect full Goal card"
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
                        <span class={styles.goalName}>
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
      </section>

      <section class={styles.logPanel}>
        <div class={styles.panelHeading}>
          <h2>Turn Log</h2>
          <span class={styles.mutedMeta}>{props.state.ruleset.id}</span>
        </div>

        <Show when={props.historyLength > 0}>
          <div class={styles.replayBar} aria-label="Turn history replay">
            <div class={styles.replayControls}>
              <button
                type="button"
                class={styles.replayBtn}
                title="First recorded step"
                aria-label="First recorded step"
                disabled={currentStep() <= 0}
                onClick={() => stepTo(0)}
              >
                ⏮
              </button>
              <button
                type="button"
                class={styles.replayBtn}
                title="Previous step"
                aria-label="Previous step"
                disabled={currentStep() <= 0}
                onClick={() => stepTo(currentStep() - 1)}
              >
                ◀
              </button>
              <input
                type="range"
                class={styles.replaySlider}
                min="0"
                max={props.historyLength}
                value={currentStep()}
                aria-label="Replay step scrubber"
                onInput={(e) => stepTo(Number(e.currentTarget.value))}
              />
              <button
                type="button"
                class={styles.replayBtn}
                title="Next step"
                aria-label="Next step"
                disabled={props.replayIndex === null}
                onClick={() => stepTo(currentStep() + 1)}
              >
                ▶
              </button>
              <button
                type="button"
                class={`${styles.replayLiveBtn}${props.replayIndex !== null ? ` ${styles.isScrubbing}` : ''}`}
                disabled={props.replayIndex === null}
                onClick={() => props.onSetReplayIndex(null)}
              >
                Live
              </button>
            </div>
            <div class={styles.replayMeta}>
              <span>
                {props.replayIndex === null
                  ? `Live · ${props.historyLength} steps recorded`
                  : `Replay step ${props.replayIndex + 1} / ${props.historyLength + 1} (T${props.state.turn})`}
              </span>
            </div>
          </div>
        </Show>

        <ol class={styles.eventLog}>
          <For each={props.state.events.slice(-40).toReversed()}>
            {(ev) => (
              <li class={`${styles.logItem}${ev.fizzled ? ` ${styles.isFizzle}` : ''}`}>
                <span class={styles.logTurn}>T{ev.turn}</span>
                <span>{ev.summary}</span>
              </li>
            )}
          </For>
        </ol>
      </section>
    </aside>
  );
}
