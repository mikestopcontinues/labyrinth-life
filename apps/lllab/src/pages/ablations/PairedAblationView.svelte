<script lang="ts">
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
  } from '~/ui/svelte';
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

  interface Props {
    readonly experiment: PairedCrnAblation;
    readonly selectedVariantId: string | null;
    readonly boardFilter: string;
    readonly sortBy: AblationSortKey;
    readonly onSelectVariant: (id: string) => void;
    readonly onChangeBoard: (board: string) => void;
    readonly onChangeSort: (sort: AblationSortKey) => void;
  }

  let {
    experiment,
    selectedVariantId,
    boardFilter,
    sortBy,
    onSelectVariant,
    onChangeBoard,
    onChangeSort,
  }: Props = $props();

  const boards = $derived([...new Set(experiment.variants.map((vr) => vr.board))]);
  const showBoardColumn = $derived(boards.length > 1);

  const filteredVariants = $derived.by(() => {
    const pool =
      boardFilter === 'all' || !boards.includes(boardFilter)
        ? experiment.variants
        : experiment.variants.filter((vr) => vr.board === boardFilter);
    return sortAblationVariants(pool, sortBy);
  });

  const selectedVariant = $derived.by(() => {
    if (selectedVariantId) {
      const hit = filteredVariants.find((vr) => vr.id === selectedVariantId);
      if (hit) return hit;
    }
    return filteredVariants[0] ?? experiment.variants[0] ?? null;
  });

  const baseline = $derived.by(() => {
    if (selectedVariant) {
      const boardBase = experiment.variants.find(
        (vr) => vr.status === 'baseline' && vr.board === selectedVariant.board,
      );
      if (boardBase) return boardBase;
    }
    return (
      experiment.variants.find((vr) => vr.id === experiment.baselineId) ??
      experiment.variants.find((vr) => vr.status === 'baseline') ??
      null
    );
  });

  const baselineByPlayers = $derived.by(() => {
    const map = new Map<number, AblationPlayerCountRow>();
    for (const row of baseline?.byPlayerCount ?? []) {
      map.set(row.players, row);
    }
    return map;
  });

  const selectedIsBase = $derived(
    selectedVariant
      ? selectedVariant.id === experiment.baselineId || selectedVariant.status === 'baseline'
      : false,
  );
  const selectedStatusMeta = $derived(
    selectedVariant ? getAblationStatusMeta(selectedVariant.status) : null,
  );
  const selectedPillarRows = $derived(
    selectedVariant
      ? PILLARS.map((pillar) => {
          const val = selectedVariant.pillars[pillar.key];
          const baseVal = baseline?.pillars[pillar.key] ?? null;
          const diff = baseVal !== null ? val - baseVal : null;
          return { pillar, val, baseVal, diff };
        })
      : [],
  );
  const selectedPlayerRows = $derived(
    selectedVariant
      ? selectedVariant.byPlayerCount.map((row) => {
          const baseRow = baselineByPlayers.get(row.players) ?? null;
          const pDelta = baseRow !== null ? row.pareto - baseRow.pareto : null;
          return { row, pDelta };
        })
      : [],
  );
</script>

