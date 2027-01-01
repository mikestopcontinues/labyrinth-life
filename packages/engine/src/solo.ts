import { ensureWasmReady } from '#wasm-runtime';
import type {
  WireCardDef,
  WireEngineError,
  WireSoloAction,
  WireSoloEvent,
  WireSoloPresetMeta,
  WireSoloState,
} from '@lablife/contract';
import { createCanonicalDeck } from './deck';
import { err, ok, type Result } from './result';
import { parseWasmJson } from './wasmJson';

type WasmModule = ReturnType<typeof ensureWasmReady>;
type WasmSoloSessionHandle = InstanceType<WasmModule['WasmSoloSession']>;

export const SOLO_PRESET_IDS = [
  'shadow-hunt',
  'usurpers-wake',
  'the-other-you',
  'patron-tour',
  'shadow-hunt-clean',
  'usurpers-wake-clean',
  'the-other-you-cross-twin',
  'patron-tour-dual-lens',
] as const;

export type SoloPresetId = (typeof SOLO_PRESET_IDS)[number];

export type SoloPresetVariant = 'v7' | 'wave1';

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
  readonly variant: SoloPresetVariant;
  readonly recommendedHintEngine: SoloHintDifficulty;
};

/**
 * Canonical catalog of the 8 playable 1-player modes (4 `v7` baselines + 4 `wave1` winners).
 * Cross-checked against Rust `wasm_solo_mode_presets_json()` in unit tests.
 */
export const SOLO_MODE_PRESETS: readonly SoloModePreset[] = [
  {
    id: 'shadow-hunt',
    archetype: 'shadow-hunt',
    variant: 'v7',
    configId: 'shadow-hunt-f5af78d6e2ae5c7b',
    recommendedHintEngine: 'az',
    title: 'Shadow Hunt',
    description:
      'Evade a stalking Hunter to score 11 points across 3 open goals—risk +2 dares in its gaze and stun it on Stalker matches.',
    configLabel: 'v7-shadow/r2-s5-1entry-t11-d30-l3',
    targetPoints: 11,
    deckSize: 30,
    resourceLabel: 'Torches',
    resourceCount: 3,
  },
  {
    id: 'usurpers-wake',
    archetype: 'usurpers-wake',
    variant: 'v7',
    configId: 'usurpers-wake-c776b361aa183094',
    recommendedHintEngine: 'az',
    title: "Auditor's Spotlight",
    description:
      'Outrace a roaming Auditor to 12 points before it steals 4 market cards, daring spotlight heists across crumbling tiles.',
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
    variant: 'v7',
    configId: 'the-other-you-c288091ce52b1ad0',
    recommendedHintEngine: 'az',
    title: 'Twin Sightline',
    description:
      'Guide two linked explorers to finish 4 goals each—line up straight sightlines so matching hexes score for both.',
    configLabel: 'v7-orbit/r2-o5-muse-zerodeath-53-burn2-d30',
    targetPoints: 16,
    deckSize: 30,
    resourceLabel: 'Deck',
    resourceCount: 30,
  },
  {
    id: 'patron-tour',
    archetype: 'patron-tour',
    variant: 'v7',
    configId: 'patron-tour-7d01d4510851ac77',
    recommendedHintEngine: 'az',
    title: 'The Grand Tour',
    description:
      'Lead a wandering Patron through the maze and score 14 points by framing commissions along its straight sightline.',
    configLabel: 'v7-patron/r2-panorama-diva-taste1-t14-d30',
    targetPoints: 14,
    deckSize: 30,
    resourceLabel: 'Deck',
    resourceCount: 30,
  },
  {
    id: 'shadow-hunt-clean',
    archetype: 'shadow-hunt',
    variant: 'wave1',
    configId: 'shadow-hunt-f8cd55a158d18e8e',
    recommendedHintEngine: 'ismcts32',
    title: 'Shadow Hunt',
    description:
      'Evade a stalking Hunter to score 9 points across 3 open goals—risk +2 dares inside its straight gaze.',
    configLabel:
      'bx/shadow-hunt:deck_size=26|goal_entries_to_bank=1|hunter_motion=always-1|open_goal_count=3|stalker_stun_on_match=false|strike_severity=torch-only|target_points=9|torches=3',
    targetPoints: 9,
    deckSize: 26,
    resourceLabel: 'Torches',
    resourceCount: 3,
  },
  {
    id: 'usurpers-wake-clean',
    archetype: 'usurpers-wake',
    variant: 'wave1',
    configId: 'usurpers-wake-5f592673edd14b9a',
    recommendedHintEngine: 'ismcts32',
    title: "Auditor's Spotlight",
    description:
      'Outrace a roaming Auditor to 11 points before it claims 4 market cards, risking +2 heists inside its spotlight.',
    configLabel:
      'bx/usurpers-wake:deck_size=28|erosion=none|obsession=none|restless_burn_cards=1|rival_board_mode=advance|rival_race_target=4|win_race_target=11',
    targetPoints: 11,
    deckSize: 28,
    resourceLabel: 'Deck',
    resourceCount: 28,
    rivalTarget: 4,
  },
  {
    id: 'the-other-you-cross-twin',
    archetype: 'the-other-you',
    variant: 'wave1',
    configId: 'the-other-you-e0eb804cc036cdf1',
    recommendedHintEngine: 'ismcts32',
    title: 'Twin Sightline',
    description:
      'Guide two linked explorers to finish 5 goals each—keep them 2–3 hexes apart so matching hexes score for both.',
    configLabel:
      'bx/the-other-you:collision_rule=swap-goals|deck_size=29|follow_steps=3|goal_quota_each=5|muse_on_bank=true|synergy=cross-twin|zero_death_burn_cards=0',
    targetPoints: 20,
    deckSize: 29,
    resourceLabel: 'Deck',
    resourceCount: 29,
  },
  {
    id: 'patron-tour-dual-lens',
    archetype: 'patron-tour',
    variant: 'wave1',
    configId: 'patron-tour-9ac81a18ce80104a',
    recommendedHintEngine: 'ismcts32',
    title: 'The Grand Tour',
    description:
      'Lead a wandering Patron through the maze and score 13 points by framing commissions down its straight sightline.',
    configLabel:
      'bx/patron-tour:deck_size=26|diva_selfie=false|motion=wandering|open_commissions=3|restless_burn_cards=1|scoring=panorama-3|target_points=13|taste_persona=false',
    targetPoints: 13,
    deckSize: 26,
    resourceLabel: 'Deck',
    resourceCount: 26,
  },
];

