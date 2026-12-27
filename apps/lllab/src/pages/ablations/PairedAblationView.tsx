import { createMemo, For, Show } from 'solid-js';
import { cx } from '~/lib/client/cx';
import {
  formatAblationBoard,
  formatSignedDelta,
  getAblationStatusMeta,
  sortAblationVariants,
  type AblationPlayerCountRow,
  type AblationSortKey,
  type AblationVariant,
  type PairedCrnAblation,
} from '~/lib/domain/ablations';
import {
  Badge,
  DataTable,
  DefinitionGrid,
  DefinitionItem,
  FilterBar,
  Plate,
  PlateBody,
  PlateHeader,
  SegmentedControl,
  TableScroll,
} from '~/ui';
import styles from '../AblationsPage.module.css';

const PILLARS: readonly {
  readonly key: keyof AblationVariant['pillars'];
  readonly label: string;
}[] = [
  { key: 'skill', label: 'Skill' },
  { key: 'arc', label: 'Arc' },
  { key: 'fairness', label: 'Fairness' },
  { key: 'pacing', label: 'Pacing' },
];

const SORT_COLUMNS: readonly {
  readonly key: AblationSortKey;
  readonly label: string;
  readonly lowerIsBetter?: boolean;
}[] = [
  { key: 'pareto2to6', label: '2–6P' },
  { key: 'deltaPareto2to6', label: 'Δ 2–6P' },
  { key: 'pareto2to5', label: '2–5P' },
  { key: 'deltaSkill', label: 'Δ Skill' },
  { key: 'minPareto', label: 'Min P' },
  { key: 'seatSkew', label: 'Seat Skew', lowerIsBetter: true },
  { key: 'turns', label: 'Turns', lowerIsBetter: true },
];

function deltaClass(value: number, invert = false): string | undefined {
  if (Math.abs(value) < 0.005) return styles.deltaFlat;
  const good = invert ? value < 0 : value > 0;
  return good ? styles.deltaPos : styles.deltaNeg;
}

function SeatWinRateStrip(props: { row: AblationPlayerCountRow }) {
  const fair = () => 100 / Math.max(1, props.row.players);
  return (
    <div class={styles.seatStrip} aria-label={`${props.row.players}P physical seat win rates`}>
      <For each={props.row.physicalSeatWrsPct}>
        {(wr, idx) => {
          const delta = () => wr - fair();
          const skewed = () => Math.abs(delta()) >= 8;
          const pctWidth = () => Math.min(100, Math.max(8, (wr / (fair() * 1.8)) * 100));
          return (
            <div
              class={cx(styles.seatChip, skewed() && styles.isSeatSkewed)}
              title={`Seat ${idx() + 1}: ${wr.toFixed(1)}% (${formatSignedDelta(delta(), 1)}pp vs fair ${fair().toFixed(1)}%)`}
            >
              <span class={`${styles.seatLabel} mono`}>S{idx() + 1}</span>
              <span class={styles.seatTrack} aria-hidden="true">
                <i class={styles.seatFill} style={{ width: `${pctWidth().toFixed(0)}%` }} />
              </span>
              <span class={`${styles.seatVal} mono`}>{wr.toFixed(0)}%</span>
            </div>
          );
        }}
      </For>
    </div>
  );
}

export interface PairedAblationViewProps {
  experiment: PairedCrnAblation;
  selectedVariantId: string | null;
  boardFilter: string;
  sortBy: AblationSortKey;
  onSelectVariant: (id: string) => void;
  onChangeBoard: (board: string) => void;
  onChangeSort: (sort: AblationSortKey) => void;
}

