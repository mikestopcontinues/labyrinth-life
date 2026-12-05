# AlphaZero v4 Generalist — Plan & Experiment Log

## Goal
Build a right-sized, convergent generalist AlphaZero v4 model (`LAZ3`, `6×512` Pre-LN ResNet + 4-Head Action-Set Self-Attention, `~7.5 MB` `f16`) spanning the full capability spectrum (`Novice → Casual → Club → Expert → Master → Oracle`) across all 2P–6P player counts and Mike's full ruleset-variation space — so we can stop iterating on AI training and focus on game balance & fun.

## Extended Ruleset Dimensions (`labyrinth-rules`)
- **Turn action ordering (`TurnOrderMode`):** `MoveThenPlay` (canonical), `PlayThenMove`, `ChoicePerTurn` (active player picks Move-first or Play-first each turn).
- **Board modification & placement scope (`BoardModifyScope`):** `AnyBoard`, `AdjacentToAnyPlayer`, `AdjacentToSelf`.
- **Avatar cards (`avatar_single_power_goal`, `avatar_ability_charges`):** Single-power goals + one-time active `AvatarAbility` (`QuickStep`, `FreeReorient`, `CycleHand`, `Ward`).
- **Scoring & power variants:** `match_points`, `mismatch_points`, `dead_end_penalty`, `void_points`, `steps_per_move` (3–6), `gusto_steps`/`command_steps` (3–6), `initial_hand_size` (3–6), `luck_draw_count` (2–5), `sabotage_cooldown_turns` (0–2), arbitrary 8–16 power decks & low-sabotage subsets.

## Key Architectural Upgrades Over v3
1. **O(1) single-slot placement validation** (`validate_single_placement` in `labyrinth-rules`) replacing full-board enumeration in `apply_action_mut`.
2. **Search upgrades (`labyrinth-ai`):** Within-turn subtree reuse (`MctsSession`), Parent-Value FPU Reduction (`0.24`), Gumbel Top-k Sequential Halving + completed-Q policy improvement targets, 8-wide SIMD-unrolled `FastLinear`.
3. **Rich v4 Perception (`STATE_DIM = 352`, `ACTION_DIM = 84`):** Per-seat public goal power matrix (`6×16`), multi-opponent Threat 1 + Threat 2 + urgency-weighted table deltas, local 6-neighbor board topology, deterministic high-recall candidate generation, and `PlayCard` best-power combo preview.
4. **Network & Stability (`LabyrinthNet v4` / `LAZ3`):** `6×512` Pre-LN ResNet + 4-Head Action-Set Self-Attention (`d=192`), multiplayer finish-rank auxiliary head, wide `300k` recency-biased replay buffer (`LRB3`).

## Exit Criteria
- [ ] **Parity & Speed:** Burn Metal GPU ↔ `FastNet` ↔ `LAZ3 f16` parity `< 1e-4` (f32) / `< 2e-2` (f16), and micro-benchmarked MCTS efficiency iterated before full training.
- [ ] **Pre-Training Validation:** 3-round micro-validation beats v3 trajectory on `p_loss`, Canonical Elo, and OOD Elo.
- [ ] **2P Ceiling:** `v4-Oracle` beats Stage-1 `Hard` `>85%` (and `v4-Master` `>70%`), decisively surpassing v3 `round-18 @ 240×2` (`68.8%` / `1889 Elo`).
- [ ] **Multiplayer Strength:** Positive Elo in `1× v4 vs (N-1)× Hard` across `3P–5P` (eliminating v3's 5P–6P collapse).
- [ ] **Zero-Shot Ruleset Generalization:** Beats `Hard` across held-out OOD power subsets + Play Mat + ChoicePerTurn/AdjacentModify + Avatar single-power modes.
- [ ] **Full Spectrum & Balance Harness:** Calibrated 6-tier ladder (`Novice → Oracle`), exported `LAZ3` weights wired into playtest UI + WASM rebuilt, and Strategy & Fun Variant Harness run across Canonical + new variants.
