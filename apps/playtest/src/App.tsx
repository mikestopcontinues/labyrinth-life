import { createEffect, createMemo, createSignal, For, Show } from 'solid-js';
import {
  applyAction,
  CANONICAL_RULESET,
  chooseAiAction,
  coordKey,
  createAiRng,
  createGame,
  flipFacing,
  getActingPlayerIndex,
  getAllBoardTiles,
  getDefaultTargetPoints,
  getLegalActions,
  getStealthShortcuts,
  PLAYER_COLORS,
  POWER_META,
  stepExplorer,
  tilePosEqual,
  type CoordKey,
  type EdgeIdx,
  type Facing,
  type GameAction,
  type GameState,
  type HexCoord,
  type PlayerConfig,
  type Portal,
  type PowerName,
  type RulesetConfig,
  type TilePos,
} from '@labyrinth-life/engine';
import { BalanceLabModal } from './components/BalanceLabModal';
import { MiniCardSvg } from './components/CardSvg';
import { HexBoard, type PlacementPreview, type TileHighlight } from './components/HexBoard';
import { SetupModal, type SetupResult } from './components/SetupModal';

type AiSpeed = 'paused' | 'slow' | 'normal' | 'fast';

const SPEED_MS: Record<Exclude<AiSpeed, 'paused'>, number> = {
  slow: 650,
  normal: 260,
  fast: 45,
};

const INITIAL_SEED = 'labyrinth-1';

const INITIAL_PLAYERS: readonly PlayerConfig[] = [
  { name: 'You', control: 'human', color: PLAYER_COLORS[0]! },
  { name: 'Aria (Med)', control: 'medium', color: PLAYER_COLORS[1]! },
  { name: 'Milo (Hard)', control: 'hard', color: PLAYER_COLORS[2]! },
];

