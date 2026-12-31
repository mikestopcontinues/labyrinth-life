<script lang="ts">
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import {
    CANONICAL_RULESET_SPEC,
    CANONICAL_SEAT_COLORS,
    type RulesetSpec,
  } from '@lablife/contract';
  import {
    diffRulesetFromBase,
    getDefaultTargetPoints,
    RULESET_PRESETS,
    type PlayerConfig,
    type SoloPresetId,
  } from '@lablife/engine';
  import { SeatDot } from '@lablife/ui/svelte';
  import ArrowLeft from '@lucide/svelte/icons/arrow-left';
  import Check from '@lucide/svelte/icons/check';
  import Copy from '@lucide/svelte/icons/copy';
  import Dices from '@lucide/svelte/icons/dices';
  import Play from '@lucide/svelte/icons/play';
  import { untrack } from 'svelte';
  import * as v from 'valibot';
  import SoloModePicker from '../components/SoloModePicker.svelte';
  import { isSoloPresetId } from '../controllers/soloAdapters';
  import { buildSoloSearchParams } from '../controllers/soloPowerHelpers';
  import { paths } from '../router';
  import {
    buildPlayersFromSearch,
    defaultNameForSeat,
    MAX_TARGET_POINTS,
    parsePlayerControl,
    playSearchSchema,
    resolvePresetById,
    resolveRulesetFromSearch,
    serializePlaySearch,
  } from '../search';
  import styles from './SettingsPage.module.css';
  import SettingsRulesetSection from './SettingsRulesetSection.svelte';

  const rollSeed = (): string => `game-${String(Math.floor(100_000 + Math.random() * 900_000))}`;

  const defaultSlots = (players: readonly PlayerConfig[]): PlayerConfig[] =>
    Array.from({ length: 6 }, (_, i) => {
      const control = players[i]?.control ?? (i === 0 ? 'human' : 'az-casual');
      return {
        name: players[i]?.name ?? defaultNameForSeat(i, control),
        control,
        color: CANONICAL_SEAT_COLORS[i % CANONICAL_SEAT_COLORS.length]!,
      };
    });

  let basePresetId = $state(RULESET_PRESETS[0]!.id);
  let ruleset = $state.raw<RulesetSpec>(CANONICAL_RULESET_SPEC);
  let playerCount = $state(3);
  let targetPoints = $state(getDefaultTargetPoints(3));
  let soloPreset = $state<SoloPresetId>('shadow-hunt-clean');
  let seed = $state('game-100001');
  let copied = $state(false);
  let slots = $state<PlayerConfig[]>(defaultSlots([]));
  let lastSyncedSearch: string | null = null;
  let copiedTimer: number | null = null;
  let disposed = false;

  $effect(() => {
    const searchStr = page.url.search;
    if (typeof window === 'undefined' || searchStr === lastSyncedSearch) return;
    lastSyncedSearch = searchStr;
    untrack(() => {
      const raw: Record<string, string> = {};
      const params = new URLSearchParams(searchStr);
      for (const [k, val] of params.entries()) {
        raw[k] = val;
      }
      const search = v.parse(playSearchSchema, raw);
      const resolved = resolveRulesetFromSearch(search);
      const preset = resolvePresetById(resolved.basePresetId);
      const players = buildPlayersFromSearch(search);
      basePresetId = resolved.basePresetId;
      ruleset = resolved.ruleset;
      playerCount = players.length;
      targetPoints =
        search.target ?? getDefaultTargetPoints(players.length, preset.targetPointsByPlayerCount);
      soloPreset = isSoloPresetId(search.solo) ? search.solo : 'shadow-hunt-clean';
      seed = search.seed ?? rollSeed();
      slots = defaultSlots(players);
    });
  });

  $effect(() => () => {
    disposed = true;
    if (copiedTimer !== null) {
      window.clearTimeout(copiedTimer);
      copiedTimer = null;
    }
  });

  const diffsFromCanonical = $derived(diffRulesetFromBase(ruleset, CANONICAL_RULESET_SPEC));

  function applyPreset(presetId: string): void {
    const preset = resolvePresetById(presetId);
    basePresetId = preset.id;
    ruleset = preset.spec;
    targetPoints = getDefaultTargetPoints(playerCount, preset.targetPointsByPlayerCount);
  }

  function resetAllToCanonical(): void {
    applyPreset(RULESET_PRESETS[0]!.id);
  }

  function handleCountChange(count: number): void {
    const preset = resolvePresetById(basePresetId);
    playerCount = count;
    targetPoints = getDefaultTargetPoints(count, preset.targetPointsByPlayerCount);
  }

  function updateSlot(idx: number, patch: Partial<PlayerConfig>): void {
    slots = slots.map((s, i) => (i === idx ? { ...s, ...patch } : s));
  }

  const playHref = $derived.by(() => {
    const activePlayers = slots.slice(0, playerCount);
    const preset = resolvePresetById(basePresetId);
    const safeTarget = Number.isFinite(targetPoints)
      ? Math.max(3, Math.min(MAX_TARGET_POINTS, Math.round(targetPoints)))
      : getDefaultTargetPoints(playerCount, preset.targetPointsByPlayerCount);
    return paths.play(
      serializePlaySearch({
        seed: seed.trim() || rollSeed(),
        ruleset,
        basePresetId,
        players: activePlayers,
        targetPoints: safeTarget,
      }),
    );
  });

  const soloLaunchHref = $derived(
    paths.play(buildSoloSearchParams(soloPreset, seed.trim() || rollSeed())),
  );

  function handleStartGame(): void {
    void goto(playHref);
  }

  function handleCopyShareLink(): void {
    const url = new URL(playHref, window.location.origin).toString();
    const clipboard = navigator.clipboard;
    if (!clipboard) return;
    void clipboard
      .writeText(url)
      .then(() => {
        if (disposed) return;
        if (copiedTimer !== null) window.clearTimeout(copiedTimer);
        copied = true;
        copiedTimer = window.setTimeout(() => {
          copiedTimer = null;
          copied = false;
        }, 1800);
      })
      .catch(() => {});
  }

  const activeSeatIndices = $derived(Array.from({ length: playerCount }, (_, i) => i));
