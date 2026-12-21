import { Show } from 'solid-js';
import { cx } from '~/lib/client/cx';
import type { BayesianRun, DatasetEpoch } from '~/lib/domain/schemas';
import styles from './BayesianRunBanner.module.css';

export interface BayesianRunBannerProps {
  epoch: DatasetEpoch;
  availableEpochs: readonly DatasetEpoch[];
  bayesianRun: BayesianRun | null;
  model?: string | null;
  onSelectEpoch: (epoch: DatasetEpoch) => void;
  onSelectTopKey?: (key: string) => void;
}

export function BayesianRunBanner(props: BayesianRunBannerProps) {
  const showBar = () => props.availableEpochs.length > 1 || props.bayesianRun !== null;

  return (
    <Show when={showBar()}>
      <section class={`plate ${styles.banner}`} aria-label="Dataset epoch and Bayesian run status">
        <div class={styles.left}>
          <Show
            when={props.availableEpochs.length > 1}
            fallback={
              <span class="mark-tag mark-tag-select">
                {props.epoch === 'v9' ? 'v9 Bayesian' : 'v7/v8 Archive'}
              </span>
            }
          >
            <div class={styles.epochGroup} role="group" aria-label="Dataset epoch">
              <button
                type="button"
                class={cx(styles.epochBtn, props.epoch === 'v9' && styles.isOn)}
                onClick={() => props.onSelectEpoch('v9')}
              >
                v9 Bayesian
              </button>
              <button
                type="button"
                class={cx(styles.epochBtn, props.epoch === 'v7' && styles.isOn)}
                onClick={() => props.onSelectEpoch('v7')}
              >
                v7/v8 Archive
              </button>
            </div>
          </Show>

          <Show when={props.bayesianRun}>
            {(run) => (
              <>
                <span
                  class={cx(
                    'mark-tag',
                    run().status === 'running' || run().status === 'seeding'
                      ? 'mark-tag-select'
                      : run().status === 'paused'
                        ? 'mark-tag-caution'
                        : '',
                  )}
                >
                  {run().status} · iter {run().iteration}
                </span>
                <Show when={props.model}>{(m) => <span class="mark-tag">{m()}</span>}</Show>
              </>
            )}
          </Show>
        </div>

        <Show when={props.bayesianRun}>
          {(run) => (
            <div class={`${styles.metrics} mono`}>
              <span>
                Grid{' '}
                <strong>
                  {run().measuredConfigs}/{run().activeGridSize}
                </strong>
              </span>
              <span>
                HV <strong>{run().paretoHypervolume.toFixed(1)}</strong> (
                {run().paretoFrontierCount} frontier)
              </span>
              <span>
                Top Joint5 <strong>{run().topJoint5.toFixed(2)}</strong> [
                {run().topJoint5Ci90[0].toFixed(1)}–{run().topJoint5Ci90[1].toFixed(1)}]
              </span>
              <span>
                <strong>{Math.round(run().throughputEvalsPerSec).toLocaleString()}</strong> evals/s
              </span>
              <span>
                LUCB/Cov {Math.round(run().acquisitionMix.lucbFrac * 100)}/
                {Math.round(run().acquisitionMix.coverageFrac * 100)}
              </span>
              <Show when={props.onSelectTopKey && run().topConfigKey}>
                <button
                  type="button"
                  class="btn"
                  onClick={() => props.onSelectTopKey?.(run().topConfigKey)}
                >
                  Inspect Top
                </button>
              </Show>
            </div>
          )}
        </Show>
      </section>
    </Show>
  );
}
