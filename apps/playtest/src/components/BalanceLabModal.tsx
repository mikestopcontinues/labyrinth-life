import { createSignal, For, Show } from 'solid-js';
import {
  POWER_META,
  RULESET_PRESETS,
  runSimulation,
  type AiDifficulty,
  type SimulationReport,
} from '@labyrinth-life/engine';

export function BalanceLabModal(props: { readonly onClose: () => void }) {
  const [games, setGames] = createSignal(20);
  const [players, setPlayers] = createSignal(3);
  const [difficulty, setDifficulty] = createSignal<AiDifficulty>('medium');
  const [presetA, setPresetA] = createSignal(RULESET_PRESETS[0]!.id);
  const [presetB, setPresetB] = createSignal(RULESET_PRESETS[1]!.id);
  const [reportA, setReportA] = createSignal<SimulationReport | null>(null);
  const [reportB, setReportB] = createSignal<SimulationReport | null>(null);
  const [running, setRunning] = createSignal(false);
  const [elapsedMs, setElapsedMs] = createSignal(0);

  const handleRun = () => {
    setRunning(true);
    setTimeout(() => {
      const t0 = performance.now();
      const rA = RULESET_PRESETS.find((r) => r.id === presetA())!;
      const rB = RULESET_PRESETS.find((r) => r.id === presetB())!;
      const diffs = Array.from({ length: players() }, () => difficulty());
      const resA = runSimulation({
        games: games(),
        playerCount: players(),
        difficulties: diffs,
        ruleset: rA,
        seedPrefix: 'lab-a',
        checkInvariants: false,
      });
      const resB =
        presetB() === presetA()
          ? null
          : runSimulation({
              games: games(),
              playerCount: players(),
              difficulties: diffs,
              ruleset: rB,
              seedPrefix: 'lab-a',
              checkInvariants: false,
            });
      setElapsedMs(performance.now() - t0);
      setReportA(resA);
      setReportB(resB);
      setRunning(false);
    }, 16);
  };

  return (
    <div class="modal-backdrop" onClick={props.onClose}>
      <div class="modal-card modal-wide" onClick={(e) => e.stopPropagation()}>
        <header class="modal-header">
          <div>
            <h2>Headless Balance Lab</h2>
            <p>
              Run seeded AI batches right in-browser to compare rulesets, seat balance, and power
              win-rate lift.
            </p>
          </div>
          <button type="button" class="btn-ghost" onClick={props.onClose}>
            &times;
          </button>
        </header>

        <div class="modal-body">
          <div class="lab-controls">
            <label class="field" for="lab-games">
              <span>Games</span>
              <input
                id="lab-games"
                name="labGames"
                type="number"
                min="4"
                max="100"
                value={games()}
                onInput={(e) => setGames(Math.max(2, Number(e.currentTarget.value)))}
              />
            </label>
            <label class="field" for="lab-players">
              <span>Players</span>
              <select
                id="lab-players"
                name="labPlayers"
                value={players()}
                onChange={(e) => setPlayers(Number(e.currentTarget.value))}
              >
                <For each={[2, 3, 4, 5, 6]}>{(n) => <option value={n}>{n}P</option>}</For>
              </select>
            </label>
            <label class="field" for="lab-ai-level">
              <span>AI Level</span>
              <select
                id="lab-ai-level"
                name="labAiLevel"
                value={difficulty()}
                onChange={(e) => setDifficulty(e.currentTarget.value as AiDifficulty)}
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
            <label class="field" for="lab-ruleset-a">
              <span>Ruleset A</span>
              <select
                id="lab-ruleset-a"
                name="labRulesetA"
                value={presetA()}
                onChange={(e) => setPresetA(e.currentTarget.value)}
              >
                <For each={RULESET_PRESETS}>{(p) => <option value={p.id}>{p.name}</option>}</For>
              </select>
            </label>
            <label class="field" for="lab-ruleset-b">
              <span>Compare vs B</span>
              <select
                id="lab-ruleset-b"
                name="labRulesetB"
                value={presetB()}
                onChange={(e) => setPresetB(e.currentTarget.value)}
              >
                <For each={RULESET_PRESETS}>{(p) => <option value={p.id}>{p.name}</option>}</For>
              </select>
            </label>
            <button type="button" class="btn-primary" disabled={running()} onClick={handleRun}>
              {running() ? 'Simulating…' : 'Run Batch'}
            </button>
          </div>

          <Show when={reportA()}>
            {(rA) => (
              <div class="lab-results">
                <div class="lab-summary-grid">
                  <div class="stat-card">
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
                      <div class="stat-card">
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

                <table class="power-table">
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
                              <span
                                class="power-pill"
                                style={{ background: POWER_META[ps.power].hex }}
                              >
                                {ps.power.toUpperCase()}
                              </span>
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