</script>

<div class={styles.pageShell}>
  <header class={styles.topHeader}>
    <div class={styles.headerInner}>
      <a href={paths.home()} class={styles.backLink}>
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
    <section class={styles.section}>
      <div class={styles.sectionHead}>
        <h2>1P Solo Modes</h2>
        <span>
          Launch any of the 4 solo modes using the seed above (deep-links via
          <code>?mode=solo&amp;solo=&lt;id&gt;</code>).
        </span>
      </div>
      <SoloModePicker
        value={soloPreset}
        onChange={(next) => {
          soloPreset = next;
        }}
      />
      <div>
        <a href={soloLaunchHref} class={styles.secondaryBtn}>
          <Play size={14} />
          <span>Start Solo Match</span>
        </a>
      </div>
    </section>

    <section class={styles.section}>
      <div class={styles.sectionHead}>
        <h2>Presets</h2>
        <span>Start from Canonical v13 rules or explore a featured variant.</span>
      </div>
      <div class={styles.presetGrid}>
        {#each RULESET_PRESETS as preset (preset.id)}
          <button
            type="button"
            class={[
              styles.presetCard,
              {
                [styles.isActive ?? '']:
                  basePresetId === preset.id &&
                  diffRulesetFromBase(ruleset, preset.spec).length === 0,
              },
            ]}
            onclick={() => applyPreset(preset.id)}
          >
            <div class={styles.presetTitleRow}>
              <strong>{preset.name}</strong>
              {#if preset.id === RULESET_PRESETS[0]!.id}
                <span class={styles.defaultBadge}>Default</span>
              {/if}
            </div>
            <p>{preset.description}</p>
          </button>
        {/each}
      </div>
    </section>

    <section class={styles.section}>
      <div class={styles.sectionHead}>
        <h2>Players &amp; Table</h2>
        <span>Configure seats, AI strength, target score (3–{MAX_TARGET_POINTS}), and seed.</span>
      </div>

      <div class={styles.setupTopGrid}>
        <div class={styles.field}>
          <span class={styles.fieldLabel}>Players</span>
          <div class={styles.segmented5}>
            {#each [2, 3, 4, 5, 6] as n (n)}
              <button
                type="button"
                class={[styles.segBtn, { [styles.isSelected ?? '']: playerCount === n }]}
                onclick={() => handleCountChange(n)}
              >
                {n}P
              </button>
            {/each}
          </div>
        </div>

        <label class={styles.field} for="adv-target-points">
          <span class={styles.fieldLabel}>Target Points</span>
          <input
            id="adv-target-points"
            type="number"
            min="3"
            max={String(MAX_TARGET_POINTS)}
            value={targetPoints}
            oninput={(e) => {
              targetPoints = Number(e.currentTarget.value);
            }}
          />
        </label>

        <label class={styles.field} for="adv-deck-seed">
          <span class={styles.fieldLabel}>Deck Seed</span>
          <div class={styles.seedRow}>
            <input
              id="adv-deck-seed"
              type="text"
              value={seed}
              oninput={(e) => {
                seed = e.currentTarget.value;
              }}
            />
            <button
              type="button"
              class={styles.iconActionBtn}
              title="Roll random seed"
              aria-label="Roll random seed"
              onclick={() => {
                seed = rollSeed();
              }}
            >
              <Dices size={15} />
            </button>
          </div>
        </label>
      </div>

      <div class={styles.seatGrid}>
        {#each activeSeatIndices as idx (idx)}
          <div class={styles.seatRow}>
            <SeatDot color={slots[idx]!.color} />
            <input
              type="text"
              aria-label={`Player ${String(idx + 1)} name`}
              value={slots[idx]!.name}
              oninput={(e) => updateSlot(idx, { name: e.currentTarget.value })}
            />
            <select
              aria-label={`Player ${String(idx + 1)} control`}
              value={slots[idx]!.control}
              onchange={(e) => {
                const prev = slots[idx]!;
                const nextControl = parsePlayerControl(e.currentTarget.value, prev.control);
                const wasDefault = prev.name.trim() === defaultNameForSeat(idx, prev.control);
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
        {/each}
      </div>
    </section>

    <SettingsRulesetSection
      {ruleset}
      onUpdateRuleset={(next) => {
        ruleset = next;
      }}
    />
  </main>

  <footer class={styles.stickyFooter}>
    <div class={styles.footerInner}>
      <div class={styles.diffSummary}>
        <strong>
          {diffsFromCanonical.length === 0
            ? 'Canonical v13 rules'
            : `${String(diffsFromCanonical.length)} ${diffsFromCanonical.length === 1 ? 'change' : 'changes'} from Canonical`}
        </strong>
        {#if diffsFromCanonical.length > 0}
          <button type="button" class={styles.textResetBtn} onclick={resetAllToCanonical}>
            Reset all
          </button>
        {/if}
      </div>

      <div class={styles.footerActions}>
        <button type="button" class={styles.secondaryBtn} onclick={handleCopyShareLink}>
          {#if copied}
            <Check size={14} />
          {:else}
            <Copy size={14} />
          {/if}
          <span>{copied ? 'Link Copied' : 'Copy Link'}</span>
        </button>

        <button type="button" class={styles.primaryBtn} onclick={handleStartGame}>
          <Play size={15} />
          <span>Start Game</span>
        </button>
      </div>
    </div>
  </footer>
</div>
