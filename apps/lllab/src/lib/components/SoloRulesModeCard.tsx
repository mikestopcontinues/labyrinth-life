import { For, Show } from 'solid-js';
import type { JSX } from '@solidjs/web';
import { formatSoloVariantLabel, type SoloRulesModeSpec } from '~/lib/domain/solo';
import {
  Badge,
  Cluster,
  DataTable,
  DefinitionGrid,
  DefinitionItem,
  Disclosure,
  Plate,
  PlateBody,
  PlateHeader,
  TableScroll,
} from '~/ui';
import styles from './SoloRulesModeCard.module.css';

export interface SoloRulesModeCardProps {
  readonly number?: string;
  readonly mode: SoloRulesModeSpec;
  readonly headerAction?: JSX.Element;
}

function statusTone(status: string): 'accent' | 'caution' | undefined {
  const lower = status.toLowerCase();
  if (lower === 'champion' || lower === 'winner' || lower === 'active') return 'accent';
  if (lower === 'control' || lower === 'retired') return 'caution';
  return undefined;
}

export function SoloRulesModeCard(props: SoloRulesModeCardProps) {
  return (
    <Plate aria-label={`${props.mode.name} rules and variations`}>
      <PlateHeader
        number={props.number}
        title={`${props.mode.name} · Rules & Variations`}
        controls={
          <Cluster gap="xs">
            <Show when={props.mode.currentChampionLabel}>
              {(champ) => <Badge tone="accent">{formatSoloVariantLabel(champ())}</Badge>}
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

        <Show
          when={
            props.mode.evaluatedVariations.length > 0 ||
            props.mode.upcomingWave3Variations.length > 0
          }
        >
          <Disclosure
            title="Evaluated & upcoming variations"
            summary={`${props.mode.evaluatedVariations.length} tested · ${props.mode.upcomingWave3Variations.length} queued`}
          >
            <Show when={props.mode.evaluatedVariations.length > 0}>
              <div class={styles.varBlock}>
                <span class="eyebrow">Evaluated Variations</span>
                <TableScroll>
                  <DataTable>
                    <thead>
                      <tr>
                        <th>Variant</th>
                        <th>Wave</th>
                        <th>Status</th>
                        <th>Change</th>
                        <th>Finding</th>
                      </tr>
                    </thead>
                    <tbody>
                      <For
                        each={props.mode.evaluatedVariations}
                        keyed={(v) => `${v.wave}:${v.label}`}
                      >
                        {(item) => (
                          <tr>
                            <td class="mono">{formatSoloVariantLabel(item().label)}</td>
                            <td class="mono">{item().wave || '—'}</td>
                            <td>
                              <Badge tone={statusTone(item().status)}>{item().status}</Badge>
                            </td>
                            <td>{item().change}</td>
                            <td>{item().finding}</td>
                          </tr>
                        )}
                      </For>
                    </tbody>
                  </DataTable>
                </TableScroll>
              </div>
            </Show>

            <Show when={props.mode.upcomingWave3Variations.length > 0}>
              <div class={styles.varBlock}>
                <span class="eyebrow">Upcoming Variations</span>
                <TableScroll>
                  <DataTable>
                    <thead>
                      <tr>
                        <th>Variation</th>
                        <th>Hypothesis</th>
                        <th>Target</th>
                      </tr>
                    </thead>
                    <tbody>
                      <For each={props.mode.upcomingWave3Variations} keyed={(u) => u.name}>
                        {(item) => (
                          <tr>
                            <td class="mono">
                              <strong>{item().name}</strong>
                            </td>
                            <td>{item().hypothesis}</td>
                            <td>{item().targetMetric || '—'}</td>
                          </tr>
                        )}
                      </For>
                    </tbody>
                  </DataTable>
                </TableScroll>
              </div>
            </Show>
          </Disclosure>
        </Show>
      </PlateBody>
    </Plate>
  );
}
