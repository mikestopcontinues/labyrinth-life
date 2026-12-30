import type { PlayerState, RulesetConfig } from '@lablife/engine';
import { CardSvg, OUTER_HEX_PATH, PowerPill, SeatDot } from '@lablife/ui';
import { X } from '@lucide/solid';
import type { TableCardView } from '../controllers/tableSessionAdapter';
import { getActivePowerCopy, getCardRolePrintText, getPowerPillLabel } from '../rulesetCardCopy';
import styles from './GoalCardOverlay.module.css';

export type GoalCardOverlayProps = {
  readonly player: PlayerState;
  readonly card: TableCardView;
  readonly targetPoints: number;
  readonly ruleset: RulesetConfig;
  readonly titleOverrides: Readonly<Record<string, string>>;
  readonly blurbOverrides: Readonly<Record<string, string>>;
  readonly onClose: () => void;
};

export function GoalCardOverlay(props: GoalCardOverlayProps) {
  const power0Copy = () => getActivePowerCopy(props.card.powers[0], props.ruleset);
  const power1Copy = () => getActivePowerCopy(props.card.powers[1], props.ruleset);
  const roleLabel = () => props.card.roleName.replace(/\s+/g, ' ').trim();

  return (
    <div
      class={styles.backdrop}
      role="dialog"
      aria-modal="true"
      aria-label={`${props.player.name}'s Goal card: ${roleLabel()}`}
      onClick={(e) => {
        if (e.target === e.currentTarget) props.onClose();
      }}
    >
      <div class={styles.stage}>
        <div class={styles.headerPill}>
          <SeatDot color={props.player.color} />
          <strong>{props.player.name}</strong>
          <span class={styles.headerScore}>
            {props.player.score}/{props.targetPoints}
          </span>
          <span class={styles.headerTag}>Goal</span>
          <button
            type="button"
            class={styles.closeBtn}
            aria-label="Close goal card"
            onClick={props.onClose}
          >
            <X size={16} />
          </button>
        </div>

        <div class={styles.hexWrap}>
          <CardSvg
            roleText={getCardRolePrintText(props.card)}
            powers={props.card.powers}
            corridors={props.card.tiles}
            roleSpin={props.card.roleSpin}
            clipId={`goal-overlay-${props.player.id}-${props.card.id}`}
            titleOverrides={props.titleOverrides}
            blurbOverrides={props.blurbOverrides}
            class={styles.hexSvg}
          />
          <svg class={styles.hexOverlay} viewBox="-106 -94 212 188" aria-hidden="true">
            <path d={OUTER_HEX_PATH} class={styles.hexHalo} />
            <path d={OUTER_HEX_PATH} class={styles.hexStroke} />
          </svg>
        </div>

        <div class={styles.powerSummary}>
          <div class={styles.powerRow}>
            <PowerPill
              power={props.card.powers[0]}
              size="sm"
              label={getPowerPillLabel(props.card.powers[0], props.ruleset)}
            />
            <span>{power0Copy().blurb}</span>
          </div>
          <div class={styles.powerRow}>
            <PowerPill
              power={props.card.powers[1]}
              size="sm"
              label={getPowerPillLabel(props.card.powers[1], props.ruleset)}
            />
            <span>{power1Copy().blurb}</span>
          </div>
        </div>
      </div>
    </div>
  );
}
