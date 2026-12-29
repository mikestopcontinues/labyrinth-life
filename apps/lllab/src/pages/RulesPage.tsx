import { ArrowRight } from '@lucide/solid';
import { createMemo, createSignal, For, Show } from 'solid-js';
import * as v from 'valibot';
import { BoardFilterSchema } from '~/lib/client/rulesViewPrefs';
import { ConfigDossier } from '~/lib/components/ConfigDossier';
import { DialLadder } from '~/lib/components/DialLadder';
import { ParetoScatter } from '~/lib/components/ParetoScatter';
import { PlaytestShortlistPlate } from '~/lib/components/PlaytestShortlistPlate';
import { RulesetSentence } from '~/lib/components/RulesetSentence';
import { TargetCurvesPanel } from '~/lib/components/TargetCurvesPanel';
import { buildPlaytestHref } from '~/lib/domain/playtestLink';
import { formatAxisValue } from '~/lib/domain/ruleset';
import { curatePlaytestShortlist } from '~/lib/domain/shortlist';
import { formatTargetVector, getRecordTargetOpt } from '~/lib/domain/targetOverrides';
import { paths } from '~/router';
import {
  Button,
  buttonClassName,
  Disclosure,
  EmptyState,
  FilterBar,
  LinkButton,
  PageHeader,
  PageShell,
  Plate,
  PlateHeader,
  Select,
} from '~/ui';
import {
  DELTA_OPTIONS,
  scrollToTargetCurves,
  TurnSearchSchema,
} from './rules/rulesLandscapeHelpers';
import { TopTradeoffsPlate } from './rules/TopTradeoffsPlate';
import { useRulesLandscapeState } from './rules/useRulesLandscapeState';
import styles from './RulesPage.module.css';

