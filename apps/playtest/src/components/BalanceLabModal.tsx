import { RULESET_PRESETS, type AiDifficulty, type SimulationReport } from '@labyrinth-life/engine';
import { PowerPill } from '@labyrinth-life/ui';
import { createSignal, For, onCleanup, Show } from 'solid-js';
import { parseAiDifficulty, type LabSearchInput } from '../search';
import { getAiWorkerClient, isAbortError } from '../worker/aiWorkerClient';
import type { BalanceProgress } from '../worker/protocol';
import styles from './BalanceLabModal.module.css';
import ui from './ui.module.css';

export type BalanceLabProps = {
  readonly games: number;
  readonly players: number;
  readonly difficulty: AiDifficulty;
  readonly presetA: string;
  readonly presetB: string;
  readonly closeHref: string;
  readonly onUpdateParams: (patch: Partial<LabSearchInput>) => void;
  readonly onClose: () => void;
};

export function BalanceLabModal(props: BalanceLabProps) {
  const [reportA, setReportA] = createSignal<SimulationReport | null>(null);
  const [reportB, setReportB] = createSignal<SimulationReport | null>(null);
  const [running, setRunning] = createSignal(false);
  const [progress, setProgress] = createSignal<BalanceProgress | null>(null);
  const [errorMsg, setErrorMsg] = createSignal<string | null>(null);
  const [elapsedMs, setElapsedMs] = createSignal(0);

  let activeController: AbortController | null = null;
  let disposed = false;

  const abortActiveBatch = () => {
    if (activeController) {
      activeController.abort();
      activeController = null;
    }
  };

  const cancelBatch = () => {
    abortActiveBatch();
    setRunning(false);
    setProgress(null);
  };

  onCleanup(() => {
    disposed = true;
    abortActiveBatch();
  });

  const handleRun = () => {
    cancelBatch();
    const rA = RULESET_PRESETS.find((r) => r.id === props.presetA) ?? RULESET_PRESETS[0]!;
    const rB = RULESET_PRESETS.find((r) => r.id === props.presetB) ?? RULESET_PRESETS[1]!;
    const compareB = rB.id === rA.id ? null : rB;

    const controller = new AbortController();
    activeController = controller;
    setRunning(true);
    setErrorMsg(null);
    setProgress({ phase: 'A', completed: 0, total: props.games, rulesetId: rA.id });

    void getAiWorkerClient()
      .runBalanceBatch(
        {
          games: props.games,
          playerCount: props.players,
          difficulty: props.difficulty,
          rulesetA: rA,
          rulesetB: compareB,
          seedPrefix: 'lab-a',
        },
        (p) => {
          if (!disposed && activeController === controller) {
            setProgress(p);
          }
        },
        controller.signal,
      )
      .then((res) => {
        if (disposed || activeController !== controller) return;
        setElapsedMs(res.elapsedMs);
        setReportA(res.reportA);
        setReportB(res.reportB);
      })
      .catch((err: unknown) => {
        if (disposed || isAbortError(err)) return;
        setErrorMsg(err instanceof Error ? err.message : String(err));
      })
      .finally(() => {
        if (activeController === controller) {
          activeController = null;
        }
        if (!disposed && activeController === null) {
          setRunning(false);
          setProgress(null);
        }
      });
  };

  return (
    <div
      class={ui.modalBackdrop}
      onClick={(e) => {
        if (e.target === e.currentTarget) props.onClose();
      }}
    >
      <div class={`${ui.modalCard} ${ui.modalWide}`}>
        <header class={ui.modalHeader}>
          <div>
            <h2>Headless Balance Lab</h2>
            <p>
              Run seeded AI batches right in-browser to compare rulesets, seat balance, and power
              win-rate lift.
            </p>
          </div>
          <a href={props.closeHref} class={ui.btnGhost} aria-label="Close Balance Lab">
            &times;
          </a>
        </header>

        <div class={ui.modalBody}>
          <div class={styles.labControls}>
            <label class={ui.field} for="lab-games">
              <span>Games</span>
              <input
                id="lab-games"
                name="labGames"
                type="number"
                min="4"
                max="100"
                value={props.games}
                onInput={(e) =>
                  props.onUpdateParams({
                    games: Math.max(2, Math.min(100, Number(e.currentTarget.value) || 20)),
                  })
                }
              />
            </label>
            <label class={ui.field} for="lab-players">
              <span>Players</span>
              <select
                id="lab-players"
                name="labPlayers"
                value={props.players}
                onChange={(e) =>
                  props.onUpdateParams({
                    players: Math.max(2, Math.min(6, Number(e.currentTarget.value) || 3)),
                  })
                }
              >
                <For each={[2, 3, 4, 5, 6]}>{(n) => <option value={n}>{n}P</option>}</For>
              </select>
            </label>
            <label class={ui.field} for="lab-ai-level">
              <span>AI Level</span>
              <select
                id="lab-ai-level"
                name="labAiLevel"
                value={props.difficulty}
                onChange={(e) =>
                  props.onUpdateParams({
                    ai: parseAiDifficulty(e.currentTarget.value, props.difficulty),
                  })
                }
              >
                <option value="easy">Easy (Heuristic)</option>
                <option value="medium">Medium (Heuristic)</option>
                <option value="hard">Hard (Heuristic)</option>
                <option value="az-novice">AlphaZero — Novice</option>
                <option value="az-casual">AlphaZero — Casual</option>
                <option value="az-club">AlphaZero — Club</option>
                <option value="az-expert">AlphaZero — Expert</option>
                <option value="az-master">AlphaZero — Master</option>
                <option value="az-oracle">AlphaZero — Oracle</option>
              </select>
            </label>
            <label class={ui.field} for="lab-ruleset-a">
              <span>Ruleset A</span>
              <select
                id="lab-ruleset-a"
                name="labRulesetA"
                value={props.presetA}
                onChange={(e) => props.onUpdateParams({ a: e.currentTarget.value })}
              >
                <For each={RULESET_PRESETS}>{(p) => <option value={p.id}>{p.name}</option>}</For>
              </select>
            </label>
            <label class={ui.field} for="lab-ruleset-b">
              <span>Compare vs B</span>
              <select
                id="lab-ruleset-b"
                name="labRulesetB"
                value={props.presetB}
                onChange={(e) => props.onUpdateParams({ b: e.currentTarget.value })}
              >
                <For each={RULESET_PRESETS}>{(p) => <option value={p.id}>{p.name}</option>}</For>
              </select>
            </label>
            <button type="button" class={ui.btnPrimary} disabled={running()} onClick={handleRun}>
              {running() ? 'Simulating…' : 'Run Batch'}
            </button>
            <Show when={running()}>
              <button type="button" class={ui.btnSecondary} onClick={cancelBatch}>
                Cancel
              </button>
            </Show>
          </div>

          <Show when={errorMsg()}>{(msg) => <div class={styles.labError}>{msg()}</div>}</Show>

          <Show when={progress()}>
            {(p) => {
              const pct = () => (p().total > 0 ? Math.round((p().completed / p().total) * 100) : 0);
              return (
                <div class={styles.labProgress} role="status" aria-live="polite">
                  <div class={styles.labProgressText}>
                    <span>
                      Simulating Ruleset {p().phase} ({p().rulesetId}) in background worker…
                    </span>
                    <strong>
                      {p().completed}/{p().total} games ({pct()}%)
                    </strong>
                  </div>
                  <div class={styles.labProgressTrack}>
                    <div class={styles.labProgressFill} style={{ width: `${pct()}%` }} />
                  </div>
                </div>
              );
            }}
          </Show>

          <Show when={reportA()}>
            {(rA) => (
              <div class={styles.labResults}>
                <div class={styles.labSummaryGrid}>
                  <div class={styles.statCard}>
                    <h3>{rA().rulesetId}</h3>
                    <dl>
                      <div>
                        <dt>Completed</dt>
                        <dd>
                          {rA().gamesCompleted}/{rA().gamesRequested} ({elapsedMs().toFixed(0)}ms)
                        </dd>
                      </div>
                      <div>
                        <dt>Avg Turns</dt>
                        <dd>
                          {rA().avgTurns.toFixed(1)} ({rA().minTurns}–{rA().maxTurns})
                        </dd>
                      </div>
                      <div>
                        <dt>Dead-ends / Voids</dt>
                        <dd>
                          {rA().deadEndsPerGame.toFixed(1)} / {rA().voidsPerGame.toFixed(1)}
                        </dd>
                      </div>
                      <div>
                        <dt>Seat Win %</dt>
                        <dd>
                          {rA()
                            .seatWinRates.map((w, i) => `P${i + 1} ${(w * 100).toFixed(0)}%`)
                            .join(' · ')}
                        </dd>
                      </div>
                    </dl>
                  </div>

                  <Show when={reportB()}>
                    {(rB) => (
                      <div class={styles.statCard}>
                        <h3>{rB().rulesetId}</h3>
                        <dl>
                          <div>
                            <dt>Completed</dt>
                            <dd>
                              {rB().gamesCompleted}/{rB().gamesRequested}
                            </dd>
                          </div>
                          <div>
                            <dt>Avg Turns</dt>
                            <dd>
                              {rB().avgTurns.toFixed(1)} ({rB().minTurns}–{rB().maxTurns})
                            </dd>
                          </div>
                          <div>
                            <dt>Dead-ends / Voids</dt>
                            <dd>
                              {rB().deadEndsPerGame.toFixed(1)} / {rB().voidsPerGame.toFixed(1)}
                            </dd>
                          </div>
                          <div>
                            <dt>Seat Win %</dt>
                            <dd>
                              {rB()
                                .seatWinRates.map((w, i) => `P${i + 1} ${(w * 100).toFixed(0)}%`)
                                .join(' · ')}
                            </dd>
                          </div>
                        </dl>
                      </div>
                    )}
                  </Show>
                </div>

                <table class={styles.powerTable}>
                  <thead>
                    <tr>
                      <th>Power</th>
                      <th>Uses/G</th>
                      <th>Fizzle %</th>
                      <th>Win % When Used (A)</th>
                      <Show when={reportB()}>
                        <th>Win % (B)</th>
                      </Show>
                    </tr>
                  </thead>
                  <tbody>
                    <For each={rA().powerStats}>
                      {(ps) => {
                        const matchB = () =>
                          reportB()?.powerStats.find((b) => b.power === ps.power);
                        return (
                          <tr>
                            <td>
                              <PowerPill power={ps.power} />
                            </td>
                            <td>{ps.avgUsesPerGame.toFixed(2)}</td>
                            <td>{(ps.fizzleRate * 100).toFixed(1)}%</td>
                            <td>{(ps.winnerUseRate * 100).toFixed(1)}%</td>
                            <Show when={reportB()}>
                              <td>{((matchB()?.winnerUseRate ?? 0) * 100).toFixed(1)}%</td>
                            </Show>
                          </tr>
                        );
                      }}
                    </For>
                  </tbody>
                </table>
              </div>
            )}
          </Show>
        </div>
      </div>
    </div>
  );
}
