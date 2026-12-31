<script lang="ts">
  import { Dialog, DialogCloseButton, DialogTitle } from '@lablife/ui/svelte';
  import Check from '@lucide/svelte/icons/check';
  import X from '@lucide/svelte/icons/x';
  import {
    MAX_FEEDBACK_NOTES_CHARS,
    saveReplayWithFeedback,
    validatePlaytestFeedbackDraft,
  } from '../controllers/feedbackHelpers';
  import styles from './PlaytestFeedbackModal.module.css';
  import ui from './ui.module.css';

  type RatingDimension = {
    readonly key: 'fun' | 'tension' | 'clarity';
    readonly label: string;
    readonly lowHint: string;
    readonly highHint: string;
  };

  const DIMENSIONS: readonly RatingDimension[] = [
    { key: 'fun', label: 'Fun', lowHint: 'Flat', highHint: 'Delightful' },
    { key: 'tension', label: 'Tension', lowHint: 'Swingy or dull', highHint: 'Nail-biter' },
    { key: 'clarity', label: 'Clarity', lowHint: 'Confusing', highHint: 'Effortless' },
  ];

  const SCORES = [1, 2, 3, 4, 5] as const;

  interface Props {
    readonly open: boolean;
    readonly seed: string;
    readonly activeRulesSummary: string;
    readonly existingReplayId: string | null;
    readonly getReplayJson: () => string;
    readonly onSavedReplayId: (id: string) => void;
    readonly onClose: () => void;
  }

  let {
    open,
    seed,
    activeRulesSummary,
    existingReplayId,
    getReplayJson,
    onSavedReplayId,
    onClose,
  }: Props = $props();

  let funRating = $state(0);
  let tensionRating = $state(0);
  let clarityRating = $state(0);
  let notes = $state('');
  let submitting = $state(false);
  let errorMsg = $state<string | null>(null);
  let savedStatus = $state<string | null>(null);
  let disposed = false;

  $effect(() => () => {
    disposed = true;
  });

  function closeAndReset(): void {
    funRating = 0;
    tensionRating = 0;
    clarityRating = 0;
    notes = '';
    errorMsg = null;
    savedStatus = null;
    onClose();
  }

  function ratingFor(key: RatingDimension['key']): number {
    switch (key) {
      case 'fun':
        return funRating;
      case 'tension':
        return tensionRating;
      case 'clarity':
        return clarityRating;
    }
    return key satisfies never;
  }

  function setRatingFor(key: RatingDimension['key'], value: number): void {
    savedStatus = null;
    errorMsg = null;
    switch (key) {
      case 'fun':
        funRating = value;
        break;
      case 'tension':
        tensionRating = value;
        break;
      case 'clarity':
        clarityRating = value;
        break;
    }
  }

  async function handleSubmit(e: SubmitEvent): Promise<void> {
    e.preventDefault();
    if (submitting) return;
    const draft = {
      funRating,
      tensionRating,
      clarityRating,
      notes,
    };
    const invalid = validatePlaytestFeedbackDraft(draft);
    if (invalid !== null) {
      errorMsg = invalid;
      return;
    }

    const submittedSeed = seed;
    submitting = true;
    errorMsg = null;
    let outcome: Awaited<ReturnType<typeof saveReplayWithFeedback>>;
    try {
      outcome = await saveReplayWithFeedback({
        seed: submittedSeed,
        existingReplayId,
        getReplayJson,
        draft,
        rulesetSummary: activeRulesSummary,
        urlSearch: typeof window !== 'undefined' ? window.location.search : '',
      });
    } finally {
      if (!disposed) {
        submitting = false;
      }
    }

    if (disposed || seed !== submittedSeed) {
      return;
    }

    if (!outcome.ok) {
      errorMsg = outcome.error;
      return;
    }
    if (outcome.replayId !== null) {
      onSavedReplayId(outcome.replayId);
    }
    if (outcome.mode === 'server') {
      savedStatus = `Saved feedback with replay ${outcome.replayId}.`;
    } else {
      savedStatus = `Downloaded enriched replay JSON for ${submittedSeed}.`;
    }
  }
</script>

<Dialog
  {open}
  onOpenChange={(next) => {
    if (!next) closeAndReset();
  }}
  ariaLabel="Rate this playtest match"
  contentClass={styles.sheet}
>
  <header class={styles.header}>
    <div>
      <DialogTitle>Rate This Match</DialogTitle>
      <p class={styles.subtitle}>{activeRulesSummary} · <span class={styles.mono}>{seed}</span></p>
    </div>
    <DialogCloseButton class={styles.closeBtn} aria-label="Close feedback">
      <X size={16} />
    </DialogCloseButton>
  </header>

  <form class={styles.form} onsubmit={(e) => void handleSubmit(e)}>
    <div class={styles.body}>
      {#each DIMENSIONS as dim (dim.key)}
        <fieldset class={styles.ratingGroup}>
          <legend class={styles.ratingLegend}>
            <span>{dim.label}</span>
            <span class={styles.ratingScaleHint}>{dim.lowHint} — {dim.highHint}</span>
          </legend>
          <div class={styles.ratingRow}>
            {#each SCORES as score (score)}
              <button
                type="button"
                class={[
                  styles.ratingPill,
                  { [styles.isSelected ?? '']: ratingFor(dim.key) === score },
                ]}
                aria-label={`${dim.label} ${String(score)} out of 5`}
                aria-pressed={ratingFor(dim.key) === score ? 'true' : 'false'}
                onclick={() => setRatingFor(dim.key, score)}
              >
                {score}
              </button>
            {/each}
          </div>
        </fieldset>
      {/each}

      <label class={styles.notesField} for="playtest-feedback-notes">
        <div class={styles.notesLabelRow}>
          <span>Quick notes (optional)</span>
          <span class={styles.charCount}>{notes.length}/{MAX_FEEDBACK_NOTES_CHARS}</span>
        </div>
        <textarea
          id="playtest-feedback-notes"
          rows="3"
          maxlength={MAX_FEEDBACK_NOTES_CHARS}
          placeholder="What felt exciting, confusing, or unbalanced about these rules?"
          value={notes}
          oninput={(e) => {
            savedStatus = null;
            notes = e.currentTarget.value;
          }}
        ></textarea>
      </label>

      <div role="status" aria-live="polite" class={styles.statusSlot}>
        {#if savedStatus}
          <p class={styles.savedBanner}>
            <Check size={14} />
            <span>{savedStatus}</span>
          </p>
        {/if}
      </div>

      {#if errorMsg}
        <p role="alert" class={styles.errorBanner}>{errorMsg}</p>
      {/if}
    </div>

    <footer class={styles.footer}>
      <button type="button" class={ui.btnSecondary} onclick={closeAndReset}>
        {savedStatus ? 'Done' : 'Cancel'}
      </button>
      <button type="submit" class={ui.btnPrimary} disabled={submitting}>
        {submitting ? 'Saving…' : 'Save Feedback'}
      </button>
    </footer>
  </form>
</Dialog>
