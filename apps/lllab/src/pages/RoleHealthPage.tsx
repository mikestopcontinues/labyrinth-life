import { useNavigate } from '@solidjs/router';
import { ArrowRight } from '@lucide/solid';
import { createDeferred, createMemo, createSignal, onSettled, Show } from 'solid-js';
import * as v from 'valibot';
import { readStorage } from '~/lib/client/persisted';
import { getRoleStudioQuery } from '~/lib/client/queries';
import {
  DeckHealthView,
  type CategoryCredibleBand,
  type DeckHealthAudit,
  type DeckHealthBottomRow,
  type DeckHealthBreakdown,
  type DeckHealthNonHumanRow,
} from '~/lib/components/DeckHealthView';
import { RoleCalibrationStudies } from '~/lib/components/RoleCalibrationStudies';
import { parseRecordArray, parseRecordObject } from '~/lib/domain/narrow';
import {
  computeLiveDeckHealthObjective,
  computeLiveDimensionDistributions,
  computeLiveRepeatedStems,
  isNonHumanOntologySlug,
  normalizeOntologySlug,
  type RoleDimensionKey,
} from '~/lib/domain/roleHealth';
import { paths } from '~/router';
import { EmptyState, LinkButton, PageHeader, PageShell } from '~/ui';

interface RoleItem {
  deckRank: number;
  id: string;
  powers: [string, string];
  flatName: string;
  printName: string;
  deckComposite100: number;
  ontology?: string;
  ontologySecondary?: string | null;
  worldLayer?: string;
  worldLayerSecondary?: string | null;
  register?: string;
  comedicDevice?: string;
  humanDomain?: string;
  humanDomainSecondary?: string | null;
  softShares?: Partial<Record<RoleDimensionKey, Record<string, number>>>;
  inhabitableAgency10?: number;
}

interface WritersRoomOption {
  optionNumber: number;
  isOriginal?: boolean;
  flatName: string;
  printName: string;
  composite100?: number;
  ontology?: string;
  ontologySecondary?: string | null;
  worldLayer?: string;
  worldLayerSecondary?: string | null;
  register?: string;
  comedicDevice?: string;
  humanDomain?: string;
  humanDomainSecondary?: string | null;
  softShares?: Partial<Record<RoleDimensionKey, Record<string, number>>>;
  inhabitableAgency10?: number;
}

interface WritersRoomCard {
  id: string;
  options: WritersRoomOption[];
  priorOptions?: WritersRoomOption[];
}

interface SetGradientStudy {
  priors?: Record<string, Record<string, number>>;
  priorBands?: Record<string, Record<string, CategoryCredibleBand>>;
  initialBreakdown?: DeckHealthBreakdown;
  optimizedBreakdown?: DeckHealthBreakdown;
}

const STORAGE_KEY = 'lllab-role-explorer-state-v1';

const SavedRoleEditsSchema = v.object({
  chosenOption: v.optional(v.record(v.string(), v.number())),
  chosenFlatName: v.optional(v.record(v.string(), v.string())),
  customPrint: v.optional(v.record(v.string(), v.string())),
});

const normalizeFlatName = (value: string): string => value.trim().toLowerCase();

