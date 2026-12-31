import { ArrowRight } from '@lucide/solid';
import { CANONICAL_POWER_META, CardSvg, EIGHT_SHOWCASE_PAIRS } from '@lablife/ui';
import { For, Show } from 'solid-js';
import type { OverviewPayload } from '~/lib/domain/apiSchemas';
import { resolveDeckCorridors } from '~/lib/domain/deckTiles';
import type { OverviewRoleTierCounts } from '~/lib/domain/iconPresets';
import { formatAxisValue, formatCompactAxisValue } from '~/lib/domain/ruleset';
import type { computeSweepStats, resolveTargetRange } from '~/lib/domain/sweep';
import { paths } from '~/router';
import {
  Badge,
  Cluster,
  DefinitionGrid,
  DefinitionItem,
  Disclosure,
  Grid,
  LinkButton,
  MetricGrid,
  MetricTile,
  Plate,
  PlateBody,
  PlateFooter,
  PlateHeader,
  Stack,
} from '~/ui';
import styles from '../OverviewPage.module.css';

const PREVIEW_CARDS = EIGHT_SHOWCASE_PAIRS.slice(0, 4);

function pluralize(count: number, singular: string, plural = `${singular}s`): string {
  return `${count} ${count === 1 ? singular : plural}`;
}

export interface OverviewSecondaryPlatesProps {
  readonly data: OverviewPayload;
  readonly sweepStats: ReturnType<typeof computeSweepStats>;
  readonly targetRange: ReturnType<typeof resolveTargetRange>;
  readonly roleStats: {
    readonly totalCards: number;
    readonly meanScore: number | null;
    readonly workingBaselineObjective: number | null;
    readonly tierCounts: OverviewRoleTierCounts | null;
    readonly editedCount: number;
    readonly customCount: number;
    readonly queuedCount: number;
  };
  readonly iconOverview: {
    readonly activeSetName: string;
    readonly changedFromWorking: number;
    readonly meanIconScore: number | null;
    readonly customOverrides: Readonly<Record<string, string>>;
  } | null;
}

