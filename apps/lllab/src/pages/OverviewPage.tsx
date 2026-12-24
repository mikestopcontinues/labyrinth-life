import { ArrowRight } from '@lucide/solid';
import {
  CANONICAL_POWER_META,
  CARD_N_CORRIDOR_COLOR,
  CardSvg,
  EIGHT_SHOWCASE_PAIRS,
  HUE_PAIRED_ORDER,
} from '@labyrinth-life/ui';
import { createDeferred, createMemo, createSignal, For, onSettled, Show } from 'solid-js';
import * as v from 'valibot';
import { useConfigDetails } from '~/lib/client/configDetails';
import { readStorage } from '~/lib/client/persisted';
import { getOverviewQuery } from '~/lib/client/queries';
import { PlayerCountStrip } from '~/lib/components/PlayerCountStrip';
import { aiMetricValue, jointScoreValue } from '~/lib/domain/landscape';
import { parseRecordArray, parseStringRecord } from '~/lib/domain/narrow';
import { formatAxisValue, formatCompactAxisValue, readRecordAxisValue } from '~/lib/domain/ruleset';
import { computeSweepStats, resolveTargetRange } from '~/lib/domain/sweep';
import { formatTargetVector, targetsEqual } from '~/lib/domain/targetOverrides';
import { paths } from '~/router';
import {
  Badge,
  Cluster,
  DefinitionGrid,
  DefinitionItem,
  Grid,
  LinkButton,
  MetricGrid,
  MetricTile,
  PageHeader,
  PageShell,
  Plate,
  PlateBody,
  PlateFooter,
  PlateHeader,
  Stack,
} from '~/ui';
import styles from './OverviewPage.module.css';

const FRONTIER_STORAGE_KEY = 'lllab-frontier-state-v1';
const TUNER_STORAGE_KEY = 'lllab-tuner-state-v1';
const ROLES_STORAGE_KEY = 'lllab-role-explorer-state-v1';
const ICONS_STORAGE_KEY = 'lllab-icon-explorer-state-v1';

const SavedKeySchema = v.object({
  selectedKey: v.optional(v.string()),
  key: v.optional(v.string()),
});

const SavedRolesSchema = v.object({
  chosenOption: v.optional(v.record(v.string(), v.number())),
  customPrint: v.optional(v.record(v.string(), v.string())),
  queuedMap: v.optional(v.record(v.string(), v.boolean())),
});

const SavedIconsSchema = v.object({
  activeSetId: v.optional(v.string()),
  selectedByPower: v.optional(v.record(v.string(), v.string())),
});

interface OverviewIconCandidate {
  id: string;
  power: string;
  svgPathD: string;
  balancedSvgPathD?: string;
  totalScore100: number;
  rankWithinPower: number;
}

interface OverviewRankedSet {
  setId: string;
  name: string;
  iconsByPower: Record<string, string>;
  totalSetScore100?: number;
}

const PREVIEW_CARDS = EIGHT_SHOWCASE_PAIRS.slice(0, 4);

function pluralize(count: number, singular: string, plural = `${singular}s`): string {
  return `${count} ${count === 1 ? singular : plural}`;
}

