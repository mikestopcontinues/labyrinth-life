import { CANONICAL_RULESET_SPEC, CANONICAL_SEAT_COLORS, type RulesetSpec } from '@lablife/contract';
import {
  diffRulesetFromBase,
  getDefaultTargetPoints,
  RULESET_PRESETS,
  type PlayerConfig,
  type SoloPresetId,
} from '@lablife/engine';
import { SeatDot } from '@lablife/ui';
import { useNavigate, useSearchParams } from '@solidjs/router';
import { ArrowLeft, Check, Copy, Dices, Play } from '@lucide/solid';
import { createEffect, createMemo, createSignal, For, onCleanup, Show, untrack } from 'solid-js';
import { SoloModePicker } from '../components/SoloModePicker';
import { isSoloPresetId } from '../controllers/soloAdapters';
import { buildSoloSearchParams } from '../controllers/soloPowerHelpers';
import { paths } from '../router';
import {
  buildPlayersFromSearch,
  defaultNameForSeat,
  MAX_TARGET_POINTS,
  parsePlayerControl,
  resolvePresetById,
  resolveRulesetFromSearch,
  serializePlaySearch,
} from '../search';
import styles from './SettingsPage.module.css';
import { SettingsRulesetSection } from './SettingsRulesetSection';

const rollSeed = (): string => `game-${Math.floor(100_000 + Math.random() * 900_000)}`;

