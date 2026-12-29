import { ArrowRight } from '@lucide/solid';
import { CANONICAL_POWER_META, CardSvg, EIGHT_SHOWCASE_PAIRS, HUE_PAIRED_ORDER } from '@lablife/ui';
import { createDeferred, createMemo, createSignal, For, onSettled, Show } from 'solid-js';
import * as v from 'valibot';
import { useConfigDetails } from '~/lib/client/configDetails';
import {
  buildProductionDefaultIconIds,
  ICON_STUDIO_STORAGE_KEY,
  IconStorageSchema,
  resolveIconSvgPath,
  type StoredIconState,
} from '~/lib/client/iconStudioState';
import { readStorage } from '~/lib/client/persisted';
import { getOverviewQuery } from '~/lib/client/queries';
import { ROLE_EXPLORER_STORAGE_KEY } from '~/lib/client/roleStudioState';
import { PlayerCountStrip } from '~/lib/components/PlayerCountStrip';
import { PlaytestShortlistPlate } from '~/lib/components/PlaytestShortlistPlate';
import {
  formatIconPresetLabel,
  normalizeIconPresetId,
  normalizeOverviewTierCounts,
} from '~/lib/domain/iconPresets';
import { aiMetricValue, jointScoreValue } from '~/lib/domain/landscape';
import { buildPlaytestHref } from '~/lib/domain/playtestLink';
import { formatAxisValue, formatCompactAxisValue, formatRulesetLines } from '~/lib/domain/ruleset';
import { curatePlaytestShortlist } from '~/lib/domain/shortlist';
import { computeSweepStats, resolveTargetRange } from '~/lib/domain/sweep';
import { formatTargetVector, targetsEqual } from '~/lib/domain/targetOverrides';
import { paths } from '~/router';
import { RULES_STORAGE_KEY } from './rules/rulesLandscapeHelpers';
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
  PowerSwatch,
  Stack,
} from '~/ui';
import styles from './OverviewPage.module.css';

const SavedKeySchema = v.object({
  selectedKey: v.optional(v.string()),
  key: v.optional(v.string()),
});

