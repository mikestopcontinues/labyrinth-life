import type { RulesetConfig } from '@lablife/engine';
import { Dialog, DialogCloseButton, DialogTitle } from '@lablife/ui';
import { X } from '@lucide/solid';
import styles from './HowToPlayModal.module.css';
import ui from './ui.module.css';

type HowToPlayModalProps = {
  readonly ruleset: RulesetConfig;
  readonly targetPoints?: number;
  readonly onClose: () => void;
};

function HowToPlayModal(props: HowToPlayModalProps) {
  const turnText = () => {
    const mode = props.ruleset.turnOrderMode ?? 'move-then-play';
    switch (mode) {
      case 'choice-per-turn':
        return 'Each turn, choose whether to Move first or Play a Card first — just tap your explorer to move or lift a hand card to place.';
      case 'play-then-move':
        return 'Each turn, place a card and use one of its powers first, then move your explorer.';
      case 'move-then-play':
        return 'Each turn, move your explorer first, then place a card and trigger one of its powers.';
    }
    return mode satisfies never;
  };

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
          <p>{props.ruleset.name}</p>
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
            <p>{turnText()}</p>
          </div>
        </section>

        <section class={styles.step}>
          <span class={styles.stepNum}>3</span>
          <div>
            <h3>Movement, scoring &amp; hazards</h3>
            <p>
              Walk <strong>5 steps</strong> along continuous gray corridors. Entering a card sharing
              either of your Goal powers scores <strong>+{props.ruleset.matchPoints}</strong>
              {props.ruleset.mismatchPoints !== 0
                ? ` (non-match ${props.ruleset.mismatchPoints})`
                : ''}
              . Hitting a dead-end wall costs <strong>{props.ruleset.deadEndPenalty}</strong> and
              reorients you; stepping into the Void costs{' '}
              <strong>{props.ruleset.voidPoints ?? 0}</strong> and lets you{' '}
              {props.ruleset.voidBehavior === 'optional-swap'
                ? 'optionally swap your Goal'
                : props.ruleset.voidBehavior === 'keep-goal'
                  ? 'reorient while keeping your Goal'
                  : 'draw a new Goal'}
              .
            </p>
          </div>
        </section>

        <section class={styles.step}>
          <span class={styles.stepNum}>4</span>
          <div>
            <h3>Powers &amp; winning</h3>
            <p>
              Every placed hex grants a choice of its two corner powers — reshaping the maze,
              shielding a 7-card Sanctuary perimeter, pushing rivals, or sifting your hand. Click
              any card on the board or in hand to inspect its active rules up close. First to{' '}
              <strong>{props.targetPoints ?? 20} points</strong> wins!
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
