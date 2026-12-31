<script lang="ts">
  import BookOpen from '@lucide/svelte/icons/book-open';
  import History from '@lucide/svelte/icons/history';
  import Home from '@lucide/svelte/icons/home';
  import Menu from '@lucide/svelte/icons/menu';
  import RotateCcw from '@lucide/svelte/icons/rotate-ccw';
  import Shuffle from '@lucide/svelte/icons/shuffle';
  import SlidersHorizontal from '@lucide/svelte/icons/sliders-horizontal';
  import Sparkles from '@lucide/svelte/icons/sparkles';
  import Star from '@lucide/svelte/icons/star';
  import Undo2 from '@lucide/svelte/icons/undo-2';
  import { DropdownMenu } from 'bits-ui';
  import type { AiSpeed } from '../search';
  import styles from './TableMenuBar.module.css';

  const SPEED_ORDER = ['fast', 'normal', 'slow', 'paused'] as const satisfies readonly AiSpeed[];
  const SPEED_LABELS: Readonly<Record<AiSpeed, string>> = {
    fast: 'Fast',
    normal: 'Normal',
    slow: 'Slow',
    paused: 'Paused',
  };

  interface Props {
    readonly canUndo: boolean;
    readonly historyOpen: boolean;
    readonly historyCount: number;
    readonly aiSpeed?: AiSpeed;
    readonly highlightGoalMatches?: boolean;
    readonly settingsHref: string;
    readonly homeHref: string;
    readonly activeRulesSummary: string;
    readonly activeRuleDiffCount?: number;
    readonly rulesDrawerOpen?: boolean;
    readonly onToggleRulesDrawer?: () => void;
    readonly onUndo: () => void;
    readonly onToggleHistory: () => void;
    readonly onChangeAiSpeed?: (speed: AiSpeed) => void;
    readonly onToggleHighlightGoals?: (checked: boolean) => void;
    readonly onRestartSeed?: () => void;
    readonly onNewSeed?: () => void;
    readonly onOpenHowToPlay: () => void;
    readonly onOpenFeedback?: () => void;
  }

  let {
    canUndo,
    historyOpen,
    historyCount,
    aiSpeed,
    highlightGoalMatches = false,
    settingsHref,
    homeHref,
    activeRulesSummary,
    activeRuleDiffCount = 0,
    rulesDrawerOpen = false,
    onToggleRulesDrawer,
    onUndo,
    onToggleHistory,
    onChangeAiSpeed,
    onToggleHighlightGoals,
    onRestartSeed,
    onNewSeed,
    onOpenHowToPlay,
    onOpenFeedback,
  }: Props = $props();

  let deferredActionTimer: number | null = null;

  function runAfterMenuCleanup(fn: () => void): void {
    if (deferredActionTimer !== null) {
      window.clearTimeout(deferredActionTimer);
    }
    // Wait past bits-ui@2.24.5 BodyScrollLock's 24ms cleanup timer so opening a Dialog
    // from a DropdownMenu item never races and leaves `body { pointer-events: none }`.
    deferredActionTimer = window.setTimeout(() => {
      deferredActionTimer = null;
      fn();
    }, 40);
  }

  $effect(() => () => {
    if (deferredActionTimer !== null) {
      window.clearTimeout(deferredActionTimer);
      deferredActionTimer = null;
    }
  });
</script>

