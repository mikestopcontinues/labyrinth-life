import {
  generateCanonicalDeck,
  PLAYER_COLORS,
  resolveDeckConfig,
  type DeckGenerationConfig,
  type DeckGenerator,
} from './deck';
import { CANONICAL_RULESET, createRuleset, getDefaultTargetPoints } from './ruleset';
import type { ResolvedTheme } from './theme';
import type { CardDef, PlayerConfig, RulesetConfig } from './types';

export type CreateGameOptions = {
  readonly seed?: string;
  readonly players?: readonly PlayerConfig[];
  readonly playerCount?: number;
  readonly targetPoints?: number;
  readonly ruleset?: Partial<RulesetConfig>;
  /** Optional pre-resolved deck (e.g., loaded from SQLite by seed + specHash). */
  readonly deck?: readonly CardDef[];
  /** Optional custom deck generation parameters (`maxDelta`, `spanValue`, `exitValue`). */
  readonly deckConfig?: Partial<DeckGenerationConfig>;
  /** Optional power subset (defaults to all 16 canonical powers). */
  readonly deckPowers?: readonly string[];
  /** Optional resolved theme whose content layer supplies role candidates. */
  readonly theme?: ResolvedTheme;
  /** Optional injectable DeckGenerator (e.g., backed by a DeckStore). */
  readonly deckGenerator?: DeckGenerator;
};

const defaultPlayers = (count: number): PlayerConfig[] =>
  Array.from({ length: count }, (_, i) => ({
    name: i === 0 ? 'You' : `AI ${i}`,
    control: i === 0 ? 'human' : 'medium',
    color: PLAYER_COLORS[i % PLAYER_COLORS.length]!,
  }));

export const buildCreateGameRequestJson = (options: CreateGameOptions = {}): string => {
  const seed = options.seed ?? 'labyrinth-life-1';
  const ruleset = options.ruleset ? createRuleset(options.ruleset) : CANONICAL_RULESET;
  const players = options.players ?? defaultPlayers(options.playerCount ?? 3);

  if (players.length < 2 || players.length > 6) {
    throw new Error(`Player count must be between 2 and 6 (received ${players.length})`);
  }

  const targetPoints = options.targetPoints ?? getDefaultTargetPoints(players.length, ruleset);
  const deckOptions =
    options.deckPowers || options.theme
      ? { powers: options.deckPowers, theme: options.theme }
      : undefined;
  const deck =
    options.deck ??
    (options.deckGenerator
      ? options.deckGenerator.getOrCreateDeck(seed, options.deckConfig, deckOptions).cards
      : generateCanonicalDeck(seed, options.deckConfig, deckOptions).cards);

  return JSON.stringify({
    seed,
    players,
    targetPoints,
    ruleset,
    deck,
    deckConfig: options.deckConfig ? resolveDeckConfig(options.deckConfig) : null,
  });
};
