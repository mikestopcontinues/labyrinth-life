<script lang="ts">
  import UserPlus from '@lucide/svelte/icons/user-plus';
  import type { RaterProfileSummary } from '~/lib/domain/humanRoleRater';
  import { Plate } from '~/ui/svelte';
  import styles from '../RoleRatePage.module.css';

  interface Props {
    readonly draftRaterName: string;
    readonly nameAlert: boolean;
    readonly raters: readonly RaterProfileSummary[];
    readonly activeSlug: string;
    readonly nameInputRef: (el: HTMLInputElement | undefined) => void;
    readonly onDraftNameInput: (value: string) => void;
    readonly onNameBlur: () => void;
    readonly onNameKeyDown: (e: KeyboardEvent) => void;
    readonly onSelectExistingRater: (name: string) => void;
    readonly onNewPerson: () => void;
  }

  let {
    draftRaterName,
    nameAlert,
    raters,
    activeSlug,
    nameInputRef,
    onDraftNameInput,
    onNameBlur,
    onNameKeyDown,
    onSelectExistingRater,
    onNewPerson,
  }: Props = $props();

  function attachNameInput(el: HTMLInputElement): () => void {
    nameInputRef(el);
    return () => nameInputRef(undefined);
  }
</script>

<Plate class={styles.raterBar} aria-label="Rater identity and roster">
  <div class={styles.nameFieldWrap}>
    <label for="human-rater-name" class={styles.nameLabel}>Rater name</label>
    <input
      {@attach attachNameInput}
      id="human-rater-name"
      name="raterName"
      type="text"
      autocomplete="name"
      class={[styles.nameInput, nameAlert && styles.nameInputAlert]}
      value={draftRaterName}
      placeholder="Type your name, press Enter…"
      oninput={(e) => onDraftNameInput(e.currentTarget.value)}
      onblur={onNameBlur}
      onkeydown={onNameKeyDown}
    />
    {#if nameAlert}
      <span class={styles.nameError} role="alert">Enter your name first, then press 1–5.</span>
    {/if}
  </div>

  <div class={styles.rosterStrip} aria-label="Asked so far">
    <span class={styles.rosterLabel}>Asked so far:</span>
    {#each raters as r (r.raterSlug)}
      <button
        type="button"
        class={[styles.raterPill, r.raterSlug === activeSlug && styles.raterPillActive]}
        onclick={() => onSelectExistingRater(r.raterName)}
        title={`Switch to ${r.raterName} (${r.ratingsCount} rated)`}
      >
        <span>{r.raterName}</span>
        <span class={['mono', styles.pillCount]}>({r.ratingsCount})</span>
      </button>
    {/each}
    <button type="button" class={[styles.raterPill, styles.newPersonBtn]} onclick={onNewPerson}>
      <UserPlus size={12} strokeWidth={1.9} aria-hidden="true" />
      <span>New person</span>
    </button>
  </div>
</Plate>