export default function OverviewPage() {
  const data = createDeferred(() => getOverviewQuery());

  const [savedRulesetKey, setSavedRulesetKey] = createSignal<string | null>(null);
  const [savedRoles, setSavedRoles] = createSignal<v.InferOutput<typeof SavedRolesSchema> | null>(
    null,
  );
  const [savedIcons, setSavedIcons] = createSignal<v.InferOutput<typeof SavedIconsSchema> | null>(
    null,
  );

  onSettled(() => {
    const frontierSaved = readStorage(FRONTIER_STORAGE_KEY, v.nullable(SavedKeySchema), null);
    const tunerSaved = readStorage(TUNER_STORAGE_KEY, v.nullable(SavedKeySchema), null);
    setSavedRulesetKey(
      frontierSaved?.selectedKey || tunerSaved?.selectedKey || tunerSaved?.key || null,
    );
    setSavedRoles(readStorage(ROLES_STORAGE_KEY, v.nullable(SavedRolesSchema), null));
    setSavedIcons(readStorage(ICONS_STORAGE_KEY, v.nullable(SavedIconsSchema), null));
  });

  const selectedRecord = createMemo(() => {
    const rs = data().ruleset;
    if (!rs.ready || rs.candidates.length === 0) return null;
    const savedKey = savedRulesetKey();
    if (savedKey) {
      const hit = rs.candidates.find((r) => r.key === savedKey);
      if (hit) return hit;
    }
    if (rs.defaultKey) {
      const def = rs.candidates.find((r) => r.key === rs.defaultKey);
      if (def) return def;
    }
    return rs.candidates[0] ?? null;
  });

  const detailFor = useConfigDetails(
    () => data().ruleset.initialDetails,
    () => [selectedRecord()?.key],
    () => data().ruleset.epoch,
    () => data().ruleset.generatedAt,
  );

  const selectedDetail = createMemo(() => {
    const rec = selectedRecord();
    return rec ? detailFor(rec.key) : undefined;
  });

  const sweepStats = createMemo(() => computeSweepStats(data().sweep.config));
  const targetRange = createMemo(() => resolveTargetRange(data().sweep.config));

  const roleStats = createMemo(() => {
    const srv = data().audience.roles;
    const loc = savedRoles();
    const locEdited = loc?.chosenOption
      ? Object.values(loc.chosenOption).filter((n) => n > 0).length
      : null;
    const locCustom = loc?.customPrint ? Object.keys(loc.customPrint).length : null;
    const locQueued = loc?.queuedMap
      ? Object.values(loc.queuedMap).filter((flag) => flag).length
      : null;

    return {
      totalCards: srv.totalCards,
      meanScore: srv.meanScore,
      workingBaselineObjective: srv.workingBaselineObjective,
      tierCounts: srv.tierCounts,
      editedCount: locEdited !== null ? locEdited : srv.backupEditedCount,
      customCount: locCustom !== null ? locCustom : srv.backupCustomCount,
      queuedCount: locQueued !== null ? locQueued : srv.backupQueuedCount,
    };
  });

  const iconOverview = createMemo(() => {
    const icons = data().audience.icons;
    if (!icons) return null;
    const rankedSets = parseRecordArray<OverviewRankedSet>(icons.rankedSets);
    const working = parseStringRecord(icons.mikeWorkingSelection);
    const candidates = parseRecordArray<OverviewIconCandidate>(icons.setReferenced);
    const byId = new Map(candidates.map((c) => [c.id, c]));

    const loc = savedIcons();
    const activeSetId = loc?.activeSetId ?? 'mike-working';
    const setObj = rankedSets.find((s) => s.setId === activeSetId);
    const activeSetName =
      activeSetId === 'mike-working'
        ? 'Production Default'
        : activeSetId === 'custom'
          ? 'Custom Mix'
          : (setObj?.name ?? activeSetId);

    const selectedByPower: Record<string, string> = {
      ...working,
      ...loc?.selectedByPower,
    };

    const customOverrides: Record<string, string> = {};
    let scoreSum = 0;
    let scoreCount = 0;
    let changedFromWorking = 0;

    for (const p of HUE_PAIRED_ORDER) {
      const id = selectedByPower[p];
      if (id && working[p] && id !== working[p]) changedFromWorking += 1;
      const cand = id ? byId.get(id) : undefined;
      if (cand) {
        customOverrides[p] = cand.balancedSvgPathD ?? cand.svgPathD;
        scoreSum += cand.totalScore100;
        scoreCount += 1;
      }
    }

    return {
      activeSetName,
      changedFromWorking,
      meanIconScore: scoreCount > 0 ? scoreSum / scoreCount : null,
      totalCandidates: icons.totalCandidates,
      customOverrides,
    };
  });

  const totalReports = createMemo(() => data().reports.rulesCount + data().reports.audienceCount);

  return (
    <PageShell>
      <PageHeader
        title="Overview"
        subtitle="Currently selected configuration across Rules, Sweep, Roles, and Style."
        actions={
          <Show when={totalReports() > 0}>
            <LinkButton href={paths.reports()} variant="quiet">
              {pluralize(totalReports(), 'Report')}
            </LinkButton>
          </Show>
        }
      />

      {/* 1. Selected Ruleset */}
      <Plate>
        <PlateHeader
          title="Selected Ruleset"
          controls={
            <>
              <LinkButton
                href={
                  selectedRecord()
                    ? paths.rules.top({ key: selectedRecord()!.key })
                    : paths.rules.top()
                }
                variant="quiet"
              >
                Top Rulesets
              </LinkButton>
              <LinkButton
                href={
                  selectedRecord()
                    ? paths.rules.tuner({ key: selectedRecord()!.key })
                    : paths.rules.tuner()
                }
                variant="primary"
              >
                Open in Tuner <ArrowRight size={12} strokeWidth={1.9} />
              </LinkButton>
            </>
          }
        />

        <PlateBody>
          <Show
            when={selectedRecord()}
            fallback={<p class="prose-muted">No active ruleset loaded from live data.</p>}
          >
            {(rec) => {
              const bayes = () => rec().bayes;
              const targetOpt = () => selectedDetail()?.targetOpt ?? bayes()?.targetOpt;
              const cells = () => selectedDetail()?.cells ?? rec().cells;
              const aiScore = () => aiMetricValue(rec());
              const monotonicNote = () => {
                const opt = targetOpt();
                if (!opt) return `${rec().audience.teachMin.toFixed(1)}m teach`;
                if (!targetsEqual(opt.optimal, opt.monotonic)) {
                  return `Monotonic ${formatTargetVector(opt.monotonic)}`;
                }
                return `${rec().audience.teachMin.toFixed(1)}m teach · ${rec().audience.playTimeMin}m play`;
              };
              const ruleChips = () => {
                const r = rec();
                const chips: string[] = [
                  formatCompactAxisValue('hazards', r.axes.hazards),
                  formatAxisValue('void_rule', r.axes.void_rule),
                  formatCompactAxisValue('hazard_move', r.axes.hazard_move),
                  `Luck: ${formatCompactAxisValue('luck', r.axes.luck)}`,
                  `Command: ${formatCompactAxisValue('command', r.axes.command)}`,
                ];
                if (r.axes.sanctuary_slot !== 'none') {
                  chips.push(
                    `Sanctuary: ${formatAxisValue('sanctuary_slot', r.axes.sanctuary_slot)}`,
                  );
                }
                const ms = readRecordAxisValue(r, 'move_steps');
                if (ms !== '5') chips.push(formatCompactAxisValue('move_steps', ms));
                if (readRecordAxisValue(r, 'power_use') === 'optional') {
                  chips.push('Optional power');
                }
                return chips;
              };

              return (
                <>
                  <Stack gap="sm">
                    <div class={styles.rulesetTitleRow}>
                      <h3 class={styles.rulesetHeadline}>
                        {formatAxisValue('board', rec().axes.board)} ·{' '}
                        {formatAxisValue('turn_order', rec().axes.turn_order)}
                      </h3>
                      <Show when={rec().jointParetoStd}>
                        <Badge tone="accent">Top Trade-Off</Badge>
                      </Show>
                    </div>
                    <Cluster gap="xs">
                      <For each={ruleChips()}>{(chip) => <Badge>{chip}</Badge>}</For>
                    </Cluster>
                  </Stack>

                  <MetricGrid columns={4}>
                    <MetricTile
                      label="Joint 5P"
                      value={(bayes()?.joint5Mean ?? jointScoreValue(rec())).toFixed(2)}
                      note={
                        bayes()
                          ? `90% CI [${bayes()!.joint5Ci90[0].toFixed(1)}, ${bayes()!.joint5Ci90[1].toFixed(1)}]`
                          : '2P–6P combined'
                      }
                    />
                    <MetricTile
                      label="AI (2–6P)"
                      value={aiScore().toFixed(2)}
                      note={`${rec().ai.avgN} games avg · ${
                        bayes()
                          ? `${(bayes()!.pGatePass * 100).toFixed(0)}% gate`
                          : rec().okAll
                            ? 'passes gates'
                            : 'gate warning'
                      }`}
                    />
                    <MetricTile
                      label="BGG Rating (CQR)"
                      value={(rec().audience.cqrBgg ?? rec().audience.coalition).toFixed(2)}
                      note={
                        <>
                          {rec().audience.cqr80
                            ? `80% CI [${rec().audience.cqr80![0].toFixed(2)}, ${rec().audience.cqr80![1].toFixed(2)}]`
                            : 'CQR forecast'}
                          {rec().audience.probBgg750 !== undefined
                            ? ` · ${(rec().audience.probBgg750! * 100).toFixed(0)}% ≥7.5`
                            : ''}
                        </>
                      }
                    />
                    <MetricTile
                      label="Optimal Targets (2P–6P)"
                      value={targetOpt() ? formatTargetVector(targetOpt()!.optimal) : '—'}
                      note={monotonicNote()}
                    />
                  </MetricGrid>

                  <Show when={cells().length > 0}>
                    <div class={styles.stripSection}>
                      <PlayerCountStrip record={rec()} detail={selectedDetail() ?? null} />
                    </div>
                  </Show>
                </>
              );
            }}
          </Show>
        </PlateBody>
      </Plate>

      {/* 2 & 3. Active Sweep + Roles (120) */}
      <Grid columns={2}>
        <Plate>
          <PlateHeader
            title="Active Sweep"
            controls={
              <>
                <LinkButton href={paths.rules.progress()} variant="quiet">
                  Progress
                </LinkButton>
                <LinkButton href={paths.rules.sweep()}>
                  Configure <ArrowRight size={12} strokeWidth={1.8} />
                </LinkButton>
              </>
            }
          />

          <PlateBody>
            <MetricGrid columns={2}>
              <MetricTile
                label="Status"
                value={data().sweep.status?.status ?? data().ruleset.bayesianRun?.status ?? 'idle'}
                note={
                  data().sweep.status?.evalsPerSec
                    ? `${Math.round(data().sweep.status!.evalsPerSec).toLocaleString()} evals/s`
                    : 'GPU worker'
                }
              />
              <MetricTile
                label="Search Space"
                value={sweepStats().totalConfigs.toLocaleString()}
                note={`${(
                  data().sweep.status?.measuredConfigs ??
                  data().ruleset.bayesianRun?.measuredConfigs ??
                  0
                ).toLocaleString()} measured`}
              />
              <MetricTile
                label="Point Targets"
                value={`${targetRange().min}–${targetRange().max} pts`}
                note={`step ${targetRange().coarseStep}`}
              />
              <MetricTile
                label="GPU Queue"
                value={data().sweep.pendingPriorityCount}
                note={`${(
                  data().sweep.status?.totalGames ??
                  data().ruleset.bayesianRun?.totalGames ??
                  0
                ).toLocaleString()} games total`}
              />
            </MetricGrid>
          </PlateBody>

          <PlateFooter>
            <DefinitionGrid columns={2} class={styles.fullWidth}>
              <DefinitionItem label="Boards">
                <Cluster gap="xs">
                  <For each={data().sweep.config.axes.board}>
                    {(b) => <Badge>{formatAxisValue('board', b)}</Badge>}
                  </For>
                </Cluster>
              </DefinitionItem>
              <DefinitionItem label="Turn Order">
                <Cluster gap="xs">
                  <For each={data().sweep.config.axes.turn_order}>
                    {(t) => <Badge>{formatAxisValue('turn_order', t)}</Badge>}
                  </For>
                </Cluster>
              </DefinitionItem>
              <DefinitionItem label="Hazards">
                <Cluster gap="xs">
                  <For each={data().sweep.config.axes.hazards}>
                    {(h) => <Badge>{formatCompactAxisValue('hazards', h)}</Badge>}
                  </For>
                </Cluster>
              </DefinitionItem>
              <Show when={data().ruleset.model}>
                {(model) => (
                  <DefinitionItem label="AI Model">
                    <span class="mono">{model()}</span>
                  </DefinitionItem>
                )}
              </Show>
            </DefinitionGrid>
          </PlateFooter>
        </Plate>

        <Plate>
          <PlateHeader
            title="Roles (120)"
            controls={
              <>
                <LinkButton href={paths.roles.health()} variant="quiet">
                  Deck Health
                </LinkButton>
                <LinkButton href={paths.roles.rater()} variant="quiet">
                  Role Rater
                </LinkButton>
                <LinkButton href={paths.roles.cards()}>
                  Cards <ArrowRight size={12} strokeWidth={1.8} />
                </LinkButton>
              </>
            }
          />

          <PlateBody>
            <MetricGrid columns={2}>
              <MetricTile
                label="Working Deck"
                value={
                  roleStats().workingBaselineObjective !== null
                    ? roleStats().workingBaselineObjective!.toFixed(1)
                    : roleStats().meanScore !== null
                      ? roleStats().meanScore!.toFixed(1)
                      : '—'
                }
                note={`${roleStats().totalCards} cards`}
              />
              <MetricTile
                label="Edited / Custom"
                value={`${roleStats().editedCount} / ${roleStats().customCount}`}
                note={`${roleStats().queuedCount} queued`}
              />
              <MetricTile
                label="Human Ratings"
                value={data().rater.totalRatings}
                note={`pool ${data().rater.poolSize} · ${pluralize(data().rater.ratersCount, 'rater')}`}
              />
              <MetricTile
                label="Top Classics"
                value={roleStats().tierCounts?.top_classic ?? '—'}
                note={
                  roleStats().tierCounts
                    ? `${roleStats().tierCounts!.iterate ?? 0} flagged to iterate`
                    : 'deck calibration'
                }
              />
            </MetricGrid>
          </PlateBody>

          <PlateFooter>
            <Show
              when={roleStats().tierCounts}
              fallback={
                <span class={styles.footerCaption}>
                  Open <a href={paths.roles.health()}>Deck Health</a> to inspect role quality tiers.
                </span>
              }
            >
              {(tiers) => {
                const top = () => tiers().top_classic ?? 0;
                const solid = () => tiers().solid_keeper ?? 0;
                const border = () => tiers().borderline ?? 0;
                const iter = () => tiers().iterate ?? 0;
                const sum = () => Math.max(1, top() + solid() + border() + iter());
                return (
                  <Stack gap="sm" class={styles.fullWidth}>
                    <div class={styles.tierBar} role="img" aria-label="Role quality tier breakdown">
                      <span class={styles.tierTop} style={{ width: `${(top() / sum()) * 100}%` }} />
                      <span
                        class={styles.tierSolid}
                        style={{ width: `${(solid() / sum()) * 100}%` }}
                      />
                      <span
                        class={styles.tierBorder}
                        style={{ width: `${(border() / sum()) * 100}%` }}
                      />
                      <span
                        class={styles.tierIterate}
                        style={{ width: `${(iter() / sum()) * 100}%` }}
                      />
                    </div>
                    <Cluster gap="xs">
                      <Badge tone="accent">Top Classic: {top()}</Badge>
                      <Badge>Solid Keeper: {solid()}</Badge>
                      <Badge>Borderline: {border()}</Badge>
                      <Badge tone="caution">Iterate: {iter()}</Badge>
                    </Cluster>
                  </Stack>
                );
              }}
            </Show>
          </PlateFooter>
        </Plate>
      </Grid>

      {/* 4. Icons & Cards */}
      <Plate>
        <PlateHeader
          title={
            <>
              Icons &amp; Cards
              <Show when={iconOverview()}>
                {(io) => <span class={styles.subTitle}> · {io().activeSetName}</span>}
              </Show>
            </>
          }
          caption="Rounded card geometry · balanced icon line weight"
          controls={
            <>
              <LinkButton href={paths.style.overview()} variant="quiet">
                Style Overview
              </LinkButton>
              <LinkButton href={paths.style.icons()}>
                Icon Config <ArrowRight size={12} strokeWidth={1.8} />
              </LinkButton>
            </>
          }
        />

        <PlateBody>
          <Show when={iconOverview()} fallback={<p class="prose-muted">Icon study not loaded.</p>}>
            {(io) => (
              <>
                <MetricGrid columns={3}>
                  <MetricTile
                    label="Mean Icon Score"
                    value={io().meanIconScore !== null ? io().meanIconScore!.toFixed(1) : '—'}
                    note="16 active power glyphs"
                  />
                  <MetricTile
                    label="Custom Overrides"
                    value={`${io().changedFromWorking} / 16`}
                    note={
                      io().changedFromWorking === 0
                        ? 'matches Production Default'
                        : 'modified from default'
                    }
                  />
                  <MetricTile
                    label="Glyph Catalog"
                    value={
                      io().totalCandidates !== null ? io().totalCandidates!.toLocaleString() : '—'
                    }
                    note="vetted candidates across 16 powers"
                  />
                </MetricGrid>

                <Stack gap="sm">
                  <span class={styles.showcaseLabel}>Showcase spread (4 of 8 power pairs)</span>
                  <div class={styles.cardPreviewGrid}>
                    <For each={PREVIEW_CARDS}>
                      {(pair, idx) => (
                        <div class={styles.previewCardCell}>
                          <CardSvg
                            roleText={`${CANONICAL_POWER_META[pair[0]]?.displayName ?? pair[0]}\n&\n${CANONICAL_POWER_META[pair[1]]?.displayName ?? pair[1]}`}
                            powers={pair}
                            clipId={`ov-card-${idx()}`}
                            microRoundScale={1}
                            corridorFill={CARD_N_CORRIDOR_COLOR}
                            iconOverrides={io().customOverrides}
                          />
                        </div>
                      )}
                    </For>
                  </div>
                </Stack>
              </>
            )}
          </Show>
        </PlateBody>
      </Plate>
    </PageShell>
  );
}
