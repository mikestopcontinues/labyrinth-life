# LLLab Design System (`~/ui`)

Canonical UI primitives and semantic tokens for `apps/lllab`, layered on top of `@labyrinth-life/ui/tokens.css` ("Plates on Paper" monograph aesthetic: stone-gray ramp, 1px hairlines, 2px max radius, zero drop shadows, CVD-safe cobalt/umber research accents).

## Rules (Enforced by `src/ui/designSystem.test.ts`)

1. **Tokens only:** Every `var(--*)` in CSS Modules must come from `packages/ui/src/tokens.css` or `apps/lllab/src/ui/tokens.css`.
2. **Exclusive primitives:** Build pages and feature components strictly with `~/ui` primitives (`Plate`, `PlateHeader`, `PlateBody`, `PlateFooter`, `PageShell`, `PageHeader`, `Button`, `LinkButton`, `Badge`, `LowConfMark`, `PowerSwatch`, `MetricGrid`, `MetricTile`, `DefinitionGrid`, `DefinitionItem`, `Select`, `TextInput`, `FilterBar`, `SegmentedControl`, `TableScroll`, `DataTable`, `EmptyState`, `Grid`, `Stack`, `Cluster`).
3. **No raw `<select>`, `<table>`, or ad-hoc global classes:** Never re-introduce `.plate`, `.btn`, `.mark-tag`, `.ledger`, or raw `<select>`/`<table>` outside `src/ui/`.
