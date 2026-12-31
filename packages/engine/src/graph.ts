import { ensureWasmReady } from '#wasm-runtime';
import { parseWasmJson } from './wasmJson';
import type {
  CardDef,
  CoordKey,
  EdgeIdx,
  ExplorerState,
  Facing,
  PlacedCard,
  PlaymatRimMode,
  Portal,
  StealthMode,
  TilePos,
} from './types';

export type StepOutcome =
  | {
      readonly kind: 'move';
      readonly next: ExplorerState;
      readonly enteredCardKey: CoordKey | null;
    }
  | {
      readonly kind: 'choice';
      readonly options: readonly {
        readonly branch: Portal;
        readonly next: ExplorerState;
        readonly enteredCardKey: CoordKey | null;
      }[];
    }
  | { readonly kind: 'dead-end' }
  | { readonly kind: 'void' };

export type StealthDestination = {
  readonly dest: TilePos;
  readonly enteredCardKeys: readonly CoordKey[];
};

export type StealthShortcutOptions = {
  readonly stealthMode?: StealthMode;
  readonly playmatRadius?: number | null;
  readonly playmatRimMode?: PlaymatRimMode;
};

export const tilePosKey = (pos: TilePos): string => `${pos.cardKey}:${pos.worldEdge}:${pos.portal}`;

export const tilePosEqual = (a: TilePos, b: TilePos): boolean =>
  a.cardKey === b.cardKey && a.worldEdge === b.worldEdge && a.portal === b.portal;

export const flipFacing = (facing: Facing): Facing => (facing === 'in' ? 'out' : 'in');

export const stepExplorer = (
  board: Readonly<Record<CoordKey, PlacedCard>>,
  cardsById: Readonly<Record<number, CardDef>>,
  explorer: ExplorerState,
  playmatRadius: number | null = null,
  playmatRimMode?: PlaymatRimMode,
): StepOutcome => {
  const raw = ensureWasmReady().wasm_step_explorer(
    JSON.stringify(board),
    JSON.stringify(cardsById),
    JSON.stringify(explorer),
    playmatRadius ?? -1,
    playmatRimMode,
  );
  return parseWasmJson<StepOutcome>(raw);
};

export const getStealthShortcuts = (
  board: Readonly<Record<CoordKey, PlacedCard>>,
  cardsById: Readonly<Record<number, CardDef>>,
  startPos: TilePos,
  options: StealthShortcutOptions = {},
): StealthDestination[] => {
  const raw = ensureWasmReady().wasm_get_stealth_shortcuts(
    JSON.stringify(board),
    JSON.stringify(cardsById),
    JSON.stringify(startPos),
    options.stealthMode !== undefined ? JSON.stringify(options.stealthMode) : undefined,
    options.playmatRadius ?? -1,
    options.playmatRimMode,
  );
  return parseWasmJson<StealthDestination[]>(raw);
};

export const getCardTiles = (
  placed: PlacedCard,
  cardsById: Readonly<Record<number, CardDef>>,
): TilePos[] => {
  const raw = ensureWasmReady().wasm_get_card_tiles(
    JSON.stringify(placed),
    JSON.stringify(cardsById),
  );
  return parseWasmJson<TilePos[]>(raw);
};

export const getAllBoardTiles = (
  board: Readonly<Record<CoordKey, PlacedCard>>,
  cardsById: Readonly<Record<number, CardDef>>,
): TilePos[] => {
  const raw = ensureWasmReady().wasm_get_all_board_tiles(
    JSON.stringify(board),
    JSON.stringify(cardsById),
  );
  return parseWasmJson<TilePos[]>(raw);
};

export const getPathConnectedNeighbors = (
  board: Readonly<Record<CoordKey, PlacedCard>>,
  cardsById: Readonly<Record<number, CardDef>>,
  key: CoordKey,
  playmatRadius: number | null = null,
  playmatRimMode?: PlaymatRimMode,
): CoordKey[] => {
  const raw = ensureWasmReady().wasm_get_path_connected_neighbors(
    JSON.stringify(board),
    JSON.stringify(cardsById),
    key,
    playmatRadius ?? -1,
    playmatRimMode,
  );
  return parseWasmJson<CoordKey[]>(raw);
};

export const isBoardConnectivityValid = (
  board: Readonly<Record<CoordKey, PlacedCard>>,
  cardsById: Readonly<Record<number, CardDef>>,
  touchedKeys: readonly CoordKey[],
  playmatRadius: number | null = null,
  playmatRimMode?: PlaymatRimMode,
): boolean =>
  ensureWasmReady().wasm_is_board_connectivity_valid(
    JSON.stringify(board),
    JSON.stringify(cardsById),
    JSON.stringify(touchedKeys),
    playmatRadius ?? -1,
    playmatRimMode,
  );

/**
 * Pure card-local SVG anchor coordinates & rotation angle (degrees, 0 = pointing right)
 * for rendering an explorer token directly on its gray stepping-stone tile.
 */
export const getTileVisualAnchor = (
  worldEdge: EdgeIdx,
  portal: Portal,
  facing: Facing,
  innerRadius: number,
): { readonly x: number; readonly y: number; readonly angleDeg: number } => {
  const sectorDeg = -90 + worldEdge * 60;
  let posDeg = sectorDeg;
  let dist = innerRadius * 0.72;
  let outDeg = sectorDeg;

  if (portal === 'outer') {
    posDeg = sectorDeg;
    dist = innerRadius * 0.72;
    outDeg = sectorDeg;
  } else if (portal === 'ccw') {
    posDeg = sectorDeg - 19;
    dist = innerRadius * 0.56;
    outDeg = sectorDeg - 120;
  } else {
    posDeg = sectorDeg + 19;
    dist = innerRadius * 0.56;
    outDeg = sectorDeg + 120;
  }

  const rad = (posDeg * Math.PI) / 180;
  const angleDeg = facing === 'out' ? outDeg : (outDeg + 180) % 360;
  return {
    x: Math.cos(rad) * dist,
    y: Math.sin(rad) * dist,
    angleDeg,
  };
};