function SettingsPage() {
  const [search] = useSearchParams(paths.settings);
  const navigate = useNavigate();

  const initial = untrack(() => {
    const resolved = resolveRulesetFromSearch(search);
    const preset = resolvePresetById(resolved.basePresetId);
    const players = buildPlayersFromSearch(search);
    const target =
      search.target ?? getDefaultTargetPoints(players.length, preset.targetPointsByPlayerCount);
    return {
      basePresetId: resolved.basePresetId,
      ruleset: resolved.ruleset,
      players,
      target,
      seed: search.seed ?? rollSeed(),
      soloPreset: isSoloPresetId(search.solo) ? search.solo : 'shadow-hunt-clean',
    };
  });

  const [basePresetId, setBasePresetId] = createSignal(initial.basePresetId);
  const [ruleset, setRuleset] = createSignal<RulesetSpec>(initial.ruleset);
  const [playerCount, setPlayerCount] = createSignal(initial.players.length);
  const [targetPoints, setTargetPoints] = createSignal(initial.target);
  const [soloPreset, setSoloPreset] = createSignal<SoloPresetId>(initial.soloPreset);
  const [seed, setSeed] = createSignal(initial.seed);

  createEffect(
    () => search.solo,
    (solo) => {
      setSoloPreset(isSoloPresetId(solo) ? solo : 'shadow-hunt-clean');
    },
  );
  createEffect(
    () => search.seed,
    (nextSeed, prevSeed) => {
      if (nextSeed !== undefined) setSeed(nextSeed);
      else if (prevSeed !== undefined) setSeed(rollSeed());
    },
  );
  const [copied, setCopied] = createSignal(false);
  const [slots, setSlots] = createSignal<PlayerConfig[]>(
    Array.from({ length: 6 }, (_, i) => {
      const control = initial.players[i]?.control ?? (i === 0 ? 'human' : 'az-casual');
      return {
        name: initial.players[i]?.name ?? defaultNameForSeat(i, control),
        control,
        color: CANONICAL_SEAT_COLORS[i % CANONICAL_SEAT_COLORS.length]!,
      };
    }),
  );

  const diffsFromCanonical = createMemo(() =>
    diffRulesetFromBase(ruleset(), CANONICAL_RULESET_SPEC),
  );

  const applyPreset = (presetId: string) => {
    const preset = resolvePresetById(presetId);
    setBasePresetId(preset.id);
    setRuleset(preset.spec);
    setTargetPoints(getDefaultTargetPoints(playerCount(), preset.targetPointsByPlayerCount));
  };

  const resetAllToCanonical = () => {
    applyPreset(RULESET_PRESETS[0]!.id);
  };

  const handleCountChange = (count: number) => {
    const preset = resolvePresetById(basePresetId());
    setPlayerCount(count);
    setTargetPoints(getDefaultTargetPoints(count, preset.targetPointsByPlayerCount));
  };

  const updateSlot = (idx: number, patch: Partial<PlayerConfig>) => {
    setSlots((prev) => prev.map((s, i) => (i === idx ? { ...s, ...patch } : s)));
  };

  const playHref = createMemo(() => {
    const activePlayers = slots().slice(0, playerCount());
    const preset = resolvePresetById(basePresetId());
    const parsedTarget = targetPoints();
    const safeTarget = Number.isFinite(parsedTarget)
      ? Math.max(3, Math.min(MAX_TARGET_POINTS, Math.round(parsedTarget)))
      : getDefaultTargetPoints(playerCount(), preset.targetPointsByPlayerCount);

    return paths.play(
      serializePlaySearch({
        seed: seed().trim() || rollSeed(),
        ruleset: ruleset(),
        basePresetId: basePresetId(),
        players: activePlayers,
        targetPoints: safeTarget,
      }),
    );
  });

  const handleStartGame = () => {
    navigate(playHref());
  };

  let copiedTimer: number | null = null;
  let disposed = false;

  onCleanup(() => {
    disposed = true;
    if (copiedTimer !== null) {
      window.clearTimeout(copiedTimer);
      copiedTimer = null;
    }
  });

  const handleCopyShareLink = () => {
    const url = new URL(playHref(), window.location.origin).toString();
    const clipboard = navigator.clipboard;
    if (!clipboard) return;
    void clipboard
      .writeText(url)
      .then(() => {
        if (disposed) return;
        if (copiedTimer !== null) {
          window.clearTimeout(copiedTimer);
        }
        setCopied(true);
        copiedTimer = window.setTimeout(() => {
          copiedTimer = null;
          setCopied(false);
        }, 1800);
      })
      .catch(() => {});
  };

  return (
    <div class={styles.pageShell}>
      <header class={styles.topHeader}>
        <div class={styles.headerInner}>
          <a href={paths()} class={styles.backLink}>
            <ArrowLeft size={16} />
            <span>Labyrinth Life</span>
          </a>
          <div>
            <h1>Advanced Settings &amp; v13 Rules</h1>
            <p>
              Algebraic 14-axis ruleset synced 1:1 with the Rust engine — illegal combinations are
              impossible and every configuration shares cleanly via URL.
            </p>
          </div>
        </div>
      </header>

      <main class={styles.content}>
        {/* 1P Solo Mode quick-launch */}
        <section class={styles.section}>
          <div class={styles.sectionHead}>
            <h2>1P Solo Modes</h2>
            <span>
              Launch any of the 4 solo modes using the seed above (deep-links via{' '}
              <code>?mode=solo&amp;solo=&lt;id&gt;</code>).
            </span>
          </div>
          <SoloModePicker value={soloPreset()} onChange={setSoloPreset} />
          <div>
            <a
              href={paths.play(buildSoloSearchParams(soloPreset(), seed().trim() || rollSeed()))}
              class={styles.secondaryBtn}
            >
              <Play size={14} />
              <span>Start Solo Match</span>
            </a>
          </div>
        </section>

        {/* Presets */}
        <section class={styles.section}>
          <div class={styles.sectionHead}>
            <h2>Presets</h2>
            <span>Start from Canonical v13 rules or explore a featured variant.</span>
          </div>
          <div class={styles.presetGrid}>
            <For each={RULESET_PRESETS}>
              {(preset) => {
                const isActive = () =>
                  basePresetId() === preset.id &&
                  diffRulesetFromBase(ruleset(), preset.spec).length === 0;
                const isCanonical = preset.id === RULESET_PRESETS[0]!.id;
                return (
                  <button
                    type="button"
                    class={`${styles.presetCard}${isActive() ? ` ${styles.isActive}` : ''}`}
                    onClick={() => applyPreset(preset.id)}
                  >
                    <div class={styles.presetTitleRow}>
                      <strong>{preset.name}</strong>
                      <Show when={isCanonical}>
                        <span class={styles.defaultBadge}>Default</span>
                      </Show>
                    </div>
                    <p>{preset.description}</p>
                  </button>
                );
              }}
            </For>
          </div>
        </section>

        {/* Table Setup */}
        <section class={styles.section}>
          <div class={styles.sectionHead}>
            <h2>Players &amp; Table</h2>
            <span>
              Configure seats, AI strength, target score (3–{MAX_TARGET_POINTS}), and seed.
            </span>
          </div>

          <div class={styles.setupTopGrid}>
            <div class={styles.field}>
              <span class={styles.fieldLabel}>Players</span>
              <div class={styles.segmented5}>
                <For each={[2, 3, 4, 5, 6]}>
                  {(n) => (
                    <button
                      type="button"
                      class={`${styles.segBtn}${playerCount() === n ? ` ${styles.isSelected}` : ''}`}
                      onClick={() => handleCountChange(n)}
                    >
                      {n}P
                    </button>
                  )}
                </For>
              </div>
            </div>

            <label class={styles.field} for="adv-target-points">
              <span class={styles.fieldLabel}>Target Points</span>
              <input
                id="adv-target-points"
                type="number"
                min="3"
                max={String(MAX_TARGET_POINTS)}
                value={targetPoints()}
                onInput={(e) => setTargetPoints(Number(e.currentTarget.value))}
              />
            </label>

            <label class={styles.field} for="adv-deck-seed">
              <span class={styles.fieldLabel}>Deck Seed</span>
              <div class={styles.seedRow}>
                <input
                  id="adv-deck-seed"
                  type="text"
                  value={seed()}
                  onInput={(e) => setSeed(e.currentTarget.value)}
                />
                <button
                  type="button"
                  class={styles.iconActionBtn}
                  title="Roll random seed"
                  aria-label="Roll random seed"
                  onClick={() => setSeed(rollSeed())}
                >
                  <Dices size={15} />
                </button>
              </div>
            </label>
          </div>

          <div class={styles.seatGrid}>
            <For each={Array.from({ length: playerCount() }, (_, i) => i)}>
              {(idx) => {
                const slot = () => slots()[idx]!;
                return (
                  <div class={styles.seatRow}>
                    <SeatDot color={slot().color} />
                    <input
                      type="text"
                      aria-label={`Player ${idx + 1} name`}
                      value={slot().name}
                      onInput={(e) => updateSlot(idx, { name: e.currentTarget.value })}
                    />
                    <select
                      aria-label={`Player ${idx + 1} control`}
                      value={slot().control}
                      onChange={(e) => {
                        const prev = slot();
                        const nextControl = parsePlayerControl(e.currentTarget.value, prev.control);
                        const wasDefault =
                          prev.name.trim() === defaultNameForSeat(idx, prev.control);
                        updateSlot(idx, {
                          control: nextControl,
                          ...(wasDefault ? { name: defaultNameForSeat(idx, nextControl) } : {}),
                        });
                      }}
                    >
                      <option value="human">Human</option>
                      <option value="az-novice">AZ · Relaxed</option>
                      <option value="az-casual">AZ · Standard</option>
                      <option value="az-club">AZ · Sharp</option>
                      <option value="az-expert">AZ · Expert</option>
                      <option value="az-master">AZ · Master</option>
                      <option value="az-oracle">AZ · Oracle</option>
                      <option value="easy">Bot · Easy</option>
                      <option value="medium">Bot · Medium</option>
                      <option value="hard">Bot · Hard</option>
                    </select>
                  </div>
                );
              }}
            </For>
          </div>
        </section>

        <SettingsRulesetSection ruleset={ruleset()} onUpdateRuleset={setRuleset} />
      </main>

      <footer class={styles.stickyFooter}>
        <div class={styles.footerInner}>
          <div class={styles.diffSummary}>
            <strong>
              {diffsFromCanonical().length === 0
                ? 'Canonical v13 rules'
                : `${diffsFromCanonical().length} ${diffsFromCanonical().length === 1 ? 'change' : 'changes'} from Canonical`}
            </strong>
            <Show when={diffsFromCanonical().length > 0}>
              <button type="button" class={styles.textResetBtn} onClick={resetAllToCanonical}>
                Reset all
              </button>
            </Show>
          </div>

          <div class={styles.footerActions}>
            <button type="button" class={styles.secondaryBtn} onClick={handleCopyShareLink}>
              <Show when={copied()} fallback={<Copy size={14} />}>
                <Check size={14} />
              </Show>
              <span>{copied() ? 'Link Copied' : 'Copy Link'}</span>
            </button>

            <button type="button" class={styles.primaryBtn} onClick={handleStartGame}>
              <Play size={15} />
              <span>Start Game</span>
            </button>
          </div>
        </div>
      </footer>
    </div>
  );
}

export default SettingsPage;