export const DEFAULT_SOLO_MODEL_SLOT = 'solo.alphazero.active';

const normalizeLimit = (limit?: number): number =>
  limit === undefined || !Number.isFinite(limit) ? 0 : Math.max(1, Math.floor(limit));

const toWireError = (cause: unknown, code: WireEngineError['code'] = 'INVALID_ACTION') => ({
  code,
  message: cause instanceof Error ? cause.message : String(cause),
});

/** Reads live Rust metadata for all 8 playable solo presets (for drift verification / diagnostics). */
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
      const canonicalDeckJson = JSON.stringify(createCanonicalDeck(seed));
      return ok(new SoloSessionClient(new WasmSoloSession(seed, presetId, canonicalDeckJson)));
    } catch (cause: unknown) {
      return err(toWireError(cause, 'INVALID_CONFIG'));
    }
  }

  static fromReplay(replayJson: string): Result<SoloSessionClient, WireEngineError> {
    try {
      const { WasmSoloSession } = ensureWasmReady();
      const MAX_CLIENT_REPLAY_BYTES = 256 * 1024;
      let canonicalDeckJson: string | undefined;
      if (replayJson.length <= MAX_CLIENT_REPLAY_BYTES) {
        try {
          const parsed: unknown = JSON.parse(replayJson);
          if (
            parsed &&
            typeof parsed === 'object' &&
            'seed' in parsed &&
            typeof parsed.seed === 'string' &&
            parsed.seed.trim().length > 0
          ) {
            canonicalDeckJson = JSON.stringify(createCanonicalDeck(parsed.seed));
          }
        } catch {
          // Malformed JSON falls through to Rust replay validation without building a deck.
        }
      }
      return ok(
        new SoloSessionClient(WasmSoloSession.from_replay_json(replayJson, canonicalDeckJson)),
      );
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
      this.cachedCardsById = raw.cardsById;
      return raw;
    }
    return { ...raw, cardsById: this.cachedCardsById ?? {} };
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
