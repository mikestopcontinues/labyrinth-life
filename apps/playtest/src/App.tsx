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
  getEffectivePlaymatRadius,
  getEffectivePlaymatRimMode,
  getLegalActions,
  getStealthShortcuts,
  PLAYER_COLORS,
  POWER_META,
  RULESET_PRESETS,
  stepExplorer,
  tilePosEqual,
  type CardDef,
  type CoordKey,
  type EdgeIdx,
  type Facing,
  type GameAction,
  type GameState,
  type HexCoord,
  type PlayerConfig,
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

const rollRandomSeed = (): string => `seed-${Math.floor(100_000 + Math.random() * 900_000)}`;

const INITIAL_SEED = rollRandomSeed();

const fetchOrStoreDeck = async (seedValue: string): Promise<readonly CardDef[] | undefined> => {
  try {
    const res = await fetch(`/api/decks/${encodeURIComponent(seedValue)}`);
    if (!res.ok) return undefined;
    const data = (await res.json()) as { cards?: readonly CardDef[] };
    return Array.isArray(data.cards) && data.cards.length === 120 ? data.cards : undefined;
  } catch {
    return undefined;
  }
};

const INITIAL_PLAYERS: readonly PlayerConfig[] = [
  { name: 'You', control: 'human', color: PLAYER_COLORS[0]! },
  { name: 'Aria (Med)', control: 'medium', color: PLAYER_COLORS[1]! },
  { name: 'Milo (Hard)', control: 'hard', color: PLAYER_COLORS[2]! },
];

const pluralSteps = (n: number): string => `${n} ${n === 1 ? 'step' : 'steps'}`;

const getSanctuaryCopy = (
  mode: RulesetConfig['sanctuaryMode'],
): { readonly blurb: string; readonly description: string } => {
  switch (mode) {
    case 'self-and-perimeter':
      return {
        blurb: 'Sanctuary: shield self & 7-card ring',
        description:
          'Protect your explorer from movement/rotation AND protect the 7-card neighborhood around you until your next turn.',
      };
    case 'perimeter-and-inhabitants':
      return {
        blurb: 'Sanctuary: shield 7-card ring & explorers',
        description:
          'Protect the 7-card neighborhood around you AND every explorer standing inside it until your next turn.',
      };
    case 'perimeter-only':
      return {
        blurb: 'Sanctuary: shield 7-card ring',
        description:
          'Protect the 7-card neighborhood around your explorer from card mutations until your next turn.',
      };
    case 'self-only':
      return {
        blurb: 'Sanctuary: shield self',
        description: 'Protect your explorer from opponent powers until your next turn.',
      };
    default:
      return {
        blurb: 'Sanctuary: shield self OR ring',
        description:
          'Choose to protect your explorer or the 7-card neighborhood around you until your next turn.',
      };
  }
};

const getActivePowerCopy = (
  power: PowerName,
  rs: RulesetConfig,
): { readonly label: string; readonly blurb: string; readonly description: string } => {
  const base = POWER_META[power];
  if (power === 'know-how') {
    if (rs.knowHowMode === 'sanctuary') {
      const s = getSanctuaryCopy(rs.sanctuaryMode);
      return { label: 'KNOW-HOW → SANCTUARY', ...s };
    }
    if (rs.knowHowMode === 'remove-and-draw') {
      return {
        label: base.name.toUpperCase(),
        blurb: 'Remove card & draw 1 (keep 3)',
        description: 'Remove an unoccupied board card, then draw 1 card and trim down to 3.',
      };
    }
  }
  if (power === 'deviance' && rs.devianceMode === 'sanctuary') {
    const s = getSanctuaryCopy(rs.sanctuaryMode);
    return { label: 'DEVIANCE → SANCTUARY', ...s };
  }
  if (power === 'luck') {
    if (rs.luckMode === 'draw2-keep3') {
      return {
        label: base.name.toUpperCase(),
        blurb: 'Draw 2, keep 3',
        description: 'Draw 2 cards from the deck, then discard back down to 3 cards.',
      };
    }
    if (rs.luckMode === 'draw3-keep3') {
      return {
        label: base.name.toUpperCase(),
        blurb: 'Draw 3, keep 3',
        description: 'Draw 3 cards from the deck, then discard back down to 3 cards.',
      };
    }
  }
  if (power === 'command') {
    if (rs.commandMode === 'positional-only') {
      return {
        label: base.name.toUpperCase(),
        blurb: `Move foe ${rs.commandSteps} steps (no hazard penalties)`,
        description: `Move another player ${rs.commandSteps} steps without hazard penalties (matches still score).`,
      };
    }
    if (rs.commandController === 'target-player') {
      return {
        label: base.name.toUpperCase(),
        blurb: `Move foe ${rs.commandSteps} (target picks forks)`,
        description: `Choose an opponent to move ${rs.commandSteps} steps; they choose their own turns at forks.`,
      };
    }
  }
  return {
    label: base.name.toUpperCase(),
    blurb: base.blurb,
    description: base.description,
  };
};

