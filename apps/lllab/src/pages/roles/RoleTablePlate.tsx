import { createMemo, For, Show } from 'solid-js';
import { TIER_LABEL, type RoleItem, type WritersRoomOption } from '~/lib/client/roleStudioState';
import { POWER_HUES } from '~/lib/domain/ruleset';
import { DataTable, Plate, PowerSwatch, TableScroll } from '~/ui';
import styles from '../RolesPage.module.css';

export interface RoleTablePlateProps {
  readonly roleIds: readonly string[];
  readonly roleById: ReadonlyMap<string, RoleItem>;
  readonly baselineRankMap: ReadonlyMap<string, number>;
  readonly getActiveOption: (role: RoleItem) => WritersRoomOption | null;
  readonly getActiveText: (role: RoleItem) => string;
  readonly getActiveTier: (role: RoleItem) => string;
  readonly isQueued: (role: RoleItem) => boolean;
  readonly onToggleQueue: (role: RoleItem) => void;
  readonly onOpenCardInGrid: (cardId: string) => void;
}

export function RoleTablePlate(props: RoleTablePlateProps) {
  return (
    <Plate>
      <TableScroll class={styles.tblScroll}>
        <DataTable interactive>
          <thead>
            <tr>
              <th class={styles.tblQueueCol}>Queue</th>
              <th class="num">#</th>
              <th>ID</th>
              <th>Active Card Text</th>
              <th>Powers</th>
              <th>Tier</th>
              <th class="num">Score</th>
              <th class="num">Grok</th>
              <th class="num">Fable</th>
              <th class="num">Astra</th>
              <th class="num">Carbon</th>
              <th class="num" title="Playtest / player-appeal decision model score">
                Playtest
              </th>
              <th class="num">Punch</th>
              <th class="num">Appeal</th>
              <th class="num" title="How many of 4 reviewers flagged this role for rewrite">
                Flagged
              </th>
              <th class="num" title="Minimum text clearance from card borders">
                Margin
              </th>
            </tr>
          </thead>
          <tbody>
            <For each={props.roleIds}>
              {(roleId) => {
                const role = createMemo(() => props.roleById.get(roleId));
                return (
                  <Show when={role()}>
                    {(r) => {
                      const currentOpt = () => props.getActiveOption(r());
                      const tier = () => props.getActiveTier(r());
                      return (
                        <tr
                          onClick={() => props.onOpenCardInGrid(roleId)}
                          title={`Click to open ${r().flatName} in Cards view`}
                        >
                          <td class={styles.tblQueueCell} onClick={(e) => e.stopPropagation()}>
                            <label class={styles.tblQueueLabel}>
                              <input
                                type="checkbox"
                                id={`tbl-queue-${roleId}`}
                                name={`tbl-queue-${roleId}`}
                                checked={props.isQueued(r())}
                                onChange={() => props.onToggleQueue(r())}
                                aria-label={`Queue ${roleId}`}
                              />
                            </label>
                          </td>
                          <td class="num mono">
                            {props.baselineRankMap.get(roleId) ?? r().deckRank}
                          </td>
                          <td class="mono">{roleId}</td>
                          <td>
                            <strong>{props.getActiveText(r()).replaceAll('\n', ' ')}</strong>
                          </td>
                          <td>
                            <span class={styles.powsInline}>
                              <For each={r().powers}>
                                {(p) => (
                                  <span class={styles.powCell}>
                                    <PowerSwatch color={POWER_HUES[p] ?? '#ccc'} />
                                    <span class="mono">{p}</span>
                                  </span>
                                )}
                              </For>
                            </span>
                          </td>
                          <td class="mono">{TIER_LABEL[tier()] ?? tier()}</td>
                          <td class="num">
                            <strong>
                              {(currentOpt()?.composite100 ?? r().deckComposite100).toFixed(1)}
                            </strong>
                          </td>
                          <td class="num">
                            {(currentOpt()?.raw10?.grok ?? r().raw10.grok).toFixed(1)}
                          </td>
                          <td class="num">
                            {(currentOpt()?.raw10?.fable ?? r().raw10.fable).toFixed(1)}
                          </td>
                          <td class="num">
                            {(currentOpt()?.raw10?.astra ?? r().raw10.astra).toFixed(1)}
                          </td>
                          <td class="num">
                            {(currentOpt()?.raw10?.carbon ?? r().raw10.carbon).toFixed(1)}
                          </td>
                          <td class="num">
                            {(currentOpt()?.raw10?.decision2 ?? r().raw10.decision2).toFixed(1)}
                          </td>
                          <td class="num">
                            {(currentOpt()?.meanPunch10 ?? r().meanPunch10).toFixed(1)}
                          </td>
                          <td class="num">
                            {(currentOpt()?.meanAppeal10 ?? r().meanAppeal10).toFixed(1)}
                          </td>
                          <td class="num">{r().iterateVotesOutOf4}/4</td>
                          <td class="num">
                            {(currentOpt()?.minClearanceMm ?? r().minClearanceMm).toFixed(2)}mm
                          </td>
                        </tr>
                      );
                    }}
                  </Show>
                );
              }}
            </For>
          </tbody>
        </DataTable>
      </TableScroll>
    </Plate>
  );
}
