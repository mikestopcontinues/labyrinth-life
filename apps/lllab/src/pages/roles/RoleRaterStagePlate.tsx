import { CardSvg } from '@lablife/ui';
import { ArrowLeft, ArrowRight, BarChart3, Check, Sparkles, UserPlus } from '@lucide/solid';
import { For, Show } from 'solid-js';
import { cx } from '~/lib/client/cx';
import { resolveDeckCorridors, type CanonicalTileLoops } from '~/lib/domain/deckTiles';
import { RATING_SCALE_OPTIONS, type CalibrationPoolRole } from '~/lib/domain/humanRoleRater';
import { paths } from '~/router';
import { Button, LinkButton, Plate } from '~/ui';
import styles from '../RoleRatePage.module.css';

export interface RoleRaterStagePlateProps {
  isSessionComplete: boolean;
  currentRole: CalibrationPoolRole | null;
  canonicalTileLoops?: CanonicalTileLoops | null;
  raterName: string;
  ratedCountForActive: number;
  poolTotalCount: number;
  remainingUnratedForActive: number;
  sessionRolesLength: number;
  cursor: number;
  cardIndex: number;
  totalInBurst: number;
  progressPct: number;
  currentExistingRating: number | null;
  flashedRating: number | null;
  sessionStats: {
    readonly count: number;
    readonly avg: number;
    readonly medianMs: number | null;
  };
  stageRef: (el: HTMLElement) => void;
  onSubmitRating: (rating: number) => void;
  onStepBack: () => void;
  onStepSkip: () => void;
  onDealSkippedRoles: () => void;
  onNewPerson: () => void;
}

