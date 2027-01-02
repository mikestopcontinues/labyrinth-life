<script lang="ts">
  import {
    countActiveCriticVoters,
    TIER_LABEL,
    type RoleItem,
    type WritersRoomOption,
  } from '~/lib/client/roleStudioState';
  import { POWER_HUES } from '~/lib/domain/ruleset';
  import { DataTable, Plate, PowerSwatch, TableScroll } from '~/ui';
  import styles from '../RolesPage.module.css';

  interface Props {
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

  let {
    roleIds,
    roleById,
    baselineRankMap,
    getActiveOption,
    getActiveText,
    getActiveTier,
    isQueued,
    onToggleQueue,
    onOpenCardInGrid,
  }: Props = $props();

  const rows = $derived.by(() =>
    roleIds.flatMap((roleId) => {
      const role = roleById.get(roleId);
      if (!role) return [];
      const opt = getActiveOption(role);
      const tier = getActiveTier(role);
      const optRaw = opt?.raw10;
      const grokVal = optRaw ? optRaw.grok : role.raw10.grok;
      const carbonVal = optRaw ? optRaw.carbon : role.raw10.carbon;
      return [
        {
          roleId,
          role,
          opt,
          tierLabel: TIER_LABEL[tier] ?? tier,
          rank: baselineRankMap.get(roleId) ?? role.deckRank,
          text: getActiveText(role).replaceAll('\n', ' '),
          queued: isQueued(role),
          grokText: grokVal !== undefined ? grokVal.toFixed(1) : '—',
          fableText: (optRaw?.fable ?? role.raw10.fable).toFixed(1),
          astraText: (optRaw?.astra ?? role.raw10.astra).toFixed(1),
          carbonText: carbonVal !== undefined ? carbonVal.toFixed(1) : '—',
          decision2Text: (optRaw?.decision2 ?? role.raw10.decision2).toFixed(1),
          criticVoterCount: countActiveCriticVoters(role.raw10),
        },
      ];
    }),
  );
</script>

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
          <th class="num">Helium</th>
          <th class="num" title="Playtest / player-appeal decision model score">Playtest</th>
          <th class="num">Punch</th>
          <th class="num">Appeal</th>
          <th class="num" title="How many active critic reviewers flagged this role for rewrite">
            Flagged
          </th>
          <th class="num" title="Minimum text clearance from card borders">Margin</th>
        </tr>
      </thead>
      <tbody>
        {#each rows as item (item.roleId)}
          <tr
            tabindex="0"
            onclick={() => onOpenCardInGrid(item.roleId)}
            onkeydown={(e) => {
              if (e.key === 'Enter' || e.key === ' ') {
                e.preventDefault();
                onOpenCardInGrid(item.roleId);
              }
            }}
            title={`Click to open ${item.role.flatName} in Cards view`}
          >
            <td class={styles.tblQueueCell} onclick={(e) => e.stopPropagation()}>
              <label class={styles.tblQueueLabel}>
                <input
                  type="checkbox"
                  id={`tbl-queue-${item.roleId}`}
                  name={`tbl-queue-${item.roleId}`}
                  checked={item.queued}
                  onchange={() => onToggleQueue(item.role)}
                  aria-label={`Queue ${item.roleId}`}
                />
              </label>
            </td>
            <td class="num mono">{item.rank}</td>
            <td class="mono">{item.roleId}</td>
            <td><strong>{item.text}</strong></td>
            <td>
              <span class={styles.powsInline}>
                {#each item.role.powers as p (p)}
                  <span class={styles.powCell}>
                    <PowerSwatch color={POWER_HUES[p] ?? '#ccc'} />
                    <span class="mono">{p}</span>
                  </span>
                {/each}
              </span>
            </td>
            <td class="mono">{item.tierLabel}</td>
            <td class="num">
              <strong>{(item.opt?.composite100 ?? item.role.deckComposite100).toFixed(1)}</strong>
            </td>
            <td class="num">{item.grokText}</td>
            <td class="num">{item.fableText}</td>
            <td class="num">{item.astraText}</td>
            <td class="num">{item.carbonText}</td>
            <td class="num">{item.decision2Text}</td>
            <td class="num">{(item.opt?.meanPunch10 ?? item.role.meanPunch10).toFixed(1)}</td>
            <td class="num">{(item.opt?.meanAppeal10 ?? item.role.meanAppeal10).toFixed(1)}</td>
            <td class="num">{item.role.iterateVotesOutOf4}/{item.criticVoterCount}</td>
            <td class="num">
              {(item.opt?.minClearanceMm ?? item.role.minClearanceMm).toFixed(2)}mm
            </td>
          </tr>
        {/each}
      </tbody>
    </DataTable>
  </TableScroll>
</Plate>
