import { ExternalLink } from '@lucide/solid';
import { createMemo, For, Show } from 'solid-js';
import type { JSX } from '@solidjs/web';
import { resolveSoloPlaytestTarget } from '~/lib/domain/playtestLink';
import type { SoloRulesModeSpec } from '~/lib/domain/solo';
import { formatSoloVariationSpec } from '~/lib/domain/soloFormat';
import {
  Badge,
  Cluster,
  DefinitionGrid,
  DefinitionItem,
  LinkButton,
  Plate,
  PlateBody,
  PlateHeader,
} from '~/ui';
import styles from './SoloRulesModeCard.module.css';

export interface SoloRulesModeCardProps {
  readonly number?: string;
  readonly mode: SoloRulesModeSpec;
  readonly headerAction?: JSX.Element;
}

/**
 * Displays documented `v7` rules from `solo-rules-report.json`. Its Play link is intentionally
 * pinned to the matching `v7` preset so viewing `bayes` never contradicts the printed rules.
 */
export function SoloRulesModeCard(props: SoloRulesModeCardProps) {
  const playTarget = createMemo(() => resolveSoloPlaytestTarget(props.mode.archetype));

  return (
    <Plate aria-label={`${props.mode.name} rules`}>
      <PlateHeader
        number={props.number}
        title={`${props.mode.name} · Rules`}
        controls={
          <Cluster gap="xs">
            <Show when={props.mode.currentChampionLabel}>
              {(champ) => (
                <Badge tone="accent" title={champ()}>
                  {formatSoloVariationSpec(champ()).headline}
                </Badge>
              )}
            </Show>
            <Show when={playTarget()}>
              {(target) => (
                <LinkButton
                  href={target().href}
                  target="_blank"
                  rel="noopener noreferrer"
                  title="Open the v7 preset matching these documented rules in Playtest"
                  aria-label={`Play ${props.mode.name} (v7) in Playtest`}
                >
                  <span>Play v7 Solo</span>
                  <ExternalLink size={12} strokeWidth={1.8} aria-hidden="true" />
                </LinkButton>
              )}
            </Show>
            <Show when={props.headerAction}>{props.headerAction}</Show>
          </Cluster>
        }
      />

      <PlateBody>
        <Show when={props.mode.tagline}>
          {(tagline) => <p class={styles.tagline}>{tagline()}</p>}
        </Show>

        <div class={styles.rulesGrid}>
          <Show when={props.mode.setup.length > 0}>
            <div class={styles.ruleSection}>
              <span class="eyebrow">Setup</span>
              <ul class={styles.ruleList}>
                <For each={props.mode.setup} keyed={(line) => line}>
                  {(line) => <li>{line()}</li>}
                </For>
              </ul>
            </div>
          </Show>

          <Show when={props.mode.turnStructure.length > 0}>
            <div class={styles.ruleSection}>
              <span class="eyebrow">Turn Structure</span>
              <ol class={styles.ruleList}>
                <For each={props.mode.turnStructure} keyed={(line) => line}>
                  {(line) => <li>{line().replace(/^\d+\.\s*/, '')}</li>}
                </For>
              </ol>
            </div>
          </Show>

          <Show when={props.mode.specialRules.length > 0}>
            <div class={styles.ruleSection}>
              <span class="eyebrow">Mode Rules</span>
              <ul class={styles.ruleList}>
                <For each={props.mode.specialRules} keyed={(line) => line}>
                  {(line) => <li>{line()}</li>}
                </For>
              </ul>
            </div>
          </Show>

          <div class={styles.ruleSection}>
            <span class="eyebrow">Win / Loss &amp; Difficulty</span>
            <DefinitionGrid columns={2}>
              <DefinitionItem label="Win">{props.mode.winLoss.win}</DefinitionItem>
              <DefinitionItem label="Loss">{props.mode.winLoss.loss}</DefinitionItem>
            </DefinitionGrid>
            <Show when={props.mode.winLoss.difficultyLadder.length > 0}>
              <ul class={styles.ruleList}>
                <For each={props.mode.winLoss.difficultyLadder} keyed={(rung) => rung}>
                  {(rung) => <li>{rung()}</li>}
                </For>
              </ul>
            </Show>
          </div>
        </div>
      </PlateBody>
    </Plate>
  );
}
