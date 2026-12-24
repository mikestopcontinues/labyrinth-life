import { Show } from 'solid-js';
import type { BayesianRun, DatasetEpoch } from '~/lib/domain/schemas';
import { Badge, Button, Plate, SegmentedControl } from '~/ui';
import styles from './BayesianRunBanner.module.css';

export interface BayesianRunBannerProps {
  epoch: DatasetEpoch;
  availableEpochs: readonly DatasetEpoch[];
  bayesianRun: BayesianRun | null;
  model?: string | null;
  selectedKey?: string | null;
  onSelectEpoch: (epoch: DatasetEpoch) => void;
  onSelectTopKey?: (key: string) => void;
}

const EPOCH_OPTIONS = [
  { value: 'v9' as const, label: 'v9 Live Search' },
  { value: 'v7' as const, label: 'v7/v8 Archive' },
];

export function BayesianRunBanner(props: BayesianRunBannerProps) {
  const showBar = () => props.availableEpochs.length > 1 || props.bayesianRun !== null;

  return (
    <Show when={showBar()}>
      <Plate class={styles.banner} aria-label="Dataset version and live search status">
        <div class={styles.left}>
          <Show
            when={props.availableEpochs.length > 1}
            fallback={
              <Badge tone="accent">
                {props.epoch === 'v9' ? 'v9 Live Search' : 'v7/v8 Archive'}
              </Badge>
            }
          >
            <SegmentedControl
              aria-label="Dataset version"
              value={props.epoch}
              options={EPOCH_OPTIONS}
              onChange={(next) => props.onSelectEpoch(next)}
            />
          </Show>

          <Show when={props.bayesianRun}>
            {(run) => (
              <>
                <Badge
                  tone={
                    run().status === 'running' || run().status === 'seeding'
                      ? 'accent'
                      : run().status === 'paused'
                        ? 'caution'
                        : 'neutral'
                  }
                >
                  {run().status} · round {run().iteration}
                </Badge>
                <Show when={props.model}>{(m) => <Badge>{m()}</Badge>}</Show>
              </>
            )}
          </Show>
        </div>

        <Show when={props.bayesianRun}>
          {(run) => (
            <div class={`${styles.metrics} mono`}>
              <span title="Rulesets tested so far out of the active search grid">
                Tested{' '}
                <strong>
                  {run().measuredConfigs}/{run().activeGridSize}
                </strong>
              </span>
              <span title="Combined area under the top trade-off curve (higher is better)">
                Coverage <strong>{run().paretoHypervolume.toFixed(1)}</strong> (
                {run().paretoFrontierCount} top)
              </span>
              <span title="Highest combined 2P–6P AI + player rating score with 90% confidence range">
                Best Combined <strong>{run().topJoint5.toFixed(2)}</strong> [
                {run().topJoint5Ci90[0].toFixed(1)}–{run().topJoint5Ci90[1].toFixed(1)}]
              </span>
              <Show
                when={run().throughputEvalsPerSec > 0}
                fallback={
                  <span>
                    <strong>{run().totalGames.toLocaleString()}</strong> games
                  </span>
                }
              >
                <span title="Neural network leaf evaluations per second across live simulation workers">
                  <strong>{Math.round(run().throughputEvalsPerSec).toLocaleString()}</strong>{' '}
                  evals/s
                </span>
              </Show>
              <span title="Share of search budget spent refining top contenders vs. exploring new areas">
                Focus/Explore {Math.round(run().acquisitionMix.lucbFrac * 100)}%/
                {Math.round(run().acquisitionMix.coverageFrac * 100)}%
              </span>
              <Show when={props.onSelectTopKey && run().topConfigKey}>
                <Button
                  active={props.selectedKey === run().topConfigKey}
                  aria-pressed={props.selectedKey === run().topConfigKey ? 'true' : 'false'}
                  title={
                    props.selectedKey === run().topConfigKey
                      ? 'Already viewing the #1 global combined (2P–6P) ruleset'
                      : 'Jump to the #1 global combined (2P–6P) ruleset across all boards'
                  }
                  onClick={() => props.onSelectTopKey?.(run().topConfigKey)}
                >
                  {props.selectedKey === run().topConfigKey ? 'Viewing Best' : 'Inspect Best'}
                </Button>
              </Show>
            </div>
          )}
        </Show>
      </Plate>
    </Show>
  );
}
