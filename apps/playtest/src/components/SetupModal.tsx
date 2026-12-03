import { createSignal, For, untrack } from 'solid-js';
import {
  CANONICAL_RULESET,
  getDefaultTargetPoints,
  PLAYER_COLORS,
  RULESET_PRESETS,
  type PlayerConfig,
  type PlayerControl,
  type RulesetConfig,
} from '@labyrinth-life/engine';

export type SetupResult = {
  readonly seed: string;
  readonly players: readonly PlayerConfig[];
  readonly targetPoints: number;
  readonly ruleset: RulesetConfig;
};

export function SetupModal(props: {
  readonly initialPlayers: readonly PlayerConfig[];
  readonly initialTarget: number;
  readonly initialSeed: string;
  readonly initialRuleset: RulesetConfig;
  readonly onCancel: () => void;
  readonly onStart: (result: SetupResult) => void;
}) {
  const init = untrack(() => ({
    players: props.initialPlayers,
    target: props.initialTarget,
    seed: props.initialSeed,
    ruleset: props.initialRuleset,
  }));

  const [playerCount, setPlayerCount] = createSignal(init.players.length);
  const [targetPoints, setTargetPoints] = createSignal(init.target);
  const [seed, setSeed] = createSignal(init.seed);
  const [presetId, setPresetId] = createSignal(init.ruleset.id);
  const [allowNegative, setAllowNegative] = createSignal(init.ruleset.allowNegativeScores);
  const [connectivity, setConnectivity] = createSignal(init.ruleset.connectivityMode);
  const [powerChainMode, setPowerChainMode] = createSignal(init.ruleset.powerChainMode);
  const [voidMode, setVoidMode] = createSignal(init.ruleset.voidOnEmptyDeck);
  const [boardRadius, setBoardRadius] = createSignal<string>(
    init.ruleset.boardRadiusLimit === null ? '' : String(init.ruleset.boardRadiusLimit),
  );

  const [slots, setSlots] = createSignal<PlayerConfig[]>(
    Array.from({ length: 6 }, (_, i) => ({
      name: init.players[i]?.name ?? (i === 0 ? 'You' : `AI ${i}`),
      control: init.players[i]?.control ?? (i === 0 ? 'human' : 'medium'),
      color: PLAYER_COLORS[i % PLAYER_COLORS.length]!,
    })),
  );

  const handleCountChange = (count: number) => {
    setPlayerCount(count);
    setTargetPoints(getDefaultTargetPoints(count));
  };

  const applyPreset = (id: string) => {
    setPresetId(id);
    const p = RULESET_PRESETS.find((r) => r.id === id) ?? CANONICAL_RULESET;
    setAllowNegative(p.allowNegativeScores);
    setConnectivity(p.connectivityMode);
    setPowerChainMode(p.powerChainMode);
    setVoidMode(p.voidOnEmptyDeck);
    setBoardRadius(p.boardRadiusLimit === null ? '' : String(p.boardRadiusLimit));
  };

  const updateSlot = (idx: number, patch: Partial<PlayerConfig>) => {
    setSlots((prev) => prev.map((s, i) => (i === idx ? { ...s, ...patch } : s)));
  };

  const handleSubmit = (e: Event) => {
    e.preventDefault();
    const base = RULESET_PRESETS.find((r) => r.id === presetId()) ?? CANONICAL_RULESET;
    const rawRadius = boardRadius().trim();
    const parsedRadius = rawRadius === '' ? null : Number(rawRadius);
    const radiusVal =
      parsedRadius !== null && Number.isFinite(parsedRadius)
        ? Math.max(1, Math.round(parsedRadius))
        : null;
    const ruleset: RulesetConfig = {
      ...base,
      allowNegativeScores: allowNegative(),
      connectivityMode: connectivity(),
      powerChainMode: powerChainMode(),
      voidOnEmptyDeck: voidMode(),
      boardRadiusLimit: radiusVal,
    };
    const parsedTarget = Number(targetPoints());
    props.onStart({
      seed: seed().trim() || `game-${Date.now()}`,
      players: slots().slice(0, playerCount()),
      targetPoints: Number.isFinite(parsedTarget) ? Math.max(3, Math.round(parsedTarget)) : 18,
      ruleset,
    });
  };

  return (
    <div class="modal-backdrop" onClick={props.onCancel}>
      <form class="modal-card" onClick={(e) => e.stopPropagation()} onSubmit={handleSubmit}>
        <header class="modal-header">
          <div>
            <h2>New Labyrinth Life Game</h2>
            <p>Configure players, AI difficulty levels, target score, and ruleset variants.</p>
          </div>
          <button type="button" class="btn-ghost" aria-label="Close modal" onClick={props.onCancel}>
            &times;
          </button>
        </header>

        <div class="modal-body">
          <div class="form-row-3">
            <div class="field">
              <span>Players</span>
              <div class="segmented">
                <For each={[2, 3, 4, 5, 6]}>
                  {(n) => (
                    <button
                      type="button"
                      class={playerCount() === n ? 'is-active' : ''}
                      onClick={() => handleCountChange(n)}
                    >
                      {n}
                    </button>
                  )}
                </For>
              </div>
            </div>

            <label class="field" for="setup-target-points">
              <span>Target Points</span>
              <input
                id="setup-target-points"
                name="targetPoints"
                type="number"
                min="3"
                max="100"
                value={targetPoints()}
                onInput={(e) => setTargetPoints(Number(e.currentTarget.value))}
              />
            </label>

            <label class="field" for="setup-deck-seed">
              <span>Deck Seed</span>
              <div class="input-with-btn">
                <input
                  id="setup-deck-seed"
                  name="seed"
                  type="text"
                  value={seed()}
                  onInput={(e) => setSeed(e.currentTarget.value)}
                />
                <button
                  type="button"
                  class="btn-secondary"
                  onClick={() => setSeed(`seed-${Math.floor(Math.random() * 100_000)}`)}
                >
                  Roll
                </button>
              </div>
            </label>
          </div>

          <fieldset class="players-fieldset">
            <legend>Players &amp; AI Difficulty</legend>
            <div class="player-config-list">
              <For each={Array.from({ length: playerCount() }, (_, i) => i)}>
                {(idx) => {
                  const slot = () => slots()[idx]!;
                  return (
                    <div class="player-config-row">
                      <span class="color-dot" style={{ background: slot().color }} />
                      <input
                        id={`setup-player-name-${idx}`}
                        name={`playerName_${idx}`}
                        type="text"
                        aria-label={`Player ${idx + 1} name`}
                        class="player-name-input"
                        value={slot().name}
                        onInput={(e) => updateSlot(idx, { name: e.currentTarget.value })}
                      />
                      <select
                        id={`setup-player-control-${idx}`}
                        name={`playerControl_${idx}`}
                        aria-label={`Player ${idx + 1} control`}
                        value={slot().control}
                        onChange={(e) =>
                          updateSlot(idx, { control: e.currentTarget.value as PlayerControl })
                        }
                      >
                        <option value="human">Human</option>
                        <option value="easy">AI — Easy</option>
                        <option value="medium">AI — Medium</option>
                        <option value="hard">AI — Hard</option>
                      </select>
                    </div>
                  );
                }}
              </For>
            </div>
          </fieldset>

          <fieldset class="ruleset-fieldset">
            <legend>Ruleset &amp; Experimental Variants</legend>
            <div class="form-row-2">
              <label class="field" for="setup-ruleset-preset">
                <span>Preset</span>
                <select
                  id="setup-ruleset-preset"
                  name="presetId"
                  value={presetId()}
                  onChange={(e) => applyPreset(e.currentTarget.value)}
                >
                  <For each={RULESET_PRESETS}>{(p) => <option value={p.id}>{p.name}</option>}</For>
                </select>
              </label>

              <label class="field" for="setup-connectivity">
                <span>Connectivity Rule</span>
                <select
                  id="setup-connectivity"
                  name="connectivityMode"
                  value={connectivity()}
                  onChange={(e) =>
                    setConnectivity(e.currentTarget.value as RulesetConfig['connectivityMode'])
                  }
                >
                  <option value="touched-only">Canonical (Touched Cards)</option>
                  <option value="all-cards">No Isolated Cards</option>
                  <option value="single-component">Single Connected Maze</option>
                </select>
              </label>

              <label class="field" for="setup-power-chain">
                <span>Power Chain Guard</span>
                <select
                  id="setup-power-chain"
                  name="powerChainMode"
                  value={powerChainMode()}
                  onChange={(e) =>
                    setPowerChainMode(e.currentTarget.value as RulesetConfig['powerChainMode'])
                  }
                >
                  <option value="no-repeat-source">No Repeat Source</option>
                  <option value="no-repeat-power">No Repeat Power</option>
                  <option value="max-depth">Max Depth Only</option>
                </select>
              </label>

              <label class="field" for="setup-void-mode">
                <span>Void on Empty Deck</span>
                <select
                  id="setup-void-mode"
                  name="voidOnEmptyDeck"
                  value={voidMode()}
                  onChange={(e) =>
                    setVoidMode(e.currentTarget.value as RulesetConfig['voidOnEmptyDeck'])
                  }
                >
                  <option value="draw-discard">Draw from Discard</option>
                  <option value="keep-goal">Keep Current Goal</option>
                  <option value="no-goal">Lose Goal</option>
                </select>
              </label>

              <label class="field" for="setup-board-radius">
                <span>Board Radius Limit (Skyscraper)</span>
                <input
                  id="setup-board-radius"
                  name="boardRadiusLimit"
                  type="number"
                  min="1"
                  max="8"
                  placeholder="Unlimited"
                  value={boardRadius()}
                  onInput={(e) => setBoardRadius(e.currentTarget.value)}
                />
              </label>

              <label class="field checkbox-field" for="setup-allow-negative">
                <input
                  id="setup-allow-negative"
                  name="allowNegativeScores"
                  type="checkbox"
                  checked={allowNegative()}
                  onChange={(e) => setAllowNegative(e.currentTarget.checked)}
                />
                <span>Allow negative scores</span>
              </label>
            </div>
          </fieldset>
        </div>

        <footer class="modal-footer">
          <button type="button" class="btn-secondary" onClick={props.onCancel}>
            Cancel
          </button>
          <button type="submit" class="btn-primary">
            Start Game
          </button>
        </footer>
      </form>
    </div>
  );
}
