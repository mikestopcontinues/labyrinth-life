import type { RulesetSpec } from '@lablife/contract';
import { Check, Copy, SlidersHorizontal, X } from '@lucide/solid';
import { createMemo, createSignal, For, onCleanup, Show } from 'solid-js';
import { buildRuleDiffRows } from '../controllers/feedbackHelpers';
import styles from './ActiveRulesDrawer.module.css';

export type ActiveRulesDrawerProps = {
  readonly open: boolean;
  readonly seed: string;
  readonly targetPoints: number;
  readonly playerCount: number;
  readonly ruleset: RulesetSpec;
  readonly presetName: string;
  readonly activeRulesSummary: string;
  readonly settingsHref: string;
  readonly onClose: () => void;
};

export function ActiveRulesDrawer(props: ActiveRulesDrawerProps) {
  const [copied, setCopied] = createSignal(false);
  let copyTimer: number | null = null;
  let disposed = false;

  onCleanup(() => {
    disposed = true;
    if (copyTimer !== null) {
      window.clearTimeout(copyTimer);
      copyTimer = null;
    }
  });

  const diffRows = createMemo(() => buildRuleDiffRows(props.ruleset));

  const handleCopyUrl = () => {
    const clipboard = navigator.clipboard;
    if (!clipboard) return;
    void clipboard
      .writeText(window.location.href)
      .then(() => {
        if (disposed) return;
        if (copyTimer !== null) {
          window.clearTimeout(copyTimer);
        }
        setCopied(true);
        copyTimer = window.setTimeout(() => {
          copyTimer = null;
          setCopied(false);
        }, 1800);
      })
      .catch(() => {});
  };

  return (
    <Show when={props.open}>
      <aside class={styles.drawer} aria-label="Active ruleset and diffs">
        <header class={styles.header}>
          <div>
            <h2>Active Rules</h2>
            <p class={styles.subtitle}>{props.activeRulesSummary}</p>
          </div>
          <button
            type="button"
            class={styles.closeBtn}
            aria-label="Close active rules"
            onClick={props.onClose}
          >
            <X size={16} />
          </button>
        </header>

        <dl class={styles.metaGrid}>
          <div class={styles.metaFull}>
            <dt>Preset</dt>
            <dd>{props.presetName}</dd>
          </div>
          <div>
            <dt>Table</dt>
            <dd class={styles.mono}>
              {props.playerCount}P · {props.targetPoints} pts
            </dd>
          </div>
          <div>
            <dt>Seed</dt>
            <dd class={styles.mono}>{props.seed}</dd>
          </div>
        </dl>

        <div class={styles.body}>
          <Show
            when={diffRows().length > 0}
            fallback={
              <div class={styles.canonicalState}>
                <strong>Matches Canonical v13 baseline</strong>
                <p>No rule variations are overridden on this table.</p>
              </div>
            }
          >
            <div class={styles.diffHeader}>
              <span>Changes vs Canonical</span>
              <span class={styles.diffCount}>{diffRows().length}</span>
            </div>
            <ul class={styles.diffList}>
              <For each={diffRows()}>
                {(row) => (
                  <li class={styles.diffRow}>
                    <span class={styles.diffLabel}>{row.label}</span>
                    <div class={styles.diffValues}>
                      <span class={styles.oldValue}>{row.canonicalValue}</span>
                      <span class={styles.arrow} aria-hidden="true">
                        &rarr;
                      </span>
                      <span class={styles.newValue}>{row.activeValue}</span>
                    </div>
                  </li>
                )}
              </For>
            </ul>
          </Show>
        </div>

        <footer class={styles.footer}>
          <button type="button" class={styles.secondaryBtn} onClick={handleCopyUrl}>
            <Show when={copied()} fallback={<Copy size={14} />}>
              <Check size={14} />
            </Show>
            <span>{copied() ? 'Link Copied' : 'Copy Link'}</span>
          </button>
          <a href={props.settingsHref} class={styles.primaryLink}>
            <SlidersHorizontal size={14} />
            <span>Edit Rules</span>
          </a>
        </footer>
      </aside>
    </Show>
  );
}
