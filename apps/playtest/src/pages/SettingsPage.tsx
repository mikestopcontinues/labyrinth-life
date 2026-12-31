import { CANONICAL_SEAT_COLORS } from '@lablife/contract';
import {
  createRuleset,
  diffRulesetFromBase,
  getDefaultTargetPoints,
  getEffectiveRulesetValue,
  ONLINE_RULESET_POLICY,
  RULESET_PRESETS,
  validateOnlineRuleset,
  validateRulesetCoherence,
  type PlayerConfig,
  type RulesetConfig,
  type SoloPresetId,
  type TunableRulesetKey,
} from '@lablife/engine';
import { SeatDot } from '@lablife/ui';
import { useNavigate, useSearchParams } from '@solidjs/router';
import { ArrowLeft, Check, Copy, Dices, Play } from '@lucide/solid';
import { createEffect, createMemo, createSignal, For, onCleanup, Show, untrack } from 'solid-js';
import { SoloModePicker } from '../components/SoloModePicker';
import { isSoloPresetId } from '../controllers/soloAdapters';
import { buildSoloSearchParams } from '../controllers/soloPowerHelpers';
import {
  applyLockedRulesetAxes,
  applySanctuarySlot,
  EXPOSED_TUNABLE_RULESET_KEYS,
  isLockedRulesetKey,
  PLAYTEST_CANONICAL_RULESET,
  type SanctuarySlot,
} from '../lockedRulesetAxes';
import { resolveCoherentRulePatch } from '../playHelpers';
import { paths } from '../router';
import {
  buildPlayersFromSearch,
  defaultNameForSeat,
  parsePlayerControl,
  resolveRulesetFromSearch,
  serializePlaySearch,
} from '../search';
import styles from './SettingsPage.module.css';
import { SettingsRulesetSection } from './SettingsRulesetSection';

const rollSeed = (): string => `game-${Math.floor(100_000 + Math.random() * 900_000)}`;

const CURATED_PRESETS: readonly {
  readonly id: string;
  readonly title: string;
  readonly summary: string;
}[] = [
  {
    id: 'v8-kit1-double-crown',
    title: 'Canonical',
    summary:
      'Optional powers, +3 Goal matches, Optional Void Swap, Sanctuary ring + explorer shields, and Luck Draw 3 Keep 3.',
  },
  {
    id: 'v8-kit1-playmat-pm9',
    title: '37-Hex Play Mat (PM9)',
    summary:
      'Canonical rules on the bounded 37-hex table with 9 alternating rim U-turn loops and card replacement.',
  },
  {
    id: 'v8-kit2-simpler-ring',
    title: 'Simpler Sanctuary Ring',
    summary:
      'Canonical rules with ring-only Sanctuary protection (simpler bookkeeping without explorer shielding).',
  },
  {
    id: 'v8-kit3-max-bgg-open',
    title: 'Open Table · Swap Deviance',
    summary:
      'Keeps printed Deviance card-swapping while Know-How becomes Sanctuary. Ideal for expansive open tables.',
  },
  {
    id: 'v8-kit4-purist-1edit',
    title: 'Minimal Edit · Printed Luck',
    summary:
      'Canonical rules keeping printed Luck (discard and replace hand) for zero hand-sifting downtime.',
  },
  {
    id: 'mp-frontier-open',
    title: 'Frontier · Open Table (n=17)',
    summary:
      'Exploratory #1 measured Open candidate (Joint5 92.10, T* 26/21/20/18): KH→Sanctuary, Hijack-3, 3-Act Chapters, Greed+, Faith table fallback.',
  },
  {
    id: 'mp-frontier-pm18',
    title: 'Frontier · PM18 Play Mat (n=14)',
    summary:
      'Exploratory #1 measured PM18 candidate (Joint5 92.27, T* 29/22/21/18): Ricochet walls/stop voids, KH→Sanctuary, Late-Twist Chapters, KH Side Hustle, Last Lap.',
  },
  {
    id: 'mp-frontier-pm9',
    title: 'Frontier · PM9 Play Mat (n=11)',
    summary:
      'Exploratory #1 measured PM9 candidate (Joint5 91.98, T* 27/21/20/18): Draw2-Keep3 Luck, Fresh Hex, 3-Act Chapters, Greed Side Hustle, Greed+.',
  },
];

