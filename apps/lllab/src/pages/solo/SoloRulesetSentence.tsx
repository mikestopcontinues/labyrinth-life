import * as Popover from '@kobalte/core/popover';
import {
  AlertTriangle,
  ChevronDown,
  GitCommitHorizontal,
  Heart,
  Pin,
  PinOff,
  Star,
  Undo2,
} from '@lucide/solid';
import { createMemo, createSignal, For, Show } from 'solid-js';
import { cx } from '~/lib/client/cx';
import { formatSoloSigned2 } from '~/lib/domain/soloCharts';
import type {
  SoloTunerAxis,
  SoloTunerEval,
  SoloTunerOption,
  SoloTunerResponse,
} from '~/lib/domain/soloTunerSchemas';
import { Badge, Button, LowConfMark, Plate, SegmentedControl } from '~/ui';
import styles from '~/lib/components/RulesetSentence.module.css';

export type SoloTunerMetric = 'soloScore' | 'soloBgg';

export interface SoloRulesetSentenceProps {
  readonly tuner: SoloTunerResponse;
  readonly metric: SoloTunerMetric;
  readonly pending?: boolean;
  readonly previousEval?: SoloTunerEval | null;
  readonly isPinnedBaseline: boolean;
  readonly hasBaseline: boolean;
  readonly canGoBack: boolean;
  readonly onSelectMode: (modeId: string) => void;
  readonly onSelectOption: (axisName: string, opt: SoloTunerOption) => void;
  readonly onTogglePin: () => void;
  readonly onBack: () => void;
  readonly onJumpTarget: (cellKey: string, configId: string) => void;
}

const GROUP_ORDER = ['Shared', 'Mode Rules', 'Threat & Pace'] as const;

function fidelityLabel(fidelity: 'high' | 'screen' | 'surrogate' | undefined): string {
  if (fidelity === 'high') return 'High';
  if (fidelity === 'screen') return 'Screen';
  return 'Est';
}