{#snippet seatStrip(row: AblationPlayerCountRow)}
  <div class={styles.seatStrip} aria-label={`${row.players}P physical seat win rates`}>
    {#each row.physicalSeatWrsPct as wr, idx (idx)}
      <div
        class={[
          styles.seatChip,
          Math.abs(wr - 100 / Math.max(1, row.players)) >= 8 && styles.isSeatSkewed,
        ]}
        title={`Seat ${idx + 1}: ${wr.toFixed(1)}% (${formatSignedDelta(wr - 100 / Math.max(1, row.players), 1)}pp vs fair ${(100 / Math.max(1, row.players)).toFixed(1)}%)`}
      >
        <span class={[styles.seatLabel, 'mono']}>S{idx + 1}</span>
        <span class={styles.seatTrack} aria-hidden="true">
          <i
            class={styles.seatFill}
            style:width={`${Math.min(100, Math.max(8, (wr / ((100 / Math.max(1, row.players)) * 1.8)) * 100)).toFixed(0)}%`}
          ></i>
        </span>
        <span class={[styles.seatVal, 'mono']}>{wr.toFixed(0)}%</span>
      </div>
    {/each}
  </div>
{/snippet}

{#snippet sortTh(colKey: AblationSortKey, label: string)}
  <th class="num" aria-sort={sortBy === colKey ? 'descending' : 'none'}>
    <button
      type="button"
      class={[styles.sortBtn, sortBy === colKey && styles.isSortActive]}
      onclick={() => onChangeSort(colKey)}
    >
      <span>{label}</span>
      {#if sortBy === colKey}
        <span class={styles.sortArrow} aria-hidden="true">
          {SORT_COLUMNS.find((c) => c.key === colKey)?.lowerIsBetter ? '↑' : '↓'}
        </span>
      {/if}
    </button>
  </th>
{/snippet}

{#if showBoardColumn}
  <FilterBar aria-label="Board filter">
    {#snippet meta()}
      {filteredVariants.length} of {experiment.variants.length} variants
    {/snippet}
    <SegmentedControl
      aria-label="Filter by board"
      value={boards.includes(boardFilter) ? boardFilter : 'all'}
      options={[
        { value: 'all', label: 'All boards' },
        ...boards.map((b) => ({ value: b, label: formatAblationBoard(b) })),
      ]}
      onchange={onChangeBoard}
    />
  </FilterBar>
{/if}

<Plate>
  <PlateHeader number="#01" title={experiment.title}>
    {#snippet controls()}
      <div class={styles.headerBadges}>
        <Badge tone="neutral">{`${filteredVariants.length} variants`}</Badge>
        <Badge tone="neutral">{`N=${experiment.gamesPerMatch}`}</Badge>
        <Badge tone="neutral">{experiment.model.replace(/\.laz$/, '')}</Badge>
      </div>
    {/snippet}
  </PlateHeader>

  <div class={[styles.baselineStrip, 'mono']}>
    <span class={styles.baselineTag}>Baseline</span>
    <span>{experiment.baselineLabel}</span>
  </div>

  <TableScroll>
    <DataTable interactive>
      <thead>
        <tr>
          <th>Variant</th>
          <th>Status</th>
          {#if showBoardColumn}
            <th>Board</th>
          {/if}
          {@render sortTh('pareto2to6', '2–6P')}
          {@render sortTh('deltaPareto2to6', 'Δ 2–6P')}
          {@render sortTh('pareto2to5', '2–5P')}
          <th class="num">Δ 2–5P</th>
          {@render sortTh('minPareto', 'Min P')}
          <th class="num">Skill</th>
          {@render sortTh('deltaSkill', 'Δ Skill')}
          {@render sortTh('seatSkew', 'Seat Skew')}
          <th class="num">MinHp</th>
          <th class="num">BT Spread</th>
          {@render sortTh('turns', 'Turns')}
        </tr>
      </thead>
      <tbody>
        {#each filteredVariants as vr (vr.id)}
          <tr
            class={[
              styles.clickableRow,
              (vr.id === experiment.baselineId || vr.status === 'baseline') && styles.isBaselineRow,
              selectedVariant?.id === vr.id && styles.isSelectedRow,
            ]}
            aria-selected={selectedVariant?.id === vr.id ? 'true' : 'false'}
            tabindex={0}
            onclick={() => onSelectVariant(vr.id)}
            onkeydown={(e) => {
              if (e.key === 'Enter' || e.key === ' ') {
                e.preventDefault();
                onSelectVariant(vr.id);
              }
            }}
          >
            <td class={styles.variantCell}>
              <strong>{vr.name}</strong>
              {#if !vr.hardGatePassed}
                <Badge tone="danger" title="Failed hard gate">Gate fail</Badge>
              {/if}
            </td>
            <td>
              <Badge tone={getAblationStatusMeta(vr.status).tone}>
                {getAblationStatusMeta(vr.status).label}
              </Badge>
            </td>
            {#if showBoardColumn}
              <td class="mono">{formatAblationBoard(vr.board)}</td>
            {/if}
            <td class="num mono"><strong>{vr.pareto2to6.toFixed(2)}</strong></td>
            <td class={['num mono', deltaClass(vr.deltaPareto2to6)]}>
              {vr.id === experiment.baselineId || vr.status === 'baseline'
                ? '—'
                : formatSignedDelta(vr.deltaPareto2to6)}
            </td>
            <td class="num mono">{vr.pareto2to5.toFixed(2)}</td>
            <td class={['num mono', deltaClass(vr.deltaPareto2to5)]}>
              {vr.id === experiment.baselineId || vr.status === 'baseline'
                ? '—'
                : formatSignedDelta(vr.deltaPareto2to5)}
            </td>
            <td class="num mono">{vr.minPareto.toFixed(2)}</td>
            <td class="num mono">{vr.pillars.skill.toFixed(1)}</td>
            <td class={['num mono', deltaClass(vr.deltaSkill)]}>
              {vr.id === experiment.baselineId || vr.status === 'baseline'
                ? '—'
                : formatSignedDelta(vr.deltaSkill, 1)}
            </td>
            <td class={['num mono', vr.metrics.maxSeatSkewPct >= 8.5 && styles.deltaNeg]}>
              {vr.metrics.maxSeatSkewPct.toFixed(1)}%
            </td>
            <td class="num mono">{vr.metrics.minPowerHandPlayRatio.toFixed(2)}</td>
            <td class="num mono">{vr.metrics.powerBtSpread.toFixed(2)}</td>
            <td class="num mono">{vr.metrics.avgTurns.toFixed(1)}</td>
          </tr>
        {/each}
      </tbody>
    </DataTable>
  </TableScroll>
</Plate>

{#if selectedVariant && selectedStatusMeta}
  <Plate>
    <PlateHeader number="#02" title={`Selected Variant · ${selectedVariant.name}`}>
      {#snippet controls()}
        <div class={styles.headerBadges}>
          <Badge tone={selectedStatusMeta.tone}>{selectedStatusMeta.label}</Badge>
          <Badge tone="neutral">{formatAblationBoard(selectedVariant.board)}</Badge>
          <Badge tone="neutral">{selectedVariant.category}</Badge>
          {#if !selectedIsBase}
            <Badge tone={selectedVariant.deltaPareto2to6 >= 0 ? 'accent' : 'danger'}>
              {`${formatSignedDelta(selectedVariant.deltaPareto2to6)} vs base`}
            </Badge>
          {/if}
        </div>
      {/snippet}
    </PlateHeader>

    <PlateBody>
      <div class={styles.detailGrid}>
        <div class={styles.detailCol}>
          <p class={styles.variantSummary}>{selectedVariant.summary}</p>

          <div class={styles.subSection}>
            <h3 class="eyebrow">Pillars vs. Baseline</h3>
            <div class={styles.pillarList}>
              {#each selectedPillarRows as pr (pr.pillar.key)}
                <div class={styles.pillarRow}>
                  <span class={styles.pillarLabel}>{pr.pillar.label}</span>
                  <div class={styles.pillarTrack} aria-hidden="true">
                    <div
                      class={styles.pillarFill}
                      style:width={`${Math.min(100, Math.max(0, pr.val)).toFixed(1)}%`}
                    ></div>
                    {#if pr.baseVal !== null && !selectedIsBase}
                      <i
                        class={styles.pillarBaseTick}
                        style:left={`${Math.min(100, Math.max(0, pr.baseVal)).toFixed(1)}%`}
                      ></i>
                    {/if}
                  </div>
                  <span class={[styles.pillarNums, 'mono']}>
                    <strong>{pr.val.toFixed(1)}</strong>
                    {#if pr.diff !== null && !selectedIsBase}
                      <span class={deltaClass(pr.diff)}>{formatSignedDelta(pr.diff, 1)}</span>
                    {/if}
                  </span>
                </div>
              {/each}
            </div>
          </div>

          <div class={styles.subSection}>
            <h3 class="eyebrow">Telemetry</h3>
            <DefinitionGrid columns={3}>
              <DefinitionItem label="Exp − Clb Rank">
                <span class="mono">{selectedVariant.metrics.expMinusClbRank.toFixed(3)}</span>
              </DefinitionItem>
              <DefinitionItem label="Max Seat Skew">
                <span
                  class={['mono', selectedVariant.metrics.maxSeatSkewPct >= 8.5 && styles.deltaNeg]}
                >
                  {selectedVariant.metrics.maxSeatSkewPct.toFixed(1)}%
                </span>
              </DefinitionItem>
              <DefinitionItem label="Min Power Play">
                <span class="mono">
                  {selectedVariant.metrics.minPowerHandPlayRatio.toFixed(2)}
                </span>
              </DefinitionItem>
              <DefinitionItem label="Power BT Spread">
                <span class="mono">{selectedVariant.metrics.powerBtSpread.toFixed(2)}</span>
              </DefinitionItem>
              <DefinitionItem label="Late Lead Changes">
                <span class="mono">{selectedVariant.metrics.avgLateLeadChanges.toFixed(2)}</span>
              </DefinitionItem>
              <DefinitionItem label="2nd-Half Close">
                <span class="mono">{selectedVariant.metrics.secondHalfClosePct.toFixed(1)}%</span>
              </DefinitionItem>
              <DefinitionItem label="Runner-Up Margin">
                <span class="mono">{selectedVariant.metrics.avgRunnerUpMargin.toFixed(2)}</span>
              </DefinitionItem>
              <DefinitionItem label="Endowment Loss">
                <span class="mono">{selectedVariant.metrics.endowmentLossPct.toFixed(1)}%</span>
              </DefinitionItem>
              <DefinitionItem label="Avg Turns">
                <span class="mono">{selectedVariant.metrics.avgTurns.toFixed(1)}</span>
              </DefinitionItem>
            </DefinitionGrid>
          </div>
        </div>

        <div class={styles.detailCol}>
          <h3 class="eyebrow">Player-Count Breakdown &amp; Physical Seat Win Rates</h3>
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
                {#each selectedPlayerRows as pr (pr.row.players)}
                  <tr>
                    <td class="mono"><strong>{pr.row.players}P</strong></td>
                    <td class="num mono">{pr.row.target}</td>
                    <td class="num mono"><strong>{pr.row.pareto.toFixed(2)}</strong></td>
                    <td class={['num mono', pr.pDelta !== null && deltaClass(pr.pDelta)]}>
                      {selectedIsBase || pr.pDelta === null ? '—' : formatSignedDelta(pr.pDelta)}
                    </td>
                    <td class="num mono">{pr.row.skill.toFixed(1)}</td>
                    <td class={['num mono', pr.row.maxSeatSkewPct >= 8.5 && styles.deltaNeg]}>
                      {pr.row.maxSeatSkewPct.toFixed(1)}%
                    </td>
                    <td class="num mono">{pr.row.avgTurns.toFixed(1)}</td>
                    <td>{@render seatStrip(pr.row)}</td>
                  </tr>
                {/each}
              </tbody>
            </DataTable>
          </TableScroll>
        </div>
      </div>
    </PlateBody>
  </Plate>
{/if}

{#if experiment.keyTakeaways.length > 0}
  <Plate>
    <PlateHeader number="#03" title="Key Takeaways" />
    <PlateBody>
      <ul class={styles.takeawayList}>
        {#each experiment.keyTakeaways as line (line)}
          <li>{line}</li>
        {/each}
      </ul>
    </PlateBody>
  </Plate>
{/if}
