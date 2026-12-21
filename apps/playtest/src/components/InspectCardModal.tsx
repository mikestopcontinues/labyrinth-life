import type { CardDef, RulesetConfig } from '@labyrinth-life/engine';
import { CardSvg, PowerPill } from '@labyrinth-life/ui';
import { Show } from 'solid-js';
import { getActivePowerCopy, getPowerPillLabel } from '../rulesetCardCopy';
import styles from './InspectCardModal.module.css';
import ui from './ui.module.css';

export type InspectCardModalProps = {
  readonly card: CardDef;
  readonly ruleset: RulesetConfig;
  readonly subtitle?: string;
  readonly titleOverrides: Readonly<Record<string, string>>;
  readonly blurbOverrides: Readonly<Record<string, string>>;
  readonly onClose: () => void;
};

export function InspectCardModal(props: InspectCardModalProps) {
  const power0Copy = () => getActivePowerCopy(props.card.powers[0], props.ruleset);
  const power1Copy = () => getActivePowerCopy(props.card.powers[1], props.ruleset);

  return (
    <div
      class={ui.modalBackdrop}
      role="dialog"
      aria-modal="true"
      aria-label={`Inspect ${props.card.roleName.replace(/\s+/g, ' ').trim()}`}
      onClick={(e) => {
        if (e.target === e.currentTarget) props.onClose();
      }}
    >
      <div class={styles.inspectCardModal}>
        <Show when={props.subtitle}>
          {(sub) => <div class={styles.inspectSubtitle}>{sub()}</div>}
        </Show>

        <CardSvg
          roleText={props.card.roleName}
          powers={props.card.powers}
          corridors={props.card.tiles}
          roleSpin={props.card.roleSpin}
          clipId={`inspect-${props.card.id}`}
          titleOverrides={props.titleOverrides}
          blurbOverrides={props.blurbOverrides}
          class={styles.inspectSvg}
        />

        <div class={styles.inspectPowerList}>
          <div class={styles.inspectPowerRow}>
            <PowerPill
              power={props.card.powers[0]}
              label={getPowerPillLabel(props.card.powers[0], props.ruleset)}
            />
            <span>{power0Copy().description}</span>
          </div>
          <div class={styles.inspectPowerRow}>
            <PowerPill
              power={props.card.powers[1]}
              label={getPowerPillLabel(props.card.powers[1], props.ruleset)}
            />
            <span>{power1Copy().description}</span>
          </div>
        </div>

        <button type="button" class={ui.btnSecondary} onClick={props.onClose}>
          Close
        </button>
      </div>
    </div>
  );
}
