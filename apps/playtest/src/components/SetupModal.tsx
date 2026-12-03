import { createSignal, For } from 'solid-js';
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
  const [playerCount, setPlayerCount] = createSignal(props.initialPlayers.length);
  const [targetPoints, setTargetPoints] = createSignal(props.initialTarget);
  const [seed, setSeed] = createSignal(props.initialSeed);
  const [presetId, setPresetId] = createSignal(props.initialRuleset.id);
  const [allowNegative, setAllowNegative] = createSignal(props.initialRuleset.allowNegativeScores);
  const [connectivity, setConnectivity] = createSignal(props.initialRuleset.connectivityMode);
  const [powerChainMode, setPowerChainMode] = createSignal(props.initialRuleset.powerChainMode);
  const [voidMode, setVoidMode] = createSignal(props.initialRuleset.voidOnEmptyDeck);
  const [boardRadius, setBoardRadius] = createSignal<string>(
    props.initialRuleset.boardRadiusLimit === null
      ? ''
      : String(props.initialRuleset.boardRadiusLimit),
  );

  const [slots, setSlots] = createSignal<PlayerConfig[]>(
    Array.from({ length: 6 }, (_, i) => ({
      name: props.initialPlayers[i]?.name ?? (i === 0 ? 'You' : `AI ${i}`),
      control: props.initialPlayers[i]?.control ?? (i === 0 ? 'human' : 'medium'),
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
    const radiusVal = boardRadius().trim() === '' ? null : Math.max(1, Number(boardRadius()));
    const ruleset: RulesetConfig = {
      ...base,
      allowNegativeScores: allowNegative(),
      connectivityMode: connectivity(),
      powerChainMode: powerChainMode(),
      voidOnEmptyDeck: voidMode(),
      boardRadiusLimit: radiusVal,
    };
    props.onStart({
      seed: seed().trim() || `game-${Date.now()}`,
      players: slots().slice(0, playerCount()),
      targetPoints: Math.max(3, targetPoints()),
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
          <button type="button" class="btn-ghost" onClick={props.onCancel}>
            &times;
          </button>
        </header>

        <div class="modal-body">
          <div class="form-row-3">
            <label class="field">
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
            </label>

            <label class="field">
              <span>Target Points</span>
              <input
                type="number"
                min="3"
                max="100"
                value={targetPoints()}
                onInput={(e) => setTargetPoints(Number(e.currentTarget.value))}
              />
            </label>

            <label class="field">
              <span>Deck Seed</span>
              <div class="input-with-btn">
                <input type="text" value={seed()} onInput={(e) => setSeed(e.currentTarget.value)} />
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
              <For each={slots().slice(0, playerCount())}>
                {(slot, idx) => (
                  <div class="player-config-row">
                    <span class="color-dot" style={{ background: slot.color }} />
                    <input
                      type="text"
                      class="player-name-input"
                      value={slot.name}
                      onInput={(e) => updateSlot(idx(), { name: e.currentTarget.value })}
                    />
                    <select
                      value={slot.control}
                      onChange={(e) =>
                        updateSlot(idx(), { control: e.currentTarget.value as PlayerControl })
                      }
                    >
                      <option value="human">Human</option>
                      <option value="easy">AI — Easy</option>
                      <option value="medium">AI — Medium</option>
                      <option value="hard">AI — Hard</option>
                    </select>
                  </div>
                )}
              </For>
            </div>
          </fieldset>

          <fieldset class="ruleset-fieldset">
            <legend>Ruleset &amp; Experimental Variants</legend>
            <div class="form-row-2">
              <label class="field">
                <span>Preset</span>
                <select value={presetId()} onChange={(e) => applyPreset(e.currentTarget.value)}>
                  <For each={RULESET_PRESETS}>{(p) => <option value={p.id}>{p.name}</option>}</For>
                </select>
              </label>

              <label class="field">
                <span>Connectivity Rule</span>
                <select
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

              <label class="field">
                <span>Power Chain Guard</span>
                <select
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

              <label class="field">
                <span>Void on Empty Deck</span>
                <select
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

              <label class="field">
                <span>Board Radius Limit (Skyscraper)</span>
                <input
                  type="number"
                  min="1"
                  max="8"
                  placeholder="Unlimited"
                  value={boardRadius()}
                  onInput={(e) => setBoardRadius(e.currentTarget.value)}
                />
              </label>

              <label class="field checkbox-field">
                <input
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
