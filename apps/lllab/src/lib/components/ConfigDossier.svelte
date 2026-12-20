<script lang="ts">
  import { ArrowRight, Pin } from '@lucide/svelte';
  import PlayerCountStrip from './PlayerCountStrip.svelte';
  import { COHORT_ORDER, getCohortMeta } from '$lib/domain/cohorts';
  import { diffAxes, formatSigned } from '$lib/domain/landscape';
  import { formatAxisValue, formatCompactAxisValue, isZeroTensionHazard, POWER_HUES } from '$lib/domain/ruleset';
  import type { JointRecord } from '$lib/domain/schemas';

  interface Props {
    record: JointRecord;
    baseline?: JointRecord | null;
    exploreHref?: string;
    onPin?: () => void;
    compact?: boolean;
  }

  let { record, baseline = null, exploreHref, onPin, compact = false }: Props = $props();

  const isBaseline = $derived(baseline?.key === record.key);
  const diff = $derived(baseline && !isBaseline ? diffAxes(baseline, record) : []);

  const orderedCohorts = $derived.by(() => {
    const map = new Map(record.audience.cohorts.map((c) => [c.id, c]));
    const baseMap = new Map((baseline?.audience.cohorts ?? []).map((c) => [c.id, c]));
    return COHORT_ORDER.map((id) => {
      const c = map.get(id);
      if (!c) return null;
      const b = baseMap.get(id);
      return {
        ...c,
        meta: getCohortMeta(id),
        delta: b && !isBaseline ? c.bgg - b.bgg : null,
      };
    }).filter((x): x is NonNullable<typeof x> => x !== null);
  });

  function dClass(val: number | null, lowerGood = false): string {
    if (val === null || Math.abs(val) < 0.005) return 'delta-flat';
    const good = lowerGood ? val < 0 : val > 0;
    return good ? 'delta-pos' : 'delta-neg';
  }
</script>

