import { UserPlus } from '@lucide/solid';
import { For, Show } from 'solid-js';
import { cx } from '~/lib/client/cx';
import type { RaterProfileSummary } from '~/lib/domain/humanRoleRater';
import { Plate } from '~/ui';
import styles from '../RoleRatePage.module.css';

export interface RoleRaterRosterBarProps {
  draftRaterName: string;
  nameAlert: boolean;
  raters: readonly RaterProfileSummary[];
  activeSlug: string;
  nameInputRef: (el: HTMLInputElement) => void;
  onDraftNameInput: (value: string) => void;
  onNameBlur: () => void;
  onNameKeyDown: (e: KeyboardEvent) => void;
  onSelectExistingRater: (name: string) => void;
  onNewPerson: () => void;
}

export function RoleRaterRosterBar(props: RoleRaterRosterBarProps) {
  return (
    <Plate class={styles.raterBar} aria-label="Rater identity and roster">
      <div class={styles.nameFieldWrap}>
        <label for="human-rater-name" class={styles.nameLabel}>
          Rater name
        </label>
        <input
          ref={(el) => props.nameInputRef(el)}
          id="human-rater-name"
          name="raterName"
          type="text"
          autocomplete="name"
          class={cx(styles.nameInput, props.nameAlert && styles.nameInputAlert)}
          value={props.draftRaterName}
          placeholder="Type your name, press Enter…"
          onInput={(e) => props.onDraftNameInput(e.currentTarget.value)}
          onBlur={props.onNameBlur}
          onKeyDown={props.onNameKeyDown}
        />
        <Show when={props.nameAlert}>
          <span class={styles.nameError} role="alert">
            Enter your name first, then press 1–5.
          </span>
        </Show>
      </div>

      <div class={styles.rosterStrip} aria-label="Asked so far">
        <span class={styles.rosterLabel}>Asked so far:</span>
        <For each={props.raters}>
          {(r) => (
            <button
              type="button"
              class={cx(
                styles.raterPill,
                r.raterSlug === props.activeSlug && styles.raterPillActive,
              )}
              onClick={() => props.onSelectExistingRater(r.raterName)}
              title={`Switch to ${r.raterName} (${r.ratingsCount} rated)`}
            >
              <span>{r.raterName}</span>
              <span class={`mono ${styles.pillCount}`}>({r.ratingsCount})</span>
            </button>
          )}
        </For>
        <button
          type="button"
          class={cx(styles.raterPill, styles.newPersonBtn)}
          onClick={props.onNewPerson}
        >
          <UserPlus size={12} strokeWidth={1.9} />
          <span>New person</span>
        </button>
      </div>
    </Plate>
  );
}
