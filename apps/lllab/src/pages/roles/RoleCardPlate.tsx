import { LoaderCircle, Sparkles } from '@lucide/solid';
import { CardSvg } from '@lablife/ui';
import { createMemo, For, Show } from 'solid-js';
import { cx } from '~/lib/client/cx';
import {
  ontologyBadgeLabel,
  ontologyBadgeTone,
  TIER_LABEL,
  type RoleItem,
  type WritersRoomCard,
  type WritersRoomOption,
} from '~/lib/client/roleStudioState';
import type { EvaluateCustomRoleJob } from '~/lib/domain/jobs';
import { resolveDeckCorridors, type CanonicalTileLoops } from '~/lib/domain/deckTiles';
import { isNonHumanOntologySlug, selectVisibleRoleOptions } from '~/lib/domain/roleHealth';
import { Badge, Button, Plate } from '~/ui';
import styles from './RoleCardPlate.module.css';

interface RankedOptionItem {
  readonly opt: WritersRoomOption;
  readonly displayRank: number;
}

function RoleOptionRow(props: {
  readonly item: RankedOptionItem;
  readonly idx: number;
  readonly total: number;
  readonly selectedOptionNumber: number;
  readonly role: RoleItem;
  readonly onSelect: (opt: WritersRoomOption) => void;
}) {
  return (
    <button
      type="button"
      class={cx(
        styles.optBtn,
        props.selectedOptionNumber === props.item.opt.optionNumber && styles.isSel,
      )}
      onClick={() => props.onSelect(props.item.opt)}
    >
      <span
        class={`mono ${styles.optNum}`}
        style={{
          '--rank-pct': `${(props.total <= 1 ? 0 : (props.idx / (props.total - 1)) * 100).toFixed(1)}%`,
        }}
      >
        #{props.item.displayRank}
      </span>
      <span class={styles.optCopy}>
        <span class={styles.optTitleLine}>
          <strong>{props.item.opt.flatName}</strong>
          <Show when={props.item.opt.isOriginal}>
            <span class={`${styles.optOrigPill} mono`}>Original</span>
          </Show>
          <Show when={props.item.opt.isCoordinateAscentOptimal}>
            <span class={`${styles.optPill} mono`}>Top Pick</span>
          </Show>
          <Show when={props.item.opt.isUserCustom}>
            <span class={`${styles.optCustomPill} mono`}>Custom</span>
          </Show>
        </span>
        <Show
          when={props.item.opt.isOriginal}
          fallback={
            <Show when={props.item.opt.composite100 !== undefined}>
              <span class={`${styles.optMeta} mono`}>
                {props.item.opt.composite100!.toFixed(1)}
                <Show when={props.item.opt.deltaVsOriginal100 !== undefined}>
                  {' '}
                  <span class={props.item.opt.deltaVsOriginal100! >= 0 ? 'delta-pos' : 'delta-neg'}>
                    ({props.item.opt.deltaVsOriginal100! >= 0 ? '+' : ''}
                    {props.item.opt.deltaVsOriginal100!.toFixed(1)})
                  </span>
                </Show>
                <Show when={props.item.opt.minClearanceMm !== undefined}>
                  {` · ${props.item.opt.minClearanceMm!.toFixed(2)}mm`}
                </Show>
              </span>
            </Show>
          }
        >
          <span class={`${styles.optMeta} mono`}>
            {(props.item.opt.composite100 ?? props.role.deckComposite100).toFixed(1)} ·{' '}
            {(props.item.opt.minClearanceMm ?? props.role.minClearanceMm).toFixed(2)}mm
          </span>
        </Show>
      </span>
    </button>
  );
}

export interface RoleCardPlateProps {
  readonly role: RoleItem;
  readonly rank: number;
  readonly canonicalTileLoops?: CanonicalTileLoops | null;
  readonly optionsEntry: WritersRoomCard | undefined;
  readonly activeOption: WritersRoomOption | null;
  readonly chosenOptionNumber: number | undefined;
  readonly customDraft: string | undefined;
  readonly liveText: string;
  readonly activeTier: string;
  readonly isEdited: boolean;
  readonly isQueued: boolean;
  readonly ontologyValue: string | undefined;
  readonly worldLayerValue: string | undefined;
  readonly activeEvalJob: EvaluateCustomRoleJob | null;
  readonly isSubmittingEval: boolean;
  readonly evalError: string | null;
  readonly onToggleQueue: (role: RoleItem) => void;
  readonly onSelectOption: (role: RoleItem, opt: WritersRoomOption) => void;
  readonly onUpdateCustomText: (roleId: string, val: string) => void;
  readonly onEvaluateCustom: (role: RoleItem) => void;
}

