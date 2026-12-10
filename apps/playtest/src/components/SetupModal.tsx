import { createSignal, For, untrack } from 'solid-js';
import {
  CANONICAL_RULESET,
  getDefaultTargetPoints,
  getEffectivePlaymatRimMode,
  INFINITE_PLAYMAT_RADIUS,
  PLAYER_COLORS,
  RULESET_PRESETS,
  type PlayerConfig,
  type PlayerControl,
  type PlaymatRimMode,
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
  const [infinitePlaymat, setInfinitePlaymat] = createSignal(init.ruleset.infinitePlaymat);
  const [playmatRimMode, setPlaymatRimMode] = createSignal<PlaymatRimMode>(
    init.ruleset.infinitePlaymat ? getEffectivePlaymatRimMode(init.ruleset) : 'half9-loops',
  );
  const [allowNegative, setAllowNegative] = createSignal(init.ruleset.allowNegativeScores);
  const [stealthAllowRevisit, setStealthAllowRevisit] = createSignal(
    init.ruleset.stealthAllowRevisitCard,
  );
  const [connectivity, setConnectivity] = createSignal(init.ruleset.connectivityMode);
  const [powerChainMode, setPowerChainMode] = createSignal(init.ruleset.powerChainMode);
  const [deckExhaustionMode, setDeckExhaustionMode] = createSignal(init.ruleset.deckExhaustionMode);
  const [overflowMode, setOverflowMode] = createSignal(init.ruleset.placementOverflowMode);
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
    const base = RULESET_PRESETS.find((r) => r.id === presetId()) ?? CANONICAL_RULESET;
    setTargetPoints(getDefaultTargetPoints(count, base));
  };

  const applyPreset = (id: string) => {
    setPresetId(id);
    const p = RULESET_PRESETS.find((r) => r.id === id) ?? CANONICAL_RULESET;
    setInfinitePlaymat(p.infinitePlaymat);
    setPlaymatRimMode(p.infinitePlaymat ? getEffectivePlaymatRimMode(p) : 'half9-loops');
    setAllowNegative(p.allowNegativeScores);
    setStealthAllowRevisit(p.stealthAllowRevisitCard);
    setConnectivity(p.connectivityMode);
    setPowerChainMode(p.powerChainMode);
    setDeckExhaustionMode(p.deckExhaustionMode);
    setOverflowMode(p.placementOverflowMode);
    setBoardRadius(p.boardRadiusLimit === null ? '' : String(p.boardRadiusLimit));
    setTargetPoints(getDefaultTargetPoints(playerCount(), p));
  };

  const handleInfinitePlaymatToggle = (checked: boolean) => {
    setInfinitePlaymat(checked);
    if (checked) {
      setPlaymatRimMode((prev) => prev || 'half9-loops');
      setBoardRadius(String(INFINITE_PLAYMAT_RADIUS));
      setOverflowMode('replace-to-discard');
    } else if (boardRadius() === String(INFINITE_PLAYMAT_RADIUS)) {
      setBoardRadius('');
    }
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
        : infinitePlaymat()
          ? INFINITE_PLAYMAT_RADIUS
          : null;
    const ruleset: RulesetConfig = {
      ...base,
      infinitePlaymat: infinitePlaymat(),
      playmatRimMode: infinitePlaymat() ? playmatRimMode() : base.playmatRimMode,
      allowNegativeScores: allowNegative(),
      stealthAllowRevisitCard: stealthAllowRevisit(),
      connectivityMode: connectivity(),
      powerChainMode: powerChainMode(),
      deckExhaustionMode: deckExhaustionMode(),
      placementOverflowMode: overflowMode(),
      boardRadiusLimit: radiusVal,
    };
    const parsedTarget = Number(targetPoints());
    props.onStart({
      seed: seed().trim() || `game-${Date.now()}`,
      players: slots().slice(0, playerCount()),
      targetPoints: Number.isFinite(parsedTarget) ? Math.max(3, Math.round(parsedTarget)) : 15,
      ruleset,
    });
  };

  return (
    <div class="modal-backdrop" onClick={props.onCancel}>
      <form class="modal-card" onClick={(e) => e.stopPropagation()} onSubmit={handleSubmit}>
        <header class="modal-header">
          <div>
            <h2>New Labyrinth Life Game</h2>
            <p>
              Configure players, AI difficulty levels, target score, playmat, and ruleset variants.
            </p>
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
                        <option value="easy">AI — Easy (Heuristic)</option>
                        <option value="medium">AI — Medium (Heuristic)</option>
                        <option value="hard">AI — Hard (Heuristic)</option>
                        <option value="az-novice">AlphaZero — Novice</option>
                        <option value="az-casual">AlphaZero — Casual</option>
                        <option value="az-club">AlphaZero — Club</option>
                        <option value="az-expert">AlphaZero — Expert</option>
                        <option value="az-master">AlphaZero — Master</option>
                        <option value="az-oracle">AlphaZero — Oracle</option>
                      </select>
                    </div>
                  );
                }}
              </For>
            </div>
          </fieldset>

          <fieldset class="ruleset-fieldset">
            <legend>Playmat &amp; Ruleset Variants</legend>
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

              <label class="field" for="setup-deck-exhaustion">
                <span>Deck Exhaustion</span>
                <select
                  id="setup-deck-exhaustion"
                  name="deckExhaustionMode"
                  value={deckExhaustionMode()}
                  onChange={(e) =>
                    setDeckExhaustionMode(
                      e.currentTarget.value as RulesetConfig['deckExhaustionMode'],
                    )
                  }
                >
                  <option value="reshuffle-then-sudden-death">
                    Reshuffle → Sudden Death (Canonical)
                  </option>
                  <option value="reshuffle-discard">Reshuffle Discard → Draw</option>
                  <option value="no-reshuffle-draw">Permanent Discard → Draw</option>
                  <option value="sudden-death-only">Permanent Discard → Sudden Death</option>
                  <option value="armageddon-only">Auto Armageddon (Reclaim Board)</option>
                  <option value="sudden-death-or-armageddon">
                    Sudden Death / Armageddon Choice (PDF Classic)
                  </option>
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
                  <option value="touched-only">Islands Allowed (Canonical)</option>
                  <option value="all-cards">No Isolated Cards</option>
                  <option value="single-component">Single Connected Maze</option>
                </select>
              </label>

              <label class="field" for="setup-power-chain">
                <span>Power Chain Rule</span>
                <select
                  id="setup-power-chain"
                  name="powerChainMode"
                  value={powerChainMode()}
                  onChange={(e) =>
                    setPowerChainMode(e.currentTarget.value as RulesetConfig['powerChainMode'])
                  }
                >
                  <option value="no-repeat-power">Repeats Vanish (Canonical)</option>
                  <option value="no-repeat-source">No Repeat Source</option>
                  <option value="max-depth">Max Depth Only</option>
                </select>
              </label>

              <label class="field" for="setup-overflow-mode">
                <span>Bounded Overflow (Skyscraper)</span>
                <select
                  id="setup-overflow-mode"
                  name="placementOverflowMode"
                  value={overflowMode()}
                  onChange={(e) =>
                    setOverflowMode(e.currentTarget.value as RulesetConfig['placementOverflowMode'])
                  }
                >
                  <option value="replace-to-discard">Replace to Discard (Canonical)</option>
                  <option value="stack">Stack on Top (Classic)</option>
                </select>
              </label>

              <label class="field" for="setup-board-radius">
                <span>Board Radius Limit</span>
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

              <label class="field checkbox-field" for="setup-infinite-playmat">
                <input
                  id="setup-infinite-playmat"
                  name="infinitePlaymat"
                  type="checkbox"
                  checked={infinitePlaymat()}
                  onChange={(e) => handleInfinitePlaymatToggle(e.currentTarget.checked)}
                />
                <span>Infinite Play Mat (37 hexes + rim loops)</span>
              </label>

              <label class="field" for="setup-playmat-rim">
                <span>Play Mat Rim Loops</span>
                <select
                  id="setup-playmat-rim"
                  name="playmatRimMode"
                  disabled={!infinitePlaymat()}
                  value={playmatRimMode()}
                  onChange={(e) => setPlaymatRimMode(e.currentTarget.value as PlaymatRimMode)}
                >
                  <option value="half9-loops">9 Alternating Loops (PM9 · Recommended)</option>
                  <option value="full18-loops">18 Rim Loops (PM18 · Full Side Loops)</option>
                  <option value="no-loops">0 Loops (PM0 · Open Rim Voids)</option>
                  <option value="six-loops">6 Centered Loops (1 per Side)</option>
                </select>
              </label>

              <label class="field checkbox-field" for="setup-stealth-revisit">
                <input
                  id="setup-stealth-revisit"
                  name="stealthAllowRevisitCard"
                  type="checkbox"
                  checked={stealthAllowRevisit()}
                  onChange={(e) => setStealthAllowRevisit(e.currentTarget.checked)}
                />
                <span>STEALTH allows card revisits</span>
              </label>

              <label class="field checkbox-field" for="setup-allow-negative">
                <input
                  id="setup-allow-negative"
                  name="allowNegativeScores"
                  type="checkbox"
                  checked={allowNegative()}
                  onChange={(e) => setAllowNegative(e.currentTarget.checked)}
                />
                <span>Allow negative scores (below 0)</span>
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