<div class={styles.menuBar} aria-label="Game controls">
  {#if onToggleRulesDrawer}
    <button
      type="button"
      class={[
        styles.rulesChip,
        {
          [styles.isActive ?? '']: rulesDrawerOpen,
          [styles.hasOverrides ?? '']: activeRuleDiffCount > 0,
        },
      ]}
      title="Inspect active rules & tweaks"
      aria-label={
        activeRuleDiffCount > 0
          ? `${String(activeRuleDiffCount)} ${activeRuleDiffCount === 1 ? 'tweak' : 'tweaks'} — toggle active rules drawer`
          : 'Rules — toggle active rules drawer'
      }
      aria-pressed={rulesDrawerOpen ? 'true' : 'false'}
      onclick={() => onToggleRulesDrawer()}
    >
      <SlidersHorizontal size={14} />
      <span class={styles.rulesChipLabel}>
        {activeRuleDiffCount > 0
          ? `${String(activeRuleDiffCount)} ${activeRuleDiffCount === 1 ? 'tweak' : 'tweaks'}`
          : 'Rules'}
      </span>
      {#if activeRuleDiffCount > 0}
        <span class={styles.rulesChipCount} aria-hidden="true">{activeRuleDiffCount}</span>
      {/if}
    </button>
  {/if}

  <button
    type="button"
    class={styles.iconBtn}
    title="Undo last move"
    aria-label="Undo"
    disabled={!canUndo}
    onclick={onUndo}
  >
    <Undo2 size={16} />
  </button>

  <button
    type="button"
    class={[styles.iconBtn, { [styles.isActive ?? '']: historyOpen }]}
    title="Turn log & replay (H)"
    aria-label={
      historyCount > 0
        ? `Turn log ${String(historyCount)} — toggle history drawer`
        : 'Toggle history drawer'
    }
    aria-pressed={historyOpen ? 'true' : 'false'}
    onclick={onToggleHistory}
  >
    <History size={16} />
    {#if historyCount > 0}
      <span class={styles.countDot}>{historyCount}</span>
    {/if}
  </button>

  <DropdownMenu.Root>
    <DropdownMenu.Trigger class={styles.iconBtn} aria-label="Game menu">
      <Menu size={16} />
    </DropdownMenu.Trigger>

    <DropdownMenu.Portal>
      <DropdownMenu.Content class={styles.menuContent} align="end" sideOffset={6}>
        <div class={styles.menuSectionHeader}>
          <span class={styles.menuTitle}>Labyrinth Life</span>
          <span class={styles.menuSubtitle}>{activeRulesSummary}</span>
        </div>

        {#if onChangeAiSpeed || onToggleHighlightGoals}
          <DropdownMenu.Separator class={styles.separator} />

          {#if onChangeAiSpeed}
            <div class={styles.speedRow}>
              <span class={styles.speedLabel}>AI Pace</span>
              <div class={styles.speedPills} role="group" aria-label="AI pace">
                {#each SPEED_ORDER as sp (sp)}
                  <button
                    type="button"
                    class={[styles.speedBtn, { [styles.isSelected ?? '']: aiSpeed === sp }]}
                    onclick={() => onChangeAiSpeed(sp)}
                  >
                    {SPEED_LABELS[sp]}
                  </button>
                {/each}
              </div>
            </div>
          {/if}

          {#if onToggleHighlightGoals}
            <DropdownMenu.CheckboxItem
              class={styles.menuItem}
              checked={highlightGoalMatches}
              onCheckedChange={(checked) => onToggleHighlightGoals(Boolean(checked))}
            >
              <Sparkles size={14} />
              <span>Highlight Goal Matches</span>
              <span class={styles.checkState}>{highlightGoalMatches ? 'On' : 'Off'}</span>
            </DropdownMenu.CheckboxItem>
          {/if}
        {/if}

        <DropdownMenu.Separator class={styles.separator} />

        {#if onRestartSeed}
          <DropdownMenu.Item class={styles.menuItem} onSelect={() => onRestartSeed()}>
            <RotateCcw size={14} />
            <span>Retry Seed</span>
          </DropdownMenu.Item>
        {/if}

        {#if onNewSeed}
          <DropdownMenu.Item class={styles.menuItem} onSelect={() => onNewSeed()}>
            <Shuffle size={14} />
            <span>New Seed</span>
          </DropdownMenu.Item>
        {/if}

        <DropdownMenu.Item
          class={styles.menuItem}
          onSelect={() => runAfterMenuCleanup(onOpenHowToPlay)}
        >
          <BookOpen size={14} />
          <span>How to Play</span>
        </DropdownMenu.Item>

        {#if onOpenFeedback}
          <DropdownMenu.Item
            class={styles.menuItem}
            onSelect={() => runAfterMenuCleanup(() => onOpenFeedback())}
          >
            <Star size={14} />
            <span>Rate Match</span>
          </DropdownMenu.Item>
        {/if}

        {#if onToggleRulesDrawer}
          <DropdownMenu.Item class={styles.menuItem} onSelect={() => onToggleRulesDrawer()}>
            <SlidersHorizontal size={14} />
            <span>Active Rules &amp; Diff</span>
          </DropdownMenu.Item>
        {/if}

        <DropdownMenu.Item>
          {#snippet child({ props: itemProps })}
            <a {...itemProps} href={settingsHref} class={styles.menuItem}>
              <SlidersHorizontal size={14} />
              <span>Rules &amp; New Game</span>
            </a>
          {/snippet}
        </DropdownMenu.Item>

        <DropdownMenu.Separator class={styles.separator} />

        <DropdownMenu.Item>
          {#snippet child({ props: itemProps })}
            <a {...itemProps} href={homeHref} class={styles.menuItem}>
              <Home size={14} />
              <span>Title Screen</span>
            </a>
          {/snippet}
        </DropdownMenu.Item>
      </DropdownMenu.Content>
    </DropdownMenu.Portal>
  </DropdownMenu.Root>
</div>
