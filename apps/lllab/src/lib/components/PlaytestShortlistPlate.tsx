import { ExternalLink } from '@lucide/solid';
import { createMemo, For, Show } from 'solid-js';
import { cx } from '~/lib/client/cx';
import { aiMetricValue, bggRatingValue } from '~/lib/domain/landscape';
import { buildPlaytestHref } from '~/lib/domain/playtestLink';
import { formatAxisValue } from '~/lib/domain/ruleset';
import type { PlaytestShortlistItem } from '~/lib/domain/shortlist';
import { formatTargetVector } from '~/lib/domain/targetOverrides';
import { Badge, Button, LinkButton, Plate, PlateHeader } from '~/ui';
import styles from './PlaytestShortlistPlate.module.css';

export interface PlaytestShortlistPlateProps {
  readonly items: readonly PlaytestShortlistItem[];
  readonly selectedKey?: string | null;
  readonly title?: string;
  readonly subtitle?: string;
  readonly onSelectKey?: (key: string) => void;
  readonly hrefForKey?: (key: string) => string;
}

export function PlaytestShortlistPlate(props: PlaytestShortlistPlateProps) {
  return (
    <Show when={props.items.length > 0}>
      <Plate aria-label="Playtest shortlist">
        <PlateHeader
          title={props.title ?? 'Playtest Shortlist'}
          controls={
            <Show when={props.subtitle}>
              {(sub) => <span class={styles.subtitle}>{sub()}</span>}
            </Show>
          }
        />

        <div class={styles.grid}>
          <For each={props.items} keyed={(item) => item.key}>
            {(item) => {
              const isSelected = createMemo(
                () => Boolean(props.selectedKey) && props.selectedKey === item().key,
              );
              const targets = createMemo(() => item().record.bayes?.targetOpt?.optimal ?? null);
              const playHref = createMemo(() => buildPlaytestHref(item().record.axes, targets()));
              const bgg = createMemo(() => bggRatingValue(item().record));
              const ai = createMemo(() => aiMetricValue(item().record));
              const headline = createMemo(
                () =>
                  `${formatAxisValue('board', item().record.axes.board)} · ${formatAxisValue('hazard_move', item().record.axes.hazard_move)}`,
              );

              return (
                <article class={cx(styles.item, isSelected() && styles.isSelected)}>
                  <div class={styles.itemHead}>
                    <span class={styles.slotLabel}>{item().slotLabel}</span>
                    <Show when={item().record.jointParetoStd}>
                      <Badge tone="accent">Frontier</Badge>
                    </Show>
                  </div>

                  <h3 class={styles.headline}>{headline()}</h3>

                  <p class={styles.diffLine}>
                    <Show
                      when={item().diffsFromReference.length > 0}
                      fallback={<span>Baseline reference candidate</span>}
                    >
                      {item().diffsFromReference.join(' · ')}
                    </Show>
                    <Show when={targets()}>
                      {(t) => (
                        <>
                          {' '}
                          <span class={styles.targetNote}>· {formatTargetVector(t())} pts</span>
                        </>
                      )}
                    </Show>
                  </p>

                  <div class={styles.metrics}>
                    <div class={styles.metric}>
                      <span class={styles.metricLabel}>AI</span>
                      <span class={`mono ${styles.metricValue}`}>{ai().toFixed(1)}</span>
                    </div>
                    <div class={styles.metric}>
                      <span class={styles.metricLabel}>BGG</span>
                      <span class={`mono ${styles.metricValue}`}>{bgg().toFixed(2)}</span>
                    </div>
                    <div class={styles.metric}>
                      <span class={styles.metricLabel}>Teach</span>
                      <span class={`mono ${styles.metricValue}`}>
                        {item().record.audience.teachMin.toFixed(1)}m
                      </span>
                    </div>
                    <div class={styles.metric}>
                      <span class={styles.metricLabel}>Games</span>
                      <span class={`mono ${styles.metricValue}`}>{item().record.ai.avgN}</span>
                    </div>
                  </div>

                  <div class={styles.actions}>
                    <LinkButton
                      href={playHref()}
                      target="_blank"
                      rel="noopener noreferrer"
                      variant="default"
                      aria-label={`Play ${item().slotLabel} (${headline()}) in Playtest`}
                    >
                      <span>Play in Playtest</span>
                      <ExternalLink size={12} strokeWidth={1.8} aria-hidden="true" />
                    </LinkButton>

                    <Show
                      when={props.onSelectKey}
                      fallback={
                        <Show when={props.hrefForKey}>
                          {(fn) => (
                            <LinkButton href={fn()(item().key)} variant="quiet">
                              Inspect
                            </LinkButton>
                          )}
                        </Show>
                      }
                    >
                      {(onSelect) => (
                        <Button
                          variant="quiet"
                          aria-pressed={isSelected() ? 'true' : 'false'}
                          onClick={() => onSelect()(item().key)}
                        >
                          {isSelected() ? 'Selected' : 'Inspect'}
                        </Button>
                      )}
                    </Show>
                  </div>
                </article>
              );
            }}
          </For>
        </div>
      </Plate>
    </Show>
  );
}