export function RoleCardPlate(props: RoleCardPlateProps) {
  const allSortedOpts = createMemo<readonly RankedOptionItem[]>(() => {
    const entry = props.optionsEntry;
    if (!entry) return [];
    const seen = new Set<number>();
    const merged: WritersRoomOption[] = [];
    for (const opt of [...entry.options, ...(entry.priorOptions ?? [])]) {
      if (seen.has(opt.optionNumber)) continue;
      seen.add(opt.optionNumber);
      merged.push(opt);
    }
    const baseComp = props.role.deckComposite100;
    merged.sort(
      (a, b) =>
        (b.composite100 ?? baseComp) - (a.composite100 ?? baseComp) ||
        a.optionNumber - b.optionNumber,
    );
    return merged.map((opt, idx) => ({ opt, displayRank: idx + 1 }));
  });

  const selectedOpt = () => props.activeOption?.optionNumber ?? props.chosenOptionNumber ?? 1;
  const visibleOpts = createMemo(() =>
    selectVisibleRoleOptions(allSortedOpts(), 12, selectedOpt()),
  );

  const activeRaw = () => {
    const opt = props.activeOption;
    const cur = props.role;
    return {
      grok: opt?.raw10?.grok ?? cur.raw10.grok,
      fable: opt?.raw10?.fable ?? cur.raw10.fable,
      astra: opt?.raw10?.astra ?? cur.raw10.astra,
      carbon: opt?.raw10?.carbon ?? cur.raw10.carbon,
      decision2: opt?.raw10?.decision2 ?? cur.raw10.decision2,
    };
  };
  const activePunch = () => props.activeOption?.meanPunch10 ?? props.role.meanPunch10;
  const activeAppeal = () => props.activeOption?.meanAppeal10 ?? props.role.meanAppeal10;
  const activeComp = () => props.activeOption?.composite100 ?? props.role.deckComposite100;
  const activeClr = () => props.activeOption?.minClearanceMm ?? props.role.minClearanceMm;
  const activePlayability = () =>
    props.activeOption?.inhabitableAgency10 ?? props.role.inhabitableAgency10;
  const activeDelta = () => {
    const opt = props.activeOption;
    return opt && !opt.isOriginal ? opt.deltaVsOriginal100 : undefined;
  };
  const activeNotes = () => props.activeOption?.notes ?? props.role.notes;
  const isEvaluating = () => props.isSubmittingEval || props.activeEvalJob !== null;
  const hasModifiedText = () => {
    if (props.customDraft === undefined) return false;
    const trimmed = props.liveText.trim();
    if (!trimmed) return false;
    const baselinePrint = (props.activeOption?.printName ?? props.role.printName).trim();
    return trimmed !== baselinePrint;
  };
  const canEvaluate = () => !isEvaluating() && hasModifiedText();

  return (
    <Plate class={cx(styles.roleCard, props.isQueued && styles.isQueued)}>
      <header class={styles.rcHead}>
        <div class={styles.rcIdRow}>
          <span class={`mono ${styles.rcRank}`}>#{props.rank}</span>
          <span class={`mono ${styles.rcId}`}>{props.role.id}</span>
          <Badge>{TIER_LABEL[props.activeTier] ?? props.activeTier}</Badge>
          <Show when={isNonHumanOntologySlug(props.ontologyValue)}>
            <Badge tone={ontologyBadgeTone(props.ontologyValue)}>
              {ontologyBadgeLabel(props.ontologyValue)}
            </Badge>
          </Show>
          <Show when={props.worldLayerValue === 'diegetic_labyrinth_lore'}>
            <Badge>Labyrinth Lore</Badge>
          </Show>
          <Show when={props.isEdited}>
            <Badge tone="accent">Edited</Badge>
          </Show>
          <Show when={!props.isEdited && props.role.iterateVotesOutOf4 >= 2}>
            <Badge tone="caution">{props.role.iterateVotesOutOf4}/4 flagged</Badge>
          </Show>
        </div>
        <label class={styles.queueToggle}>
          <input
            id={`queue-${props.role.id}`}
            name={`queue-${props.role.id}`}
            type="checkbox"
            checked={props.isQueued}
            onChange={() => props.onToggleQueue(props.role)}
          />
          <span>Queue</span>
        </label>
      </header>

      <div class={styles.rcBody}>
        <div class={styles.rcSvgCol}>
          <div class={styles.svgFrame}>
            <CardSvg
              roleText={props.liveText}
              powers={props.role.powers}
              corridors={resolveDeckCorridors(
                props.canonicalTileLoops,
                props.role.id,
                props.role.powers,
              )}
              clipId={`role-${props.role.id}`}
            />
          </div>
          <div class={`${styles.svgMeta} mono`}>
            <span title="Minimum text clearance from card edges">
              Margin <strong>{activeClr().toFixed(2)}mm</strong>
            </span>
            <Show when={activePlayability() !== undefined}>
              <span title="How fun and natural this character is to play as (out of 10)">
                Playability <strong>{activePlayability()!.toFixed(1)}</strong>
              </span>
            </Show>
            <span title="Overall blended role quality score (out of 100)">
              Score <strong>{activeComp().toFixed(1)}</strong>
              <Show when={activeDelta() !== undefined}>
                {' '}
                <span class={activeDelta()! >= 0 ? 'delta-pos' : 'delta-neg'}>
                  ({activeDelta()! >= 0 ? '+' : ''}
                  {activeDelta()!.toFixed(1)})
                </span>
              </Show>
            </span>
          </div>
        </div>

        <div class={styles.rcInfoCol}>
          <div class={styles.editorBox}>
            <div class={styles.editorHead}>
              <label for={`copy-${props.role.id}`} class="eyebrow">
                Card text (press Enter for line breaks)
              </label>
              <Button
                class={styles.evalBtn}
                active={canEvaluate()}
                disabled={!canEvaluate()}
                title="Evaluate across all 5 models and save to this card (Cmd/Ctrl+Enter)"
                onClick={() => props.onEvaluateCustom(props.role)}
              >
                <Show
                  when={isEvaluating()}
                  fallback={
                    <>
                      <Sparkles size={11} strokeWidth={1.8} />
                      <span>Evaluate &amp; Add</span>
                    </>
                  }
                >
                  <LoaderCircle size={11} strokeWidth={2} class={styles.spinIcon} />
                  <span>
                    {props.activeEvalJob?.status === 'queued' ? 'Queued…' : 'Evaluating 5 models…'}
                  </span>
                </Show>
              </Button>
            </div>
            <textarea
              id={`copy-${props.role.id}`}
              name={`copy-${props.role.id}`}
              rows={Math.max(1, props.liveText.split('\n').length)}
              disabled={isEvaluating()}
              value={props.liveText}
              onInput={(e) => props.onUpdateCustomText(props.role.id, e.currentTarget.value)}
              onKeyDown={(e) => {
                if ((e.metaKey || e.ctrlKey) && e.key === 'Enter' && canEvaluate()) {
                  e.preventDefault();
                  props.onEvaluateCustom(props.role);
                }
              }}
            />
            <Show when={props.evalError}>{(err) => <p class={styles.evalError}>{err()}</p>}</Show>
          </div>

          <section class={styles.scoresSection} aria-label="Scores and critic notes">
            <span class="eyebrow">Scores &amp; notes</span>

            <div class={`${styles.scoreGrid} mono`}>
              <div>
                <span class="eyebrow">Grok</span>
                <strong>{activeRaw().grok.toFixed(1)}</strong>
              </div>
              <div>
                <span class="eyebrow">Fable</span>
                <strong>{activeRaw().fable.toFixed(1)}</strong>
              </div>
              <div>
                <span class="eyebrow">Astra</span>
                <strong>{activeRaw().astra.toFixed(1)}</strong>
              </div>
              <div>
                <span class="eyebrow">Carbon</span>
                <strong>{activeRaw().carbon.toFixed(1)}</strong>
              </div>
              <div title="Playtest / player-appeal decision model score">
                <span class="eyebrow">Play</span>
                <strong>{activeRaw().decision2.toFixed(1)}</strong>
              </div>
              <div>
                <span class="eyebrow">Punch</span>
                <strong>{activePunch().toFixed(1)}</strong>
              </div>
              <div>
                <span class="eyebrow">Appeal</span>
                <strong>{activeAppeal().toFixed(1)}</strong>
              </div>
            </div>

            <Show
              when={
                activeNotes().grok ||
                activeNotes().fable ||
                activeNotes().astra ||
                activeNotes().carbon
              }
            >
              <div class={styles.notesList}>
                <Show when={activeNotes().grok}>
                  {(n) => (
                    <p>
                      <strong>Grok 4.7:</strong> {n()}
                    </p>
                  )}
                </Show>
                <Show when={activeNotes().fable}>
                  {(n) => (
                    <p>
                      <strong>Fable 5.2:</strong> {n()}
                    </p>
                  )}
                </Show>
                <Show when={activeNotes().astra}>
                  {(n) => (
                    <p>
                      <strong>Astra 6.3:</strong> {n()}
                    </p>
                  )}
                </Show>
                <Show when={activeNotes().carbon}>
                  {(n) => (
                    <p>
                      <strong>Carbon:</strong> {n()}
                    </p>
                  )}
                </Show>
              </div>
            </Show>
          </section>
        </div>

        <Show when={visibleOpts().length > 0}>
          <div class={styles.optPicker}>
            <span class="eyebrow">
              {allSortedOpts().length > visibleOpts().length
                ? `Role Suggestions · Top ${visibleOpts().length} of ${allSortedOpts().length} (incl. Original)`
                : `Role Suggestions (${visibleOpts().length})`}
            </span>
            <div
              class={styles.optList}
              style={{
                '--opt-rows': String(Math.max(1, Math.ceil(visibleOpts().length / 2))),
              }}
            >
              <For each={visibleOpts()}>
                {(item, idx) => (
                  <RoleOptionRow
                    item={item}
                    idx={idx()}
                    total={visibleOpts().length}
                    selectedOptionNumber={selectedOpt()}
                    role={props.role}
                    onSelect={(opt) => props.onSelectOption(props.role, opt)}
                  />
                )}
              </For>
            </div>
          </div>
        </Show>
      </div>
    </Plate>
  );
}