export function SoloRulesetSentence(props: SoloRulesetSentenceProps) {
  const modeOptions = createMemo(() =>
    props.tuner.spaceMeta.modes.map((m) => ({ value: m.modeId, label: m.label })),
  );

  const groupedAxes = createMemo(() => {
    const axes = props.tuner.axes ?? [];
    const byGroup = new Map<string, SoloTunerAxis[]>();
    for (const ax of axes) {
      const list = byGroup.get(ax.group);
      if (list) list.push(ax);
      else byGroup.set(ax.group, [ax]);
    }
    const ordered: { group: string; axes: SoloTunerAxis[] }[] = [];
    for (const g of GROUP_ORDER) {
      const list = byGroup.get(g);
      if (list && list.length > 0) {
        ordered.push({ group: g, axes: list });
        byGroup.delete(g);
      }
    }
    for (const [g, list] of byGroup) {
      ordered.push({ group: g, axes: list });
    }
    return ordered;
  });

  const selected = createMemo(() => props.tuner.selected ?? null);

  const compareRef = createMemo<{
    label: string;
    dScore: number;
    dBgg: number;
    dUplift: number;
  } | null>(() => {
    const cur = selected();
    if (!cur) return null;
    if (
      props.tuner.deltas &&
      props.tuner.baseline &&
      props.tuner.baseline.cellKey !== cur.cellKey
    ) {
      return {
        label: 'vs baseline',
        dScore: props.tuner.deltas.soloScore,
        dBgg: props.tuner.deltas.soloBgg,
        dUplift: props.tuner.deltas.sharedBoxUplift,
      };
    }
    const prev = props.previousEval;
    if (prev && prev.cellKey !== cur.cellKey) {
      return {
        label: 'vs prev',
        dScore: cur.soloScore - prev.soloScore,
        dBgg: cur.soloBgg - prev.soloBgg,
        dUplift: cur.sharedBoxUplift - prev.sharedBoxUplift,
      };
    }
    return null;
  });

  const jumpTargets = createMemo(
    () => props.tuner.jumpTargets ?? props.tuner.globalJumpTargets ?? null,
  );

  function SoloClauseEditor(clauseProps: { readonly axis: SoloTunerAxis }) {
    const [open, setOpen] = createSignal(false);
    const currentOpt = () =>
      clauseProps.axis.options.find((o) => o.value === clauseProps.axis.currentValue);
    const displayLabel = () => currentOpt()?.label ?? clauseProps.axis.currentValue;
    const isOffGrid = () =>
      currentOpt() !== undefined && currentOpt()!.coherent && !currentOpt()!.activeInSweep;

    return (
      <Popover.Root open={open()} onOpenChange={setOpen} placement="bottom-start" gutter={6}>
        <Popover.Trigger
          class={cx(styles.clauseBtn, isOffGrid() && styles.clauseBtnOverridden)}
          aria-label={`${clauseProps.axis.label}: ${displayLabel()}`}
          title={`${clauseProps.axis.label} — ${clauseProps.axis.description}`}
        >
          <span>{displayLabel()}</span>
          <ChevronDown size={11} strokeWidth={1.9} />
        </Popover.Trigger>
        <Popover.Portal>
          <Popover.Content class="ll-popover">
            <div class={styles.popHead}>
              <span class="eyebrow">{clauseProps.axis.label}</span>
              <span class={styles.popDesc}>{clauseProps.axis.description}</span>
            </div>
            <div class={styles.popList}>
              <For each={clauseProps.axis.options}>
                {(opt) => {
                  const isSurr = () => opt.fidelity === 'surrogate';
                  const delta = () =>
                    props.metric === 'soloBgg'
                      ? (opt.deltaSoloBgg ?? null)
                      : (opt.deltaSoloScore ?? null);
                  const sd = () => (props.metric === 'soloBgg' ? opt.soloBggSd : opt.soloScoreSd);
                  const good = () => delta() !== null && delta()! > 0.005;
                  const bad = () => delta() !== null && delta()! < -0.005;
                  return (
                    <Show
                      when={opt.coherent}
                      fallback={
                        <div
                          class={`${styles.popItem} ${styles.isUnsim}`}
                          title={opt.forbiddenReason ?? 'Incompatible with current rules'}
                        >
                          <span>{opt.label}</span>
                          <span class="mono">incompatible</span>
                        </div>
                      }
                    >
                      <button
                        type="button"
                        class={cx(styles.popItem, opt.isCurrent && styles.isCur)}
                        title={
                          isSurr()
                            ? `Predicted from similar rulesets (0g tested yet, ±${(sd() ?? 0).toFixed(props.metric === 'soloBgg' ? 2 : 1)} SD)`
                            : opt.hint
                        }
                        onClick={() => {
                          props.onSelectOption(clauseProps.axis.name, opt);
                          setOpen(false);
                        }}
                      >
                        <span class={styles.popName}>
                          <span>{opt.label}</span>
                          <Show when={!opt.activeInSweep}>
                            <span class={styles.popFlag}>off grid</span>
                          </Show>
                        </span>
                        <span class={`${styles.popMeta} mono`}>
                          <Show when={!opt.isCurrent} fallback="current">
                            <Show when={delta() !== null}>
                              <Show when={isSurr()}>
                                <LowConfMark title="Surrogate estimate (0g)" />{' '}
                              </Show>
                              <span class={cx(good() && 'delta-pos', bad() && 'delta-neg')}>
                                {formatSoloSigned2(delta()!)}
                              </span>
                              {isSurr()
                                ? ` ±${(sd() ?? 0).toFixed(props.metric === 'soloBgg' ? 2 : 1)} · 0g`
                                : ` · ${fidelityLabel(opt.fidelity)}`}
                            </Show>
                          </Show>
                        </span>
                      </button>
                    </Show>
                  );
                }}
              </For>
            </div>
          </Popover.Content>
        </Popover.Portal>
      </Popover.Root>
    );
  }

  return (
    <Plate class={styles.sentenceBar} aria-label="Active solo ruleset configurator">
      <div class={styles.commandRow} style={{ 'padding-top': 0, 'border-top': 0 }}>
        <SegmentedControl
          aria-label="Select 1P solo mode"
          options={modeOptions()}
          value={props.tuner.modeId ?? modeOptions()[0]?.value ?? ''}
          onChange={props.onSelectMode}
        />
        <Show when={props.pending}>
          <span class={`${styles.outcomeRef} mono`}>Updating…</span>
        </Show>
      </div>

      <Show when={!props.tuner.coherent && props.tuner.forbiddenReason}>
        <div
          role="alert"
          style={{
            display: 'flex',
            'align-items': 'center',
            gap: '8px',
            color: 'var(--delta-neg)',
            'font-size': '12px',
          }}
        >
          <AlertTriangle size={14} strokeWidth={2} />
          <span>{props.tuner.forbiddenReason}</span>
        </div>
      </Show>

      <div class={styles.categoryRows}>
        <div class={styles.categoryRow}>
          <For each={groupedAxes()} keyed={(g) => g.group}>
            {(grp) => (
              <div class={styles.catGroup}>
                <span class={`eyebrow ${styles.catLabel}`}>{grp().group}</span>
                <div class={styles.catChips}>
                  <For each={grp().axes} keyed={(a) => a.name}>
                    {(ax) => <SoloClauseEditor axis={ax()} />}
                  </For>
                </div>
              </div>
            )}
          </For>
        </div>
      </div>

      <Show when={selected()}>
        {(cur) => {
          const isSurr = () => cur().source === 'surrogate';
          return (
            <div class={styles.outcomeStrip} aria-label="Live solo outcome preview">
              <div class={styles.outcomeMetric}>
                <span class="eyebrow">SoloScore</span>
                <div class={`${styles.outcomeValue} mono`}>
                  <strong>{cur().soloScore.toFixed(1)}</strong>
                  <Show when={isSurr()}>
                    <span class={styles.outcomeCi}>±{cur().soloScoreSd.toFixed(1)}</span>
                  </Show>
                  <Show when={compareRef()}>
                    {(d) => (
                      <span
                        class={cx(d().dScore >= 0 ? 'delta-pos' : 'delta-neg', styles.outcomeDelta)}
                      >
                        {formatSoloSigned2(d().dScore)}
                      </span>
                    )}
                  </Show>
                </div>
              </div>

              <div class={styles.outcomeMetric}>
                <span class="eyebrow">1P Appeal (BGG)</span>
                <div class={`${styles.outcomeValue} mono`}>
                  <strong>{cur().soloBgg.toFixed(2)}</strong>
                  <Show when={isSurr()}>
                    <span class={styles.outcomeCi}>±{cur().soloBggSd.toFixed(2)}</span>
                  </Show>
                  <Show when={compareRef()}>
                    {(d) => (
                      <span
                        class={cx(d().dBgg >= 0 ? 'delta-pos' : 'delta-neg', styles.outcomeDelta)}
                      >
                        {formatSoloSigned2(d().dBgg)}
                      </span>
                    )}
                  </Show>
                </div>
              </div>

              <div class={styles.outcomeMetric}>
                <span class="eyebrow">Shared-Box Uplift</span>
                <div class={`${styles.outcomeValue} mono`}>
                  <strong>{formatSoloSigned2(cur().sharedBoxUplift)}</strong>
                  <span class={styles.outcomeCi}>Box {cur().combinedBoxBgg.toFixed(2)}</span>
                  <Show when={compareRef()}>
                    {(d) => (
                      <span
                        class={cx(
                          d().dUplift >= 0 ? 'delta-pos' : 'delta-neg',
                          styles.outcomeDelta,
                        )}
                      >
                        {formatSoloSigned2(d().dUplift)}
                      </span>
                    )}
                  </Show>
                </div>
              </div>

              <div class={styles.outcomeBadges}>
                <Show when={compareRef()}>
                  {(d) => <span class={`${styles.outcomeRef} mono`}>{d().label}</span>}
                </Show>
                <Show when={cur().winRate !== null}>
                  <span class={`${styles.outcomeRef} mono`}>
                    Win {(cur().winRate! * 100).toFixed(1)}%
                  </span>
                </Show>
                <Show
                  when={!isSurr()}
                  fallback={<Badge tone="caution">Surrogate estimate · 0g</Badge>}
                >
                  <Badge tone={cur().fidelity === 'high' ? 'accent' : 'neutral'}>
                    {cur().fidelity === 'high'
                      ? `High · ${cur().gamesTested}g`
                      : `Screen · ${cur().gamesTested}g`}
                  </Badge>
                </Show>
                <Badge tone={cur().activeInSweep ? 'baseline' : 'caution'}>
                  {cur().activeInSweep ? 'In sweep' : 'Paused in sweep'}
                </Badge>
              </div>
            </div>
          );
        }}
      </Show>

      <div class={styles.commandRow}>
        <div class={styles.cmdGroup}>
          <Button
            active={
              Boolean(jumpTargets()?.bestScore) &&
              selected()?.cellKey === jumpTargets()?.bestScore?.cellKey
            }
            aria-pressed={
              Boolean(jumpTargets()?.bestScore) &&
              selected()?.cellKey === jumpTargets()?.bestScore?.cellKey
                ? 'true'
                : 'false'
            }
            disabled={!jumpTargets()?.bestScore}
            onClick={() => {
              const t = jumpTargets()?.bestScore;
              if (t) props.onJumpTarget(t.cellKey, t.configId);
            }}
          >
            <Star size={12} strokeWidth={1.8} />
            <span>Best SoloScore</span>
            <Show when={jumpTargets()?.bestScore}>
              {(t) => <span class={`mono ${styles.cmdScore}`}>{t().soloScore.toFixed(1)}</span>}
            </Show>
          </Button>

          <Button
            active={
              Boolean(jumpTargets()?.bestAppeal) &&
              selected()?.cellKey === jumpTargets()?.bestAppeal?.cellKey
            }
            aria-pressed={
              Boolean(jumpTargets()?.bestAppeal) &&
              selected()?.cellKey === jumpTargets()?.bestAppeal?.cellKey
                ? 'true'
                : 'false'
            }
            disabled={!jumpTargets()?.bestAppeal}
            onClick={() => {
              const t = jumpTargets()?.bestAppeal;
              if (t) props.onJumpTarget(t.cellKey, t.configId);
            }}
          >
            <Heart size={12} strokeWidth={1.8} />
            <span>Best 1P appeal</span>
            <Show when={jumpTargets()?.bestAppeal}>
              {(t) => <span class={`mono ${styles.cmdScore}`}>{t().soloBgg.toFixed(2)}</span>}
            </Show>
          </Button>

          <Button
            active={
              Boolean(jumpTargets()?.bestTradeoff) &&
              selected()?.cellKey === jumpTargets()?.bestTradeoff?.cellKey
            }
            aria-pressed={
              Boolean(jumpTargets()?.bestTradeoff) &&
              selected()?.cellKey === jumpTargets()?.bestTradeoff?.cellKey
                ? 'true'
                : 'false'
            }
            disabled={!jumpTargets()?.bestTradeoff}
            onClick={() => {
              const t = jumpTargets()?.bestTradeoff;
              if (t) props.onJumpTarget(t.cellKey, t.configId);
            }}
          >
            <GitCommitHorizontal size={12} strokeWidth={1.8} />
            <span>Best overall trade-off</span>
            <Show when={jumpTargets()?.bestTradeoff}>
              {(t) => (
                <span class={`mono ${styles.cmdScore}`}>
                  {t().soloScore.toFixed(0)} · {t().soloBgg.toFixed(2)}
                </span>
              )}
            </Show>
          </Button>
        </div>

        <div class={styles.cmdGroup}>
          <Button
            variant={props.isPinnedBaseline ? 'baseline' : 'default'}
            disabled={!selected()}
            onClick={props.onTogglePin}
          >
            <Show
              when={props.isPinnedBaseline}
              fallback={
                <>
                  <Pin size={12} strokeWidth={1.8} />
                  <span>{props.hasBaseline ? 'Replace baseline' : 'Pin as baseline'}</span>
                </>
              }
            >
              <PinOff size={12} strokeWidth={1.8} />
              <span>Unpin baseline</span>
            </Show>
          </Button>

          <Button disabled={!props.canGoBack} onClick={props.onBack} title="Step back (Backspace)">
            <Undo2 size={12} strokeWidth={1.8} />
            <span>Back</span>
          </Button>
        </div>
      </div>
    </Plate>
  );
}
