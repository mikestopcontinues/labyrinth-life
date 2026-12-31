import {
  DEAD_END_PENALTY,
  MATCH_POINTS,
  STEPS_PER_MOVE,
  VOID_PENALTY,
  type RulesetSpec,
} from '@lablife/contract';
import { Dialog, DialogCloseButton, DialogTitle } from '@lablife/ui';
import { X } from '@lucide/solid';
import styles from './HowToPlayModal.module.css';
import ui from './ui.module.css';

type HowToPlayModalProps = {
  readonly ruleset: RulesetSpec;
  readonly targetPoints?: number;
  readonly onClose: () => void;
};

const goalSwapText = (mode: RulesetSpec['goalSwap']): string => {
  switch (mode) {
    case 'blind-top':
      return 'swap blindly for the top card of the deck';
    case 'draw2-pick1':
      return 'draw 2 cards, keep 1 as your new Goal, and discard the other';
    case 'draw1-pick-hand':
      return 'draw 1 card into hand and promote any hand card as your new Goal';
    default: {
      const exhaustive: never = mode;
      return exhaustive;
    }
  }
};

function HowToPlayModal(props: HowToPlayModalProps) {
  return (
    <Dialog
      open={true}
      onOpenChange={(open) => {
        if (!open) props.onClose();
      }}
      ariaLabel="How to play Labyrinth Life"
      contentClass={styles.sheet}
    >
      <header class={styles.header}>
        <div>
          <DialogTitle as="h2">How to Play</DialogTitle>
          <p>{props.ruleset.board === 'pm18' ? 'Playmat 18 Loops' : 'Open Table'} · v13 Rules</p>
        </div>
        <DialogCloseButton class={styles.closeBtn} aria-label="Close">
          <X size={16} />
        </DialogCloseButton>
      </header>

      <div class={styles.body}>
        <section class={styles.step}>
          <span class={styles.stepNum}>1</span>
          <div>
            <h3>Setup on the table</h3>
            <p>
              Pick one card from your opening hand as your face-up <strong>Goal</strong> (its two
              powers are what score you points), place one starting hex on the table, then set your
              explorer arrow onto any stepping-stone path tile.
            </p>
          </div>
        </section>

        <section class={styles.step}>
          <span class={styles.stepNum}>2</span>
          <div>
            <h3>Your turn</h3>
            <p>
              Each turn, choose whether to Move first or Play a Card first — just tap your explorer
              to move or lift a hand card to place.
            </p>
          </div>
        </section>

        <section class={styles.step}>
          <span class={styles.stepNum}>3</span>
          <div>
            <h3>Movement, scoring &amp; hazards</h3>
            <p>
              Walk <strong>{STEPS_PER_MOVE} steps</strong> along continuous gray corridors. Entering
              a card sharing either of your Goal powers scores <strong>+{MATCH_POINTS}</strong>.
              Hitting a dead-end wall costs <strong>{DEAD_END_PENALTY}</strong>; stepping into the
              Void costs <strong>{VOID_PENALTY}</strong> and lets you optionally{' '}
              {goalSwapText(props.ruleset.goalSwap)}.
            </p>
          </div>
        </section>

        <section class={styles.step}>
          <span class={styles.stepNum}>4</span>
          <div>
            <h3>Powers &amp; winning</h3>
            <p>
              Every placed hex grants an optional choice of its two corner powers — reshaping the
              maze, casting Sanctuary shields (ring or single-card crest), peeking/swapping hands,
              or sifting cards. Empty decks reshuffle cleanly from discard. First to{' '}
              <strong>{props.targetPoints ?? 24} points</strong> wins!
            </p>
          </div>
        </section>
      </div>

      <footer class={styles.footer}>
        <span class={styles.shortcutHint}>
          Shortcuts: <code>Space</code> step · <code>Q</code>/<code>E</code> rotate ·{' '}
          <code>Enter</code> confirm · <code>H</code> history · <code>Esc</code> cancel
        </span>
        <button type="button" class={ui.btnPrimary} onClick={props.onClose}>
          Got it
        </button>
      </footer>
    </Dialog>
  );
}

export default HowToPlayModal;
