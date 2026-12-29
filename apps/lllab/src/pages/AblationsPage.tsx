import { useSearchParams } from '@solidjs/router';
import { createDeferred, createMemo, For, Show } from 'solid-js';
import * as v from 'valibot';
import { getAblationsQuery } from '~/lib/client/queries';
import {
  AblationSortKeySchema,
  type AblationSortKey,
  type CqrCounterfactual,
  type PairedCrnAblation,
} from '~/lib/domain/ablations';
import { EmptyState, FilterBar, PageHeader, PageShell, Select } from '~/ui';
import { CqrCounterfactualView } from './ablations/CqrCounterfactualView';
import { PairedAblationView } from './ablations/PairedAblationView';

export interface AblationsPageProps {
  readonly embedded?: boolean;
}

export default function AblationsPage(props: AblationsPageProps = {}) {
  const data = createDeferred(() => getAblationsQuery());
  const [searchParams, setSearchParams] = useSearchParams();

  const activeExperiment = createMemo(() => {
    const exps = data().experiments;
    if (exps.length === 0) return null;
    const requested = typeof searchParams.exp === 'string' ? searchParams.exp : null;
    if (requested) {
      const hit = exps.find((e) => e.id === requested);
      if (hit) return hit;
    }
    return exps[0] ?? null;
  });

  const pairedExperiment = createMemo<PairedCrnAblation | null>(() => {
    const exp = activeExperiment();
    return exp?.kind === 'paired-crn-ablation' ? exp : null;
  });

  const cqrExperiment = createMemo<CqrCounterfactual | null>(() => {
    const exp = activeExperiment();
    return exp?.kind === 'cqr-counterfactual' ? exp : null;
  });

  const activeSort = createMemo<AblationSortKey>(() => {
    const raw = typeof searchParams.sort === 'string' ? searchParams.sort : null;
    const parsed = v.safeParse(AblationSortKeySchema, raw);
    return parsed.success ? parsed.output : 'pareto2to6';
  });

  const activeBoard = createMemo(() =>
    typeof searchParams.board === 'string' && searchParams.board ? searchParams.board : 'all',
  );

  const selectedVariantId = createMemo(() =>
    typeof searchParams.variant === 'string' && searchParams.variant ? searchParams.variant : null,
  );

  const filterMeta = createMemo(() => {
    const exp = activeExperiment();
    if (!exp) return '';
    if (exp.kind === 'paired-crn-ablation') {
      const pRange =
        exp.playerCounts.length > 0
          ? `${exp.playerCounts[0]}–${exp.playerCounts[exp.playerCounts.length - 1]}P`
          : '';
      return `${exp.totalGames.toLocaleString('en-US')} games · N=${exp.gamesPerMatch} · ${pRange}`;
    }
    return `${exp.scenarios.length} counterfactual scenarios · EB5 ${exp.championEb5.toFixed(2)}`;
  });

  function selectExperiment(id: string) {
    setSearchParams({ exp: id, variant: undefined, board: undefined }, { replace: true });
  }

  const body = () => (
    <Show
      when={data().ready && activeExperiment()}
      fallback={
        <EmptyState
          title="No ablation studies yet"
          description="Drop an ablations/index.json manifest and experiment JSONs into lllab-data/ablations/ to inspect paired-CRN mechanic ablations and CQR counterfactuals here."
        />
      }
    >
      {(exp) => (
        <>
          <FilterBar aria-label="Ablation experiment selector" meta={filterMeta()}>
            <Select
              id="ablation-experiment-select"
              aria-label="Select ablation study"
              value={exp().id}
              onChange={(e) => selectExperiment(e.currentTarget.value)}
            >
              <For each={data().experiments} keyed={(item) => item.id}>
                {(item) => <option value={item().id}>{item().title}</option>}
              </For>
            </Select>
          </FilterBar>

          <Show when={pairedExperiment()}>
            {(paired) => (
              <PairedAblationView
                experiment={paired()}
                selectedVariantId={selectedVariantId()}
                boardFilter={activeBoard()}
                sortBy={activeSort()}
                onSelectVariant={(variantId) =>
                  setSearchParams({ variant: variantId }, { replace: true })
                }
                onChangeBoard={(board) =>
                  setSearchParams(
                    { board: board === 'all' ? undefined : board, variant: undefined },
                    { replace: true },
                  )
                }
                onChangeSort={(sort) => setSearchParams({ sort }, { replace: true })}
              />
            )}
          </Show>

          <Show when={cqrExperiment()}>
            {(cqr) => <CqrCounterfactualView experiment={cqr()} />}
          </Show>
        </>
      )}
    </Show>
  );

  return (
    <Show when={!props.embedded} fallback={body()}>
      <PageShell>
        <PageHeader title="Ablations" />
        {body()}
      </PageShell>
    </Show>
  );
}