export default function RulesPage() {
  const s = useRulesLandscapeState();
  const [swapsOpen, setSwapsOpen] = createSignal(false);
  const [curvesOpen, setCurvesOpen] = createSignal(false);

  const shortlist = createMemo(() =>
    curatePlaytestShortlist(s.eligibleRecords(), s.baselineRecord() ?? s.selectedRecord(), 4),
  );

  const activeDeltaLabel = createMemo(
    () => DELTA_OPTIONS.find((opt) => opt.key === s.deltaMetric())?.label ?? 'Combined',
  );

  const targetCurvesSummary = createMemo(() => {
    const rec = s.selectedRecord();
    if (!rec) return '';
    const eff = s.effectiveSelected();
    const opt = getRecordTargetOpt(rec, s.detailFor(rec.key));
    const vec = eff?.activeTargets ?? opt?.optimal;
    const parts: string[] = [];
    if (vec) parts.push(`${eff?.overrideSummary ? 'Custom' : 'T*'} ${formatTargetVector(vec)}`);
    const queued = s.gpuQueue.pendingPriorityKeys().size;
    if (queued > 0) parts.push(`${queued} GPU queued`);
    return parts.join(' · ');
  });

  function focusTargetCurves() {
    setCurvesOpen(true);
    queueMicrotask(scrollToTargetCurves);
  }

  return (
    <Show
      when={s.data().ready && s.selectedRecord() ? s.selectedRecord() : false}
      fallback={
        <EmptyState
          eyebrow="Multi Rules unavailable"
          title={
            <>
              Dataset missing from <code>lllab-data/</code>
            </>
          }
        />
      }
    >
      {(rec) => (
        <PageShell class={styles.rulesPage}>
          <PageHeader
            title="Multi Rules"
            actions={
              <>
                <LinkButton href={paths.rules.progress()} variant="quiet">
                  <span>Multi Progress</span>
                  <ArrowRight size={12} strokeWidth={1.8} />
                </LinkButton>
                <a
                  class={buttonClassName('primary')}
                  href={buildPlaytestHref(rec().axes, s.effectiveSelected()?.activeTargets)}
                  target="_blank"
                  rel="noopener noreferrer"
                  title="Open this ruleset in the interactive Playtest browser app"
                >
                  Play in Playtest
                </a>
              </>
            }
          />

          <Show when={s.detailLoadError()}>
            {(err) => (
              <Plate variant="danger" role="alert">
                <div
                  style={{
                    display: 'flex',
                    'align-items': 'center',
                    'justify-content': 'space-between',
                    gap: '0.75rem',
                    'flex-wrap': 'wrap',
                  }}
                >
                  <span>Could not load ruleset details: {err()}</span>
                  <Button size="sm" onClick={s.handleRetryDetailLoad}>
                    Retry
                  </Button>
                </div>
              </Plate>
            )}
          </Show>

          <FilterBar
            aria-label="Ruleset filters"
            meta={
              <>
                {s.eligibleRecords().length.toLocaleString()} shown ·{' '}
                {(s.data().records.length - s.eligibleRecords().length).toLocaleString()} filtered
                out
              </>
            }
          >
            <Button
              active={s.filter().requireCoherent}
              aria-pressed={s.filter().requireCoherent ? 'true' : 'false'}
              onClick={() => s.setRequireCoherent((prev) => !prev)}
              title="Hide rule combinations that contradict each other"
            >
              Valid rules
            </Button>
            <Button
              active={s.filter().requireGatePass}
              aria-pressed={s.filter().requireGatePass ? 'true' : 'false'}
              onClick={() => s.setRequireGatePass((prev) => !prev)}
              title="Hide rulesets that failed minimum balance or pacing checks"
            >
              Passes checks
            </Button>
            <Select
              id="rules-board-filter"
              name="boardFilter"
              aria-label="Filter by board"
              value={s.filter().boardFilter}
              onChange={(e) => {
                const parsed = v.safeParse(BoardFilterSchema, e.currentTarget.value);
                if (parsed.success) {
                  s.setSearchParams(
                    { board: parsed.output === 'all' ? undefined : parsed.output },
                    { replace: true, scroll: false },
                  );
                }
              }}
            >
              <option value="all">All boards</option>
              <option value="open">{formatAxisValue('board', 'open')}</option>
              <option value="pm18">{formatAxisValue('board', 'pm18')}</option>
              <option value="pm9">{formatAxisValue('board', 'pm9')}</option>
            </Select>
            <Select
              id="rules-turn-order-filter"
              name="turnOrderFilter"
              aria-label="Filter by turn order"
              value={s.filter().turnOrderFilter}
              onChange={(e) => {
                const parsed = v.safeParse(TurnSearchSchema, e.currentTarget.value);
                if (parsed.success) {
                  s.setSearchParams(
                    { turn: parsed.output === 'all' ? undefined : parsed.output },
                    { replace: true, scroll: false },
                  );
                }
              }}
            >
              <option value="all">All turn orders</option>
              <option value="choice">{formatAxisValue('turn_order', 'choice')}</option>
              <option value="move-first">{formatAxisValue('turn_order', 'move-first')}</option>
              <option value="play-then-move">
                {formatAxisValue('turn_order', 'play-then-move')}
              </option>
            </Select>
            <Select
              id="rules-min-n-filter"
              name="minAvgN"
              aria-label="Minimum games tested"
              value={String(s.filter().minAvgN)}
              onChange={(e) => {
                const val = Number(e.currentTarget.value);
                s.setSearchParams(
                  { minN: Number.isFinite(val) && val > 0 ? String(val) : undefined },
                  { replace: true, scroll: false },
                );
              }}
            >
              <option value="0">Any sample</option>
              <option value="24">24+ games</option>
              <option value="36">36+ games</option>
              <option value="84">84+ games</option>
              <option value="180">180+ games</option>
            </Select>
          </FilterBar>

          <RulesetSentence
            record={rec()}
            baseline={s.baselineRecord()}
            detail={s.detailFor(rec().key)}
            ladder={s.ladder()}
            index={s.index()}
            metric={s.deltaMetric()}
            epoch={s.data().epoch}
            canGoBack={s.stepBackDepth() > 0}
            targetOverrides={s.targetOverrides()}
            onChangeTarget={s.handleChangeTarget}
            onApplyMonotonic={s.handleApplyMonotonic}
            onResetTargets={s.handleResetTargets}
            onFocusTargetCurves={
              s.detailFor(rec().key)?.targetCurves?.length ? focusTargetCurves : undefined
            }
            onSelect={s.selectKey}
            onBack={s.stepBack}
            onTogglePin={s.togglePin}
            bestAiTarget={s.bestAiTarget()}
            bestAudienceTarget={s.bestAudienceTarget()}
            bestTradeoffTarget={s.bestTradeoffTarget()}
            onJumpGlobalBest={s.jumpGlobalBest}
            onJumpBestAudience={s.jumpBestAudience}
            onJumpPareto={s.jumpBestPareto}
          />

          <Plate>
            <PlateHeader title="AI Balance vs. Player Appeal" />
            <ParetoScatter
              records={s.data().records}
              frontier={s.frontier()}
              selectedKey={rec().key}
              baselineKey={s.baselineRecord()?.key ?? null}
              filter={s.filter()}
              height="420px"
              onSelect={s.selectKey}
            />
          </Plate>

          <PlaytestShortlistPlate
            items={shortlist()}
            selectedKey={rec().key}
            subtitle="Distinct top rulesets from active filters"
            onSelectKey={s.selectKey}
          />

          <TopTradeoffsPlate
            frontier={s.frontier()}
            selectedKey={rec().key}
            hasDecoupledTargets={s.hasDecoupledTargets()}
            hrefForKey={s.hrefForKey}
            onSelect={s.selectKey}
          />

          <ConfigDossier
            record={s.effectiveSelected()?.record ?? rec()}
            baseline={s.baselineRecord()}
            detail={s.effectiveSelected()?.detail ?? s.detailFor(rec().key)}
            detailPending={s.selectedDetailPending()}
            baselineDetail={s.detailFor(s.baselineRecord()?.key)}
            targetOverrideSummary={s.effectiveSelected()?.overrideSummary ?? null}
            targetOverrides={s.targetOverrides()}
            onResetTargets={s.handleResetTargets}
            onPin={s.togglePin}
            wide
          />

          <Disclosure
            id="multi-single-rule-swaps"
            title="Single-Rule Swaps"
            summary={activeDeltaLabel()}
            defaultOpen={swapsOpen()}
            onToggle={setSwapsOpen}
          >
            <div class={styles.disclosureControls}>
              <For each={DELTA_OPTIONS}>
                {(opt) => (
                  <Button
                    active={s.deltaMetric() === opt.key}
                    onClick={() =>
                      s.setSearchParams(
                        { delta: opt.key === 'eb5' ? undefined : opt.key },
                        { replace: true, scroll: false },
                      )
                    }
                  >
                    {opt.label}
                  </Button>
                )}
              </For>
            </div>
            <DialLadder
              rows={s.ladder()}
              metric={s.deltaMetric()}
              pending={s.neighborhoodPending()}
              onSelect={s.selectKey}
            />
          </Disclosure>

          <Disclosure
            id="multi-target-curves"
            title="Point Target Confidence (2P–5P)"
            summary={targetCurvesSummary()}
            defaultOpen={curvesOpen()}
            onToggle={setCurvesOpen}
          >
            <TargetCurvesPanel
              record={rec()}
              detail={s.detailFor(rec().key)}
              detailPending={s.selectedDetailPending()}
              overrides={s.targetOverrides()}
              onChangeTarget={s.handleChangeTarget}
              onApplyMonotonic={s.handleApplyMonotonic}
              onResetOverrides={s.handleResetTargets}
              pendingPriorityKeys={s.gpuQueue.pendingPriorityKeys()}
              requestingCellKeys={s.gpuQueue.requestingCellKeys()}
              gpuQueueError={s.gpuQueue.queueError()}
              onRequestGpuTest={(p, t, cellKey) => void s.handleRequestGpuTest(p, t, cellKey)}
              onRequestAllGpuTests={(cells) => void s.handleRequestAllGpuTests(cells)}
            />
          </Disclosure>
        </PageShell>
      )}
    </Show>
  );
}
