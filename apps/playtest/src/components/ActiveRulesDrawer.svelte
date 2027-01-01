<script lang="ts">
  import type { RulesetSpec } from '@lablife/contract';
  import Check from '@lucide/svelte/icons/check';
  import Copy from '@lucide/svelte/icons/copy';
  import SlidersHorizontal from '@lucide/svelte/icons/sliders-horizontal';
  import X from '@lucide/svelte/icons/x';
  import { buildRuleDiffRows } from '../controllers/feedbackHelpers';
  import styles from './ActiveRulesDrawer.module.css';

  interface Props {
    readonly open: boolean;
    readonly seed: string;
    readonly targetPoints: number;
    readonly playerCount: number;
    readonly ruleset: RulesetSpec;
    readonly presetName: string;
    readonly activeRulesSummary: string;
    readonly settingsHref: string;
    readonly onClose: () => void;
  }

  let {
    open,
    seed,
    targetPoints,
    playerCount,
    ruleset,
    presetName,
    activeRulesSummary,
    settingsHref,
    onClose,
  }: Props = $props();

  let copied = $state(false);
  let copyTimer: number | null = null;
  let disposed = false;

  $effect(() => () => {
    disposed = true;
    if (copyTimer !== null) {
      window.clearTimeout(copyTimer);
      copyTimer = null;
    }
  });

  const diffRows = $derived(buildRuleDiffRows(ruleset));

  function handleCopyUrl(): void {
    const clipboard = navigator.clipboard;
    if (!clipboard) return;
    void clipboard
      .writeText(window.location.href)
      .then(() => {
        if (disposed) return;
        if (copyTimer !== null) {
          window.clearTimeout(copyTimer);
        }
        copied = true;
        copyTimer = window.setTimeout(() => {
          copyTimer = null;
          copied = false;
        }, 1800);
      })
      .catch(() => {});
  }
</script>

{#if open}
  <aside class={styles.drawer} aria-label="Active ruleset and diffs" data-playtest-overlay="true">
    <header class={styles.header}>
      <div>
        <h2>Active Rules</h2>
        <p class={styles.subtitle}>{activeRulesSummary}</p>
      </div>
      <button
        type="button"
        class={styles.closeBtn}
        aria-label="Close active rules"
        onclick={onClose}
      >
        <X size={16} />
      </button>
    </header>

    <dl class={styles.metaGrid}>
      <div class={styles.metaFull}>
        <dt>Preset</dt>
        <dd>{presetName}</dd>
      </div>
      <div>
        <dt>Table</dt>
        <dd class={styles.mono}>{playerCount}P · {targetPoints} pts</dd>
      </div>
      <div>
        <dt>Seed</dt>
        <dd class={styles.mono}>{seed}</dd>
      </div>
    </dl>

    <div class={styles.body}>
      {#if diffRows.length > 0}
        <div class={styles.diffHeader}>
          <span>Changes vs Canonical</span>
          <span class={styles.diffCount}>{diffRows.length}</span>
        </div>
        <ul class={styles.diffList}>
          {#each diffRows as row (row.key)}
            <li class={styles.diffRow}>
              <span class={styles.diffLabel}>{row.label}</span>
              <div class={styles.diffValues}>
                <span class={styles.oldValue}>{row.canonicalValue}</span>
                <span class={styles.arrow} aria-hidden="true">&rarr;</span>
                <span class={styles.newValue}>{row.activeValue}</span>
              </div>
            </li>
          {/each}
        </ul>
      {:else}
        <div class={styles.canonicalState}>
          <strong>Matches Canonical v13 baseline</strong>
          <p>No rule variations are overridden on this table.</p>
        </div>
      {/if}
    </div>

    <footer class={styles.footer}>
      <button type="button" class={styles.secondaryBtn} onclick={handleCopyUrl}>
        {#if copied}
          <Check size={14} />
        {:else}
          <Copy size={14} />
        {/if}
        <span>{copied ? 'Link Copied' : 'Copy Link'}</span>
      </button>
      <a href={settingsHref} class={styles.primaryLink}>
        <SlidersHorizontal size={14} />
        <span>Edit Rules</span>
      </a>
    </footer>
  </aside>
{/if}