export default function RoleHealthPage() {
  const data = createDeferred(() => getRoleStudioQuery());
  const navigate = useNavigate();

  const [chosenOption, setChosenOption] = createSignal<Record<string, number>>({});
  const [chosenFlatName, setChosenFlatName] = createSignal<Record<string, string>>({});
  const [customPrint, setCustomPrint] = createSignal<Record<string, string>>({});

  onSettled(() => {
    const parsed = readStorage(STORAGE_KEY, v.nullable(SavedRoleEditsSchema), null);
    if (parsed?.chosenOption) setChosenOption(parsed.chosenOption);
    if (parsed?.chosenFlatName) setChosenFlatName(parsed.chosenFlatName);
    if (parsed?.customPrint) setCustomPrint(parsed.customPrint);
  });

  const roles = createMemo(() => parseRecordArray<RoleItem>(data().audit?.ranked120));
  const writersRoomMap = createMemo(() => {
    const cards = parseRecordArray<WritersRoomCard>(data().writersRoom?.cards);
    return new Map(cards.map((c) => [c.id, c]));
  });
  const priorClinicMap = createMemo(() => {
    const cards = parseRecordArray<WritersRoomCard>(data().writersRoom?.priorClinicCards);
    return new Map(cards.map((c) => [c.id, c]));
  });
  const setGradient = createMemo(() =>
    parseRecordObject<SetGradientStudy>(data().setGradient ?? data().writersRoom?.setOptimization),
  );
  const workingBaselineAudit = createMemo(() =>
    parseRecordObject<DeckHealthAudit>(data().workingBaselineAudit),
  );

  function cardOptionsEntry(cardId: string): WritersRoomCard | undefined {
    return writersRoomMap().get(cardId) ?? priorClinicMap().get(cardId);
  }

  function activeOption(r: RoleItem): WritersRoomOption | null {
    const entry = cardOptionsEntry(r.id);
    if (!entry) return null;
    const allOpts = [...entry.options, ...(entry.priorOptions ?? [])];
    if (allOpts.length === 0) return null;
    const flat = chosenFlatName()[r.id];
    if (flat) {
      const target = normalizeFlatName(flat);
      const byName = allOpts.find((o) => normalizeFlatName(o.flatName) === target);
      if (byName) return byName;
    }
    const optNum = chosenOption()[r.id];
    if (optNum !== undefined) {
      const byNum = allOpts.find((o) => o.optionNumber === optNum);
      if (byNum) return byNum;
    }
    return (
      allOpts.find((o) => o.isOriginal) ??
      allOpts.find((o) => o.optionNumber === 1) ??
      allOpts[0] ??
      null
    );
  }

  function activeText(r: RoleItem): string {
    const cp = customPrint();
    if (Object.hasOwn(cp, r.id) && cp[r.id] !== undefined) {
      return cp[r.id]!;
    }
    const opt = activeOption(r);
    if (opt && !opt.isOriginal) return opt.printName;
    return r.printName;
  }

  function activeDimensionValue(r: RoleItem, dim: RoleDimensionKey): string | undefined {
    const opt = activeOption(r);
    const val = opt?.[dim] ?? r[dim];
    return dim === 'ontology' ? normalizeOntologySlug(val) : val;
  }

  function isCardEdited(r: RoleItem): boolean {
    const cp = customPrint();
    if (
      Object.hasOwn(cp, r.id) &&
      cp[r.id] !== undefined &&
      cp[r.id]!.trim() !== r.printName.trim()
    ) {
      return true;
    }
    const opt = activeOption(r);
    return Boolean(opt && !opt.isOriginal);
  }

  const activePriors = createMemo(
    () => workingBaselineAudit()?.priors ?? setGradient()?.priors ?? {},
  );
  const activePriorBands = createMemo(
    () => workingBaselineAudit()?.priorBands ?? setGradient()?.priorBands,
  );

  const liveDistributions = createMemo(() =>
    computeLiveDimensionDistributions(
      roles().map((r) => {
        const opt = activeOption(r);
        const softShares = opt
          ? (opt.softShares ?? (opt.isOriginal ? r.softShares : undefined))
          : r.softShares;
        return {
          ontology: activeDimensionValue(r, 'ontology'),
          worldLayer: activeDimensionValue(r, 'worldLayer'),
          register: activeDimensionValue(r, 'register'),
          comedicDevice: activeDimensionValue(r, 'comedicDevice'),
          humanDomain: activeDimensionValue(r, 'humanDomain'),
          softShares,
        };
      }),
    ),
  );

  const liveDeckHealth = createMemo(() => {
    const list = roles();
    if (list.length === 0) return null;
    const dists = liveDistributions();
    const stems = computeLiveRepeatedStems(
      list.map((r) => ({ id: r.id, activeText: activeText(r) })),
    );

    let scoreSum = 0;
    let editedCount = 0;
    const scored = list.map((r) => {
      const opt = activeOption(r);
      const score = opt?.composite100 ?? r.deckComposite100;
      scoreSum += score;
      if (isCardEdited(r)) editedCount += 1;
      const flat = activeText(r).replaceAll('\n', ' ').trim();
      const ontology = activeDimensionValue(r, 'ontology') ?? 'human_vocational_aspirational';
      const agency10 = opt?.inhabitableAgency10 ?? r.inhabitableAgency10 ?? 7.5;
      return { r, score, flat, ontology, agency10 };
    });

    const objective = computeLiveDeckHealthObjective({
      meanQuality100: scoreSum / list.length,
      distributions: dists,
      priors: activePriors(),
      priorBands: activePriorBands(),
      repeatedStems: stems.duplicateStems,
    });

    const asc = scored.toSorted((a, b) => a.score - b.score || b.r.deckRank - a.r.deckRank);
    const weakestRankById = new Map<string, number>();
    asc.forEach((item, idx) => weakestRankById.set(item.r.id, idx + 1));

    const bottom15: DeckHealthBottomRow[] = asc.slice(0, 15).map((item, idx) => {
      const entry = cardOptionsEntry(item.r.id);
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
          workingBaselineAudit() || setGradient()
            ? { audit: workingBaselineAudit(), sg: setGradient() }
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
            liveDistributions={liveDistributions()}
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
