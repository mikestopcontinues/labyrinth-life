import { CANONICAL_POWER_META, CANONICAL_SEAT_COLORS } from '@lablife/contract';
import {
  ALL_TUNABLE_RULESET_KEYS,
  CANONICAL_ONLINE_RULESET,
  createRuleset,
  diffRulesetFromBase,
  getDefaultTargetPoints,
  getEffectiveRulesetValue,
  getOptionDisabledReason,
  getVariationDisabledReason,
  isVariationEnabledOnline,
  ONLINE_RULESET_POLICY,
  POWER_NAMES,
  RULESET_PRESETS,
  RULESET_VARIATION_CATALOG,
  RULESET_VARIATION_GROUPS,
  validateOnlineRuleset,
  validateRulesetCoherence,
  type PlayerConfig,
  type PowerName,
  type RulesetConfig,
  type RulesetVariationSpec,
  type TunableRulesetKey,
} from '@lablife/engine';
import { SeatDot } from '@lablife/ui';
import { useNavigate, useSearchParams } from '@solidjs/router';
import { ArrowLeft, Check, Copy, Dices, Lock, Play, RotateCcw } from '@lucide/solid';
import { createMemo, createSignal, For, Show, untrack } from 'solid-js';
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
      'Choice-per-turn, +3 Goal matches, Optional Void Swap, Sanctuary ring + explorer shields, and Luck Draw 3 Keep 3.',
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
    id: 'sudden-death-armageddon',
    title: 'Classic PDF Rules',
    summary:
      'Original 3-page PDF ruleset: Move-then-Play, Sudden Death or Armageddon endgame, and 21/18/15/12/9 targets.',
  },
];

