import { RULESET_PRESETS } from './ruleset';
import { runSimulation } from './simulate';
import type { AiDifficulty } from './types';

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

const preset = RULESET_PRESETS.find((r) => r.id === presetId) ?? RULESET_PRESETS[0]!;
const started = performance.now();
const report = runSimulation({
  games,
  playerCount,
  difficulties: Array.from({ length: playerCount }, () => difficulty),
  ruleset: preset.spec,
});
const elapsedMs = performance.now() - started;

console.log(
  `\n=== Labyrinth Life Headless Playtest (${preset.name}) ===\n` +
    `Games: ${report.gamesCompleted}/${report.gamesRequested} completed (${report.gamesTimedOut} timed out, ${report.invariantFailures} invariant failures) in ${elapsedMs.toFixed(0)}ms\n` +
    `Turns: avg ${report.avgTurns.toFixed(1)} (min ${report.minTurns}, max ${report.maxTurns}) | Avg Win Score: ${report.avgWinningScore.toFixed(1)} | Spread: ${report.avgScoreSpread.toFixed(1)}\n` +
    `Seat Win Rates: ${report.seatWinRates.map((r, i) => `P${i + 1} ${(r * 100).toFixed(1)}%`).join(' · ')}\n` +
    `Dead-ends/game: ${report.deadEndsPerGame.toFixed(2)} | Voids/game: ${report.voidsPerGame.toFixed(2)} | Sudden Death: ${report.suddenDeathGames} | Armageddon: ${report.armageddonGames}\n`,
);

console.log('Power Balance Summary (sorted by winner correlation):');
console.log('Power        Uses   Uses/G   Fizzle%   WinRateWhenUsed');
for (const p of report.powerStats) {
  console.log(
    `${p.power.padEnd(12)} ${String(p.uses).padStart(4)}   ${p.avgUsesPerGame.toFixed(2).padStart(6)}   ${(p.fizzleRate * 100).toFixed(1).padStart(6)}%   ${(p.winnerUseRate * 100).toFixed(1).padStart(14)}%`,
  );
}
