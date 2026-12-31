import type { RulesetSpec } from '@lablife/contract';
import type { PlayerState } from '@lablife/engine';
import {
  CardSvg,
  Dialog,
  DialogCloseButton,
  OUTER_HEX_PATH,
  PowerPill,
  SeatDot,
} from '@lablife/ui';
import { X } from '@lucide/solid';
import { For, Show } from 'solid-js';
import type { TableCardView } from '../controllers/tableSessionAdapter';
import { getActivePowerCopy, getCardRolePrintText, getPowerPillLabel } from '../rulesetCardCopy';
import styles from './GoalCardOverlay.module.css';

export type GoalCardOverlayProps = {
  readonly player: PlayerState;
  readonly card: TableCardView;
  readonly knownHandCards?: readonly TableCardView[];
  readonly targetPoints: number;
  readonly ruleset: RulesetSpec;
  readonly titleOverrides: Readonly<Record<string, string>>;
  readonly blurbOverrides: Readonly<Record<string, string>>;
  readonly onClose: () => void;
};

export function GoalCardOverlay(props: GoalCardOverlayProps) {
  const power0Copy = () => getActivePowerCopy(props.card.powers[0], props.ruleset);
  const power1Copy = () => getActivePowerCopy(props.card.powers[1], props.ruleset);
  const roleLabel = () => props.card.roleName.replace(/\s+/g, ' ').trim();

  return (
    <Dialog
      open={true}
      onOpenChange={(open) => {
        if (!open) props.onClose();
      }}
      ariaLabel={`${props.player.name}'s Goal card: ${roleLabel()}`}
      overlayClass={styles.overlay}
      positionerClass={styles.positioner}
      contentClass={styles.stage}
    >
      <div class={styles.headerPill}>
        <SeatDot color={props.player.color} />
        <strong>{props.player.name}</strong>
        <span class={styles.headerScore}>
          {props.player.score}/{props.targetPoints}
        </span>
        <span class={styles.headerTag}>Goal</span>
        <DialogCloseButton class={styles.closeBtn} aria-label="Close goal card">
          <X size={16} />
        </DialogCloseButton>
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
        <Show when={(props.knownHandCards?.length ?? 0) > 0}>
          <div class={styles.knownHandNote} data-known-hand-count={props.knownHandCards?.length}>
            <strong>Known hand (peeked):</strong>{' '}
            <For each={props.knownHandCards}>
              {(kc, idx) => (
                <span>
                  {idx() > 0 ? ', ' : ''}
                  {kc.roleName.replace(/\s+/g, ' ').trim()} ({kc.powers[0]}/{kc.powers[1]})
                </span>
              )}
            </For>
          </div>
        </Show>
      </div>
    </Dialog>
  );
}