function SettingsPage() {
  const [search] = useSearchParams(paths.settings);
  const navigate = useNavigate();

  const initial = untrack(() => {
    const resolved = resolveRulesetFromSearch(search);
    const players = buildPlayersFromSearch(search);
    const target = search.target ?? getDefaultTargetPoints(players.length, resolved.ruleset);
    return {
      basePreset: resolved.basePreset,
      ruleset: resolved.ruleset,
      players,
      target,
      seed: search.seed ?? rollSeed(),
      soloPreset: isSoloPresetId(search.solo) ? search.solo : 'shadow-hunt-clean',
    };
  });

  const [basePreset, setBasePreset] = createSignal<RulesetConfig>(initial.basePreset);
  const [ruleset, setRuleset] = createSignal<RulesetConfig>(initial.ruleset);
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

  const presets = createMemo(() =>
    CURATED_PRESETS.map((meta) => {
      const config = RULESET_PRESETS.find((r) => r.id === meta.id);
      return config ? { ...meta, config: applyLockedRulesetAxes(config) } : null;
    }).filter((entry): entry is (typeof CURATED_PRESETS)[number] & { config: RulesetConfig } =>
      Boolean(entry),
    ),
  );

  const diffsFromCanonical = createMemo(() =>
    diffRulesetFromBase(ruleset(), PLAYTEST_CANONICAL_RULESET),
  );
  const diffKeySet = createMemo(() => new Set(diffsFromCanonical().map((d) => d.key)));
  const policyCheck = createMemo(() =>
    validateOnlineRuleset(ruleset(), ONLINE_RULESET_POLICY, PLAYTEST_CANONICAL_RULESET),
  );
  const coherenceCheck = createMemo(() => validateRulesetCoherence(ruleset()));
  const policyViolations = createMemo(() => {
    const check = policyCheck();
    return check.ok ? [] : check.violations;
  });
  const coherenceViolations = createMemo(() => {
    const check = coherenceCheck();
    return check.ok ? [] : check.violations;
  });
  const canStartGame = createMemo(() => policyCheck().ok && coherenceCheck().ok);

  const updateRuleKey = (key: TunableRulesetKey, value: unknown) => {
    if (isLockedRulesetKey(key)) return;
    const curr = ruleset();
    const patch = resolveCoherentRulePatch(curr, key, value);

    setRuleset(
      applyLockedRulesetAxes(
        createRuleset({
          ...curr,
          ...patch,
          id: curr.id,
          name: curr.name,
          description: curr.description,
          targetPointsByPlayerCount: curr.targetPointsByPlayerCount,
        }),
      ),
    );
  };

  const resetRuleKey = (key: TunableRulesetKey) => {
    updateRuleKey(key, getEffectiveRulesetValue(PLAYTEST_CANONICAL_RULESET, key));
  };

  const selectSanctuarySlot = (slot: SanctuarySlot) => {
    setRuleset(applySanctuarySlot(ruleset(), slot));
  };

  const applyPreset = (preset: RulesetConfig) => {
    const locked = applyLockedRulesetAxes(preset);
    setBasePreset(locked);
    setRuleset(locked);
    setTargetPoints(getDefaultTargetPoints(playerCount(), locked));
  };

  const resetAllToCanonical = () => {
    applyPreset(PLAYTEST_CANONICAL_RULESET);
  };

  const handleCountChange = (count: number) => {
    setPlayerCount(count);
    setTargetPoints(getDefaultTargetPoints(count, ruleset()));
  };

  const updateSlot = (idx: number, patch: Partial<PlayerConfig>) => {
    setSlots((prev) => prev.map((s, i) => (i === idx ? { ...s, ...patch } : s)));
  };

  const playHref = createMemo(() => {
    const activePlayers = slots().slice(0, playerCount());
    const parsedTarget = targetPoints();
    const safeTarget = Number.isFinite(parsedTarget)
      ? Math.max(3, Math.min(100, Math.round(parsedTarget)))
      : getDefaultTargetPoints(playerCount(), ruleset());

    return paths.play(
      serializePlaySearch({
        seed: seed().trim() || rollSeed(),
        ruleset: ruleset(),
        basePreset: basePreset(),
        players: activePlayers,
        targetPoints: safeTarget,
      }),
    );
  });

  const handleStartGame = () => {
    if (!canStartGame()) return;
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
            <h1>Advanced Settings &amp; Rules Variations</h1>
            <p>
              Synced 1:1 with the game engine ({EXPOSED_TUNABLE_RULESET_KEYS.length} active ruleset
              variations). Any configuration produces a shareable game link.
            </p>
          </div>
        </div>
      </header>

      <main class={styles.content}>
        {/* Policy or coherence violation notice if opened via an invalid shared link */}
        <Show when={policyViolations().length > 0 || coherenceViolations().length > 0}>
          <div class={styles.policyBanner} role="alert">
            <div>
              <Show when={policyViolations().length > 0}>
                <strong>Some variations in this link are disabled online:</strong>
                <ul>
                  <For each={policyViolations()}>
                    {(v) => (
                      <li>
                        <strong>{v.label}:</strong> {v.reason}
                      </li>
                    )}
                  </For>
                </ul>
              </Show>
              <Show when={coherenceViolations().length > 0}>
                <strong>Conflicting ruleset options selected:</strong>
                <ul>
                  <For each={coherenceViolations()}>{(v) => <li>{v.message}</li>}</For>
                </ul>
              </Show>
            </div>
            <button type="button" class={styles.secondaryBtn} onClick={resetAllToCanonical}>
              Reset to Canonical
            </button>
          </div>
        </Show>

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
            <span>Start from Canonical rules or load a curated variant kit.</span>
          </div>
          <div class={styles.presetGrid}>
            <For each={presets()}>
              {(entry) => {
                const isActive = () =>
                  basePreset().id === entry.config.id &&
                  diffRulesetFromBase(ruleset(), entry.config).length === 0;
                const isCanonical = entry.config.id === PLAYTEST_CANONICAL_RULESET.id;
                return (
                  <button
                    type="button"
                    class={`${styles.presetCard}${isActive() ? ` ${styles.isActive}` : ''}`}
                    onClick={() => applyPreset(entry.config)}
                  >
                    <div class={styles.presetTitleRow}>
                      <strong>{entry.title}</strong>
                      <Show when={isCanonical}>
                        <span class={styles.defaultBadge}>Default</span>
                      </Show>
                    </div>
                    <p>{entry.summary}</p>
                  </button>
                );
              }}
            </For>
          </div>
        </section>

        {/* Table Setup: Players, Seats, Target & Seed */}
        <section class={styles.section}>
          <div class={styles.sectionHead}>
            <h2>Players &amp; Table</h2>
            <span>Configure seats, AI strength, target score, and deck seed.</span>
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
                max="100"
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

        <SettingsRulesetSection
          ruleset={ruleset()}
          diffKeySet={diffKeySet()}
          onUpdateRuleKey={updateRuleKey}
          onResetRuleKey={resetRuleKey}
          onSelectSanctuarySlot={selectSanctuarySlot}
        />
      </main>

      {/* Sticky Footer Action Bar */}
      <footer class={styles.stickyFooter}>
        <div class={styles.footerInner}>
          <div class={styles.diffSummary}>
            <strong>
              {diffsFromCanonical().length === 0
                ? 'Canonical rules'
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

            <button
              type="button"
              class={styles.primaryBtn}
              disabled={!canStartGame()}
              onClick={handleStartGame}
            >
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
