import { ensureWasmReady } from '#wasm-runtime';
import type {
  WireCardDef,
  WireEngineError,
  WireSoloAction,
  WireSoloEvent,
  WireSoloPresetMeta,
  WireSoloState,
} from '@lablife/contract';
import { err, ok, type Result } from './result';
import { parseWasmJson } from './wasmJson';

type WasmModule = ReturnType<typeof ensureWasmReady>;
type WasmSoloSessionHandle = InstanceType<WasmModule['WasmSoloSession']>;

export type SoloPresetId = 'shadow-hunt' | 'usurpers-wake' | 'the-other-you' | 'patron-tour';

export type SoloHintDifficulty =
  | 'greedy'
  | 'ismcts32'
  | 'ismcts128'
  | 'random'
  | 'pol'
  | 'az'
  | 'alphazero';

export type SoloModePreset = WireSoloPresetMeta & {
  readonly id: SoloPresetId;
};

/**
 * Canonical catalog of the 4 crowned `solo-v7` 1-player modes.
 * Cross-checked against Rust `wasm_solo_mode_presets_json()` in unit tests.
 */
export const SOLO_MODE_PRESETS: readonly SoloModePreset[] = [
  {
    id: 'shadow-hunt',
    archetype: 'shadow-hunt',
    title: 'Shadow Hunt',
    description: "Score 11 points across 3 open goals while dodging the stalking Hunter's Gaze.",
    configLabel: 'v7-shadow/r2-s5-1entry-t11-d30-l3',
    targetPoints: 11,
    deckSize: 30,
    resourceLabel: 'Torches',
    resourceCount: 3,
  },
  {
    id: 'usurpers-wake',
    archetype: 'usurpers-wake',
    title: "Auditor's Spotlight",
    description: 'Out-score the roaming Rival to 12 points before it steals 4 market cards.',
    configLabel: 'v7-rival/r3-r4-moatpause-burn2-t12-r4-d30',
    targetPoints: 12,
    deckSize: 30,
    resourceLabel: 'Deck',
    resourceCount: 30,
    rivalTarget: 4,
  },
  {
    id: 'the-other-you',
    archetype: 'the-other-you',
    title: 'Twin Sightline',
    description:
      'Guide two linked explorers to bank 4 goals each before the 30-card deck runs dry.',
    configLabel: 'v7-orbit/r2-o5-muse-zerodeath-53-burn2-d30',
    targetPoints: 16,
    deckSize: 30,
    resourceLabel: 'Deck',
    resourceCount: 30,
  },
  {
    id: 'patron-tour',
    archetype: 'patron-tour',
    title: 'The Grand Tour',
    description:
      "Score 14 points along the wandering Celebrity Patron's open commission sightlines.",
    configLabel: 'v7-patron/r2-panorama-diva-taste1-t14-d30',
    targetPoints: 14,
    deckSize: 30,
    resourceLabel: 'Deck',
    resourceCount: 30,
  },
];

export const DEFAULT_SOLO_MODEL_SLOT = 'solo.alphazero.active';

const normalizeLimit = (limit?: number): number =>
  limit === undefined || !Number.isFinite(limit) ? 0 : Math.max(1, Math.floor(limit));

const toWireError = (cause: unknown, code: WireEngineError['code'] = 'INVALID_ACTION') => ({
  code,
  message: cause instanceof Error ? cause.message : String(cause),
});

/** Reads live Rust metadata for the 4 crowned solo presets (for drift verification / diagnostics). */
export const getRustSoloModePresets = (): Result<WireSoloPresetMeta[], WireEngineError> => {
  try {
    const raw = ensureWasmReady().wasm_solo_mode_presets_json();
    return ok(parseWasmJson<WireSoloPresetMeta[]>(raw));
  } catch (cause: unknown) {
    return err(toWireError(cause, 'INVALID_CONFIG'));
  }
};

/**
 * Stateful, zero-card-copy TypeScript facade over Rust `WasmSoloSession`.
 *
 * Caches the immutable 120-card `cardsById` map once on first state read and merges it
 * onto every subsequent `include_cards = false` snapshot across moves and rewinds.
 */
export class SoloSessionClient {
  private wasm: WasmSoloSessionHandle | null;
  private cachedCardsById: Readonly<Record<string, WireCardDef>> | null = null;

  private constructor(wasm: WasmSoloSessionHandle) {
    this.wasm = wasm;
  }

  static create(
    presetId: SoloPresetId,
    seed = 'solo-default',
  ): Result<SoloSessionClient, WireEngineError> {
    try {
      const { WasmSoloSession } = ensureWasmReady();
      return ok(new SoloSessionClient(new WasmSoloSession(seed, presetId)));
    } catch (cause: unknown) {
      return err(toWireError(cause, 'INVALID_CONFIG'));
    }
  }

