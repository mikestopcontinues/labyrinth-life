#!/usr/bin/env -S npx tsx

import {
  createDeckGenerator,
  RULESET_PRESETS,
  runSimulation,
  type AiDifficulty,
  type DeckStore,
  type GeneratedDeck,
} from '@labyrinth-life/engine';
import { db, getOrCreateEngineDeck } from 'db';

const args = process.argv.slice(2);
const getArg = (flag: string, fallback: string): string => {
  const idx = args.indexOf(flag);
  return idx >= 0 && args[idx + 1] ? args[idx + 1]! : fallback;
};

const parseDifficulty = (val: string): AiDifficulty => {
  if (val === 'easy' || val === 'medium' || val === 'hard') return val;
  return 'medium';
};

const games = Number(getArg('--games', '50'));
const playerCount = Number(getArg('--players', '3'));
const difficulty = parseDifficulty(getArg('--ai', 'medium'));
const presetId = getArg('--preset', 'canonical');
const seedPrefix = getArg('--seed-prefix', 'playtest');

const preset = RULESET_PRESETS.find((r) => r.id === presetId) ?? RULESET_PRESETS[0]!;

// Pre-resolve every game's deck through SQLite so existing seeds are pulled from DB
// and any new permutations are persisted to `engine_deck`.
const seeds = Array.from({ length: games }, (_, g) => `${seedPrefix}-${g + 1}`);
const decks = await Promise.all(seeds.map((seed) => getOrCreateEngineDeck(db, seed)));
const preloaded = new Map<string, GeneratedDeck>();
let recalledFromDb = 0;
let generatedNew = 0;
for (const deck of decks) {
  preloaded.set(deck.seed, deck);
  if (deck.source === 'store') {
    recalledFromDb++;
  } else {
    generatedNew++;
  }
}

const syncCacheStore: DeckStore = {
  findBySeed: (seed) => preloaded.get(seed) ?? null,
  save: (deck) => {
    preloaded.set(deck.seed, deck);
  },
};

const started = performance.now();
const report = runSimulation({
  games,
  seedPrefix,
  playerCount,
  difficulties: Array.from({ length: playerCount }, () => difficulty),
  ruleset: preset,
  deckGenerator: createDeckGenerator(syncCacheStore),
});
const elapsedMs = performance.now() - started;

console.log(
  `\n=== Labyrinth Life Headless Playtest (${preset.name}) ===\n` +
    `Games: ${report.gamesCompleted}/${report.gamesRequested} completed (${report.gamesTimedOut} timed out, ${report.invariantFailures} invariant failures) in ${elapsedMs.toFixed(0)}ms\n` +
    `Decks: ${recalledFromDb} loaded from SQLite · ${generatedNew} newly generated & stored (maxDelta <= 1)\n` +
    `Total Turns: avg ${report.avgTurns.toFixed(1)} (${(report.avgTurns / playerCount).toFixed(1)} turns/player | min ${report.minTurns}, max ${report.maxTurns}) | Avg Win Score: ${report.avgWinningScore.toFixed(1)} | Spread: ${report.avgScoreSpread.toFixed(1)}\n` +
    `Seat Win Rates: ${report.seatWinRates.map((r, i) => `P${i + 1} ${(r * 100).toFixed(1)}%`).join(' · ')}\n` +
    `Dead-ends/game: ${report.deadEndsPerGame.toFixed(2)} | Voids/game: ${report.voidsPerGame.toFixed(2)} | Reshuffles/game: ${report.reshufflesPerGame.toFixed(2)} | Sudden Death: ${report.suddenDeathGames} | Armageddon: ${report.armageddonGames} | Draws: ${report.drawGames}\n`,
);

console.log('Power Balance Summary (sorted by winner correlation):');
console.log('Power        Uses   Uses/G   Fizzle%   WinRateWhenUsed');
for (const p of report.powerStats) {
  console.log(
    `${p.power.padEnd(12)} ${String(p.uses).padStart(4)}   ${p.avgUsesPerGame.toFixed(2).padStart(6)}   ${(p.fizzleRate * 100).toFixed(1).padStart(6)}%   ${(p.winnerUseRate * 100).toFixed(1).padStart(14)}%`,
  );
}