export function App() {
  const initialRuleset = RULESET_PRESETS[0] ?? CANONICAL_RULESET;
  const [seed, setSeed] = createSignal(INITIAL_SEED);
  const [playerConfigs, setPlayerConfigs] = createSignal<readonly PlayerConfig[]>(INITIAL_PLAYERS);
  const [ruleset, setRuleset] = createSignal<RulesetConfig>(initialRuleset);
  const [state, setState] = createSignal<GameState>(
    createGame({
      seed: INITIAL_SEED,
      players: INITIAL_PLAYERS,
      targetPoints: getDefaultTargetPoints(INITIAL_PLAYERS.length, initialRuleset),
      ruleset: initialRuleset,
    }),
  );
  const [history, setHistory] = createSignal<GameState[]>([]);
  const [errorMsg, setErrorMsg] = createSignal<string | null>(null);
  const [aiSpeed, setAiSpeed] = createSignal<AiSpeed>('normal');
  const [showSetup, setShowSetup] = createSignal(false);
  const [setupDraftSeed, setSetupDraftSeed] = createSignal(INITIAL_SEED);
  const [showLab, setShowLab] = createSignal(false);

  // Persist initial rolled seed into SQLite deck store in dev mode
  void fetchOrStoreDeck(INITIAL_SEED);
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

  // Compute full untruncated legal actions only on human turns
  const legalActions = createMemo(() => {
    const s = state();
    if (s.phase.kind === 'game-over' || !isHumanTurn()) return [];
    return getLegalActions(s);
  });

  const hasSanctuaryActions = createMemo(() =>
    legalActions().some((a) => a.type === 'power-sanctuary'),
  );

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
    setHistory((h) => [...h.slice(-80), curr]);
    setState(res.value);
    clearDrafts();
  };

  // Smart Undo: when AI is running in a game with human players, rewind back to the most recent
  // human decision point so AI doesn't immediately replay over the undone step.
  const handleUndo = () => {
    const h = history();
    if (h.length === 0) return;

    const hasHumans = state().players.some((p) => p.control === 'human');
    if (hasHumans && aiSpeed() !== 'paused') {
      let idx = h.length - 1;
      while (idx > 0) {
        const snap = h[idx]!;
        const actorIdx = getActingPlayerIndex(snap);
        if (actorIdx >= 0 && snap.players[actorIdx]?.control === 'human') {
          break;
        }
        idx -= 1;
      }
      const target = h[idx]!;
      setHistory(h.slice(0, idx));
      setState(target);
      clearDrafts();
      return;
    }

    // All-AI spectator mode or paused AI: pop single step and pause so user can inspect
    if (aiSpeed() !== 'paused') {
      setAiSpeed('paused');
    }
    const prev = h[h.length - 1]!;
    setHistory(h.slice(0, -1));
    setState(prev);
    clearDrafts();
  };

  const openNewGameSetup = () => {
    setSetupDraftSeed(rollRandomSeed());
    setShowSetup(true);
  };

  const startNewGame = async (cfg: SetupResult) => {
    const deck = await fetchOrStoreDeck(cfg.seed);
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
        deck,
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

  // Automatic AI loop when it's an AI player's turn, not paused, and no modal is open
  createEffect(
    () => ({
      curr: state(),
      speed: aiSpeed(),
      actor: actingPlayer(),
      modalOpen: showSetup() || showLab(),
    }),
    ({ curr, speed, actor, modalOpen }) => {
      if (
        modalOpen ||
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

  // Current step preview during move phase (move / choice / dead-end / void)
  const currentMoveStep = createMemo(() => {
    const s = state();
    if (s.phase.kind !== 'move') return null;
    const mover = s.players[s.phase.move.targetPlayerId];
    if (!mover?.explorer) return null;
    return {
      mover,
      step: stepExplorer(
        s.board,
        s.cardsById,
        mover.explorer,
        getEffectivePlaymatRadius(s.ruleset),
        getEffectivePlaymatRimMode(s.ruleset),
      ),
    };
  });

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

  // Valid rotations for staged LOGIC or CREATIVITY board card
  const stagedBoardCardRotations = createMemo<EdgeIdx[]>(() => {
    const s = state();
    const k = selectedBoardKey1();
    if (!isHumanTurn() || s.phase.kind !== 'resolve-power' || !k) return [];
    const power = s.phase.pending.power;
    if (power === 'logic') {
      return legalActions()
        .filter(
          (a): a is Extract<GameAction, { type: 'power-logic' }> =>
            a.type === 'power-logic' && a.cardKey === k,
        )
        .map((a) => a.rotation);
    }
    if (power === 'creativity') {
      const handId = selectedHandCardId();
      if (handId === null) return [];
      return legalActions()
        .filter(
          (a): a is Extract<GameAction, { type: 'power-creativity' }> =>
            a.type === 'power-creativity' && a.targetKey === k && a.handCardId === handId,
        )
        .map((a) => a.rotation);
    }
    return [];
  });

  // Valid (rotationA, rotationB) pairs for staged DEVIANCE swap
  const stagedDeviancePairs = createMemo<readonly { rotA: EdgeIdx; rotB: EdgeIdx }[]>(() => {
    const s = state();
    const kA = selectedBoardKey1();
    const kB = selectedBoardKey2();
    if (
      !isHumanTurn() ||
      s.phase.kind !== 'resolve-power' ||
      s.phase.pending.power !== 'deviance' ||
      !kA ||
      !kB
    ) {
      return [];
    }
    const pairs: { rotA: EdgeIdx; rotB: EdgeIdx }[] = [];
    for (const a of legalActions()) {
      if (a.type !== 'power-deviance') continue;
      if (a.keyA === kA && a.keyB === kB) {
        pairs.push({ rotA: a.rotationA, rotB: a.rotationB });
      } else if (a.keyA === kB && a.keyB === kA) {
        pairs.push({ rotA: a.rotationB, rotB: a.rotationA });
      }
    }
    return pairs;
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

  // Dim board cards that are being live-previewed in-place or moved away
  const dimmedBoardKeys = createMemo(() => {
    const s = state();
    const keys = new Set<CoordKey>();
    if (!isHumanTurn() || s.phase.kind !== 'resolve-power') return keys;
    const p = s.phase.pending.power;
    if ((p === 'logic' || p === 'creativity') && selectedBoardKey1()) {
      keys.add(selectedBoardKey1()!);
    } else if (p === 'brawn' && selectedBoardKey1() && selectedSlot()) {
      keys.add(selectedBoardKey1()!);
    } else if (p === 'deviance' && selectedBoardKey1() && selectedBoardKey2()) {
      keys.add(selectedBoardKey1()!);
      keys.add(selectedBoardKey2()!);
    }
    return keys;
  });

  // Clickable gray tiles on the board (setup-explorer, move next/branches/dead-end/void, STEALTH)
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
      const moveInfo = currentMoveStep();
      const explorer = moveInfo?.mover.explorer;
      if (!moveInfo || !explorer) return [];
      const { step } = moveInfo;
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
      if (step.kind === 'dead-end') {
        return [
          {
            pos: explorer.pos,
            kind: 'dead-end' as const,
            label: '↺',
            onSelect: () => dispatch({ type: 'step-move' }),
          },
        ];
      }
      if (step.kind === 'void') {
        return [
          {
            pos: explorer.pos,
            kind: 'void' as const,
            label: '✦',
            onSelect: () => dispatch({ type: 'step-move' }),
          },
        ];
      }
    }

    if (s.phase.kind === 'resolve-power' && s.phase.pending.power === 'stealth') {
      const active = s.players[s.activePlayerIndex];
      if (!active?.explorer) return [];
      return getStealthShortcuts(s.board, s.cardsById, active.explorer.pos, {
        allowRevisitCard: s.ruleset.stealthAllowRevisitCard,
      }).map((sc) => ({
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

  // Live board previews for setup-place, play-card, BRAWN, LOGIC, CREATIVITY, and DEVIANCE
  const placementPreviews = createMemo<readonly PlacementPreview[]>(() => {
    const s = state();
    if (!isHumanTurn()) return [];

    if (s.phase.kind === 'setup-place' || s.phase.kind === 'play-card') {
      const slot = selectedSlot();
      const cardId = selectedHandCardId();
      if (!slot || cardId === null) return [];
      return [{ cardId, coord: slot, rotation: selectedRotation() }];
    }

    if (s.phase.kind === 'resolve-power') {
      const power = s.phase.pending.power;
      if (power === 'brawn') {
        const slot = selectedSlot();
        const fromKey = selectedBoardKey1();
        const placed = fromKey ? s.board[fromKey] : undefined;
        if (!slot || !placed) return [];
        return [{ cardId: placed.cardId, coord: slot, rotation: selectedRotation() }];
      }
      if (power === 'logic') {
        const key = selectedBoardKey1();
        const placed = key ? s.board[key] : undefined;
        if (!placed) return [];
        return [{ cardId: placed.cardId, coord: placed.coord, rotation: selectedRotation() }];
      }
      if (power === 'creativity') {
        const key = selectedBoardKey1();
        const handId = selectedHandCardId();
        const placed = key ? s.board[key] : undefined;
        if (!placed || handId === null) return [];
        return [{ cardId: handId, coord: placed.coord, rotation: selectedRotation() }];
      }
      if (power === 'deviance') {
        const kA = selectedBoardKey1();
        const kB = selectedBoardKey2();
        const cardA = kA ? s.board[kA] : undefined;
        const cardB = kB ? s.board[kB] : undefined;
        if (!cardA || !cardB) return [];
        return [
          { cardId: cardB.cardId, coord: cardA.coord, rotation: selectedRotation() },
          { cardId: cardA.cardId, coord: cardB.coord, rotation: rotation2() },
        ];
      }
    }

    return [];
  });

  const cycleRotation = (valid: readonly EdgeIdx[], current: EdgeIdx, delta: 1 | -1): EdgeIdx => {
    if (valid.length > 0) {
      const idx = valid.indexOf(current);
      const nextIdx = ((idx === -1 ? 0 : idx + delta) + valid.length) % valid.length;
      return valid[nextIdx]!;
    }
    return (((current + delta) % 6) + 6) as EdgeIdx;
  };

  const rotatePreview = (delta: 1 | -1) => {
    const s = state();
    if (
      s.phase.kind === 'resolve-power' &&
      (s.phase.pending.power === 'logic' || s.phase.pending.power === 'creativity')
    ) {
      setSelectedRotation(cycleRotation(stagedBoardCardRotations(), selectedRotation(), delta));
      return;
    }
    const slot = selectedSlot();
    const valid = slot ? placementInfo().validRotationsFor(slot) : [];
    setSelectedRotation(cycleRotation(valid, selectedRotation(), delta));
  };

  const rotateDevianceCard = (which: 'A' | 'B', delta: 1 | -1) => {
    const pairs = stagedDeviancePairs();
    if (pairs.length === 0) return;
    if (which === 'A') {
      const currB = rotation2();
      const sameB = Array.from(new Set(pairs.filter((p) => p.rotB === currB).map((p) => p.rotA)));
      if (sameB.length > 1) {
        setSelectedRotation(cycleRotation(sameB, selectedRotation(), delta));
        return;
      }
      const allA = Array.from(new Set(pairs.map((p) => p.rotA)));
      const nextA = cycleRotation(allA, selectedRotation(), delta);
      const match = pairs.find((p) => p.rotA === nextA) ?? pairs[0]!;
      setSelectedRotation(match.rotA);
      setRotation2(match.rotB);
    } else {
      const currA = selectedRotation();
      const sameA = Array.from(new Set(pairs.filter((p) => p.rotA === currA).map((p) => p.rotB)));
      if (sameA.length > 1) {
        setRotation2(cycleRotation(sameA, rotation2(), delta));
        return;
      }
      const allB = Array.from(new Set(pairs.map((p) => p.rotB)));
      const nextB = cycleRotation(allB, rotation2(), delta);
      const match = pairs.find((p) => p.rotB === nextB) ?? pairs[0]!;
      setSelectedRotation(match.rotA);
      setRotation2(match.rotB);
    }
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

  const confirmStagedPreview = () => {
    const s = state();
    if (!isHumanTurn()) return;

    if (s.phase.kind === 'setup-place' || s.phase.kind === 'play-card') {
      const slot = selectedSlot();
      const cardId = selectedHandCardId();
      if (!slot || cardId === null) return;
      dispatch({
        type: s.phase.kind === 'setup-place' ? 'setup-place' : 'play-card',
        cardId,
        coord: slot,
        rotation: selectedRotation(),
      });
      return;
    }

    if (s.phase.kind === 'resolve-power') {
      const power = s.phase.pending.power;
      if (power === 'brawn' && selectedBoardKey1() && selectedSlot()) {
        dispatch({
          type: 'power-brawn',
          fromKey: selectedBoardKey1()!,
          toCoord: selectedSlot()!,
          rotation: selectedRotation(),
        });
      } else if (power === 'logic' && selectedBoardKey1()) {
        dispatch({
          type: 'power-logic',
          cardKey: selectedBoardKey1()!,
          rotation: selectedRotation(),
        });
      } else if (power === 'creativity' && selectedHandCardId() !== null && selectedBoardKey1()) {
        dispatch({
          type: 'power-creativity',
          handCardId: selectedHandCardId()!,
          targetKey: selectedBoardKey1()!,
          rotation: selectedRotation(),
        });
      } else if (power === 'deviance' && selectedBoardKey1() && selectedBoardKey2()) {
        dispatch({
          type: 'power-deviance',
          keyA: selectedBoardKey1()!,
          keyB: selectedBoardKey2()!,
          rotationA: selectedRotation(),
          rotationB: rotation2(),
        });
      }
    }
  };

  // Keyboard shortcuts for snappy playtesting
  createEffect(
    () => true,
    () => {
      const onKeyDown = (e: KeyboardEvent) => {
        if (e.key === 'Escape') {
          if (inspectedCardId() !== null) {
            setInspectedCardId(null);
            return;
          }
          if (showSetup()) {
            setShowSetup(false);
            return;
          }
          if (showLab()) {
            setShowLab(false);
            return;
          }
          clearDrafts();
          return;
        }

        if (showSetup() || showLab() || inspectedCardId() !== null) return;
        if (e.target instanceof HTMLInputElement || e.target instanceof HTMLSelectElement) return;
        const s = state();
        if (!isHumanTurn()) return;

        if (e.code === 'Space' && s.phase.kind === 'move') {
          const acts = legalActions();
          if (acts.length === 1) {
            e.preventDefault();
            dispatch(acts[0]!);
          }
          return;
        }

        const hasRotatableDraft =
          selectedSlot() !== null ||
          (s.phase.kind === 'resolve-power' &&
            (s.phase.pending.power === 'logic' || s.phase.pending.power === 'creativity') &&
            selectedBoardKey1() !== null);

        if (
          (e.key === 'e' || e.key === 'E' || e.key === 'r' || e.key === 'R') &&
          hasRotatableDraft
        ) {
          e.preventDefault();
          rotatePreview(1);
        } else if ((e.key === 'q' || e.key === 'Q') && hasRotatableDraft) {
          e.preventDefault();
          rotatePreview(-1);
        } else if (e.key === 'Enter' && placementPreviews().length > 0) {
          e.preventDefault();
          confirmStagedPreview();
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
      case 'choose-turn-order':
        return `Turn ${s.turn} · Choose Turn Order`;
      case 'move': {
        const m = s.phase.move;
        const targetName = s.players[m.targetPlayerId]!.name;
        return `Turn ${s.turn} · Move ${targetName} (${m.stepsRemaining} left)`;
      }
      case 'choose-void-goal':
        return `Turn ${s.turn} · Void Hit — Keep or Swap Goal?`;
      case 'play-card':
        return `Turn ${s.turn} · ${s.phase.isGreedBonus ? 'GREED Bonus Play' : 'Play a Card'}`;
      case 'choose-power':
        return `Turn ${s.turn} · Choose Power`;
      case 'resolve-power':
        return `Turn ${s.turn} · Resolve ${s.phase.pending.power.toUpperCase()}`;
      case 'trim-hand':
        return `Turn ${s.turn} · Trim Hand to ${s.phase.maxHand} Cards`;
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

  // Detect whether CHARM has multiple facing options for the same target player
  const charmHasMultipleFacings = createMemo(() => {
    const acts = legalActions();
    const seen = new Set<number>();
    for (const a of acts) {
      if (a.type === 'power-charm') {
        if (seen.has(a.targetPlayerId)) return true;
        seen.add(a.targetPlayerId);
      }
    }
    return false;
  });

  return (
    <div class="app-shell">
      {/* Top Bar */}
      <header class="top-bar">
        <div class="brand-group">
          <h1 class="brand-title">Labyrinth Life</h1>
          <span class="phase-pill">{phaseBadgeText()}</span>
          <Show when={state().ruleset.infinitePlaymat}>
            <span class="phase-pill is-playmat">Infinite Play Mat</span>
          </Show>
          <Show when={state().suddenDeath}>
            <span class="phase-pill is-warning">Sudden Death</span>
          </Show>
        </div>

        <div class="top-controls">
          <span class="deck-pill" title="Draw pile / Discard pile / Cards in maze">
            Deck {state().drawPile.length} · Board {Object.keys(state().board).length} · Discard{' '}
            {state().discardPile.length}
          </span>

          <label class="speed-control" for="top-ai-speed">
            <span>AI</span>
            <select
              id="top-ai-speed"
              name="aiSpeed"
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

          <label class="toggle-chip" for="top-highlight-goals">
            <input
              id="top-highlight-goals"
              name="highlightGoalMatches"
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
          <button type="button" class="btn-primary" onClick={openNewGameSetup}>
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
            previews={placementPreviews()}
            onSelectSlot={handleSelectSlot}
            targetableCardKeys={targetableBoardKeys()}
            selectedCardKeys={selectedBoardKeys()}
            dimmedCardKeys={dimmedBoardKeys()}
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
                <button type="button" class="btn-primary" onClick={openNewGameSetup}>
                  Play Again
                </button>
              </div>
            </Show>

            <Show when={state().phase.kind !== 'game-over' && !isHumanTurn()}>
              <div class="action-prompt">
                <span class="dot-inline" style={{ background: actingPlayer()?.color }} />
                <span>
                  <strong>{actingPlayer()?.name}</strong> ({actingPlayer()?.control.toUpperCase()}{' '}
                  AI) {aiSpeed() === 'paused' ? 'is paused.' : 'is thinking…'}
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

                {/* CHOOSE TURN ORDER */}
                <Show when={state().phase.kind === 'choose-turn-order'}>
                  <div class="btn-group">
                    <span>Choose your action order for this turn:</span>
                    <button
                      type="button"
                      class="btn-primary"
                      onClick={() => dispatch({ type: 'choose-turn-order', order: 'move-first' })}
                    >
                      Move First, Then Play
                    </button>
                    <button
                      type="button"
                      class="btn-secondary"
                      onClick={() => dispatch({ type: 'choose-turn-order', order: 'play-first' })}
                    >
                      Play Card First, Then Move
                    </button>
                  </div>
                </Show>

                {/* AVATAR ABILITY */}
                <Show when={legalActions().some((a) => a.type === 'use-avatar-ability')}>
                  <button
                    type="button"
                    class="btn-secondary"
                    onClick={() => dispatch({ type: 'use-avatar-ability' })}
                  >
                    Use Avatar Ability ({actingPlayer()?.avatarAbility ?? 'special'})
                  </button>
                </Show>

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
                      <button type="button" class="btn-primary" onClick={confirmStagedPreview}>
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
                  {(() => {
                    const remaining = () =>
                      (state().phase as Extract<GameState['phase'], { kind: 'move' }>).move
                        .stepsRemaining;
                    const stepKind = () => currentMoveStep()?.step.kind ?? 'move';
                    return (
                      <Show
                        when={legalActions().length > 1}
                        fallback={
                          <div class="btn-group">
                            <span>
                              {stepKind() === 'void'
                                ? `Void ahead — reorient & draw a new goal (${pluralSteps(remaining())} left)`
                                : stepKind() === 'dead-end'
                                  ? `Dead-end ahead — reverse direction (${pluralSteps(remaining())} left)`
                                  : `Move forward (${pluralSteps(remaining())} left)`}
                            </span>
                            <button
                              type="button"
                              class="btn-primary"
                              onClick={() => dispatch({ type: 'step-move' })}
                            >
                              {stepKind() === 'void'
                                ? 'Enter Void (Space)'
                                : stepKind() === 'dead-end'
                                  ? 'Reverse Direction (Space)'
                                  : 'Step Forward (Space)'}
                            </button>
                          </div>
                        }
                      >
                        <div class="btn-group">
                          <span>
                            Intersection! Pick branch A or B on the board (
                            {pluralSteps(remaining())} left):
                          </span>
                          <For each={legalActions()}>
                            {(act, idx) => (
                              <button
                                type="button"
                                class="btn-primary"
                                onClick={() => dispatch(act)}
                              >
                                Branch {idx() === 0 ? 'A' : 'B'} (
                                {(act as Extract<GameAction, { type: 'step-move' }>).branch})
                              </button>
                            )}
                          </For>
                        </div>
                      </Show>
                    );
                  })()}
                </Show>

                {/* CHOOSE VOID GOAL */}
                <Show when={state().phase.kind === 'choose-void-goal'}>
                  <div class="btn-group">
                    <span>You hit the Void! Keep your current Goal or draw a new one?</span>
                    <button
                      type="button"
                      class="btn-primary"
                      onClick={() => dispatch({ type: 'choose-void-goal', swapGoal: false })}
                    >
                      Keep Current Goal
                    </button>
                    <button
                      type="button"
                      class="btn-secondary"
                      onClick={() => dispatch({ type: 'choose-void-goal', swapGoal: true })}
                    >
                      Swap for New Goal
                    </button>
                  </div>
                </Show>

                {/* TRIM HAND */}
                <Show when={state().phase.kind === 'trim-hand'}>
                  <div class="btn-group">
                    <span>Hand limit reached — choose 1 card to discard:</span>
                    <For
                      each={legalActions().filter(
                        (a): a is Extract<GameAction, { type: 'discard-hand-card' }> =>
                          a.type === 'discard-hand-card',
                      )}
                    >
                      {(act) => {
                        const card = state().cardsById[act.cardId];
                        return (
                          <button type="button" class="btn-secondary" onClick={() => dispatch(act)}>
                            Discard {card?.roleName ?? `#${act.cardId}`} (
                            {card ? `${card.powers[0]}/${card.powers[1]}` : ''})
                          </button>
                        );
                      }}
                    </For>
                  </div>
                </Show>

                {/* CHOOSE POWER */}
                <Show when={state().phase.kind === 'choose-power'}>
                  <div class="btn-group">
                    <span>Choose which power to trigger:</span>
                    <For each={legalActions()}>
                      {(act) => {
                        const pName = (act as Extract<GameAction, { type: 'choose-power' }>).power;
                        const meta = POWER_META[pName];
                        const copy = getActivePowerCopy(pName, state().ruleset);
                        return (
                          <button
                            type="button"
                            class="power-action-btn"
                            style={{ background: meta.hex }}
                            title={copy.description}
                            onClick={() => dispatch(act)}
                          >
                            <strong>{copy.label}</strong>
                            <span>{copy.blurb}</span>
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
                        <span
                          class="power-pill"
                          style={{ background: POWER_META[p()].hex }}
                          title={getActivePowerCopy(p(), state().ruleset).description}
                        >
                          {getActivePowerCopy(p(), state().ruleset).label}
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

                          <Show when={hasSanctuaryActions()}>
                            <span>Activate Sanctuary shield until your next turn:</span>
                            <For
                              each={legalActions().filter(
                                (a): a is Extract<GameAction, { type: 'power-sanctuary' }> =>
                                  a.type === 'power-sanctuary',
                              )}
                            >
                              {(act) => {
                                const sm = state().ruleset.sanctuaryMode ?? 'self-or-perimeter';
                                const label =
                                  sm === 'self-and-perimeter'
                                    ? 'Protect Self + 7-Card Perimeter'
                                    : sm === 'perimeter-and-inhabitants'
                                      ? 'Protect 7-Card Perimeter + All Inhabitants'
                                      : sm === 'self-only'
                                        ? 'Protect Self (Immune to Charm/Command)'
                                        : sm === 'perimeter-only'
                                          ? 'Protect 7-Card Perimeter (No Board Mutation)'
                                          : act.protectPerimeter
                                            ? 'Protect Adjacent Ring (No Board Mutation)'
                                            : 'Protect Self (Immune to Charm/Command)';
                                return (
                                  <button
                                    type="button"
                                    class="btn-primary"
                                    onClick={() => dispatch(act)}
                                  >
                                    {label}
                                  </button>
                                );
                              }}
                            </For>
                          </Show>

                          <Show when={p() === 'luck'}>
                            <Show when={legalActions().some((a) => a.type === 'power-luck')}>
                              <button
                                type="button"
                                class="btn-primary"
                                onClick={() => dispatch({ type: 'power-luck' })}
                              >
                                {state().ruleset.luckMode === 'draw2-keep3'
                                  ? 'Draw 2 Cards (Keep 3)'
                                  : state().ruleset.luckMode === 'draw3-keep3'
                                    ? 'Draw 3 Cards (Keep 3)'
                                    : `Discard Hand & Draw ${state().ruleset.luckDrawCount ?? 3}`}
                              </button>
                            </Show>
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
                            <span>
                              {p() === 'command'
                                ? `${getActivePowerCopy('command', state().ruleset).blurb} — choose target:`
                                : 'Choose target player:'}
                            </span>
                            <For each={legalActions()}>
                              {(act) => {
                                const typed = act as Extract<
                                  GameAction,
                                  { type: 'power-charm' | 'power-command' }
                                >;
                                const target = state().players[typed.targetPlayerId]!;
                                const suffix =
                                  typed.type === 'power-charm' && charmHasMultipleFacings()
                                    ? ` (${typed.facing})`
                                    : '';
                                return (
                                  <button
                                    type="button"
                                    class="btn-primary"
                                    onClick={() => dispatch(act)}
                                  >
                                    {target.name}
                                    {suffix}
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
                                const copy = getActivePowerCopy(pn, state().ruleset);
                                return (
                                  <button
                                    type="button"
                                    class="power-action-btn"
                                    style={{ background: POWER_META[pn].hex }}
                                    title={copy.description}
                                    onClick={() => dispatch(act)}
                                  >
                                    <strong>{copy.label}</strong>
                                    <span>{copy.blurb}</span>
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
                              {(act) => {
                                const copy = getActivePowerCopy(act.power, state().ruleset);
                                return (
                                  <button
                                    type="button"
                                    class="power-action-btn"
                                    style={{ background: POWER_META[act.power].hex }}
                                    title={copy.description}
                                    onClick={() => dispatch(act)}
                                  >
                                    <strong>{copy.label}</strong>
                                    <span>{copy.blurb}</span>
                                  </button>
                                );
                              }}
                            </For>
                          </Show>

                          <Show when={p() === 'philosophy'}>
                            <span>Click a card in your hand below to become your new Goal.</span>
                          </Show>

                          <Show when={p() === 'know-how' && !hasSanctuaryActions()}>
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
                            <span>
                              {selectedBoardKey1()
                                ? 'Rotate preview (Q/E) and confirm:'
                                : 'Click an uninhabited card on the board to rotate.'}
                            </span>
                            <Show when={selectedBoardKey1()}>
                              <button
                                type="button"
                                class="btn-secondary"
                                onClick={() => rotatePreview(-1)}
                              >
                                ↺ 60°
                              </button>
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
                                onClick={confirmStagedPreview}
                              >
                                Confirm Rotation ({selectedRotation() * 60}°)
                              </button>
                            </Show>
                          </Show>

                          <Show when={p() === 'brawn'}>
                            <span>
                              {selectedBoardKey1()
                                ? 'Click a + destination slot, rotate (Q/E), and confirm:'
                                : 'Click an uninhabited card on the board to move.'}
                            </span>
                            <Show when={selectedBoardKey1() && selectedSlot()}>
                              <button
                                type="button"
                                class="btn-secondary"
                                onClick={() => rotatePreview(-1)}
                              >
                                ↺ 60°
                              </button>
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
                                onClick={confirmStagedPreview}
                              >
                                Move Card
                              </button>
                            </Show>
                          </Show>

                          <Show when={p() === 'deviance' && !hasSanctuaryActions()}>
                            <span>
                              {selectedBoardKey1() && selectedBoardKey2()
                                ? `Swap (${selectedBoardKey1()}) ↔ (${selectedBoardKey2()}):`
                                : selectedBoardKey1()
                                  ? 'Now click a second uninhabited card to swap with.'
                                  : 'Click two uninhabited cards on the board to swap.'}
                            </span>
                            <Show when={selectedBoardKey1() && selectedBoardKey2()}>
                              <button
                                type="button"
                                class="btn-secondary"
                                onClick={() => rotateDevianceCard('A', 1)}
                              >
                                ↻ Rotate A
                              </button>
                              <button
                                type="button"
                                class="btn-secondary"
                                onClick={() => rotateDevianceCard('B', 1)}
                              >
                                ↻ Rotate B
                              </button>
                              <button
                                type="button"
                                class="btn-primary"
                                onClick={confirmStagedPreview}
                              >
                                Confirm Swap
                              </button>
                            </Show>
                          </Show>

                          <Show when={p() === 'creativity'}>
                            <span>
                              {selectedBoardKey1()
                                ? 'Rotate preview (Q/E) and confirm exchange:'
                                : 'Select a hand card, then click an uninhabited maze card:'}
                            </span>
                            <Show when={selectedHandCardId() !== null && selectedBoardKey1()}>
                              <button
                                type="button"
                                class="btn-secondary"
                                onClick={() => rotatePreview(-1)}
                              >
                                ↺ 60°
                              </button>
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
                                onClick={confirmStagedPreview}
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
                        // Keep selectedSlot if it is still valid for the newly selected hand card
                        const slot = selectedSlot();
                        if (
                          slot &&
                          (s.phase.kind === 'setup-place' || s.phase.kind === 'play-card')
                        ) {
                          const rots = legalActions()
                            .filter(
                              (
                                a,
                              ): a is Extract<GameAction, { type: 'setup-place' | 'play-card' }> =>
                                (a.type === 'setup-place' || a.type === 'play-card') &&
                                a.cardId === cardId &&
                                a.coord.q === slot.q &&
                                a.coord.r === slot.r,
                            )
                            .map((a) => a.rotation);
                          if (rots.length > 0) {
                            setSelectedRotation(rots[0]!);
                          } else {
                            setSelectedSlot(null);
                          }
                        } else if (
                          s.phase.kind === 'resolve-power' &&
                          s.phase.pending.power === 'creativity' &&
                          selectedBoardKey1()
                        ) {
                          const key = selectedBoardKey1()!;
                          const rots = legalActions()
                            .filter(
                              (a): a is Extract<GameAction, { type: 'power-creativity' }> =>
                                a.type === 'power-creativity' &&
                                a.handCardId === cardId &&
                                a.targetKey === key,
                            )
                            .map((a) => a.rotation);
                          if (rots.length > 0) {
                            setSelectedRotation(rots[0]!);
                          } else {
                            setSelectedBoardKey1(null);
                          }
                        } else {
                          setSelectedSlot(null);
                        }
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
              <For each={state().players.map((p) => p.id)}>
                {(playerId) => {
                  const p = () => state().players[playerId]!;
                  const pct = () =>
                    Math.max(0, Math.min(100, (p().score / state().targetPoints) * 100));
                  const isActive = () => playerId === state().activePlayerIndex;
                  const goalCard = () =>
                    p().goalCardId !== null ? state().cardsById[p().goalCardId!]! : null;
                  return (
                    <div class={`score-row${isActive() ? ' is-active' : ''}`}>
                      <div class="score-row-top">
                        <div class="player-id">
                          <span class="color-dot" style={{ background: p().color }} />
                          <strong>{p().name}</strong>
                          <span class="role-badge">{p().control}</span>
                        </div>
                        <span class={`score-value${p().score < 0 ? ' is-negative' : ''}`}>
                          {p().score}
                        </span>
                      </div>
                      <div class="score-bar-track">
                        <div
                          class="score-bar-fill"
                          style={{ width: `${pct()}%`, background: p().color }}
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
          initialSeed={setupDraftSeed()}
          initialRuleset={ruleset()}
          onCancel={() => setShowSetup(false)}
          onStart={(cfg) => {
            void startNewGame(cfg);
          }}
        />
      </Show>

      <Show when={showLab()}>
        <BalanceLabModal onClose={() => setShowLab(false)} />
      </Show>
    </div>
  );
}