export function SettingsPage() {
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
    };
  });

  const [basePreset, setBasePreset] = createSignal<RulesetConfig>(initial.basePreset);
  const [ruleset, setRuleset] = createSignal<RulesetConfig>(initial.ruleset);
  const [playerCount, setPlayerCount] = createSignal(initial.players.length);
  const [targetPoints, setTargetPoints] = createSignal(initial.target);
  const [seed, setSeed] = createSignal(initial.seed);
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
      return config ? { ...meta, config } : null;
    }).filter((entry): entry is (typeof CURATED_PRESETS)[number] & { config: RulesetConfig } =>
      Boolean(entry),
    ),
  );

  const diffsFromCanonical = createMemo(() =>
    diffRulesetFromBase(ruleset(), CANONICAL_ONLINE_RULESET),
  );
  const diffKeySet = createMemo(() => new Set(diffsFromCanonical().map((d) => d.key)));
  const policyCheck = createMemo(() => validateOnlineRuleset(ruleset(), ONLINE_RULESET_POLICY));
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

  const disabledSpecs = createMemo(() =>
    ALL_TUNABLE_RULESET_KEYS.filter((k) => !isVariationEnabledOnline(k, ONLINE_RULESET_POLICY)).map(
      (k) => ({
        spec: RULESET_VARIATION_CATALOG[k],
        reason: getVariationDisabledReason(k, ONLINE_RULESET_POLICY) ?? 'Unavailable online.',
      }),
    ),
  );

  const updateRuleKey = (key: TunableRulesetKey, value: unknown) => {
    const curr = ruleset();
    const patch = resolveCoherentRulePatch(curr, key, value);

    setRuleset(
      createRuleset({
        ...curr,
        ...patch,
        id: curr.id,
        name: curr.name,
        description: curr.description,
        targetPointsByPlayerCount: curr.targetPointsByPlayerCount,
      }),
    );
  };

  const resetRuleKey = (key: TunableRulesetKey) => {
    updateRuleKey(key, getEffectiveRulesetValue(CANONICAL_ONLINE_RULESET, key));
  };

  const applyPreset = (preset: RulesetConfig) => {
    setBasePreset(preset);
    setRuleset(preset);
    setTargetPoints(getDefaultTargetPoints(playerCount(), preset));
  };

  const resetAllToCanonical = () => {
    applyPreset(CANONICAL_ONLINE_RULESET);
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

  const handleCopyShareLink = () => {
    const url = new URL(playHref(), window.location.origin).toString();
    void navigator.clipboard?.writeText(url).then(() => {
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1800);
    });
  };

  const renderControl = (spec: RulesetVariationSpec) => {
    const key = spec.key;
    const currentValue = () => getEffectiveRulesetValue(ruleset(), key);

    if (spec.control === 'boolean') {
      const checked = () => Boolean(currentValue());
      return (
        <label class={styles.switchControl}>
          <input
            type="checkbox"
            aria-label={spec.label}
            checked={checked()}
            onChange={(e) => updateRuleKey(key, e.currentTarget.checked)}
          />
          <span>{checked() ? 'Enabled' : 'Off'}</span>
        </label>
      );
    }

    if (spec.control === 'number') {
      const numVal = () => Number(currentValue());
      return (
        <div class={styles.numberControl}>
          <input
            type="number"
            min={spec.min}
            max={spec.max}
            step={spec.step ?? 1}
            value={numVal()}
            aria-label={spec.label}
            onInput={(e) => {
              const raw = Number(e.currentTarget.value);
              if (Number.isInteger(raw) && raw >= spec.min && raw <= spec.max) {
                updateRuleKey(key, raw);
              }
            }}
          />
          <Show when={spec.unit}>{(u) => <span class={styles.unitTag}>{u()}</span>}</Show>
        </div>
      );
    }

    if (spec.control === 'nullable-number') {
      const val = (): number | null => {
        const raw = currentValue();
        return typeof raw === 'number' ? raw : null;
      };
      return (
        <div class={styles.nullableControl}>
          <label class={styles.nullToggle}>
            <input
              type="checkbox"
              checked={val() !== null}
              onChange={(e) => updateRuleKey(key, e.currentTarget.checked ? spec.min : null)}
            />
            <span>{val() === null ? spec.nullLabel : 'Limit:'}</span>
          </label>
          <Show when={val() !== null}>
            <input
              type="number"
              min={spec.min}
              max={spec.max}
              value={val() ?? spec.min}
              aria-label={spec.label}
              onInput={(e) => {
                const raw = Number(e.currentTarget.value);
                if (Number.isInteger(raw) && raw >= spec.min && raw <= spec.max) {
                  updateRuleKey(key, raw);
                }
              }}
            />
            <Show when={spec.unit}>{(u) => <span class={styles.unitTag}>{u()}</span>}</Show>
          </Show>
        </div>
      );
    }

    if (spec.control === 'power-list') {
      const selected = () => {
        const raw = currentValue();
        const items: PowerName[] = [];
        if (Array.isArray(raw)) {
          for (const item of raw) {
            const match = POWER_NAMES.find((p) => p === item);
            if (match) items.push(match);
          }
        }
        return new Set(items);
      };
      return (
        <div class={styles.powerChips} role="group" aria-label={spec.label}>
          <For each={POWER_NAMES}>
            {(power) => {
              const isOff = () => selected().has(power);
              return (
                <button
                  type="button"
                  class={`${styles.powerChip}${isOff() ? ` ${styles.isDisabledPower}` : ''}`}
                  style={{ '--pow-bg': CANONICAL_POWER_META[power]?.hex ?? '#dddddd' }}
                  aria-pressed={isOff() ? 'true' : 'false'}
                  onClick={() => {
                    const next = new Set(selected());
                    if (next.has(power)) next.delete(power);
                    else next.add(power);
                    updateRuleKey(key, Array.from(next));
                  }}
                >
                  {CANONICAL_POWER_META[power]?.displayName ?? power}
                </button>
              );
            }}
          </For>
        </div>
      );
    }

    // Select control
    const strVal = () => String(currentValue());
    const activeOption = () => spec.options.find((opt) => opt.value === strVal());

    return (
      <div class={styles.selectControl}>
        <select
          aria-label={spec.label}
          value={strVal()}
          onChange={(e) => updateRuleKey(key, e.currentTarget.value)}
        >
          <For each={spec.options}>
            {(opt) => {
              const disabledReason = getOptionDisabledReason(key, opt.value, ONLINE_RULESET_POLICY);
              return (
                <option value={opt.value} disabled={Boolean(disabledReason)}>
                  {opt.label}
                  {disabledReason ? ' (Unavailable online)' : ''}
                </option>
              );
            }}
          </For>
        </select>
        <Show when={activeOption()}>
          {(opt) => <span class={styles.optionDesc}>{opt().description}</span>}
        </Show>
      </div>
    );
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
              Synced 1:1 with the game engine ({ALL_TUNABLE_RULESET_KEYS.length} ruleset
              parameters). Any configuration produces a shareable game link.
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
                const isCanonical = entry.config.id === CANONICAL_ONLINE_RULESET.id;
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

        {/* Synced Engine Ruleset Variation Groups */}
        <For each={RULESET_VARIATION_GROUPS}>
          {(group) => {
            const enabledSpecs = createMemo(() =>
              ALL_TUNABLE_RULESET_KEYS.map((k) => RULESET_VARIATION_CATALOG[k]).filter(
                (spec) =>
                  spec.group === group.id &&
                  isVariationEnabledOnline(spec.key, ONLINE_RULESET_POLICY),
              ),
            );
            const modifiedCount = createMemo(
              () => enabledSpecs().filter((s) => diffKeySet().has(s.key)).length,
            );

            return (
              <Show when={enabledSpecs().length > 0}>
                <section class={styles.section}>
                  <div class={styles.sectionHead}>
                    <div class={styles.sectionTitleRow}>
                      <h2>{group.label}</h2>
                      <Show when={modifiedCount() > 0}>
                        <span class={styles.modCountBadge}>{modifiedCount()} modified</span>
                      </Show>
                    </div>
                    <span>{group.description}</span>
                  </div>

                  <div class={styles.ruleList}>
                    <For each={enabledSpecs()}>
                      {(spec) => {
                        const isModified = () => diffKeySet().has(spec.key);
                        return (
                          <div
                            class={`${styles.ruleRow}${isModified() ? ` ${styles.isModified}` : ''}`}
                          >
                            <div class={styles.ruleInfo}>
                              <div class={styles.ruleNameRow}>
                                <strong>{spec.label}</strong>
                                <Show when={isModified()}>
                                  <button
                                    type="button"
                                    class={styles.modifiedPill}
                                    title={`Reset ${spec.label} to Canonical`}
                                    onClick={() => resetRuleKey(spec.key)}
                                  >
                                    <span>Modified</span>
                                    <RotateCcw size={11} />
                                  </button>
                                </Show>
                              </div>
                              <p>{spec.description}</p>
                            </div>
                            <div class={styles.ruleControl}>{renderControl(spec)}</div>
                          </div>
                        );
                      }}
                    </For>
                  </div>
                </section>
              </Show>
            );
          }}
        </For>

        {/* Transparent collapsed section for variations disabled in the online engine */}
        <Show when={disabledSpecs().length > 0}>
          <details class={styles.disabledDetails}>
            <summary class={styles.disabledSummary}>
              <Lock size={14} />
              <span>Unavailable online ({disabledSpecs().length} engine variations)</span>
            </summary>
            <div class={styles.disabledList}>
              <For each={disabledSpecs()}>
                {(entry) => (
                  <div class={styles.disabledRow}>
                    <div>
                      <strong>{entry.spec.label}</strong>
                      <p>{entry.reason}</p>
                    </div>
                    <span class={styles.lockedTag}>Disabled online</span>
                  </div>
                )}
              </For>
            </div>
          </details>
        </Show>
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