export function OverviewSecondaryPlates(props: OverviewSecondaryPlatesProps) {
  return (
    <>
      <Grid columns={2}>
        <Plate>
          <PlateHeader
            title="Active Sweep"
            controls={
              <LinkButton href={paths.rules.progress()}>
                Multi Progress <ArrowRight size={12} strokeWidth={1.8} />
              </LinkButton>
            }
          />

          <PlateBody>
            <MetricGrid columns={2}>
              <MetricTile
                label="Status"
                value={
                  props.data.sweep.status?.status ??
                  props.data.ruleset.bayesianRun?.status ??
                  'idle'
                }
                note={
                  props.data.sweep.status?.evalsPerSec
                    ? `${Math.round(props.data.sweep.status.evalsPerSec).toLocaleString()} evals/s`
                    : undefined
                }
              />
              <MetricTile
                label="Search Space"
                value={props.sweepStats.totalConfigs.toLocaleString()}
                note={`${(
                  props.data.sweep.status?.measuredConfigs ??
                  props.data.ruleset.bayesianRun?.measuredConfigs ??
                  0
                ).toLocaleString()} measured`}
              />
              <MetricTile
                label="Point Targets"
                value={`${props.targetRange.min}–${props.targetRange.max} pts`}
                note={`step ${props.targetRange.coarseStep}`}
              />
              <MetricTile
                label="GPU Queue"
                value={props.data.sweep.pendingPriorityCount}
                note={`${(
                  props.data.sweep.status?.totalGames ??
                  props.data.ruleset.bayesianRun?.totalGames ??
                  0
                ).toLocaleString()} games`}
              />
            </MetricGrid>

            <Disclosure
              title="Grid & model details"
              summary={
                props.data.ruleset.model ?? `${props.data.sweep.config.axes.board.length} boards`
              }
            >
              <DefinitionGrid columns={2} class={styles.fullWidth}>
                <DefinitionItem label="Boards">
                  <Cluster gap="xs">
                    <For each={props.data.sweep.config.axes.board}>
                      {(b) => <Badge>{formatAxisValue('board', b)}</Badge>}
                    </For>
                  </Cluster>
                </DefinitionItem>
                <DefinitionItem label="Hazard Move">
                  <Cluster gap="xs">
                    <For each={props.data.sweep.config.axes.hazard_move}>
                      {(m) => <Badge>{formatAxisValue('hazard_move', m)}</Badge>}
                    </For>
                  </Cluster>
                </DefinitionItem>
                <DefinitionItem label="Sanctuary Slot">
                  <Cluster gap="xs">
                    <For each={props.data.sweep.config.axes.sanctuary_slot}>
                      {(s) => <Badge>{formatCompactAxisValue('sanctuary_slot', s)}</Badge>}
                    </For>
                  </Cluster>
                </DefinitionItem>
                <Show when={props.data.ruleset.model}>
                  {(model) => (
                    <DefinitionItem label="AI Model">
                      <span class="mono">{model()}</span>
                    </DefinitionItem>
                  )}
                </Show>
              </DefinitionGrid>
            </Disclosure>
          </PlateBody>
        </Plate>

        <Plate>
          <PlateHeader
            title="Roles"
            controls={
              <>
                <LinkButton href={paths.roles.health()} variant="quiet">
                  Deck Health
                </LinkButton>
                <LinkButton href={paths.roles.rater()} variant="quiet">
                  Role Rater
                </LinkButton>
                <LinkButton href={paths.roles.cards()}>
                  Cards <ArrowRight size={12} strokeWidth={1.8} />
                </LinkButton>
              </>
            }
          />

          <PlateBody>
            <MetricGrid columns={2}>
              <MetricTile
                label="Working Deck"
                value={
                  props.roleStats.workingBaselineObjective !== null
                    ? props.roleStats.workingBaselineObjective.toFixed(1)
                    : props.roleStats.meanScore !== null
                      ? props.roleStats.meanScore.toFixed(1)
                      : '—'
                }
                note={`${props.roleStats.totalCards} cards`}
              />
              <MetricTile
                label="Edited / Custom"
                value={`${props.roleStats.editedCount} / ${props.roleStats.customCount}`}
                note={`${props.roleStats.queuedCount} queued`}
              />
              <MetricTile
                label="Human Ratings"
                value={props.data.rater.totalRatings}
                note={pluralize(props.data.rater.ratersCount, 'rater')}
              />
              <MetricTile
                label="Top Classics"
                value={props.roleStats.tierCounts?.top_classic ?? '—'}
                note={
                  props.roleStats.tierCounts
                    ? `${props.roleStats.tierCounts.iterate ?? 0} to iterate`
                    : undefined
                }
              />
            </MetricGrid>
          </PlateBody>

          <PlateFooter>
            <Show
              when={props.roleStats.tierCounts}
              fallback={
                <span class={styles.footerCaption}>
                  Open <a href={paths.roles.health()}>Deck Health</a> to inspect role quality tiers.
                </span>
              }
            >
              {(tiers) => {
                const top = () => tiers().top_classic ?? 0;
                const solid = () => tiers().solid_keeper ?? 0;
                const border = () => tiers().borderline ?? 0;
                const iter = () => tiers().iterate ?? 0;
                const sum = () => Math.max(1, top() + solid() + border() + iter());
                return (
                  <Stack gap="sm" class={styles.fullWidth}>
                    <div class={styles.tierBar} role="img" aria-label="Role quality tier breakdown">
                      <span class={styles.tierTop} style={{ width: `${(top() / sum()) * 100}%` }} />
                      <span
                        class={styles.tierSolid}
                        style={{ width: `${(solid() / sum()) * 100}%` }}
                      />
                      <span
                        class={styles.tierBorder}
                        style={{ width: `${(border() / sum()) * 100}%` }}
                      />
                      <span
                        class={styles.tierIterate}
                        style={{ width: `${(iter() / sum()) * 100}%` }}
                      />
                    </div>
                    <span class={`${styles.footerCaption} mono`}>
                      Top {top()} · Solid {solid()} · Borderline {border()} · Iterate {iter()}
                    </span>
                  </Stack>
                );
              }}
            </Show>
          </PlateFooter>
        </Plate>
      </Grid>

      <Plate>
        <PlateHeader
          title={
            <>
              Icons &amp; Cards
              <Show when={props.iconOverview}>
                {(io) => (
                  <span class={styles.subTitle}>
                    {' '}
                    · {io().activeSetName}
                    <Show when={io().meanIconScore !== null}>
                      {` · ${io().meanIconScore!.toFixed(1)} avg`}
                    </Show>
                    <Show when={io().changedFromWorking > 0}>
                      {` · ${io().changedFromWorking}/16 custom`}
                    </Show>
                  </span>
                )}
              </Show>
            </>
          }
          controls={
            <>
              <LinkButton href={paths.style.overview()} variant="quiet">
                Style Overview
              </LinkButton>
              <LinkButton href={paths.style.icons()}>
                Icon Config <ArrowRight size={12} strokeWidth={1.8} />
              </LinkButton>
            </>
          }
        />

        <PlateBody>
          <Show
            when={props.iconOverview}
            fallback={<p class="prose-muted">Icon study not loaded.</p>}
          >
            {(io) => (
              <div class={styles.cardPreviewGrid}>
                <For each={PREVIEW_CARDS}>
                  {(pair, idx) => (
                    <div class={styles.previewCardCell}>
                      <CardSvg
                        roleText={`${CANONICAL_POWER_META[pair[0]]?.displayName ?? pair[0]}\n&\n${CANONICAL_POWER_META[pair[1]]?.displayName ?? pair[1]}`}
                        powers={pair}
                        corridors={resolveDeckCorridors(props.data.canonicalTileLoops, null, pair)}
                        clipId={`ov-card-${idx()}`}
                        iconOverrides={io().customOverrides}
                      />
                    </div>
                  )}
                </For>
              </div>
            )}
          </Show>
        </PlateBody>
      </Plate>
    </>
  );
}
