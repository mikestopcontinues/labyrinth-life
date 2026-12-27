import { useNavigate } from '@solidjs/router';
import { ArrowRight } from '@lucide/solid';
import { createDeferred, createMemo, Show } from 'solid-js';
import { getRoleStudioQuery } from '~/lib/client/queries';
import { normalizeFlatName, useRoleStudioWorkingSet } from '~/lib/client/roleStudioState';
import {
  DeckHealthView,
  type DeckHealthBottomRow,
  type DeckHealthBreakdown,
  type DeckHealthNonHumanRow,
} from '~/lib/components/DeckHealthView';
import { RoleCalibrationStudies } from '~/lib/components/RoleCalibrationStudies';
import {
  computeLiveDeckHealthObjective,
  computeLiveRepeatedStems,
  isNonHumanOntologySlug,
  normalizeOntologySlug,
  type RoleDimensionKey,
} from '~/lib/domain/roleHealth';
import { paths } from '~/router';
import { EmptyState, LinkButton, PageHeader, PageShell } from '~/ui';

export default function RoleHealthPage() {
  const data = createDeferred(() => getRoleStudioQuery());
  const navigate = useNavigate();
  const ws = useRoleStudioWorkingSet(data, { hydrateOnMount: true });

  const liveDeckHealth = createMemo(() => {
    const list = ws.roles();
    if (list.length === 0) return null;
    const dists = ws.liveDistributions();
    const stems = computeLiveRepeatedStems(
      list.map((r) => ({ id: r.id, activeText: ws.activeText(r) })),
    );

    let scoreSum = 0;
    let editedCount = 0;
    const scored = list.map((r) => {
      const opt = ws.activeOption(r);
      const score = opt?.composite100 ?? r.deckComposite100;
      scoreSum += score;
      if (ws.isCardEdited(r)) editedCount += 1;
      const flat = ws.activeText(r).replaceAll('\n', ' ').trim();
      const ontology = ws.activeDimensionValue(r, 'ontology') ?? 'human_vocational_aspirational';
      const agency10 = opt?.inhabitableAgency10 ?? r.inhabitableAgency10 ?? 7.5;
      return { r, score, flat, ontology, agency10 };
    });

    const objective = computeLiveDeckHealthObjective({
      meanQuality100: scoreSum / list.length,
      distributions: dists,
      priors: ws.activePriors(),
      priorBands: ws.activePriorBands(),
      repeatedStems: stems.duplicateStems,
    });

    const asc = scored.toSorted((a, b) => a.score - b.score || b.r.deckRank - a.r.deckRank);
    const weakestRankById = new Map<string, number>();
    asc.forEach((item, idx) => weakestRankById.set(item.r.id, idx + 1));

    const bottom15: DeckHealthBottomRow[] = asc.slice(0, 15).map((item, idx) => {
      const entry = ws.cardOptionsEntry(item.r.id);
      const allOpts = entry ? [...entry.options, ...(entry.priorOptions ?? [])] : [];
      const topIdeas = allOpts
        .filter(
          (o) =>
            !o.isOriginal &&
            o.composite100 !== undefined &&
            normalizeFlatName(o.flatName) !== normalizeFlatName(item.flat),
        )
        .toSorted((a, b) => (b.composite100 ?? 0) - (a.composite100 ?? 0))
        .slice(0, 3)
        .map((o) => ({ flatName: o.flatName, score: o.composite100! }));
      return {
        weakestRank: idx + 1,
        cardId: item.r.id,
        powers: item.r.powers,
        flatName: item.flat,
        ontology: item.ontology,
        setFit100: item.score,
        topIdeas,
      };
    });

    const nonHumans: DeckHealthNonHumanRow[] = scored
      .filter((item) => isNonHumanOntologySlug(item.ontology))
      .toSorted((a, b) => b.score - a.score || a.r.id.localeCompare(b.r.id))
      .map((item) => ({
        cardId: item.r.id,
        powers: item.r.powers,
        flatName: item.flat,
        ontology: item.ontology,
        agency10: item.agency10,
        workingSetFit100: item.score,
        workingWeakestRank: weakestRankById.get(item.r.id) ?? 60,
      }));

    const breakdown: DeckHealthBreakdown = {
      ...objective,
      duplicateStems: stems.duplicateStems.map((s) => ({ stem: s.stem, count: s.count })),
      empiricalDistributions: dists.shares,
    };

    return {
      objective: breakdown,
      modifiedCount: editedCount,
      bottom15,
      nonHumans,
      repeatedStems: stems.duplicateStems,
    };
  });

  function inspectCard(cardId: string) {
    navigate(paths.roles.cards({ focus: cardId }));
  }

  function filterStem(stem: string) {
    navigate(paths.roles.cards({ stem }));
  }

  function filterDimension(dim: RoleDimensionKey, bucket: string) {
    const normalized = dim === 'ontology' ? (normalizeOntologySlug(bucket) ?? bucket) : bucket;
    navigate(paths.roles.cards({ [dim]: normalized }));
  }

  return (
    <PageShell>
      <PageHeader
        title="Deck Health"
        actions={
          <LinkButton href={paths.roles.cards()} variant="primary">
            <span>Open Cards (120)</span>
            <ArrowRight size={13} strokeWidth={1.8} />
          </LinkButton>
        }
      />

      <Show
        when={
          ws.workingBaselineAudit() || ws.setGradient()
            ? { audit: ws.workingBaselineAudit(), sg: ws.setGradient() }
            : false
        }
        fallback={
          <EmptyState
            title="Deck health audit unavailable"
            description={
              <>
                Waiting for <code>working-baseline-v1-audit.json</code> or{' '}
                <code>deck-set-gradient-study.json</code>.
              </>
            }
          />
        }
      >
        {(bundle) => (
          <DeckHealthView
            audit={bundle().audit}
            priors={bundle().audit?.priors ?? bundle().sg?.priors}
            priorBands={bundle().audit?.priorBands ?? bundle().sg?.priorBands}
            fallbackBefore={bundle().sg?.initialBreakdown}
            fallbackAfter={bundle().sg?.optimizedBreakdown}
            liveObjective={liveDeckHealth()?.objective}
            liveModifiedCount={liveDeckHealth()?.modifiedCount}
            liveBottom15={liveDeckHealth()?.bottom15}
            liveNonHumans={liveDeckHealth()?.nonHumans}
            liveRepeatedStems={liveDeckHealth()?.repeatedStems}
            liveDistributions={ws.liveDistributions()}
            onInspectCard={inspectCard}
            onSearchStem={filterStem}
            onFilterDimension={filterDimension}
          />
        )}
      </Show>

      <RoleCalibrationStudies roleStudies={data().roleStudies} />
    </PageShell>
  );
}