const SavedRolesSchema = v.object({
  chosenOption: v.optional(v.record(v.string(), v.number())),
  customPrint: v.optional(v.record(v.string(), v.string())),
  queuedMap: v.optional(v.record(v.string(), v.boolean())),
});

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
  const [savedIcons, setSavedIcons] = createSignal<StoredIconState | null>(null);

  onSettled(() => {
    const rulesSaved = readStorage(RULES_STORAGE_KEY, v.nullable(SavedKeySchema), null);
    setSavedRulesetKey(rulesSaved?.selectedKey || rulesSaved?.key || null);
    setSavedRoles(readStorage(ROLE_EXPLORER_STORAGE_KEY, v.nullable(SavedRolesSchema), null));
    setSavedIcons(readStorage(ICON_STUDIO_STORAGE_KEY, v.nullable(IconStorageSchema), null));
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
    () => data().ruleset.snapshotVersion ?? data().ruleset.generatedAt,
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
      tierCounts: normalizeOverviewTierCounts(srv.tierCounts),
      editedCount: locEdited !== null ? locEdited : srv.backupEditedCount,
      customCount: locCustom !== null ? locCustom : srv.backupCustomCount,
      queuedCount: locQueued !== null ? locQueued : srv.backupQueuedCount,
    };
  });

  const iconOverview = createMemo(() => {
    const icons = data().audience.icons;
    if (!icons) return null;
    const rankedSets = icons.rankedSets ?? [];
    const working = icons.mikeWorkingSelection ?? {};
    const candidates = icons.setReferenced;
    const byId = new Map(candidates.map((c) => [c.id, c]));

    const loc = savedIcons();
    const activeSetId = normalizeIconPresetId(loc?.activeSetId);
    const setObj = rankedSets.find(
      (s) => s.setId === activeSetId || s.setId.toLowerCase() === activeSetId.toLowerCase(),
    );
    const activeSetName = formatIconPresetLabel(activeSetId, rankedSets);

    const hasExplicitSelection = Boolean(
      loc?.selectedByPower && Object.keys(loc.selectedByPower).length > 0,
    );
    const useLockedCanonicalDefaults = activeSetId === 'LOCKED_CANONICAL' && !hasExplicitSelection;
    const selectedByPower: Record<string, string> = useLockedCanonicalDefaults
      ? buildProductionDefaultIconIds(working)
      : {
          ...working,
          ...setObj?.iconsByPower,
          ...loc?.selectedByPower,
        };

    const customOverrides: Record<string, string> = {};
    let scoreSum = 0;
    let scoreCount = 0;
    let changedFromWorking = 0;

    for (const p of HUE_PAIRED_ORDER) {
      const id = selectedByPower[p];
      if (!useLockedCanonicalDefaults && id && working[p] && id !== working[p]) {
        changedFromWorking += 1;
      }
      const cand = id ? byId.get(id) : undefined;
      if (cand) {
        if (!useLockedCanonicalDefaults) {
          customOverrides[p] = resolveIconSvgPath(p, selectedByPower, byId);
        }
        scoreSum += cand.totalScore100;
        scoreCount += 1;
      }
    }

    return {
      activeSetName,
      changedFromWorking,
      meanIconScore: scoreCount > 0 ? scoreSum / scoreCount : null,
      totalCandidates: icons.totalCandidates ?? null,
      customOverrides,
    };
  });

  const totalReports = createMemo(() => data().reports.rulesCount + data().reports.audienceCount);
  const shortlist = createMemo(() =>
    curatePlaytestShortlist(data().ruleset.candidates, selectedRecord(), 4),
  );

  return (
    <PageShell>
      <PageHeader
        title="Overview"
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
            <Show
              when={selectedRecord()}
              fallback={
                <LinkButton href={paths.rules()} variant="primary">
                  Open Rules <ArrowRight size={12} strokeWidth={1.9} />
                </LinkButton>
              }
            >
              {(rec) => (
                <>
                  <LinkButton href={paths.rules({ key: rec().key })} variant="quiet">
                    Inspect in Rules <ArrowRight size={12} strokeWidth={1.8} />
                  </LinkButton>
                  <LinkButton
                    href={buildPlaytestHref(
                      rec().axes,
                      selectedDetail()?.targetOpt?.optimal ?? rec().bayes?.targetOpt?.optimal,
                    )}
                    target="_blank"
                    rel="noopener noreferrer"
                    variant="primary"
                  >
                    Play in Playtest
                  </LinkButton>
                </>
              )}
            </Show>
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
              const ruleLines = () => formatRulesetLines(rec().axes);
              const coreExtras = () => [...ruleLines().turn.slice(2), ...ruleLines().hazardsVoid];

              return (
                <>
                  <Stack gap="sm">
                    <div class={styles.rulesetTitleRow}>
                      <h3 class={styles.rulesetHeadline}>
                        {formatAxisValue('board', rec().axes.board)} ·{' '}
                        {formatAxisValue('turn_order', rec().axes.turn_order)}
                      </h3>
                      <Show when={rec().jointParetoStd}>
                        <Badge tone="accent">Frontier</Badge>
                      </Show>
                    </div>
                    <div class={styles.ruleSummary}>
                      <div class={styles.ruleSummaryLine}>
                        <For each={coreExtras()} keyed={(t) => `${t.text}:${t.swatch ?? ''}`}>
                          {(tok, idx) => (
                            <>
                              <Show when={idx() > 0}>
                                <span class={styles.ruleDot} aria-hidden="true">
                                  ·
                                </span>
                              </Show>
                              <span class={styles.ruleItem}>
                                <Show when={tok().swatch}>
                                  {(sw) => <PowerSwatch color={sw()} />}
                                </Show>
                                {tok().text}
                              </span>
                            </>
                          )}
                        </For>
                      </div>
                      <div class={styles.ruleSummaryLine}>
                        <For
                          each={ruleLines().powersEndgame}
                          keyed={(t) => `${t.text}:${t.swatch ?? ''}`}
                        >
                          {(tok, idx) => (
                            <>
                              <Show when={idx() > 0}>
                                <span class={styles.ruleDot} aria-hidden="true">
                                  ·
                                </span>
                              </Show>
                              <span class={styles.ruleItem}>
                                <Show when={tok().swatch}>
                                  {(sw) => <PowerSwatch color={sw()} />}
                                </Show>
                                {tok().text}
                              </span>
                            </>
                          )}
                        </For>
                      </div>
                    </div>
                  </Stack>

                  <MetricGrid columns={4}>
                    <MetricTile
                      label="Combined Score"
                      value={(bayes()?.joint5Mean ?? jointScoreValue(rec())).toFixed(2)}
                      note={
                        bayes()
                          ? `90% CI [${bayes()!.joint5Ci90[0].toFixed(1)}, ${bayes()!.joint5Ci90[1].toFixed(1)}]`
                          : '2P–5P combined'
                      }
                    />
                    <MetricTile
                      label="AI Balance"
                      value={aiScore().toFixed(2)}
                      note={`${rec().ai.avgN} games avg · ${
                        bayes()
                          ? `${(bayes()!.pGatePass * 100).toFixed(0)}% pass`
                          : rec().okAll
                            ? 'passes checks'
                            : 'check warning'
                      }`}
                    />
                    <MetricTile
                      label="BGG Rating"
                      value={(rec().audience.cqrBgg ?? rec().audience.coalition).toFixed(2)}
                      note={
                        rec().audience.cqr80
                          ? `80% CI [${rec().audience.cqr80![0].toFixed(2)}, ${rec().audience.cqr80![1].toFixed(2)}]`
                          : 'Forecast'
                      }
                    />
                    <MetricTile
                      label="Optimal Targets (2P–5P)"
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

      {/* 2. Curated Playtest Shortlist */}
      <PlaytestShortlistPlate
        items={shortlist()}
        selectedKey={selectedRecord()?.key ?? null}
        subtitle="Distinct top rulesets across boards"
        hrefForKey={(key) => paths.rules({ key })}
      />

      {/* 2 & 3. Active Sweep + Roles (120) */}
      <Grid columns={2}>
        <Plate>
          <PlateHeader
            title="Active Sweep"
            controls={
              <LinkButton href={paths.rules.progress()}>
                Configure <ArrowRight size={12} strokeWidth={1.8} />
              </LinkButton>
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
