import type { EChartsCoreOption } from 'echarts/core';
import { createMemo, For, Show } from 'solid-js';
import { cx } from '~/lib/client/cx';
import { EChart } from '~/lib/components/EChart';
import { formatSignedDelta, type CqrCounterfactual } from '~/lib/domain/ablations';
import { escapeHtml } from '~/lib/domain/html';
import { Badge, DataTable, Plate, PlateFooter, PlateHeader, TableScroll } from '~/ui';
import styles from '../AblationsPage.module.css';

function deltaClass(value: number, invert = false): string | undefined {
  if (Math.abs(value) < 0.005) return styles.deltaFlat;
  const good = invert ? value < 0 : value > 0;
  return good ? styles.deltaPos : styles.deltaNeg;
}

export interface CqrCounterfactualViewProps {
  experiment: CqrCounterfactual;
}

export function CqrCounterfactualView(props: CqrCounterfactualViewProps) {
  const chartOption = createMemo<EChartsCoreOption>(() => {
    const scenarios = props.experiment.scenarios;
    const names = scenarios.map((s) => s.name);
    const allBounds = scenarios.flatMap((s) => [s.cqr80[0], s.cqr80[1], s.cqrBgg]);
    const xMin = Math.floor((Math.min(...allBounds, 6.8) - 0.05) * 10) / 10;
    const xMax = Math.ceil((Math.max(...allBounds, 7.9) + 0.05) * 10) / 10;

    return {
      animation: false,
      backgroundColor: 'transparent',
      grid: { left: 230, right: 32, top: 32, bottom: 34 },
      tooltip: {
        trigger: 'axis',
        axisPointer: { type: 'shadow' },
        backgroundColor: '#ffffff',
        borderColor: '#1a1e1d',
        borderWidth: 1,
        textStyle: {
          color: '#1a1e1d',
          fontSize: 11.5,
          fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace',
        },
        formatter: (raw: unknown) => {
          const arr = Array.isArray(raw) ? raw : [];
          const first = arr[0];
          const idx =
            typeof first === 'object' &&
            first !== null &&
            'dataIndex' in first &&
            typeof first.dataIndex === 'number'
              ? first.dataIndex
              : -1;
          const sc = idx >= 0 ? scenarios[idx] : null;
          if (!sc) return '';
          return `<strong>${escapeHtml(sc.name)}</strong><br/>CQR BGG: <strong>${sc.cqrBgg.toFixed(3)}</strong> (${escapeHtml(formatSignedDelta(sc.deltaBgg, 3))})<br/>80% CI: [${sc.cqr80[0].toFixed(3)}, ${sc.cqr80[1].toFixed(3)}]<br/>P ≥ 7.50: ${sc.probBgg750Pct.toFixed(1)}% · P ≥ 7.85: ${sc.probBgg785Pct.toFixed(1)}%`;
        },
      },
      xAxis: {
        type: 'value',
        name: 'Projected BGG Rating (CQR v3)',
        nameLocation: 'middle',
        nameGap: 22,
        nameTextStyle: { color: '#5a605e', fontSize: 10.5 },
        min: xMin,
        max: xMax,
        axisLine: { lineStyle: { color: '#bec3c1' } },
        splitLine: { lineStyle: { color: '#ecefed' } },
        axisLabel: {
          color: '#5a605e',
          fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace',
          fontSize: 10.5,
          formatter: (val: number) => val.toFixed(2),
        },
      },
      yAxis: {
        type: 'category',
        inverse: true,
        data: names,
        axisLine: { lineStyle: { color: '#bec3c1' } },
        axisTick: { show: false },
        axisLabel: {
          color: '#1a1e1d',
          fontSize: 11.5,
          width: 215,
          overflow: 'truncate',
        },
      },
      series: [
        {
          name: '80% CI Low',
          type: 'bar',
          stack: 'ci80',
          barWidth: 8,
          silent: true,
          itemStyle: { color: 'transparent' },
          data: scenarios.map((s) => Number(s.cqr80[0].toFixed(3))),
        },
        {
          name: '80% CI',
          type: 'bar',
          stack: 'ci80',
          barWidth: 8,
          itemStyle: { color: '#b7ced9', borderRadius: 2 },
          data: scenarios.map((s) => Number((s.cqr80[1] - s.cqr80[0]).toFixed(3))),
        },
        {
          name: 'CQR BGG',
          type: 'scatter',
          symbolSize: 10,
          z: 5,
          itemStyle: { color: '#1b5e7a', borderColor: '#ffffff', borderWidth: 1.5 },
          data: scenarios.map((s, i) => [Number(s.cqrBgg.toFixed(3)), i]),
          markLine: {
            silent: true,
            animation: false,
            symbol: ['none', 'none'],
            lineStyle: { color: '#8a4f1f', type: 'dashed', width: 1.2 },
            label: {
              formatter: '7.50',
              position: 'start',
              rotate: 0,
              distance: 6,
              color: '#8a4f1f',
              backgroundColor: '#f6efe2',
              borderColor: '#d9c5a3',
              borderWidth: 1,
              borderRadius: 2,
              padding: [1, 4],
              fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace',
              fontSize: 10,
            },
            data: [{ xAxis: 7.5 }],
          },
        },
      ],
    };
  });

  return (
    <Plate>
      <PlateHeader
        number="#01"
        title={props.experiment.title}
        controls={
          <div class={styles.headerBadges}>
            <Badge tone="neutral">{`${props.experiment.scenarios.length} scenarios`}</Badge>
            <Badge tone="neutral">{`Champion EB5 ${props.experiment.championEb5.toFixed(2)}`}</Badge>
          </div>
        }
      />

      <div class={styles.cqrChartPad}>
        <EChart
          option={chartOption()}
          height="230px"
          ariaLabel="Box framing CQR v3 projected BGG rating and 80% confidence intervals"
        />
      </div>

      <TableScroll>
        <DataTable>
          <thead>
            <tr>
              <th>Scenario</th>
              <th class="num">CQR BGG</th>
              <th class="num">Δ BGG</th>
              <th class="num">Ridge</th>
              <th class="num">80% CI</th>
              <th class="num">90% CI</th>
              <th class="num">P ≥ 7.50</th>
              <th class="num">P ≥ 7.85</th>
              <th>Note</th>
            </tr>
          </thead>
          <tbody>
            <For each={props.experiment.scenarios} keyed={(sc) => sc.id}>
              {(sc, idx) => {
                const isBase = () => idx() === 0 && Math.abs(sc().deltaBgg) < 0.0005;
                return (
                  <tr class={cx(isBase() && styles.isBaselineRow)}>
                    <td class={styles.scenarioName}>
                      <strong>{sc().name}</strong>
                    </td>
                    <td class="num mono">
                      <strong>{sc().cqrBgg.toFixed(3)}</strong>
                    </td>
                    <td class={cx('num mono', deltaClass(sc().deltaBgg))}>
                      {isBase() ? '—' : formatSignedDelta(sc().deltaBgg, 3)}
                    </td>
                    <td class="num mono">{sc().cqrRidgeBgg.toFixed(3)}</td>
                    <td class="num mono">
                      [{sc().cqr80[0].toFixed(2)}, {sc().cqr80[1].toFixed(2)}]
                    </td>
                    <td class="num mono">
                      [{sc().cqr90[0].toFixed(2)}, {sc().cqr90[1].toFixed(2)}]
                    </td>
                    <td class="num mono">{sc().probBgg750Pct.toFixed(1)}%</td>
                    <td class="num mono">{sc().probBgg785Pct.toFixed(1)}%</td>
                    <td class={styles.noteCell}>{sc().note}</td>
                  </tr>
                );
              }}
            </For>
          </tbody>
        </DataTable>
      </TableScroll>

      <Show when={props.experiment.caveat}>
        <PlateFooter>
          <div class={styles.caveatNote}>{props.experiment.caveat}</div>
        </PlateFooter>
      </Show>
    </Plate>
  );
}
