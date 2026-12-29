import { Dialog, DialogCloseButton, DialogTitle } from '@lablife/ui';
import { Check, X } from '@lucide/solid';
import { createSignal, For, onCleanup, Show } from 'solid-js';
import {
  MAX_FEEDBACK_NOTES_CHARS,
  saveReplayWithFeedback,
  validatePlaytestFeedbackDraft,
} from '../controllers/feedbackHelpers';
import styles from './PlaytestFeedbackModal.module.css';
import ui from './ui.module.css';

export type PlaytestFeedbackModalProps = {
  readonly open: boolean;
  readonly seed: string;
  readonly activeRulesSummary: string;
  readonly existingReplayId: string | null;
  readonly getReplayJson: () => string;
  readonly onSavedReplayId: (id: string) => void;
  readonly onClose: () => void;
};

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

export function PlaytestFeedbackModal(props: PlaytestFeedbackModalProps) {
  const [funRating, setFunRating] = createSignal(0);
  const [tensionRating, setTensionRating] = createSignal(0);
  const [clarityRating, setClarityRating] = createSignal(0);
  const [notes, setNotes] = createSignal('');
  const [submitting, setSubmitting] = createSignal(false);
  const [errorMsg, setErrorMsg] = createSignal<string | null>(null);
  const [savedStatus, setSavedStatus] = createSignal<string | null>(null);
  let disposed = false;

  onCleanup(() => {
    disposed = true;
  });

  const ratingFor = (key: RatingDimension['key']): number => {
    switch (key) {
      case 'fun':
        return funRating();
      case 'tension':
        return tensionRating();
      case 'clarity':
        return clarityRating();
      default: {
        const exhaustive: never = key;
        return exhaustive;
      }
    }
  };

  const setRatingFor = (key: RatingDimension['key'], value: number) => {
    setSavedStatus(null);
    setErrorMsg(null);
    switch (key) {
      case 'fun':
        setFunRating(value);
        break;
      case 'tension':
        setTensionRating(value);
        break;
      case 'clarity':
        setClarityRating(value);
        break;
    }
  };

  const handleSubmit = async (e: Event) => {
    e.preventDefault();
    if (submitting()) return;
    const draft = {
      funRating: funRating(),
      tensionRating: tensionRating(),
      clarityRating: clarityRating(),
      notes: notes(),
    };
    const invalid = validatePlaytestFeedbackDraft(draft);
    if (invalid !== null) {
      setErrorMsg(invalid);
      return;
    }

    const submittedSeed = props.seed;
    setSubmitting(true);
    setErrorMsg(null);
    let outcome: Awaited<ReturnType<typeof saveReplayWithFeedback>>;
    try {
      outcome = await saveReplayWithFeedback({
        seed: submittedSeed,
        existingReplayId: props.existingReplayId,
        getReplayJson: props.getReplayJson,
        draft,
        rulesetSummary: props.activeRulesSummary,
        urlSearch: typeof window !== 'undefined' ? window.location.search : '',
      });
    } finally {
      if (!disposed) {
        setSubmitting(false);
      }
    }

    if (disposed || props.seed !== submittedSeed) {
      return;
    }

    if (!outcome.ok) {
      setErrorMsg(outcome.error);
      return;
    }
    if (outcome.replayId !== null) {
      props.onSavedReplayId(outcome.replayId);
    }
    if (outcome.mode === 'server') {
      setSavedStatus(`Saved feedback with replay ${outcome.replayId}.`);
    } else {
      setSavedStatus(`Downloaded enriched replay JSON for ${submittedSeed}.`);
    }
  };

  return (
    <Dialog
      open={props.open}
      onOpenChange={(open) => {
        if (!open) props.onClose();
      }}
      ariaLabel="Rate this playtest match"
      contentClass={styles.sheet}
    >
      <header class={styles.header}>
        <div>
          <DialogTitle as="h2">Rate This Match</DialogTitle>
          <p class={styles.subtitle}>
            {props.activeRulesSummary} · <span class={styles.mono}>{props.seed}</span>
          </p>
        </div>
        <DialogCloseButton class={styles.closeBtn} aria-label="Close feedback">
          <X size={16} />
        </DialogCloseButton>
      </header>

      <form class={styles.form} onSubmit={(e) => void handleSubmit(e)}>
        <div class={styles.body}>
          <For each={DIMENSIONS}>
            {(dim) => (
              <fieldset class={styles.ratingGroup}>
                <legend class={styles.ratingLegend}>
                  <span>{dim.label}</span>
                  <span class={styles.ratingScaleHint}>
                    {dim.lowHint} — {dim.highHint}
                  </span>
                </legend>
                <div class={styles.ratingRow}>
                  <For each={[1, 2, 3, 4, 5]}>
                    {(score) => {
                      const active = () => ratingFor(dim.key) === score;
                      return (
                        <button
                          type="button"
                          class={`${styles.ratingPill}${active() ? ` ${styles.isSelected}` : ''}`}
                          aria-label={`${dim.label} ${String(score)} out of 5`}
                          aria-pressed={active() ? 'true' : 'false'}
                          onClick={() => setRatingFor(dim.key, score)}
                        >
                          {score}
                        </button>
                      );
                    }}
                  </For>
                </div>
              </fieldset>
            )}
          </For>

          <label class={styles.notesField} for="playtest-feedback-notes">
            <div class={styles.notesLabelRow}>
              <span>Quick notes (optional)</span>
              <span class={styles.charCount}>
                {notes().length}/{MAX_FEEDBACK_NOTES_CHARS}
              </span>
            </div>
            <textarea
              id="playtest-feedback-notes"
              rows={3}
              maxlength={MAX_FEEDBACK_NOTES_CHARS}
              placeholder="What felt exciting, confusing, or unbalanced about these rules?"
              value={notes()}
              onInput={(e) => {
                setSavedStatus(null);
                setNotes(e.currentTarget.value);
              }}
            />
          </label>

          <div role="status" aria-live="polite" class={styles.statusSlot}>
            <Show when={savedStatus()}>
              {(msg) => (
                <p class={styles.savedBanner}>
                  <Check size={14} />
                  <span>{msg()}</span>
                </p>
              )}
            </Show>
          </div>

          <Show when={errorMsg()}>
            {(err) => (
              <p role="alert" class={styles.errorBanner}>
                {err()}
              </p>
            )}
          </Show>
        </div>

        <footer class={styles.footer}>
          <button type="button" class={ui.btnSecondary} onClick={props.onClose}>
            {savedStatus() ? 'Done' : 'Cancel'}
          </button>
          <button type="submit" class={ui.btnPrimary} disabled={submitting()}>
            {submitting() ? 'Saving…' : 'Save Feedback'}
          </button>
        </footer>
      </form>
    </Dialog>
  );
}