<aside class="dossier plate" aria-label="Selected ruleset dossier">
  <header class="dos-head">
    <div class="dos-eyebrow-row">
      <span class="eyebrow">Selected Dossier</span>
      <div class="dos-tags">
        {#if record.jointParetoStd}
          <span class="mark-tag mark-tag-select">Joint Pareto</span>
        {/if}
        {#if isZeroTensionHazard(record.axes.hazards)}
          <span class="mark-tag mark-tag-caution">No tension floor</span>
        {/if}
        {#if record.ai.avgN <= 36}
          <span class="mark-tag mark-tag-caution">N={record.ai.avgN} unconfirmed</span>
        {:else}
          <span class="mark-tag">N={record.ai.avgN}</span>
        {/if}
        {#if !record.coherent}
          <span class="mark-tag mark-tag-caution">Incoherent</span>
        {:else if !record.okAll}
          <span class="mark-tag mark-tag-caution">Gate fail</span>
        {/if}
      </div>
    </div>

    <h3 class="dos-title">
      {formatAxisValue('board', record.axes.board)} · {formatAxisValue('turn_order', record.axes.turn_order)}
    </h3>
    <div class="dos-rule-summary mono">
      <span>{formatCompactAxisValue('hazards', record.axes.hazards)}</span>
      <span>{record.axes.void_rule}</span>
      <span>{formatCompactAxisValue('hazard_move', record.axes.hazard_move)}</span>
      {#if (record.axes.target_offset ?? 0) !== 0}
        <span>T{record.axes.target_offset! > 0 ? `+${record.axes.target_offset}` : record.axes.target_offset}</span>
      {/if}
      {#if record.axes.know_how_override}
        <span>KH:{record.axes.know_how_override}</span>
      {/if}
    </div>

    <div class="dos-powers">
      {#if record.axes.sanctuary_slot !== 'none'}
        <span class="pow-item">
          <i class="power-swatch" style:background={POWER_HUES[record.axes.sanctuary_slot]}></i>
          <span>Sanc→{formatAxisValue('sanctuary_slot', record.axes.sanctuary_slot)}</span>
        </span>
      {/if}
      <span class="pow-item">
        <i class="power-swatch" style:background={POWER_HUES.luck}></i>
        <span>Luck: {formatAxisValue('luck', record.axes.luck)}</span>
      </span>
      <span class="pow-item">
        <i class="power-swatch" style:background={POWER_HUES.command}></i>
        <span>Cmd: {formatAxisValue('command', record.axes.command)}</span>
      </span>
    </div>
  </header>

  <section class="dos-section">
    <div class="metric-table">
      <div class="mt-row">
        <span>AI EB246 <em class="mt-sub">raw {record.ai.raw.toFixed(1)}</em></span>
        <span class="num mono">
          <strong>{record.ai.eb246.toFixed(2)}</strong>
          {#if baseline && !isBaseline}
            <span class={dClass(record.ai.eb246 - baseline.ai.eb246)}>
              {formatSigned(record.ai.eb246 - baseline.ai.eb246, 2)}
            </span>
          {/if}
        </span>
      </div>
      <div class="mt-row">
        <span>BGG Coalition <em class="mt-sub">core {record.audience.coreBgg.toFixed(2)}</em></span>
        <span class="num mono">
          <strong>{record.audience.coalition.toFixed(3)}</strong>
          {#if baseline && !isBaseline}
            <span class={dClass(record.audience.coalition - baseline.audience.coalition)}>
              {formatSigned(record.audience.coalition - baseline.audience.coalition, 3)}
            </span>
          {/if}
        </span>
      </div>
      <div class="mt-row">
        <span>Loss / Sting <em class="mt-sub">LA {record.audience.lossAversion.toFixed(3)}</em></span>
        <span class="num mono">
          {record.ai.lossPct.toFixed(1)}%
          {#if baseline && !isBaseline}
            <span class={dClass(record.ai.lossPct - baseline.ai.lossPct, true)}>
              {formatSigned(record.ai.lossPct - baseline.ai.lossPct, 1)}
            </span>
          {/if}
        </span>
      </div>
      <div class="mt-row">
        <span>Teach / Time <em class="mt-sub">wt {record.audience.weight.toFixed(2)}</em></span>
        <span class="num mono">
          {record.audience.teachMin.toFixed(1)}m · {record.audience.playTimeMin}m
        </span>
      </div>
      <div class="mt-row">
        <span>Turns / p95 / SD</span>
        <span class="num mono">
          {record.ai.turns.toFixed(1)} / {record.ai.p95.toFixed(0)} / {record.ai.sdPct.toFixed(1)}%
        </span>
      </div>
      <div class="mt-row">
        <span>DE dodge / Live void</span>
        <span class="num mono">
          {record.ai.ded.toFixed(2)} / {record.ai.vl.toFixed(2)}
        </span>
      </div>
    </div>

    <div class="pillars-bar">
      <div class="pillar">
        <span class="eyebrow">Skill</span>
        <span class="mono">{record.ai.skill.toFixed(1)}</span>
      </div>
      <div class="pillar">
        <span class="eyebrow">Pace</span>
        <span class="mono">{record.ai.pacing.toFixed(1)}</span>
      </div>
      <div class="pillar">
        <span class="eyebrow">Arc</span>
        <span class="mono">{record.ai.arc.toFixed(1)}</span>
      </div>
      <div class="pillar">
        <span class="eyebrow">Fair</span>
        <span class="mono">{record.ai.fairness.toFixed(1)}</span>
      </div>
    </div>
  </section>

  {#if diff.length > 0 && baseline}
    <section class="dos-section diff-box">
      <span class="eyebrow">Changes vs. pinned baseline ({diff.length})</span>
      <ul class="diff-list">
        {#each diff as d (d.axis)}
          <li>
            <span class="diff-axis">{d.label}</span>
            <span class="mono diff-vals">
              {formatCompactAxisValue(d.axis, d.baseVal)} → <strong>{formatCompactAxisValue(d.axis, d.candVal)}</strong>
            </span>
          </li>
        {/each}
      </ul>
    </section>
  {/if}

  <section class="dos-section">
    <div class="sec-head">
      <span class="eyebrow">2P–6P Player Poll & AI</span>
      <span class="mono sec-sub">{record.audience.bestAt}</span>
    </div>
    <PlayerCountStrip {record} {baseline} />
  </section>

  {#if !compact}
    <section class="dos-section">
      <div class="sec-head">
        <span class="eyebrow">6-Cohort BGG Forecast</span>
        <span class="mono sec-sub">bounce {record.audience.churnPct.toFixed(1)}%</span>
      </div>
      <div class="cohorts">
        {#each orderedCohorts as c (c.id)}
          {@const w = Math.max(4, Math.min(100, ((c.bgg - 4.5) / 4.2) * 100))}
          <div class="cohort-row">
            <span class="cohort-name" title={c.meta.roleLabel}>{c.meta.shortName}</span>
            <div class="cohort-track">
              <span
                class="cohort-fill"
                class:is-guard={c.meta.role === 'guardrail'}
                style:width="{w}%"
              ></span>
            </div>
            <span class="num mono cohort-val">
              {c.bgg.toFixed(2)}
              {#if c.delta !== null && Math.abs(c.delta) >= 0.01}
                <span class={dClass(c.delta)}>{formatSigned(c.delta, 2)}</span>
              {/if}
            </span>
          </div>
        {/each}
      </div>
    </section>
  {/if}

  {#if record.audience.frictions.length > 0}
    <section class="dos-section friction-box">
      <span class="eyebrow">Audience Friction Notes</span>
      <ul class="friction-list">
        {#each record.audience.frictions as f (f)}
          <li>{f}</li>
        {/each}
      </ul>
    </section>
  {/if}

  {#if exploreHref || onPin}
    <footer class="dos-foot">
      {#if onPin}
        <button type="button" class="btn" class:btn-baseline={isBaseline} onclick={onPin}>
          <Pin size={12} strokeWidth={1.8} />
          <span>{isBaseline ? 'Pinned baseline' : 'Pin baseline'}</span>
        </button>
      {/if}
      {#if exploreHref}
        <a href={exploreHref} class="btn btn-active">
          <span>Explore neighbors</span>
          <ArrowRight size={13} strokeWidth={1.9} />
        </a>
      {/if}
    </footer>
  {/if}
</aside>

<style>
  .dossier {
    display: flex;
    flex-direction: column;
    min-width: 0;
    width: 100%;
    overflow: hidden;
  }

  .dos-head {
    padding: 14px 16px 12px;
    border-bottom: 1px solid var(--border-subtle);
    display: grid;
    gap: 8px;
    min-width: 0;
  }

  .dos-eyebrow-row {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: wrap;
  }

  .dos-tags {
    display: flex;
    gap: 4px;
    flex-wrap: wrap;
  }

  .dos-title {
    font-size: 15px;
    font-weight: 600;
    line-height: 1.25;
  }

  .dos-rule-summary {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 10px;
    font-size: 11px;
    color: var(--ink-muted);
  }

  .dos-powers {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
    font-size: 11px;
    color: var(--ink-muted);
  }

  .pow-item {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }

  .dos-section {
    padding: 11px 16px;
    border-bottom: 1px solid var(--border-subtle);
    display: grid;
    gap: 8px;
  }

  .dos-section:last-of-type {
    border-bottom: 0;
  }

  .metric-table {
    display: grid;
  }

  .mt-row {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 12px;
    padding: 4px 0;
    border-bottom: 1px solid var(--border-subtle);
    font-size: 12px;
  }

  .mt-row:last-child {
    border-bottom: 0;
  }

  .mt-sub {
    font-style: normal;
    font-family: var(--font-mono);
    font-size: 10.5px;
    color: var(--ink-subtle);
    margin-left: 4px;
  }

  .pillars-bar {
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    border: 1px solid var(--border-subtle);
    background: var(--surface-soft);
  }

  .pillar {
    display: grid;
    justify-items: center;
    padding: 6px 4px;
    border-right: 1px solid var(--border-subtle);
    font-size: 12.5px;
    font-weight: 600;
  }

  .pillar:last-child {
    border-right: 0;
  }

  .diff-box {
    background: var(--accent-baseline-soft);
  }

  .diff-list {
    margin: 0;
    padding: 0;
    list-style: none;
    display: grid;
    gap: 3px;
    font-size: 11.5px;
  }

  .diff-list li {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    align-items: baseline;
    gap: 8px;
  }

  .diff-axis {
    color: var(--ink-muted);
    white-space: nowrap;
  }

  .diff-vals {
    text-align: right;
    overflow-wrap: anywhere;
    font-size: 11px;
  }

  .sec-head {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 8px;
    flex-wrap: wrap;
  }

  .sec-sub {
    font-size: 10px;
    color: var(--ink-subtle);
    overflow-wrap: anywhere;
  }

  .cohorts {
    display: grid;
    gap: 5px;
  }

  .cohort-row {
    display: grid;
    grid-template-columns: minmax(96px, 120px) minmax(44px, 1fr) 72px;
    align-items: center;
    gap: 8px;
    font-size: 11.5px;
    min-width: 0;
  }

  .cohort-name {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    color: var(--ink-muted);
  }

  .cohort-track {
    height: 7px;
    background: var(--board-bg);
    border-radius: 1px;
    overflow: hidden;
  }

  .cohort-fill {
    display: block;
    height: 100%;
    background: var(--ink-primary);
  }

  .cohort-fill.is-guard {
    background: #879397;
  }

  .cohort-val {
    font-size: 11px;
  }

  .friction-box {
    background: var(--accent-caution-soft);
  }

  .friction-list {
    margin: 0;
    padding-left: 16px;
    font-size: 11.5px;
    color: var(--accent-caution);
    display: grid;
    gap: 3px;
  }

  .dos-foot {
    margin-top: auto;
    padding: 10px 16px;
    border-top: 1px solid var(--border-subtle);
    background: var(--surface-soft);
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }
</style>