export function PairedAblationView(props: PairedAblationViewProps) {
  const boards = createMemo(() => [...new Set(props.experiment.variants.map((vr) => vr.board))]);
  const showBoardColumn = createMemo(() => boards().length > 1);

  const filteredVariants = createMemo(() => {
    const b = props.boardFilter;
    const pool =
      b === 'all' || !boards().includes(b)
        ? props.experiment.variants
        : props.experiment.variants.filter((vr) => vr.board === b);
    return sortAblationVariants(pool, props.sortBy);
  });

  const selectedVariant = createMemo(() => {
    const list = filteredVariants();
    if (props.selectedVariantId) {
      const hit = list.find((vr) => vr.id === props.selectedVariantId);
      if (hit) return hit;
    }
    return list[0] ?? props.experiment.variants[0] ?? null;
  });

  const baseline = createMemo(() => {
    const sel = selectedVariant();
    if (sel) {
      const boardBase = props.experiment.variants.find(
        (vr) => vr.status === 'baseline' && vr.board === sel.board,
      );
      if (boardBase) return boardBase;
    }
    return (
      props.experiment.variants.find((vr) => vr.id === props.experiment.baselineId) ??
      props.experiment.variants.find((vr) => vr.status === 'baseline') ??
      null
    );
  });

  const baselineByPlayers = createMemo(() => {
    const map = new Map<number, AblationPlayerCountRow>();
    for (const row of baseline()?.byPlayerCount ?? []) {
      map.set(row.players, row);
    }
    return map;
  });

  function renderSortTh(colKey: AblationSortKey, label: string) {
    const active = () => props.sortBy === colKey;
    return (
      <th class="num" aria-sort={active() ? 'descending' : 'none'}>
        <button
          type="button"
          class={cx(styles.sortBtn, active() && styles.isSortActive)}
          onClick={() => props.onChangeSort(colKey)}
        >
          <span>{label}</span>
          <Show when={active()}>
            <span class={styles.sortArrow} aria-hidden="true">
              {SORT_COLUMNS.find((c) => c.key === colKey)?.lowerIsBetter ? '↑' : '↓'}
            </span>
          </Show>
        </button>
      </th>
    );
  }

  return (
    <>
      <Show when={showBoardColumn()}>
        <FilterBar
          aria-label="Board filter"
          meta={`${filteredVariants().length} of ${props.experiment.variants.length} variants`}
        >
          <SegmentedControl
            aria-label="Filter by board"
            value={boards().includes(props.boardFilter) ? props.boardFilter : 'all'}
            options={[
              { value: 'all', label: 'All boards' },
              ...boards().map((b) => ({ value: b, label: formatAblationBoard(b) })),
            ]}
            onChange={props.onChangeBoard}
          />
        </FilterBar>
      </Show>

      <Plate>
        <PlateHeader
          number="#01"
          title={props.experiment.title}
          controls={
            <div class={styles.headerBadges}>
              <Badge tone="neutral">{`${filteredVariants().length} variants`}</Badge>
              <Badge tone="neutral">{`N=${props.experiment.gamesPerMatch}`}</Badge>
              <Badge tone="neutral">{props.experiment.model.replace(/\.laz$/, '')}</Badge>
            </div>
          }
        />

        <div class={`${styles.baselineStrip} mono`}>
          <span class={styles.baselineTag}>Baseline</span>
          <span>{props.experiment.baselineLabel}</span>
        </div>

        <TableScroll>
          <DataTable interactive>
            <thead>
              <tr>
                <th>Variant</th>
                <th>Status</th>
                <Show when={showBoardColumn()}>
                  <th>Board</th>
                </Show>
                {renderSortTh('pareto2to6', '2–6P')}
                {renderSortTh('deltaPareto2to6', 'Δ 2–6P')}
                {renderSortTh('pareto2to5', '2–5P')}
                <th class="num">Δ 2–5P</th>
                {renderSortTh('minPareto', 'Min P')}
                <th class="num">Skill</th>
                {renderSortTh('deltaSkill', 'Δ Skill')}
                {renderSortTh('seatSkew', 'Seat Skew')}
                <th class="num">MinHp</th>
                <th class="num">BT Spread</th>
                {renderSortTh('turns', 'Turns')}
              </tr>
            </thead>
            <tbody>
              <For each={filteredVariants()} keyed={(vr) => vr.id}>
                {(vr) => {
                  const statusMeta = () => getAblationStatusMeta(vr().status);
                  const isSel = () => selectedVariant()?.id === vr().id;
                  const isBase = () =>
                    vr().id === props.experiment.baselineId || vr().status === 'baseline';
                  return (
                    <tr
                      class={cx(
                        styles.clickableRow,
                        isBase() && styles.isBaselineRow,
                        isSel() && styles.isSelectedRow,
                      )}
                      aria-selected={isSel() ? 'true' : 'false'}
                      tabindex={0}
                      onClick={() => props.onSelectVariant(vr().id)}
                      onKeyDown={(e) => {
                        if (e.key === 'Enter' || e.key === ' ') {
                          e.preventDefault();
                          props.onSelectVariant(vr().id);
                        }
                      }}
                    >
                      <td class={styles.variantCell}>
                        <strong>{vr().name}</strong>
                        <Show when={!vr().hardGatePassed}>
                          <Badge tone="danger" title="Failed hard gate">
                            Gate fail
                          </Badge>
                        </Show>
                      </td>
                      <td>
                        <Badge tone={statusMeta().tone}>{statusMeta().label}</Badge>
                      </td>
                      <Show when={showBoardColumn()}>
                        <td class="mono">{formatAblationBoard(vr().board)}</td>
                      </Show>
                      <td class="num mono">
                        <strong>{vr().pareto2to6.toFixed(2)}</strong>
                      </td>
                      <td class={cx('num mono', deltaClass(vr().deltaPareto2to6))}>
                        {isBase() ? '—' : formatSignedDelta(vr().deltaPareto2to6)}
                      </td>
                      <td class="num mono">{vr().pareto2to5.toFixed(2)}</td>
                      <td class={cx('num mono', deltaClass(vr().deltaPareto2to5))}>
                        {isBase() ? '—' : formatSignedDelta(vr().deltaPareto2to5)}
                      </td>
                      <td class="num mono">{vr().minPareto.toFixed(2)}</td>
                      <td class="num mono">{vr().pillars.skill.toFixed(1)}</td>
                      <td class={cx('num mono', deltaClass(vr().deltaSkill))}>
                        {isBase() ? '—' : formatSignedDelta(vr().deltaSkill, 1)}
                      </td>
                      <td
                        class={cx(
                          'num mono',
                          vr().metrics.maxSeatSkewPct >= 8.5 && styles.deltaNeg,
                        )}
                      >
                        {vr().metrics.maxSeatSkewPct.toFixed(1)}%
                      </td>
                      <td class="num mono">{vr().metrics.minPowerHandPlayRatio.toFixed(2)}</td>
                      <td class="num mono">{vr().metrics.powerBtSpread.toFixed(2)}</td>
                      <td class="num mono">{vr().metrics.avgTurns.toFixed(1)}</td>
                    </tr>
                  );
                }}
              </For>
            </tbody>
          </DataTable>
        </TableScroll>
      </Plate>

      <Show when={selectedVariant()}>
        {(sel) => {
          const statusMeta = () => getAblationStatusMeta(sel().status);
          const isBase = () =>
            sel().id === props.experiment.baselineId || sel().status === 'baseline';
          return (
            <Plate>
              <PlateHeader
                number="#02"
                title={`Selected Variant · ${sel().name}`}
                controls={
                  <div class={styles.headerBadges}>
                    <Badge tone={statusMeta().tone}>{statusMeta().label}</Badge>
                    <Badge tone="neutral">{formatAblationBoard(sel().board)}</Badge>
                    <Badge tone="neutral">{sel().category}</Badge>
                    <Show when={!isBase()}>
                      <Badge tone={sel().deltaPareto2to6 >= 0 ? 'accent' : 'danger'}>
                        {`${formatSignedDelta(sel().deltaPareto2to6)} vs base`}
                      </Badge>
                    </Show>
                  </div>
                }
              />

              <PlateBody>
                <div class={styles.detailGrid}>
                  <div class={styles.detailCol}>
                    <p class={styles.variantSummary}>{sel().summary}</p>

                    <div class={styles.subSection}>
                      <h3 class="eyebrow">Pillars vs. Baseline</h3>
                      <div class={styles.pillarList}>
                        <For each={PILLARS} keyed={(p) => p.key}>
                          {(pillar) => {
                            const val = () => sel().pillars[pillar().key];
                            const baseVal = () => baseline()?.pillars[pillar().key] ?? null;
                            const diff = () => (baseVal() !== null ? val() - baseVal()! : null);
                            return (
                              <div class={styles.pillarRow}>
                                <span class={styles.pillarLabel}>{pillar().label}</span>
                                <div class={styles.pillarTrack} aria-hidden="true">
                                  <div
                                    class={styles.pillarFill}
                                    style={{
                                      width: `${Math.min(100, Math.max(0, val())).toFixed(1)}%`,
                                    }}
                                  />
                                  <Show when={baseVal() !== null && !isBase()}>
                                    <i
                                      class={styles.pillarBaseTick}
                                      style={{
                                        left: `${Math.min(100, Math.max(0, baseVal()!)).toFixed(1)}%`,
                                      }}
                                    />
                                  </Show>
                                </div>
                                <span class={`${styles.pillarNums} mono`}>
                                  <strong>{val().toFixed(1)}</strong>
                                  <Show when={diff() !== null && !isBase()}>
                                    <span class={deltaClass(diff()!)}>
                                      {formatSignedDelta(diff()!, 1)}
                                    </span>
                                  </Show>
                                </span>
                              </div>
                            );
                          }}
                        </For>
                      </div>
                    </div>

                    <div class={styles.subSection}>
                      <h3 class="eyebrow">Telemetry</h3>
                      <DefinitionGrid columns={3}>
                        <DefinitionItem label="Exp − Clb Rank">
                          <span class="mono">{sel().metrics.expMinusClbRank.toFixed(3)}</span>
                        </DefinitionItem>
                        <DefinitionItem label="Max Seat Skew">
                          <span
                            class={cx(
                              'mono',
                              sel().metrics.maxSeatSkewPct >= 8.5 && styles.deltaNeg,
                            )}
                          >
                            {sel().metrics.maxSeatSkewPct.toFixed(1)}%
                          </span>
                        </DefinitionItem>
                        <DefinitionItem label="Min Power Play">
                          <span class="mono">{sel().metrics.minPowerHandPlayRatio.toFixed(2)}</span>
                        </DefinitionItem>
                        <DefinitionItem label="Power BT Spread">
                          <span class="mono">{sel().metrics.powerBtSpread.toFixed(2)}</span>
                        </DefinitionItem>
                        <DefinitionItem label="Late Lead Changes">
                          <span class="mono">{sel().metrics.avgLateLeadChanges.toFixed(2)}</span>
                        </DefinitionItem>
                        <DefinitionItem label="2nd-Half Close">
                          <span class="mono">{sel().metrics.secondHalfClosePct.toFixed(1)}%</span>
                        </DefinitionItem>
                        <DefinitionItem label="Runner-Up Margin">
                          <span class="mono">{sel().metrics.avgRunnerUpMargin.toFixed(2)}</span>
                        </DefinitionItem>
                        <DefinitionItem label="Endowment Loss">
                          <span class="mono">{sel().metrics.endowmentLossPct.toFixed(1)}%</span>
                        </DefinitionItem>
                        <DefinitionItem label="Avg Turns">
                          <span class="mono">{sel().metrics.avgTurns.toFixed(1)}</span>
                        </DefinitionItem>
                      </DefinitionGrid>
                    </div>
                  </div>

                  <div class={styles.detailCol}>
                    <h3 class="eyebrow">Player-Count Breakdown & Physical Seat Win Rates</h3>
                    <TableScroll>
                      <DataTable>
                        <thead>
                          <tr>
                            <th>P</th>
                            <th class="num">Target</th>
                            <th class="num">Pareto</th>
                            <th class="num">Δ Base</th>
                            <th class="num">Skill</th>
                            <th class="num">Skew</th>
                            <th class="num">Turns</th>
                            <th>Physical Seats (vs. fair 100/P%)</th>
                          </tr>
                        </thead>
                        <tbody>
                          <For each={sel().byPlayerCount} keyed={(r) => r.players}>
                            {(row) => {
                              const baseRow = () => baselineByPlayers().get(row().players) ?? null;
                              const pDelta = () =>
                                baseRow() !== null ? row().pareto - baseRow()!.pareto : null;
                              return (
                                <tr>
                                  <td class="mono">
                                    <strong>{row().players}P</strong>
                                  </td>
                                  <td class="num mono">{row().target}</td>
                                  <td class="num mono">
                                    <strong>{row().pareto.toFixed(2)}</strong>
                                  </td>
                                  <td
                                    class={cx(
                                      'num mono',
                                      pDelta() !== null ? deltaClass(pDelta()!) : undefined,
                                    )}
                                  >
                                    {isBase() || pDelta() === null
                                      ? '—'
                                      : formatSignedDelta(pDelta()!)}
                                  </td>
                                  <td class="num mono">{row().skill.toFixed(1)}</td>
                                  <td
                                    class={cx(
                                      'num mono',
                                      row().maxSeatSkewPct >= 8.5 && styles.deltaNeg,
                                    )}
                                  >
                                    {row().maxSeatSkewPct.toFixed(1)}%
                                  </td>
                                  <td class="num mono">{row().avgTurns.toFixed(1)}</td>
                                  <td>
                                    <SeatWinRateStrip row={row()} />
                                  </td>
                                </tr>
                              );
                            }}
                          </For>
                        </tbody>
                      </DataTable>
                    </TableScroll>
                  </div>
                </div>
              </PlateBody>
            </Plate>
          );
        }}
      </Show>

      <Show when={props.experiment.keyTakeaways.length > 0}>
        <Plate>
          <PlateHeader number="#03" title="Key Takeaways" />
          <PlateBody>
            <ul class={styles.takeawayList}>
              <For each={props.experiment.keyTakeaways}>{(line) => <li>{line}</li>}</For>
            </ul>
          </PlateBody>
        </Plate>
      </Show>
    </>
  );
}
