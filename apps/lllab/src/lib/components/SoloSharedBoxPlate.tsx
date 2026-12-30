import { For, Show } from 'solid-js';
import {
  humanSoloArchetype,
  type LiveSharedBoxSummary,
  type LiveSoloAudienceEval,
} from '~/lib/domain/solo';
import { formatSoloVariationSpec } from '~/lib/domain/soloFormat';
import { formatSoloSigned2 } from '~/lib/domain/soloCharts';
import { Badge, MetricGrid, MetricTile, Plate, PlateBody, PlateHeader } from '~/ui';
import styles from './SoloSharedBoxPlate.module.css';

export interface SoloSharedBoxPlateProps {
  readonly summary: LiveSharedBoxSummary;
  readonly selectedEval: LiveSoloAudienceEval | null;
  readonly selectedConfigId: string;
  readonly selectedLabel: string;
  readonly onSelectBest: () => void;
}

export function SoloSharedBoxPlate(props: SoloSharedBoxPlateProps) {
  const active = () => props.selectedEval;
  const upliftDelta = () => active()?.soloUpliftDelta ?? props.summary.soloUpliftDelta;
  const combinedBgg = () => active()?.combinedBoxBgg ?? props.summary.combinedBoxBgg;
  const baseMpBgg = () => active()?.baseMpBgg ?? props.summary.baseMpBgg;
  const soloBgg = () => active()?.soloBgg ?? props.summary.bestSoloBgg;
  const recOnBox = () => active()?.recommended1POnBox ?? props.summary.recommended1POnBox;
  const voterSharePct = () => Math.round(props.summary.soloVoterShare * 100);
  const sourceNote = () =>
    props.summary.baseMpBggSource === 'mp-snapshot'
      ? `Live MP baseline · ${voterSharePct()}% solo voter weight`
      : `Studio MP baseline · ${voterSharePct()}% solo voter weight`;

  return (
    <Plate aria-label="Shared-box 1P and multiplayer uplift">
      <PlateHeader
        title="Shared-Box Impact (1P + 2P–5P)"
        controls={
          <Badge tone={recOnBox() ? 'accent' : 'caution'}>
            {recOnBox() ? 'Recommended on box' : 'Hold before shipping'}
          </Badge>
        }
      />
      <PlateBody>
        <MetricGrid columns={4}>
          <MetricTile
            label={active() ? 'Selected 1P BGG' : 'Best 1P BGG'}
            value={soloBgg().toFixed(2)}
            note={
              active()?.profileTier
                ? `Live Rust model (${active()!.profileTier} tier)`
                : 'Live Rust solo model'
            }
          />
          <MetricTile label="Base MP (2P–5P)" value={baseMpBgg().toFixed(2)} note={sourceNote()} />
          <MetricTile
            label="Combined Box (1–6P)"
            value={combinedBgg().toFixed(2)}
            note={formatSoloVariationSpec(props.selectedLabel).shortSummary}
          />
          <MetricTile
            label="Net Box Uplift"
            value={formatSoloSigned2(upliftDelta())}
            tone={upliftDelta() >= 0 ? 'accent' : 'caution'}
            note={`Top mode: ${humanSoloArchetype(props.summary.bestArchetype)}`}
          />
        </MetricGrid>

        <Show when={active()}>
          {(ev) => (
            <div class={styles.detailRow}>
              <div class={styles.archetypeRow}>
                <span class={styles.sectionLabel}>Solo buyer groups</span>
                <div class={styles.scores}>
                  <span class={styles.groupItem}>
                    Puzzle Tacticians{' '}
                    <strong class="mono">{ev().puzzleTacticianBgg.toFixed(2)}</strong>
                  </span>
                  <span class={styles.groupItem}>
                    Brisk Lunchbreak{' '}
                    <strong class="mono">{ev().briskLunchbreakBgg.toFixed(2)}</strong>
                  </span>
                  <span class={styles.groupItem}>
                    Automa Skeptics <strong class="mono">{ev().automaSkepticBgg.toFixed(2)}</strong>
                  </span>
                </div>
              </div>

              <div class={styles.pollCol}>
                <span class={styles.sectionLabel}>Predicted 1P poll</span>
                <div
                  class={styles.pollBar}
                  role="img"
                  aria-label={`Predicted 1P poll: ${Math.round(ev().soloBestPct)}% best, ${Math.round(ev().soloRecPct)}% recommended, ${Math.round(ev().soloNotRecPct)}% not recommended`}
                >
                  <span class={styles.segBest} style={{ width: `${ev().soloBestPct}%` }} />
                  <span class={styles.segRec} style={{ width: `${ev().soloRecPct}%` }} />
                  <span class={styles.segNot} style={{ width: `${ev().soloNotRecPct}%` }} />
                </div>
                <span class={`mono ${styles.pollMeta}`}>
                  Best {Math.round(ev().soloBestPct)}% · Rec {Math.round(ev().soloRecPct)}% · Not
                  rec {Math.round(ev().soloNotRecPct)}%
                </span>
              </div>
            </div>
          )}
        </Show>

        <Show when={active()?.bounceFlags.length ? active()?.bounceFlags : null}>
          {(flags) => (
            <ul class={styles.flags} aria-label="Solo bounce risks">
              <For each={flags()}>{(flag) => <li>{flag}</li>}</For>
            </ul>
          )}
        </Show>

        <Show
          when={props.summary.bestConfigId && props.selectedConfigId !== props.summary.bestConfigId}
        >
          <div class={styles.jumpRow}>
            <span class={styles.jumpCopy}>
              Highest live shared-box score:{' '}
              <strong>
                {humanSoloArchetype(props.summary.bestArchetype)} ·{' '}
                {formatSoloVariationSpec(props.summary.bestLabel).shortSummary}
              </strong>{' '}
              (<span class="mono">{props.summary.bestSoloBgg.toFixed(2)}</span> BGG)
            </span>
            <button type="button" class={styles.jumpBtn} onClick={props.onSelectBest}>
              Inspect top mode
            </button>
          </div>
        </Show>
      </PlateBody>
    </Plate>
  );
}
