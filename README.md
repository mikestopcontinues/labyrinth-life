# Labyrinth Life

Labyrinth Life is a thoroughly over-engineered board game. Each copy of the game is entirely unique, featuring different procedurally-generated elements and personalization.

## To Do

- [ ] Use ICC profile for better color printing
- [ ] Generate the rules booklet
- [ ] Generate the box art
- [ ] Generate a scoreboard

## Future Ideas

- [ ] Website for user-customization
- [ ] GenAI for new characters and images
- [ ] Generated color palettes
- [ ] Themed packs
- [ ] Generate the "Infinite Play" mat

## Playtest Engine, UI & Formal Verification (`everystate`)

- **Headless rules engine & AI (`packages/engine`):** Pure, deterministic TypeScript state machine modeling all 120 canonical cards, gray stepping-stone & white-space (`STEALTH`) topology, all 16 powers, configurable `RulesetConfig` variants, 3 AI difficulty levels (`easy` / `medium` / `hard`), and a headless balance simulator.
  - Run CLI playtest sweep: `pnpm simulate -- --games 50 --players 3 --ai medium --preset canonical`
- **Interactive SVG playtest UI (`apps/playtest`):** SolidJS 2 + scoped native CSS tabletop with Google-Maps-style pan/zoom/pinch hexagonal SVG grid, snapping card placement, scorekeeper, and built-in Balance Lab.
  - Launch UI: `pnpm playtest` (opens at `http://localhost:4173`)
- **Formal TLA+ ruleset verification (`spec/`):** Exhaustive model checks for power chaining and deck exhaustion plus `everystate conform` trace checking against live engine runs.
  - Run specs: `pnpm spec:check`
  - Read findings: [docs/ruleset-audit.md](docs/ruleset-audit.md)

## Tech

- [Drizzle](https://orm.drizzle.team/docs/overview)
- [Honeycomb](https://abbekeultjes.nl/honeycomb/guide/getting-started.html)
- [Chroma.js](https://gka.github.io/chroma.js/)
- [Valibot](https://valibot.dev/api/)
- [SVG.js](https://svgjs.dev/docs/3.2/)
- [Vite](https://vite.dev/config/)
- [Vitest](https://vitest.dev/config/)

## References

- [MDN: SVG](https://developer.mozilla.org/en-US/docs/Web/SVG)
- [Hexagonal Grids](https://www.redblobgames.com/grids/hexagons/)
- [TGC Color Profile](https://help.thegamecrafter.com/article/30-color-profile)
