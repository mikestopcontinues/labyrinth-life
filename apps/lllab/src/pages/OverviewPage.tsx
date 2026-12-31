import { ArrowRight } from '@lucide/solid';
import { HUE_PAIRED_ORDER } from '@lablife/ui';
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
import { formatAxisValue, formatRulesetLines } from '~/lib/domain/ruleset';
import { curatePlaytestShortlist } from '~/lib/domain/shortlist';
import { computeSweepStats, resolveTargetRange } from '~/lib/domain/sweep';
import { formatTargetVector, targetsEqual } from '~/lib/domain/targetOverrides';
import { paths } from '~/router';
import {
  Badge,
  LinkButton,
  MetricGrid,
  MetricTile,
  PageHeader,
  PageShell,
  Plate,
  PlateBody,
  PlateHeader,
  PowerSwatch,
  Stack,
} from '~/ui';
import { ConvergenceActionsPlates } from './overview/ConvergenceActionsPlates';
import { OverviewSecondaryPlates } from './overview/OverviewSecondaryPlates';
import { ReleaseConvergenceHeroPlate } from './overview/ReleaseConvergenceHeroPlate';
import { RULES_STORAGE_KEY } from './rules/rulesLandscapeHelpers';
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

function pluralize(count: number, singular: string, plural = `${singular}s`): string {
  return `${count} ${count === 1 ? singular : plural}`;
}

export default function OverviewPage() {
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

  const data = createDeferred(() => getOverviewQuery(savedRulesetKey()));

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

      <Show when={data().releaseConvergence}>
        {(report) => {
          const heroRecord = () => {
            const key = data().convergenceConfigKey;
            const rs = data().ruleset;
            return (
              (key ? rs.candidates.find((c) => c.key === key) : undefined) ??
              selectedRecord() ??
              null
            );
          };
          return (
            <>
              <ReleaseConvergenceHeroPlate
                report={report()}
                selectedConfigKey={data().convergenceConfigKey ?? null}
                selectedConfigSummary={
                  heroRecord()
                    ? `${formatAxisValue('board', heroRecord()!.axes.board)} · ${formatAxisValue('hazard_move', heroRecord()!.axes.hazard_move)}`
                    : null
                }
                requestedConfigKey={savedRulesetKey()}
              />
              <ConvergenceActionsPlates
                gaps={report().gaps}
                opportunities={report().opportunities}
              />
            </>
          );
        }}
      </Show>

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
                        {formatAxisValue('hazard_move', rec().axes.hazard_move)}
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

      <PlaytestShortlistPlate
        items={shortlist()}
        selectedKey={selectedRecord()?.key ?? null}
        subtitle="Distinct top rulesets across boards"
        hrefForKey={(key) => paths.rules({ key })}
      />

      <OverviewSecondaryPlates
        data={data()}
        sweepStats={sweepStats()}
        targetRange={targetRange()}
        roleStats={roleStats()}
        iconOverview={iconOverview()}
      />
    </PageShell>
  );
}