export function App() {
  const [seed, setSeed] = createSignal(INITIAL_SEED);
  const [playerConfigs, setPlayerConfigs] = createSignal<readonly PlayerConfig[]>(INITIAL_PLAYERS);
  const [ruleset, setRuleset] = createSignal<RulesetConfig>(CANONICAL_RULESET);
  const [state, setState] = createSignal<GameState>(
    createGame({
      seed: INITIAL_SEED,
      players: INITIAL_PLAYERS,
      targetPoints: getDefaultTargetPoints(INITIAL_PLAYERS.length),
      ruleset: CANONICAL_RULESET,
    }),
  );
  const [history, setHistory] = createSignal<GameState[]>([]);
  const [errorMsg, setErrorMsg] = createSignal<string | null>(null);
  const [aiSpeed, setAiSpeed] = createSignal<AiSpeed>('normal');
  const [showSetup, setShowSetup] = createSignal(false);
  const [showLab, setShowLab] = createSignal(false);
  const [highlightGoalMatches, setHighlightGoalMatches] = createSignal(true);
  const [inspectedCardId, setInspectedCardId] = createSignal<number | null>(null);

  // Interactive staging state for multi-click human actions
  const [rawSelectedHandCardId, setSelectedHandCardId] = createSignal<number | null>(null);
  const [selectedSlot, setSelectedSlot] = createSignal<HexCoord | null>(null);
  const [selectedRotation, setSelectedRotation] = createSignal<EdgeIdx>(0);
  const [explorerDraft, setExplorerDraft] = createSignal<{ pos: TilePos; facing: Facing } | null>(
    null,
  );
  const [selectedBoardKey1, setSelectedBoardKey1] = createSignal<CoordKey | null>(null);
  const [selectedBoardKey2, setSelectedBoardKey2] = createSignal<CoordKey | null>(null);
  const [rotation2, setRotation2] = createSignal<EdgeIdx>(0);
  const [stealthDraft, setStealthDraft] = createSignal<{ pos: TilePos; facing: Facing } | null>(
    null,
  );

  let aiRng = createAiRng(`ui-ai:${INITIAL_SEED}`);

  const clearDrafts = () => {
    setSelectedSlot(null);
    setSelectedRotation(0);
    setExplorerDraft(null);
    setSelectedBoardKey1(null);
    setSelectedBoardKey2(null);
    setRotation2(0);
    setStealthDraft(null);
    setErrorMsg(null);
  };

  const actingIndex = createMemo(() => getActingPlayerIndex(state()));
  const actingPlayer = createMemo(() => {
    const idx = actingIndex();
    return idx >= 0 ? state().players[idx]! : null;
  });
  const isHumanTurn = createMemo(() => actingPlayer()?.control === 'human');

  const legalActions = createMemo(() => {
    const s = state();
    if (s.phase.kind === 'game-over') return [];
    // Cap only huge deviance lists in UI; specific targeted queries read state directly
    return getLegalActions(s, 600);
  });

  // Pure derived hand-card selection (auto-defaults to first card in hand during hand-selection phases)
  const selectedHandCardId = createMemo<number | null>(() => {
    const s = state();
    const actor = actingPlayer();
    const raw = rawSelectedHandCardId();
    if (!actor || actor.control !== 'human') return raw;
    if (raw !== null && actor.hand.includes(raw)) return raw;
    if (
      s.phase.kind === 'setup-place' ||
      s.phase.kind === 'play-card' ||
      (s.phase.kind === 'resolve-power' &&
        (s.phase.pending.power === 'creativity' || s.phase.pending.power === 'lust'))
    ) {
      return actor.hand[0] ?? null;
    }
    return null;
  });

  const dispatch = (action: GameAction) => {
    const curr = state();
    const res = applyAction(curr, action);
    if (!res.ok) {
      setErrorMsg(res.error.message);
      return;
    }
    setHistory((h) => [...h.slice(-60), curr]);
    setState(res.value);
    clearDrafts();
  };

  const handleUndo = () => {
    const h = history();
    if (h.length === 0) return;
    const prev = h[h.length - 1]!;
    setHistory(h.slice(0, -1));
    setState(prev);
    clearDrafts();
  };

  const startNewGame = (cfg: SetupResult) => {
    setSeed(cfg.seed);
    setPlayerConfigs(cfg.players);
    setRuleset(cfg.ruleset);
    aiRng = createAiRng(`ui-ai:${cfg.seed}`);
    setHistory([]);
    setState(
      createGame({
        seed: cfg.seed,
        players: cfg.players,
        targetPoints: cfg.targetPoints,
        ruleset: cfg.ruleset,
      }),
    );
    setSelectedHandCardId(null);
    clearDrafts();
    setShowSetup(false);
  };

  const stepAiOnce = () => {
    const curr = state();
    const actor = actingPlayer();
    if (!actor || actor.control === 'human' || curr.phase.kind === 'game-over') return;
    const action = chooseAiAction(curr, actor.control, aiRng);
    dispatch(action);
  };

  // Automatic AI loop when it's an AI player's turn and not paused
  createEffect(
    () => ({ curr: state(), speed: aiSpeed(), actor: actingPlayer() }),
    ({ curr, speed, actor }) => {
      if (
        curr.phase.kind === 'game-over' ||
        !actor ||
        actor.control === 'human' ||
        speed === 'paused'
      ) {
        return;
      }
      const timer = window.setTimeout(() => {
        stepAiOnce();
      }, SPEED_MS[speed]);
      return () => window.clearTimeout(timer);
    },
  );

  // Placement slots for setup-place, play-card, or BRAWN
  const placementInfo = createMemo(() => {
    const s = state();
    if (!isHumanTurn())
      return { coords: [] as HexCoord[], validRotationsFor: () => [] as EdgeIdx[] };

    if (s.phase.kind === 'setup-place' || s.phase.kind === 'play-card') {
      const cardId = selectedHandCardId();
      if (cardId === null) {
        return { coords: [] as HexCoord[], validRotationsFor: () => [] as EdgeIdx[] };
      }
      const matching = legalActions().filter(
        (a): a is Extract<GameAction, { type: 'setup-place' | 'play-card' }> =>
          (a.type === 'setup-place' || a.type === 'play-card') && a.cardId === cardId,
      );
      const coordMap = new Map<CoordKey, HexCoord>();
      const rotMap = new Map<CoordKey, EdgeIdx[]>();
      for (const a of matching) {
        const k = coordKey(a.coord);
        coordMap.set(k, a.coord);
        const list = rotMap.get(k) ?? [];
        if (!list.includes(a.rotation)) list.push(a.rotation);
        rotMap.set(k, list);
      }
      return {
        coords: Array.from(coordMap.values()),
        validRotationsFor: (c: HexCoord) => rotMap.get(coordKey(c)) ?? [],
      };
    }

    if (s.phase.kind === 'resolve-power' && s.phase.pending.power === 'brawn') {
      const fromKey = selectedBoardKey1();
      if (!fromKey) {
        return { coords: [] as HexCoord[], validRotationsFor: () => [] as EdgeIdx[] };
      }
      const matching = legalActions().filter(
        (a): a is Extract<GameAction, { type: 'power-brawn' }> =>
          a.type === 'power-brawn' && a.fromKey === fromKey,
      );
      const coordMap = new Map<CoordKey, HexCoord>();
      const rotMap = new Map<CoordKey, EdgeIdx[]>();
      for (const a of matching) {
        const k = coordKey(a.toCoord);
        coordMap.set(k, a.toCoord);
        const list = rotMap.get(k) ?? [];
        if (!list.includes(a.rotation)) list.push(a.rotation);
        rotMap.set(k, list);
      }
      return {
        coords: Array.from(coordMap.values()),
        validRotationsFor: (c: HexCoord) => rotMap.get(coordKey(c)) ?? [],
      };
    }

    return { coords: [] as HexCoord[], validRotationsFor: () => [] as EdgeIdx[] };
  });

  // Targetable board cards during LOGIC / BRAWN / DEVIANCE / CREATIVITY / KNOW-HOW
  const targetableBoardKeys = createMemo(() => {
    const s = state();
    const keys = new Set<CoordKey>();
    if (!isHumanTurn() || s.phase.kind !== 'resolve-power') return keys;
    const acts = legalActions();
    for (const a of acts) {
      if (a.type === 'power-logic') keys.add(a.cardKey);
      else if (a.type === 'power-brawn') keys.add(a.fromKey);
      else if (a.type === 'power-deviance') {
        keys.add(a.keyA);
        keys.add(a.keyB);
      } else if (a.type === 'power-creativity') {
        if (selectedHandCardId() === null || a.handCardId === selectedHandCardId()) {
          keys.add(a.targetKey);
        }
      } else if (a.type === 'power-know-how') keys.add(a.cardKey);
    }
    return keys;
  });

  const selectedBoardKeys = createMemo(() => {
    const keys = new Set<CoordKey>();
    if (selectedBoardKey1()) keys.add(selectedBoardKey1()!);
    if (selectedBoardKey2()) keys.add(selectedBoardKey2()!);
    return keys;
  });

  // Clickable gray tiles on the board (setup-explorer, move next/branches, STEALTH destinations)
  const tileHighlights = createMemo<TileHighlight[]>(() => {
    const s = state();
    if (!isHumanTurn()) return [];

    if (s.phase.kind === 'setup-explorer') {
      return getAllBoardTiles(s.board, s.cardsById).map((pos) => ({
        pos,
        kind: 'explorer-start' as const,
        onSelect: () => {
          const curr = explorerDraft();
          if (curr && tilePosEqual(curr.pos, pos)) {
            setExplorerDraft({ pos, facing: flipFacing(curr.facing) });
          } else {
            setExplorerDraft({ pos, facing: 'out' });
          }
        },
      }));
    }

    if (s.phase.kind === 'move') {
      const mover = s.players[s.phase.move.targetPlayerId];
      if (!mover?.explorer) return [];
      const step = stepExplorer(s.board, s.cardsById, mover.explorer);
      if (step.kind === 'choice') {
        return step.options.map((opt, idx) => ({
          pos: opt.next.pos,
          kind: 'branch' as const,
          label: idx === 0 ? 'A' : 'B',
          onSelect: () => dispatch({ type: 'step-move', branch: opt.branch }),
        }));
      }
      if (step.kind === 'move') {
        return [
          {
            pos: step.next.pos,
            kind: 'next-step' as const,
            label: '→',
            onSelect: () => dispatch({ type: 'step-move' }),
          },
        ];
      }
    }

    if (s.phase.kind === 'resolve-power' && s.phase.pending.power === 'stealth') {
      const active = s.players[s.activePlayerIndex];
      if (!active?.explorer) return [];
      return getStealthShortcuts(s.board, s.cardsById, active.explorer.pos).map((sc) => ({
        pos: sc.dest,
        kind: 'stealth' as const,
        onSelect: () => {
          const curr = stealthDraft();
          if (curr && tilePosEqual(curr.pos, sc.dest)) {
            setStealthDraft({ pos: sc.dest, facing: flipFacing(curr.facing) });
          } else {
            setStealthDraft({ pos: sc.dest, facing: 'out' });
          }
        },
      }));
    }

    return [];
  });

  // Live preview of snapped card on the hex board
  const placementPreview = createMemo<PlacementPreview | null>(() => {
    const s = state();
    const slot = selectedSlot();
    if (!slot || !isHumanTurn()) return null;

    if (s.phase.kind === 'setup-place' || s.phase.kind === 'play-card') {
      const cardId = selectedHandCardId();
      if (cardId === null) return null;
      return { cardId, coord: slot, rotation: selectedRotation() };
    }
    if (s.phase.kind === 'resolve-power' && s.phase.pending.power === 'brawn') {
      const fromKey = selectedBoardKey1();
      const placed = fromKey ? s.board[fromKey] : undefined;
      if (!placed) return null;
      return { cardId: placed.cardId, coord: slot, rotation: selectedRotation() };
    }
    return null;
  });

  const rotatePreview = (delta: 1 | -1) => {
    const slot = selectedSlot();
    const valid = slot ? placementInfo().validRotationsFor(slot) : [];
    if (valid.length > 0) {
      const idx = valid.indexOf(selectedRotation());
      const nextIdx = ((idx === -1 ? 0 : idx + delta) + valid.length) % valid.length;
      setSelectedRotation(valid[nextIdx]!);
      return;
    }
    setSelectedRotation((((selectedRotation() + delta) % 6) + 6) as EdgeIdx);
  };

  const handleSelectSlot = (coord: HexCoord) => {
    setSelectedSlot(coord);
    const valid = placementInfo().validRotationsFor(coord);
    if (valid.length > 0) {
      setSelectedRotation(valid[0]!);
    }
  };

  const handleSelectBoardCard = (key: CoordKey) => {
    const s = state();
    if (s.phase.kind !== 'resolve-power') return;
    const power = s.phase.pending.power;

    if (power === 'know-how') {
      dispatch({ type: 'power-know-how', cardKey: key });
      return;
    }
    if (power === 'logic') {
      setSelectedBoardKey1(key);
      const validRots = legalActions()
        .filter(
          (a): a is Extract<GameAction, { type: 'power-logic' }> =>
            a.type === 'power-logic' && a.cardKey === key,
        )
        .map((a) => a.rotation);
      if (validRots.length > 0) setSelectedRotation(validRots[0]!);
      return;
    }
    if (power === 'brawn') {
      setSelectedBoardKey1(key);
      setSelectedSlot(null);
      return;
    }
    if (power === 'creativity') {
      setSelectedBoardKey1(key);
      const handId = selectedHandCardId();
      const validRots = legalActions()
        .filter(
          (a): a is Extract<GameAction, { type: 'power-creativity' }> =>
            a.type === 'power-creativity' && a.targetKey === key && a.handCardId === handId,
        )
        .map((a) => a.rotation);
      if (validRots.length > 0) setSelectedRotation(validRots[0]!);
      return;
    }
    if (power === 'deviance') {
      if (!selectedBoardKey1() || selectedBoardKey1() === key) {
        setSelectedBoardKey1(key);
        setSelectedBoardKey2(null);
      } else {
        setSelectedBoardKey2(key);
        const kA = selectedBoardKey1()!;
        const match = legalActions().find(
          (a): a is Extract<GameAction, { type: 'power-deviance' }> =>
            a.type === 'power-deviance' &&
            ((a.keyA === kA && a.keyB === key) || (a.keyA === key && a.keyB === kA)),
        );
        if (match) {
          setSelectedRotation(match.keyA === kA ? match.rotationA : match.rotationB);
          setRotation2(match.keyA === kA ? match.rotationB : match.rotationA);
        }
      }
    }
  };

  // Keyboard shortcuts for snappy playtesting
  createEffect(
    () => true,
    () => {
      const onKeyDown = (e: KeyboardEvent) => {
        if (showSetup() || showLab()) return;
        if (e.target instanceof HTMLInputElement || e.target instanceof HTMLSelectElement) return;
        const s = state();
        if (!isHumanTurn()) return;

        if (e.code === 'Space' && s.phase.kind === 'move') {
          const acts = legalActions();
          if (acts.length === 1) {
            e.preventDefault();
            dispatch(acts[0]!);
          }
        } else if (
          (e.key === 'e' || e.key === 'E' || e.key === 'r' || e.key === 'R') &&
          selectedSlot()
        ) {
          e.preventDefault();
          rotatePreview(1);
        } else if ((e.key === 'q' || e.key === 'Q') && selectedSlot()) {
          e.preventDefault();
          rotatePreview(-1);
        } else if (e.key === 'Enter' && selectedSlot()) {
          const prev = placementPreview();
          if (!prev) return;
          e.preventDefault();
          if (s.phase.kind === 'setup-place') {
            dispatch({
              type: 'setup-place',
              cardId: prev.cardId,
              coord: prev.coord,
              rotation: prev.rotation,
            });
          } else if (s.phase.kind === 'play-card') {
            dispatch({
              type: 'play-card',
              cardId: prev.cardId,
              coord: prev.coord,
              rotation: prev.rotation,
            });
          } else if (
            s.phase.kind === 'resolve-power' &&
            s.phase.pending.power === 'brawn' &&
            selectedBoardKey1()
          ) {
            dispatch({
              type: 'power-brawn',
              fromKey: selectedBoardKey1()!,
              toCoord: prev.coord,
              rotation: prev.rotation,
            });
          }
        }
      };
      window.addEventListener('keydown', onKeyDown);
      return () => window.removeEventListener('keydown', onKeyDown);
    },
  );

  // Goal power highlight for the acting human player (or player 0)
  const goalFilter = createMemo<readonly [string, string] | null>(() => {
    if (!highlightGoalMatches()) return null;
    const p = isHumanTurn() ? actingPlayer() : state().players[0];
    if (!p || p.goalCardId === null) return null;
    return state().cardsById[p.goalCardId]!.powers;
  });

  const phaseBadgeText = createMemo(() => {
    const s = state();
    switch (s.phase.kind) {
      case 'setup-goal':
        return 'Setup 1/3 · Choose Goal';
      case 'setup-place':
        return 'Setup 2/3 · Place Starting Card';
      case 'setup-explorer':
        return 'Setup 3/3 · Place Explorer';
      case 'move': {
        const m = s.phase.move;
        const targetName = s.players[m.targetPlayerId]!.name;
        return `Turn ${s.turn} · Move ${targetName} (${m.stepsRemaining} left)`;
      }
      case 'play-card':
        return `Turn ${s.turn} · ${s.phase.isGreedBonus ? 'GREED Bonus Play' : 'Play a Card'}`;
      case 'choose-power':
        return `Turn ${s.turn} · Choose Power`;
      case 'resolve-power':
        return `Turn ${s.turn} · Resolve ${s.phase.pending.power.toUpperCase()}`;
      case 'draw-exhausted':
        return `Turn ${s.turn} · Deck Empty!`;
      case 'game-over':
        return 'Game Over';
    }
  });

  // Hand to display in the bottom dock (acting human player, else first human player, else active player)
  const dockPlayer = createMemo(() => {
    const s = state();
    if (isHumanTurn() && actingPlayer()) return actingPlayer()!;
    const firstHuman = s.players.find((p) => p.control === 'human');
    return firstHuman ?? s.players[s.activePlayerIndex]!;
  });

  const onlyFizzle = createMemo(() => {
    const acts = legalActions();
    return acts.length === 1 && acts[0]!.type === 'power-fizzle';
  });

  return (
    <div class="app-shell">
      {/* Top Bar */}
      <header class="top-bar">
        <div class="brand-group">
          <h1 class="brand-title">Labyrinth Life</h1>
          <span class="phase-pill">{phaseBadgeText()}</span>
          <Show when={state().suddenDeath}>
            <span class="phase-pill is-warning">Sudden Death</span>
          </Show>
        </div>

        <div class="top-controls">
          <span class="deck-pill" title="Draw pile / Discard pile / Cards in maze">
            Deck {state().drawPile.length} · Board {Object.keys(state().board).length} · Discard{' '}
            {state().discardPile.length}
          </span>

          <label class="speed-control">
            <span>AI</span>
            <select
              value={aiSpeed()}
              onChange={(e) => setAiSpeed(e.currentTarget.value as AiSpeed)}
            >
              <option value="fast">Fast</option>
              <option value="normal">Normal</option>
              <option value="slow">Slow</option>
              <option value="paused">Paused</option>
            </select>
          </label>

          <Show when={!isHumanTurn() && state().phase.kind !== 'game-over'}>
            <button type="button" class="btn-secondary" onClick={stepAiOnce}>
              Step AI
            </button>
          </Show>

          <label class="toggle-chip">
            <input
              type="checkbox"
              checked={highlightGoalMatches()}
              onChange={(e) => setHighlightGoalMatches(e.currentTarget.checked)}
            />
            <span>Highlight Goal Matches</span>
          </label>

          <button
            type="button"
            class="btn-secondary"
            disabled={history().length === 0}
            onClick={handleUndo}
          >
            Undo
          </button>
          <button type="button" class="btn-secondary" onClick={() => setShowLab(true)}>
            Balance Lab
          </button>
          <button type="button" class="btn-primary" onClick={() => setShowSetup(true)}>
            New Game
          </button>
        </div>
      </header>

      {/* Main Split: Infinite Hex SVG Board + Scorekeeper Sidebar */}
      <div class="workspace-grid">
        <main class="board-column">
          <HexBoard
            state={state()}
            placementSlots={placementInfo().coords}
            preview={placementPreview()}
            onSelectSlot={handleSelectSlot}
            targetableCardKeys={targetableBoardKeys()}
            selectedCardKeys={selectedBoardKeys()}
            onSelectBoardCard={handleSelectBoardCard}
            tileHighlights={tileHighlights()}
            selectedExplorerStart={explorerDraft() ?? stealthDraft()}
            goalPowerFilter={goalFilter()}
          />

          {/* Contextual Action Prompt Bar */}
          <div class="action-bar">
            <Show when={errorMsg()}>{(msg) => <div class="error-toast">{msg()}</div>}</Show>

            <Show when={state().phase.kind === 'game-over'}>
              <div class="action-prompt is-victory">
                <strong>
                  {state().phase.kind === 'game-over'
                    ? (state().phase as Extract<GameState['phase'], { kind: 'game-over' }>).reason
                    : ''}
                </strong>
                <button type="button" class="btn-primary" onClick={() => setShowSetup(true)}>
                  Play Again
                </button>
              </div>
            </Show>

            <Show when={state().phase.kind !== 'game-over' && !isHumanTurn()}>
              <div class="action-prompt">
                <span class="dot-inline" style={{ background: actingPlayer()?.color }} />
                <span>
                  <strong>{actingPlayer()?.name}</strong> ({actingPlayer()?.control.toUpperCase()}{' '}
                  AI) is thinking…
                </span>
                <button type="button" class="btn-secondary" onClick={stepAiOnce}>
                  Step Now
                </button>
              </div>
            </Show>

            <Show when={isHumanTurn()}>
              <div class="action-prompt">
                <span class="dot-inline" style={{ background: actingPlayer()?.color }} />
                <strong>{actingPlayer()?.name}:</strong>

                {/* SETUP GOAL */}
                <Show when={state().phase.kind === 'setup-goal'}>
                  <span>Click a card in your hand below to set as your Goal.</span>
                </Show>

                {/* SETUP PLACE & PLAY CARD */}
                <Show
                  when={state().phase.kind === 'setup-place' || state().phase.kind === 'play-card'}
                >
                  <span>
                    Pick a card in hand, click a <code>+</code> hex slot, rotate (<code>Q</code>/
                    <code>E</code>), and confirm.
                  </span>
                  <Show when={selectedSlot()}>
                    <div class="btn-group">
                      <button type="button" class="btn-secondary" onClick={() => rotatePreview(-1)}>
                        ↺ 60°
                      </button>
                      <button type="button" class="btn-secondary" onClick={() => rotatePreview(1)}>
                        ↻ 60°
                      </button>
                      <button
                        type="button"
                        class="btn-primary"
                        onClick={() => {
                          const prev = placementPreview();
                          if (!prev) return;
                          dispatch({
                            type:
                              state().phase.kind === 'setup-place' ? 'setup-place' : 'play-card',
                            cardId: prev.cardId,
                            coord: prev.coord,
                            rotation: prev.rotation,
                          });
                        }}
                      >
                        Confirm Placement
                      </button>
                    </div>
                  </Show>
                </Show>

                {/* SETUP EXPLORER */}
                <Show when={state().phase.kind === 'setup-explorer'}>
                  <span>Click any highlighted gray path tile to place your explorer.</span>
                  <Show when={explorerDraft()}>
                    {(draft) => (
                      <div class="btn-group">
                        <button
                          type="button"
                          class="btn-secondary"
                          onClick={() =>
                            setExplorerDraft({
                              pos: draft().pos,
                              facing: flipFacing(draft().facing),
                            })
                          }
                        >
                          Flip Direction ({draft().facing})
                        </button>
                        <button
                          type="button"
                          class="btn-primary"
                          onClick={() =>
                            dispatch({
                              type: 'setup-explorer',
                              pos: draft().pos,
                              facing: draft().facing,
                            })
                          }
                        >
                          Place Explorer
                        </button>
                      </div>
                    )}
                  </Show>
                </Show>

                {/* MOVE */}
                <Show when={state().phase.kind === 'move'}>
                  <Show
                    when={legalActions().length > 1}
                    fallback={
                      <div class="btn-group">
                        <span>
                          Move forward (
                          {
                            (state().phase as Extract<GameState['phase'], { kind: 'move' }>).move
                              .stepsRemaining
                          }{' '}
                          steps left)
                        </span>
                        <button
                          type="button"
                          class="btn-primary"
                          onClick={() => dispatch({ type: 'step-move' })}
                        >
                          Step Forward (Space)
                        </button>
                      </div>
                    }
                  >
                    <div class="btn-group">
                      <span>Intersection! Pick branch A or B on the board:</span>
                      <For each={legalActions()}>
                        {(act, idx) => (
                          <button type="button" class="btn-primary" onClick={() => dispatch(act)}>
                            Branch {idx() === 0 ? 'A' : 'B'} (
                            {(act as Extract<GameAction, { type: 'step-move' }>).branch})
                          </button>
                        )}
                      </For>
                    </div>
                  </Show>
                </Show>

                {/* CHOOSE POWER */}
                <Show when={state().phase.kind === 'choose-power'}>
                  <div class="btn-group">
                    <span>Choose which power to trigger:</span>
                    <For each={legalActions()}>
                      {(act) => {
                        const pName = (act as Extract<GameAction, { type: 'choose-power' }>).power;
                        const meta = POWER_META[pName];
                        return (
                          <button
                            type="button"
                            class="power-action-btn"
                            style={{ background: meta.hex }}
                            title={meta.description}
                            onClick={() => dispatch(act)}
                          >
                            <strong>{meta.name.toUpperCase()}</strong>
                            <span>{meta.blurb}</span>
                          </button>
                        );
                      }}
                    </For>
                  </div>
                </Show>

                {/* RESOLVE POWER */}
                <Show when={state().phase.kind === 'resolve-power'}>
                  {(() => {
                    const p = () =>
                      (state().phase as Extract<GameState['phase'], { kind: 'resolve-power' }>)
                        .pending.power;
                    return (
                      <div class="btn-group">
                        <span class="power-pill" style={{ background: POWER_META[p()].hex }}>
                          {p().toUpperCase()}
                        </span>

                        <Show
                          when={!onlyFizzle()}
                          fallback={
                            <>
                              <span>No legal targets available.</span>
                              <button
                                type="button"
                                class="btn-secondary"
                                onClick={() => dispatch({ type: 'power-fizzle' })}
                              >
                                Fizzle Power
                              </button>
                            </>
                          }
                        >
                          <Show when={p() === 'gusto'}>
                            <button
                              type="button"
                              class="btn-primary"
                              onClick={() => dispatch({ type: 'power-gusto' })}
                            >
                              Move +{state().ruleset.gustoSteps} Tiles
                            </button>
                          </Show>

                          <Show when={p() === 'luck'}>
                            <button
                              type="button"
                              class="btn-primary"
                              onClick={() => dispatch({ type: 'power-luck' })}
                            >
                              Discard Hand &amp; Draw 3
                            </button>
                          </Show>

                          <Show when={p() === 'greed'}>
                            <button
                              type="button"
                              class="btn-primary"
                              onClick={() => dispatch({ type: 'power-greed' })}
                            >
                              Draw &amp; Play Another Card
                            </button>
                          </Show>

                          <Show when={p() === 'curiosity'}>
                            <For each={legalActions()}>
                              {(act) => (
                                <button
                                  type="button"
                                  class="btn-primary"
                                  onClick={() => dispatch(act)}
                                >
                                  Reorient (
                                  {(act as Extract<GameAction, { type: 'power-curiosity' }>).facing}
                                  )
                                </button>
                              )}
                            </For>
                          </Show>

                          <Show when={p() === 'charm' || p() === 'command'}>
                            <span>Choose target player:</span>
                            <For each={legalActions()}>
                              {(act) => {
                                const tid = (
                                  act as Extract<
                                    GameAction,
                                    { type: 'power-charm' | 'power-command' }
                                  >
                                ).targetPlayerId;
                                const target = state().players[tid]!;
                                return (
                                  <button
                                    type="button"
                                    class="btn-primary"
                                    onClick={() => dispatch(act)}
                                  >
                                    {target.name}
                                  </button>
                                );
                              }}
                            </For>
                          </Show>

                          <Show when={p() === 'faith' || p() === 'wit'}>
                            <span>Choose chained power:</span>
                            <For each={legalActions()}>
                              {(act) => {
                                const pn = (
                                  act as Extract<GameAction, { type: 'power-faith' | 'power-wit' }>
                                ).power;
                                return (
                                  <button
                                    type="button"
                                    class="power-action-btn"
                                    style={{ background: POWER_META[pn].hex }}
                                    onClick={() => dispatch(act)}
                                  >
                                    <strong>{pn.toUpperCase()}</strong>
                                    <span>{POWER_META[pn].blurb}</span>
                                  </button>
                                );
                              }}
                            </For>
                          </Show>

                          <Show when={p() === 'lust'}>
                            <span>Select a card in hand, then pick one of its powers:</span>
                            <For
                              each={legalActions().filter(
                                (a): a is Extract<GameAction, { type: 'power-lust' }> =>
                                  a.type === 'power-lust' && a.handCardId === selectedHandCardId(),
                              )}
                            >
                              {(act) => (
                                <button
                                  type="button"
                                  class="power-action-btn"
                                  style={{ background: POWER_META[act.power].hex }}
                                  onClick={() => dispatch(act)}
                                >
                                  <strong>{act.power.toUpperCase()}</strong>
                                  <span>{POWER_META[act.power].blurb}</span>
                                </button>
                              )}
                            </For>
                          </Show>

                          <Show when={p() === 'philosophy'}>
                            <span>Click a card in your hand below to become your new Goal.</span>
                          </Show>

                          <Show when={p() === 'know-how'}>
                            <span>
                              Click any glowing uninhabited card on the board to remove it.
                            </span>
                          </Show>

                          <Show when={p() === 'stealth'}>
                            <span>Click a highlighted tile across white space, then confirm.</span>
                            <Show when={stealthDraft()}>
                              {(sd) => (
                                <>
                                  <button
                                    type="button"
                                    class="btn-secondary"
                                    onClick={() =>
                                      setStealthDraft({
                                        pos: sd().pos,
                                        facing: flipFacing(sd().facing),
                                      })
                                    }
                                  >
                                    Flip Facing ({sd().facing})
                                  </button>
                                  <button
                                    type="button"
                                    class="btn-primary"
                                    onClick={() =>
                                      dispatch({
                                        type: 'power-stealth',
                                        dest: sd().pos,
                                        facing: sd().facing,
                                      })
                                    }
                                  >
                                    Jump Here
                                  </button>
                                </>
                              )}
                            </Show>
                          </Show>

                          <Show when={p() === 'logic'}>
                            <span>Click an uninhabited card to rotate:</span>
                            <Show when={selectedBoardKey1()}>
                              {(k) => {
                                const validRots = () =>
                                  legalActions()
                                    .filter(
                                      (a): a is Extract<GameAction, { type: 'power-logic' }> =>
                                        a.type === 'power-logic' && a.cardKey === k(),
                                    )
                                    .map((a) => a.rotation);
                                return (
                                  <For each={validRots()}>
                                    {(r) => (
                                      <button
                                        type="button"
                                        class="btn-primary"
                                        onClick={() =>
                                          dispatch({
                                            type: 'power-logic',
                                            cardKey: k(),
                                            rotation: r,
                                          })
                                        }
                                      >
                                        Rotate to {r * 60}°
                                      </button>
                                    )}
                                  </For>
                                );
                              }}
                            </Show>
                          </Show>

                          <Show when={p() === 'brawn'}>
                            <span>
                              {selectedBoardKey1()
                                ? 'Click a + destination slot, rotate, and confirm:'
                                : 'Click an uninhabited card on the board to move.'}
                            </span>
                            <Show when={selectedBoardKey1() && selectedSlot()}>
                              <button
                                type="button"
                                class="btn-secondary"
                                onClick={() => rotatePreview(1)}
                              >
                                ↻ 60°
                              </button>
                              <button
                                type="button"
                                class="btn-primary"
                                onClick={() =>
                                  dispatch({
                                    type: 'power-brawn',
                                    fromKey: selectedBoardKey1()!,
                                    toCoord: selectedSlot()!,
                                    rotation: selectedRotation(),
                                  })
                                }
                              >
                                Move Card
                              </button>
                            </Show>
                          </Show>

                          <Show when={p() === 'deviance'}>
                            <span>
                              {selectedBoardKey1() && selectedBoardKey2()
                                ? `Swap (${selectedBoardKey1()}) ↔ (${selectedBoardKey2()})`
                                : selectedBoardKey1()
                                  ? 'Now click a second uninhabited card to swap with.'
                                  : 'Click two uninhabited cards on the board to swap.'}
                            </span>
                            <Show when={selectedBoardKey1() && selectedBoardKey2()}>
                              <button
                                type="button"
                                class="btn-primary"
                                onClick={() =>
                                  dispatch({
                                    type: 'power-deviance',
                                    keyA: selectedBoardKey1()!,
                                    keyB: selectedBoardKey2()!,
                                    rotationA: selectedRotation(),
                                    rotationB: rotation2(),
                                  })
                                }
                              >
                                Confirm Swap
                              </button>
                            </Show>
                          </Show>

                          <Show when={p() === 'creativity'}>
                            <span>
                              Select a hand card, click an uninhabited maze card, then confirm:
                            </span>
                            <Show when={selectedHandCardId() !== null && selectedBoardKey1()}>
                              <button
                                type="button"
                                class="btn-primary"
                                onClick={() =>
                                  dispatch({
                                    type: 'power-creativity',
                                    handCardId: selectedHandCardId()!,
                                    targetKey: selectedBoardKey1()!,
                                    rotation: selectedRotation(),
                                  })
                                }
                              >
                                Exchange Card
                              </button>
                            </Show>
                          </Show>
                        </Show>
                      </div>
                    );
                  })()}
                </Show>

                {/* DRAW EXHAUSTED */}
                <Show when={state().phase.kind === 'draw-exhausted'}>
                  <div class="btn-group">
                    <span>Draw pile is empty! Choose endgame mode:</span>
                    <For each={legalActions()}>
                      {(act) => {
                        const mode = (act as Extract<GameAction, { type: 'choose-exhaustion' }>)
                          .mode;
                        return (
                          <button type="button" class="btn-primary" onClick={() => dispatch(act)}>
                            {mode === 'sudden-death' ? 'Sudden Death' : 'Armageddon'}
                          </button>
                        );
                      }}
                    </For>
                  </div>
                </Show>
              </div>
            </Show>
          </div>

          {/* Bottom Hand Dock */}
          <section class="hand-dock">
            <div class="hand-header">
              <span>
                <strong>{dockPlayer().name}&rsquo;s Hand</strong> ({dockPlayer().hand.length} cards)
              </span>
              <Show when={dockPlayer().goalCardId}>
                {(gid) => {
                  const goal = () => state().cardsById[gid()]!;
                  return (
                    <span class="goal-inline">
                      Goal:
                      <span
                        class="power-pill"
                        style={{ background: POWER_META[goal().powers[0]].hex }}
                      >
                        {goal().powers[0].toUpperCase()}
                      </span>
                      <span
                        class="power-pill"
                        style={{ background: POWER_META[goal().powers[1]].hex }}
                      >
                        {goal().powers[1].toUpperCase()}
                      </span>
                    </span>
                  );
                }}
              </Show>
            </div>
            <div class="hand-cards">
              <For each={dockPlayer().hand}>
                {(cardId) => {
                  const card = () => state().cardsById[cardId]!;
                  const isSelected = () => selectedHandCardId() === cardId;
                  return (
                    <button
                      type="button"
                      class={`hand-card-btn${isSelected() ? ' is-selected' : ''}`}
                      onClick={() => {
                        const s = state();
                        if (isHumanTurn() && s.phase.kind === 'setup-goal') {
                          dispatch({ type: 'setup-goal', cardId });
                          return;
                        }
                        if (
                          isHumanTurn() &&
                          s.phase.kind === 'resolve-power' &&
                          s.phase.pending.power === 'philosophy'
                        ) {
                          dispatch({ type: 'power-philosophy', newGoalCardId: cardId });
                          return;
                        }
                        setSelectedHandCardId(cardId);
                        setSelectedSlot(null);
                      }}
                    >
                      <MiniCardSvg card={card()} clipId={`hand-${cardId}`} />
                      <div class="hand-card-meta">
                        <span
                          class="power-dot"
                          style={{ background: POWER_META[card().powers[0]].hex }}
                          title={card().powers[0]}
                        />
                        <span
                          class="power-dot"
                          style={{ background: POWER_META[card().powers[1]].hex }}
                          title={card().powers[1]}
                        />
                        <span class="hand-role">{card().roleName.replace(/\s+/g, ' ').trim()}</span>
                      </div>
                    </button>
                  );
                }}
              </For>
            </div>
          </section>
        </main>

        {/* Right Sidebar: Scorekeeper + Face-Up Goals + Turn Log */}
        <aside class="sidebar">
          <section class="scorekeeper-panel">
            <div class="panel-heading">
              <h2>Scorekeeper</h2>
              <span class="target-badge">Target {state().targetPoints}</span>
            </div>

            <div class="score-list">
              <For each={state().players}>
                {(p) => {
                  const pct = () =>
                    Math.max(0, Math.min(100, (p.score / state().targetPoints) * 100));
                  const isActive = () => p.id === state().activePlayerIndex;
                  const goalCard = () =>
                    p.goalCardId !== null ? state().cardsById[p.goalCardId]! : null;
                  return (
                    <div class={`score-row${isActive() ? ' is-active' : ''}`}>
                      <div class="score-row-top">
                        <div class="player-id">
                          <span class="color-dot" style={{ background: p.color }} />
                          <strong>{p.name}</strong>
                          <span class="role-badge">{p.control}</span>
                        </div>
                        <span class={`score-value${p.score < 0 ? ' is-negative' : ''}`}>
                          {p.score}
                        </span>
                      </div>
                      <div class="score-bar-track">
                        <div
                          class="score-bar-fill"
                          style={{ width: `${pct()}%`, background: p.color }}
                        />
                      </div>
                      <Show when={goalCard()}>
                        {(g) => (
                          <button
                            type="button"
                            class="goal-strip"
                            title="Click to inspect full Goal card"
                            onClick={() => setInspectedCardId(g().id)}
                          >
                            <span
                              class="power-mini"
                              style={{ background: POWER_META[g().powers[0]].hex }}
                            >
                              {g().powers[0]}
                            </span>
                            <span
                              class="power-mini"
                              style={{ background: POWER_META[g().powers[1]].hex }}
                            >
                              {g().powers[1]}
                            </span>
                            <span class="goal-name">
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

          <section class="log-panel">
            <div class="panel-heading">
              <h2>Turn Log</h2>
              <span class="muted-meta">{state().ruleset.id}</span>
            </div>
            <ol class="event-log">
              <For each={state().events.slice(-40).toReversed()}>
                {(ev) => (
                  <li class={`log-item${ev.fizzled ? ' is-fizzle' : ''}`}>
                    <span class="log-turn">T{ev.turn}</span>
                    <span class="log-text">{ev.summary}</span>
                  </li>
                )}
              </For>
            </ol>
          </section>
        </aside>
      </div>

      {/* Inspect Goal Card Popover */}
      <Show when={inspectedCardId() !== null}>
        <div class="modal-backdrop" onClick={() => setInspectedCardId(null)}>
          <div class="inspect-card-modal" onClick={(e) => e.stopPropagation()}>
            <MiniCardSvg
              card={state().cardsById[inspectedCardId()!]!}
              clipId={`inspect-${inspectedCardId()}`}
              class="inspect-svg"
            />
            <button type="button" class="btn-secondary" onClick={() => setInspectedCardId(null)}>
              Close
            </button>
          </div>
        </div>
      </Show>

      <Show when={showSetup()}>
        <SetupModal
          initialPlayers={playerConfigs()}
          initialTarget={state().targetPoints}
          initialSeed={seed()}
          initialRuleset={ruleset()}
          onCancel={() => setShowSetup(false)}
          onStart={startNewGame}
        />
      </Show>

      <Show when={showLab()}>
        <BalanceLabModal onClose={() => setShowLab(false)} />
      </Show>
    </div>
  );
}
