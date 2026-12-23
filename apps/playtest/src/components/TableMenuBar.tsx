import { DropdownMenu } from '@kobalte/core/dropdown-menu';
import {
  BookOpen,
  FlaskConical,
  History,
  Home,
  Menu,
  SlidersHorizontal,
  Sparkles,
  Undo2,
} from '@lucide/solid';
import { Show } from 'solid-js';
import type { AiSpeed } from '../search';
import styles from './TableMenuBar.module.css';

export type TableMenuBarProps = {
  readonly canUndo: boolean;
  readonly historyOpen: boolean;
  readonly historyCount: number;
  readonly aiSpeed: AiSpeed;
  readonly highlightGoalMatches: boolean;
  readonly settingsHref: string;
  readonly labHref: string;
  readonly homeHref: string;
  readonly activeRulesSummary: string;
  readonly onUndo: () => void;
  readonly onToggleHistory: () => void;
  readonly onChangeAiSpeed: (speed: AiSpeed) => void;
  readonly onToggleHighlightGoals: (checked: boolean) => void;
  readonly onOpenHowToPlay: () => void;
};

const SPEED_LABELS: Readonly<Record<AiSpeed, string>> = {
  fast: 'Fast',
  normal: 'Normal',
  slow: 'Slow',
  paused: 'Paused',
};

export function TableMenuBar(props: TableMenuBarProps) {
  return (
    <div class={styles.menuBar} aria-label="Game controls">
      <button
        type="button"
        class={styles.iconBtn}
        title="Undo last move"
        aria-label="Undo"
        disabled={!props.canUndo}
        onClick={props.onUndo}
      >
        <Undo2 size={16} />
      </button>

      <button
        type="button"
        class={`${styles.iconBtn}${props.historyOpen ? ` ${styles.isActive}` : ''}`}
        title="Turn log & replay (H)"
        aria-label="Toggle history drawer"
        aria-pressed={props.historyOpen ? 'true' : 'false'}
        onClick={props.onToggleHistory}
      >
        <History size={16} />
        <Show when={props.historyCount > 0}>
          <span class={styles.countDot}>{props.historyCount}</span>
        </Show>
      </button>

      <DropdownMenu>
        <DropdownMenu.Trigger class={styles.iconBtn} aria-label="Game menu">
          <Menu size={16} />
        </DropdownMenu.Trigger>

        <DropdownMenu.Portal>
          <DropdownMenu.Content class={styles.menuContent}>
            <div class={styles.menuSectionHeader}>
              <span class={styles.menuTitle}>Labyrinth Life</span>
              <span class={styles.menuSubtitle}>{props.activeRulesSummary}</span>
            </div>

            <DropdownMenu.Separator class={styles.separator} />

            <div class={styles.speedRow}>
              <span class={styles.speedLabel}>AI Pace</span>
              <div class={styles.speedPills} role="group" aria-label="AI pace">
                {(['fast', 'normal', 'slow', 'paused'] as const).map((sp) => (
                  <button
                    type="button"
                    class={`${styles.speedBtn}${props.aiSpeed === sp ? ` ${styles.isSelected}` : ''}`}
                    onClick={() => props.onChangeAiSpeed(sp)}
                  >
                    {SPEED_LABELS[sp]}
                  </button>
                ))}
              </div>
            </div>

            <DropdownMenu.CheckboxItem
              class={styles.menuItem}
              checked={props.highlightGoalMatches}
              onChange={props.onToggleHighlightGoals}
            >
              <Sparkles size={14} />
              <span>Highlight Goal Matches</span>
              <span class={styles.checkState}>{props.highlightGoalMatches ? 'On' : 'Off'}</span>
            </DropdownMenu.CheckboxItem>

            <DropdownMenu.Separator class={styles.separator} />

            <DropdownMenu.Item class={styles.menuItem} onSelect={props.onOpenHowToPlay}>
              <BookOpen size={14} />
              <span>How to Play</span>
            </DropdownMenu.Item>

            <a href={props.settingsHref} class={styles.menuItem}>
              <SlidersHorizontal size={14} />
              <span>Rules &amp; New Game</span>
            </a>

            <a href={props.labHref} class={styles.menuItem}>
              <FlaskConical size={14} />
              <span>Balance Lab</span>
            </a>

            <DropdownMenu.Separator class={styles.separator} />

            <a href={props.homeHref} class={styles.menuItem}>
              <Home size={14} />
              <span>Title Screen</span>
            </a>
          </DropdownMenu.Content>
        </DropdownMenu.Portal>
      </DropdownMenu>
    </div>
  );
}
