import fs from 'node:fs/promises';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { check, conform, init } from 'everystate';
import { beforeAll, describe, expect, test } from 'vitest';
import { formatTraceJsonl, recordGameTrace } from './trace';

const here = path.dirname(fileURLToPath(import.meta.url));
const specDir = path.resolve(here, '../../../spec');

const loadSpec = async (name: string, cfgName = name) => {
  const [tla, cfg] = await Promise.all([
    fs.readFile(path.join(specDir, `${name}.tla`), 'utf8'),
    fs.readFile(path.join(specDir, `${cfgName}.cfg`), 'utf8'),
  ]);
  return { root: name, modules: { [name]: tla }, config: cfg };
};

beforeAll(async () => {
  await init();
});

describe('everystate formal TLA+ verification', () => {
  test('PowerChains: guarded ruleset passes exhaustively while naive PDF rules violate BoundedChain', async () => {
    const guarded = await loadSpec('PowerChains');
    const guardedRes = check(guarded);
    expect(guardedRes.result.status).toBe('ok');
    expect(guardedRes.result.distinct).toBeGreaterThan(100);

    const naive = await loadSpec('PowerChains', 'PowerChainsNaive');
    const naiveRes = check(naive);
    expect(naiveRes.result.status).toBe('invariant');
    expect(naiveRes.result.name).toBe('BoundedChain');
  });

  test('DeckExhaustion: guarded ruleset passes exhaustively while naive PDF rules violate NoEmptyArmageddonLoop', async () => {
    const guarded = await loadSpec('DeckExhaustion');
    const guardedRes = check(guarded);
    expect(guardedRes.result.status).toBe('ok');
    expect(guardedRes.result.distinct).toBeGreaterThan(100);

    const naive = await loadSpec('DeckExhaustion', 'DeckExhaustionNaive');
    const naiveRes = check(naive);
    expect(naiveRes.result.status).toBe('invariant');
    expect(naiveRes.result.name).toBe('NoEmptyArmageddonLoop');
  });

  test('LabyrinthLife: spec simulates cleanly and real headless engine traces conform', async () => {
    const spec = await loadSpec('LabyrinthLife');
    const simRes = check({
      ...spec,
      simulate: { traces: 100, depth: 80, seed: 42 },
    });
    expect(simRes.result.status).toBe('ok');

    // Record real headless games and verify 100% conformance against the TLA+ spec!
    for (const seed of ['conform-a', 'conform-b']) {
      const { observations } = recordGameTrace({
        seed,
        playerCount: 2,
        difficulty: 'medium',
        targetPoints: 12,
      });
      const jsonl = formatTraceJsonl(observations);
      const conf = conform({
        ...spec,
        trace: jsonl,
      });
      expect(conf.status).toBe('conforms');
      expect(conf.matched).toBe(observations.length);
    }
  });
});