  static fromReplay(replayJson: string): Result<SoloSessionClient, WireEngineError> {
    try {
      const { WasmSoloSession } = ensureWasmReady();
      return ok(new SoloSessionClient(WasmSoloSession.from_replay_json(replayJson)));
    } catch (cause: unknown) {
      return err(toWireError(cause, 'INVALID_CONFIG'));
    }
  }

  get isDisposed(): boolean {
    return this.wasm === null;
  }

  private getHandle(): Result<WasmSoloSessionHandle, WireEngineError> {
    if (this.wasm === null) {
      return err({ code: 'INVALID_PHASE', message: 'SoloSessionClient has been disposed.' });
    }
    return ok(this.wasm);
  }

  private hydrateState(raw: WireSoloState, includedCards: boolean): WireSoloState {
    if (includedCards) {
      this.cachedCardsById = { ...raw.cardsById };
      return raw;
    }
    return { ...raw, cardsById: { ...this.cachedCardsById } };
  }

  getState(): Result<WireSoloState, WireEngineError> {
    const handle = this.getHandle();
    if (!handle.ok) return handle;
    try {
      const includeCards = this.cachedCardsById === null;
      const raw = parseWasmJson<WireSoloState>(handle.value.state_json(includeCards));
      return ok(this.hydrateState(raw, includeCards));
    } catch (cause: unknown) {
      return err(toWireError(cause, 'INVALID_PHASE'));
    }
  }

  legalActions(maxActions?: number): Result<WireSoloAction[], WireEngineError> {
    const handle = this.getHandle();
    if (!handle.ok) return handle;
    try {
      const raw = handle.value.legal_actions_json(normalizeLimit(maxActions));
      return ok(parseWasmJson<WireSoloAction[]>(raw));
    } catch (cause: unknown) {
      return err(toWireError(cause, 'INVALID_PHASE'));
    }
  }

  applyAction(action: WireSoloAction): Result<WireSoloState, WireEngineError> {
    const handle = this.getHandle();
    if (!handle.ok) return handle;
    try {
      const includeCards = this.cachedCardsById === null;
      const raw = handle.value.apply_action_and_state_json(JSON.stringify(action), includeCards);
      const parsed = parseWasmJson<Result<WireSoloState, WireEngineError>>(raw);
      if (!parsed.ok) return parsed;
      return ok(this.hydrateState(parsed.value, includeCards));
    } catch (cause: unknown) {
      return err(toWireError(cause));
    }
  }

  rewindTo(actionCount: number): Result<WireSoloState, WireEngineError> {
    const handle = this.getHandle();
    if (!handle.ok) return handle;
    if (!Number.isInteger(actionCount) || actionCount < 0 || actionCount > 0xffff_ffff) {
      return err({
        code: 'INVALID_ACTION',
        message: `Invalid rewind actionCount: ${String(actionCount)}`,
      });
    }
    try {
      const includeCards = this.cachedCardsById === null;
      const raw = parseWasmJson<WireSoloState>(handle.value.rewind_to(actionCount, includeCards));
      return ok(this.hydrateState(raw, includeCards));
    } catch (cause: unknown) {
      return err(toWireError(cause));
    }
  }

  actionCount(): number {
    return this.wasm === null ? 0 : this.wasm.action_count();
  }

  isGameOver(): boolean {
    return this.wasm === null ? true : this.wasm.is_game_over();
  }

  events(): Result<WireSoloEvent[], WireEngineError> {
    const handle = this.getHandle();
    if (!handle.ok) return handle;
    try {
      return ok(parseWasmJson<WireSoloEvent[]>(handle.value.events_json()));
    } catch (cause: unknown) {
      return err(toWireError(cause, 'INVALID_PHASE'));
    }
  }

  toReplayJson(): Result<string, WireEngineError> {
    const handle = this.getHandle();
    if (!handle.ok) return handle;
    try {
      return ok(handle.value.to_replay_json());
    } catch (cause: unknown) {
      return err(toWireError(cause, 'INVALID_PHASE'));
    }
  }

  validateInvariants(): Result<string[], WireEngineError> {
    const handle = this.getHandle();
    if (!handle.ok) return handle;
    try {
      return ok(parseWasmJson<string[]>(handle.value.validate_invariants_json()));
    } catch (cause: unknown) {
      return err(toWireError(cause, 'INVALID_PHASE'));
    }
  }

  chooseHintAction(
    difficulty: SoloHintDifficulty = 'az',
    rngSeed = 'hint',
    sims = 16,
    modelSlot = DEFAULT_SOLO_MODEL_SLOT,
  ): Result<WireSoloAction, WireEngineError> {
    const handle = this.getHandle();
    if (!handle.ok) return handle;
    try {
      const raw = handle.value.choose_hint_action_json(difficulty, rngSeed, sims, modelSlot);
      return ok(parseWasmJson<WireSoloAction>(raw));
    } catch (cause: unknown) {
      return err(toWireError(cause));
    }
  }

  dispose(): void {
    this.cachedCardsById = null;
    if (this.wasm !== null) {
      const handle = this.wasm;
      this.wasm = null;
      handle.free();
    }
  }
}
