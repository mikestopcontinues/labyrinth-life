import { createMemo, For, Show } from 'solid-js';
import { cx } from '~/lib/client/cx';
import { aiMetricValue, bggRatingValue, classifyConfidence } from '~/lib/domain/landscape';
import { formatRulesetLines, type RulesetDisplayToken } from '~/lib/domain/ruleset';
import type { JointRecord } from '~/lib/domain/schemas';
import {
  formatTargetVector,
  hasActiveTargetAtBound,
  monotonicDirectionLabel,
} from '~/lib/domain/targetOverrides';
import { Badge, DataTable, LowConfMark, Plate, PlateHeader, PowerSwatch, TableScroll } from '~/ui';
import styles from '../RulesPage.module.css';

function RulesetTokenLine(props: { tokens: readonly RulesetDisplayToken[]; primary?: boolean }) {
  return (
    <span data-rule-line="" class={cx(styles.ruleLine, props.primary && styles.ruleLinePrimary)}>
      <For each={props.tokens} keyed={(t) => `${t.text}:${t.swatch ?? ''}`}>
        {(tok, idx) => (
          <>
            <Show when={idx() > 0}>
              <span class={styles.ruleSep} aria-hidden="true">
                ·
              </span>
            </Show>
            <span class={styles.ruleTok}>
              <Show when={tok().swatch}>{(sw) => <PowerSwatch color={sw()} />}</Show>
              <span>{tok().text}</span>
            </span>
          </>
        )}
      </For>
    </span>
  );
}

export interface TopTradeoffsPlateProps {
  frontier: readonly JointRecord[];
  selectedKey: string;
  hasDecoupledTargets: boolean;
  hrefForKey: (key: string) => string;
  onSelect: (key: string) => void;
}

export function TopTradeoffsPlate(props: TopTradeoffsPlateProps) {
  return (
    <Plate>
      <PlateHeader number="#02" title="Top Trade-Off Rulesets" />
      <TableScroll>
        <DataTable interactive>
          <thead>
            <tr>
              <th>#</th>
              <th>Ruleset</th>
              <Show when={props.hasDecoupledTargets}>
                <th
                  class="num"
                  title="Independently optimized 2P–5P point targets for each ruleset"
                >
                  Targets (2P–5P)
                </th>
              </Show>
              <th class="num">AI (2P–5P)</th>
              <th class="num">Games</th>
              <th class="num">BGG</th>
              <th class="num">Setbacks</th>
              <th class="num">Teach</th>
            </tr>
          </thead>
          <tbody>
            <For each={props.frontier} keyed={(r) => r.key}>
              {(r, i) => (
                <tr
                  class={cx(r().key === props.selectedKey && 'is-selected')}
                  onClick={(ev) => {
                    if (ev.metaKey || ev.ctrlKey || ev.shiftKey || ev.altKey) return;
                    if (ev.target instanceof Element && ev.target.closest('a, button')) return;
                    props.onSelect(r().key);
                  }}
                >
                  <td class="mono">{i() + 1}</td>
                  <td>
                    {(() => {
                      const lines = createMemo(() => formatRulesetLines(r().axes));
                      return (
                        <a
                          href={props.hrefForKey(r().key)}
                          class={styles.rowLink}
                          onClick={(ev) => {
                            if (ev.metaKey || ev.ctrlKey || ev.shiftKey || ev.altKey) return;
                            ev.preventDefault();
                            props.onSelect(r().key);
                          }}
                        >
                          <span class={styles.ruleLines}>
                            <RulesetTokenLine tokens={lines().turn} primary />
                            <RulesetTokenLine tokens={lines().hazardsVoid} />
                            <RulesetTokenLine tokens={lines().powersEndgame} />
                          </span>
                        </a>
                      );
                    })()}
                  </td>
                  <Show when={props.hasDecoupledTargets}>
                    <td class="num mono">
                      <Show when={r().bayes?.targetOpt} fallback="—">
                        {(opt) => (
                          <span
                            title={`Optimal: ${formatTargetVector(opt().optimal)} · Monotonic (${monotonicDirectionLabel(opt().monotonic)}): ${formatTargetVector(opt().monotonic)}`}
                          >
                            {formatTargetVector(opt().optimal)}
                            <Show when={hasActiveTargetAtBound(opt())}>
                              {' '}
                              <Badge tone="caution">bound</Badge>
                            </Show>
                          </span>
                        )}
                      </Show>
                    </td>
                  </Show>
                  <td class="num">
                    <strong>{aiMetricValue(r()).toFixed(2)}</strong>
                  </td>
                  <td class="num">
                    <Show when={classifyConfidence(r()) !== 'confident'} fallback={r().ai.avgN}>
                      <LowConfMark
                        title={
                          classifyConfidence(r()) === 'estimated'
                            ? 'Low confidence (predicted, 0 games tested)'
                            : `Low confidence (${r().ai.avgN} games tested)`
                        }
                      />{' '}
                      {r().ai.avgN}
                    </Show>
                  </td>
                  <td class="num">
                    <strong>{bggRatingValue(r()).toFixed(3)}</strong>
                  </td>
                  <td class="num">{r().ai.lossPct.toFixed(1)}%</td>
                  <td class="num">{r().audience.teachMin.toFixed(1)}m</td>
                </tr>
              )}
            </For>
          </tbody>
        </DataTable>
      </TableScroll>
    </Plate>
  );
}
