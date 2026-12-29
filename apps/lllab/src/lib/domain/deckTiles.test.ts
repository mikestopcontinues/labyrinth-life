import { describe, expect, it } from 'vitest';
import { resolveDeckCorridors, type CanonicalTileLoops } from './deckTiles';

const SAMPLE_LOOP = ['wall', 'east', 'loop', 'west', 'wall', 'east'] as const;
const PAIR_LOOP = ['loop', 'west', 'wall', 'east', 'loop', 'fork'] as const;

const FIXTURE: CanonicalTileLoops = {
  seed: 'canonical-preview',
  specHash: 'abc123def456',
  byRoleId: { 'base-001': [...SAMPLE_LOOP] },
  byPair: { 'brawn+command': [...PAIR_LOOP] },
};

describe('resolveDeckCorridors', () => {
  it('prefers roleId match and falls back to sorted power-pair key', () => {
    expect(resolveDeckCorridors(FIXTURE, 'base-001', ['command', 'brawn'])).toEqual(SAMPLE_LOOP);
    expect(resolveDeckCorridors(FIXTURE, 'unknown-id', ['command', 'brawn'])).toEqual(PAIR_LOOP);
    expect(resolveDeckCorridors(FIXTURE, null, ['BRAWN', 'COMMAND'])).toEqual(PAIR_LOOP);
  });

  it('returns undefined gracefully when loops are missing or unmatched', () => {
    expect(resolveDeckCorridors(null, 'base-001', ['brawn', 'command'])).toBeUndefined();
    expect(resolveDeckCorridors(FIXTURE, 'nope', ['lust', 'faith'])).toBeUndefined();
    expect(resolveDeckCorridors(FIXTURE, null, ['only-one'])).toBeUndefined();
  });
});