export function RoleRaterStagePlate(props: RoleRaterStagePlateProps) {
  return (
    <Show
      when={!props.isSessionComplete && props.currentRole ? props.currentRole : false}
      fallback={
        <div class={styles.completeStack}>
          <Plate class={styles.completeCard}>
            <div class={styles.completeBadge}>
              <Check size={16} strokeWidth={2.2} />
              <span>
                {props.remainingUnratedForActive === 0
                  ? 'Full pool complete!'
                  : `Session complete${props.raterName.trim() ? ` for ${props.raterName.trim()}` : ''}`}
              </span>
            </div>
            <h2 class={styles.completeTitle}>
              <Show
                when={props.sessionStats.count > 0}
                fallback={
                  <>
                    {props.raterName.trim() || 'This rater'} has rated {props.ratedCountForActive}{' '}
                    of {props.poolTotalCount} roles.
                  </>
                }
              >
                Rated {props.sessionStats.count} role{props.sessionStats.count === 1 ? '' : 's'} ·
                avg {props.sessionStats.avg.toFixed(2)} / 5
                <Show when={props.sessionStats.medianMs !== null}>
                  {' '}
                  · median {(props.sessionStats.medianMs! / 1000).toFixed(1)}s/card
                </Show>
              </Show>
            </h2>
            <p class="prose-muted">
              {props.remainingUnratedForActive > 0
                ? `${props.remainingUnratedForActive} skipped or unrated role${props.remainingUnratedForActive === 1 ? '' : 's'} remain in the ${props.poolTotalCount}-role calibration pool.`
                : `Every role in the ${props.poolTotalCount}-role calibration pool has been rated by this person.`}
            </p>
            <div class={styles.completeActions}>
              <Show when={props.remainingUnratedForActive > 0}>
                <Button variant="primary" onClick={props.onDealSkippedRoles}>
                  <ArrowRight size={14} strokeWidth={2} />
                  <span>
                    Rate {props.remainingUnratedForActive} skipped role
                    {props.remainingUnratedForActive === 1 ? '' : 's'}
                  </span>
                </Button>
              </Show>
              <Button onClick={props.onNewPerson}>
                <UserPlus size={14} strokeWidth={1.9} />
                <span>Hand off to next person</span>
              </Button>
              <LinkButton href={paths.roles.insights()}>
                <BarChart3 size={14} strokeWidth={1.9} />
                <span>View Rater Insights</span>
              </LinkButton>
              <Show when={props.sessionRolesLength > 0 && props.cursor > 0}>
                <Button onClick={props.onStepBack}>
                  <ArrowLeft size={14} strokeWidth={1.9} />
                  <span>Review last card</span>
                </Button>
              </Show>
            </div>
          </Plate>
        </div>
      }
    >
      {(role) => (
        <Plate class={styles.stage} aria-label="Blind role rating stage">
          <div ref={(el) => props.stageRef(el)} tabindex={-1}>
            <div class={styles.stageTop}>
              <div class={styles.progressMeta}>
                <span class={`mono ${styles.progressCount}`}>
                  Card {props.cardIndex} of {props.totalInBurst}
                </span>
                <span class={styles.blindPill}>
                  <Sparkles size={11} strokeWidth={2} />
                  <span>Blind rating</span>
                </span>
              </div>
              <span class={`mono ${styles.poolMeta}`}>
                <Show
                  when={props.raterName.trim()}
                  fallback={<span>Enter name to save ratings</span>}
                >
                  <span>
                    {props.raterName.trim()}: {props.ratedCountForActive}/{props.poolTotalCount}{' '}
                    pool
                  </span>
                </Show>
              </span>
            </div>

            <div class={styles.progressTrack} aria-hidden="true">
              <div class={styles.progressFill} style={{ width: `${props.progressPct}%` }} />
            </div>

            <div class={styles.cardStage}>
              <CardSvg
                roleText={role().printName}
                powers={role().powers}
                corridors={resolveDeckCorridors(
                  props.canonicalTileLoops,
                  role().cardId,
                  role().powers,
                )}
                clipId={`rate-${role().cardId}-${props.cursor}`}
                class={styles.cardSvg}
                ariaLabel={`Role card: ${role().flatName}`}
              />
            </div>

            <div class={styles.ratingRow} role="group" aria-label="Rate this role from 1 to 5">
              <For each={RATING_SCALE_OPTIONS}>
                {(opt) => {
                  const isSelected = () => props.currentExistingRating === opt.value;
                  const isFlashed = () => props.flashedRating === opt.value;
                  return (
                    <button
                      type="button"
                      class={cx(
                        styles.rateBtn,
                        styles[`rate${opt.value}` as keyof typeof styles],
                        isSelected() && styles.rateBtnSelected,
                        isFlashed() && styles.rateBtnFlash,
                      )}
                      aria-pressed={isSelected() ? 'true' : 'false'}
                      onClick={() => props.onSubmitRating(opt.value)}
                    >
                      <kbd class={styles.keycap}>{opt.keycap}</kbd>
                      <span class={styles.rateLabel}>{opt.label}</span>
                    </button>
                  );
                }}
              </For>
            </div>

            <div class={styles.stageFoot}>
              <Button
                disabled={props.cursor === 0}
                onClick={props.onStepBack}
                title="Step back and revise (Backspace or Left Arrow)"
              >
                <ArrowLeft size={13} strokeWidth={1.8} />
                <span>Back</span>
                <kbd class={styles.miniKbd}>←</kbd>
              </Button>

              <div class={styles.shortcutsHint}>
                <span>
                  <kbd class={styles.miniKbd}>1</kbd>–<kbd class={styles.miniKbd}>5</kbd> rate &amp;
                  advance
                </span>
                <span>·</span>
                <span>
                  <kbd class={styles.miniKbd}>Backspace</kbd> revise
                </span>
                <span>·</span>
                <span>
                  <kbd class={styles.miniKbd}>0</kbd> / <kbd class={styles.miniKbd}>→</kbd> skip
                </span>
              </div>

              <Button onClick={props.onStepSkip} title="Skip without rating (0 or Right Arrow)">
                <span>Skip</span>
                <kbd class={styles.miniKbd}>→</kbd>
                <ArrowRight size={13} strokeWidth={1.8} />
              </Button>
            </div>
          </div>
        </Plate>
      )}
    </Show>
  );
}
