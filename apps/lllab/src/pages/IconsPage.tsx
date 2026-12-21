import * as Dialog from '@kobalte/core/dialog';
import { useSearchParams } from '@solidjs/router';
import { Check, Copy, Download, RotateCcw, X } from '@lucide/solid';
import {
  createDeferred,
  createEffect,
  createMemo,
  createSignal,
  For,
  onSettled,
  Show,
  untrack,
} from 'solid-js';
import * as v from 'valibot';
import {
  CANONICAL_POWER_META,
  CARD_N_CORRIDOR_COLOR,
  CardSvg,
  EIGHT_SHOWCASE_PAIRS,
  HUE_PAIRED_ORDER,
} from '@labyrinth-life/ui';
import { cx } from '~/lib/client/cx';
import { readStorage, writeStorage } from '~/lib/client/persisted';
import { getIconStudioQuery } from '~/lib/client/queries';
import { CornerPentagon } from '~/lib/components/CornerPentagon';
import { PlateHeader } from '~/lib/components/PlateHeader';
import { parseRecordArray, parseStringRecord } from '~/lib/domain/narrow';
import { paths } from '~/router';
import styles from './IconsPage.module.css';

interface IconCandidate {
  id: string;
  power: string;
  authorModel: string;
  slot: number;
  register: string;
  title: string;
  metaphor: string;
  svgPathD: string;
  balancedSvgPathD?: string;
  totalScore100: number;
  rankWithinPower: number;
  printPhysics?: { inkCoverageRatio?: number };
  opticalBalance?: {
    balancedOpticalMass?: number;
    p90InkDepth?: number;
    solidityDiagnosis?: string;
  };
  empiricalPlayerModel?: { empiricalPlayerScore100?: number };
  decisionEval?: { meanTruePowerPosterior?: number; top1Power120?: string };
  astraJury?: { compositeRaw10?: number };
  fableJury?: { compositeRaw10?: number };
  carbonJury?: { compositeRaw10?: number };
}

interface RankedSet {
  setId: string;
  name: string;
  strategyTag: string;
  description: string;
  rank: number;
  iconsByPower: Record<string, string>;
  totalSetScore100?: number;
  meanIconScore100?: number;
  maxPairwiseRotationalIou?: number;
  meanEmpiricalPlayerScore100?: number;
  balancedOpticalMassCv?: number;
}

const STORAGE_KEY = 'lllab-icon-explorer-state-v1';

const IconStorageSchema = v.object({
  activePower: v.optional(v.string()),
  activeSetId: v.optional(v.string()),
  selectedByPower: v.optional(v.record(v.string(), v.string())),
  microRound: v.optional(v.number()),
  useBalancedPath: v.optional(v.boolean()),
});

export default function IconsPage() {
  const data = createDeferred(() => getIconStudioQuery());
  const [searchParams, setSearchParams] = useSearchParams(paths.sims.icons);

  const candidates = createMemo(() =>
    parseRecordArray<IconCandidate>(data().permutations?.candidates),
  );
  const rankedSets = createMemo(() => parseRecordArray<RankedSet>(data().permutations?.rankedSets));
  const mikeWorking = createMemo(() =>
    parseStringRecord(data().permutations?.mikeWorkingSelection),
  );

  const candidateById = createMemo(() => new Map(candidates().map((c) => [c.id, c])));
  const candidatesByPower = createMemo(() => {
    const map = new Map<string, IconCandidate[]>();
    for (const p of HUE_PAIRED_ORDER) map.set(p, []);
    for (const c of candidates()) {
      const list = map.get(c.power);
      if (list) list.push(c);
    }
    for (const list of map.values()) {
      list.sort((a, b) => a.rankWithinPower - b.rankWithinPower);
    }
    return map;
  });

  const [activePower, setActivePower] = createSignal(
    untrack(() =>
      searchParams.power && HUE_PAIRED_ORDER.includes(searchParams.power)
        ? searchParams.power
        : 'lust',
    ),
  );
  const [activeSetId, setActiveSetId] = createSignal(
    untrack(() => searchParams.set ?? 'LOCKED_CANONICAL'),
  );
  const [selectedByPower, setSelectedByPower] = createSignal<Record<string, string>>({});
  const [microRound, setMicroRound] = createSignal(1);
  const [useBalancedPath, setUseBalancedPath] = createSignal(true);
  const [exportOpen, setExportOpen] = createSignal(false);
  const [copied, setCopied] = createSignal(false);
  const [initialized, setInitialized] = createSignal(false);

  onSettled(() => {
    const parsed = readStorage(STORAGE_KEY, v.nullable(IconStorageSchema), null);
    if (parsed) {
      if (parsed.activePower && HUE_PAIRED_ORDER.includes(parsed.activePower)) {
        setActivePower(parsed.activePower);
      }
      if (parsed.activeSetId) setActiveSetId(parsed.activeSetId);
      if (parsed.selectedByPower) setSelectedByPower(parsed.selectedByPower);
      if (parsed.microRound === 0 || parsed.microRound === 1) setMicroRound(parsed.microRound);
      if (typeof parsed.useBalancedPath === 'boolean') setUseBalancedPath(parsed.useBalancedPath);
    }
    if (searchParams.power && HUE_PAIRED_ORDER.includes(searchParams.power)) {
      setActivePower(searchParams.power);
    }
    if (searchParams.set) setActiveSetId(searchParams.set);
    setInitialized(true);
  });

  createEffect(
    () => ({
      i: initialized(),
      activePower: activePower(),
      activeSetId: activeSetId(),
      selectedByPower: selectedByPower(),
      microRound: microRound(),
      useBalancedPath: useBalancedPath(),
    }),
    ({ i, ...state }) => {
      if (!i) return;
      writeStorage(STORAGE_KEY, state);
      const nextPower = state.activePower === 'lust' ? undefined : state.activePower;
      const nextSet = state.activeSetId === 'LOCKED_CANONICAL' ? undefined : state.activeSetId;
      const cur = untrack(() => ({ power: searchParams.power, set: searchParams.set }));
      if (cur.power !== nextPower || cur.set !== nextSet) {
        setSearchParams({ power: nextPower, set: nextSet }, { replace: true, scroll: false });
      }
    },
  );

  function resolveIconPath(power: string): string {
    const cid = selectedByPower()[power];
    if (cid) {
      const cand = candidateById().get(cid);
      if (cand) {
        return useBalancedPath() && cand.balancedSvgPathD ? cand.balancedSvgPathD : cand.svgPathD;
      }
    }
    return CANONICAL_POWER_META[power]?.iconPath ?? '';
  }

  const iconOverrides = createMemo(() => {
    const out: Record<string, string> = {};
    for (const p of HUE_PAIRED_ORDER) {
      out[p] = resolveIconPath(p);
    }
    return out;
  });

  function applySet(setId: string, icons: Record<string, string>) {
    setActiveSetId(setId);
    setSelectedByPower({ ...icons });
  }

  function resetToLockedCanonical() {
    setActiveSetId('LOCKED_CANONICAL');
    setSelectedByPower({});
  }

  function pickCandidate(cand: IconCandidate) {
    setActiveSetId('CUSTOM');
    setSelectedByPower((prev) => ({ ...prev, [cand.power]: cand.id }));
  }

  const activeCandidates = createMemo(() => candidatesByPower().get(activePower()) ?? []);
  const activeSelectedId = createMemo(() => selectedByPower()[activePower()] ?? null);
  const activeMeta = createMemo(() => CANONICAL_POWER_META[activePower()]);

  const exportPayload = createMemo(() => {
    const icons: Record<string, { candidateId: string; title: string; svgPathD: string }> = {};
    const sel = selectedByPower();
    const byId = candidateById();
    for (const p of HUE_PAIRED_ORDER) {
      const cid = sel[p];
      const cand = cid ? byId.get(cid) : undefined;
      icons[p] = {
        candidateId: cand?.id ?? `locked_canonical_${p}`,
        title: cand?.title ?? `Locked r=0.022 canonical ${p}`,
        svgPathD: resolveIconPath(p),
      };
    }
    return JSON.stringify(
      {
        exportedAt: new Date().toISOString(),
        preset: activeSetId(),
        microRoundScale: microRound(),
        useBalancedPath: useBalancedPath(),
        icons,
      },
      null,
      2,
    );
  });

  async function copyExport() {
    try {
      await navigator.clipboard.writeText(exportPayload());
      setCopied(true);
      setTimeout(() => setCopied(false), 2000);
    } catch {
      setCopied(false);
    }
  }

  return (
    <>
      <div class={styles.iconStudio}>
        <header class={styles.pageHead}>
          <div class={styles.headTop}>
            <h1 class={styles.pageTitle}>
              4×4 hue-paired pentagon matrix &amp; live 8-card spread
            </h1>
            <div class={styles.headActions}>
              <button
                type="button"
                class={cx('btn', microRound() === 1 && 'btn-active')}
                onClick={() => setMicroRound(microRound() === 1 ? 0 : 1)}
              >
                {microRound() === 1 ? 'Micro-round: ON' : 'Sharp corners'}
              </button>
              <button
                type="button"
                class={cx('btn', useBalancedPath() && 'btn-active')}
                onClick={() => setUseBalancedPath(!useBalancedPath())}
              >
                {useBalancedPath() ? 'Iso-balanced paths' : 'Raw paths'}
              </button>
              <button type="button" class="btn" onClick={resetToLockedCanonical}>
                <RotateCcw size={12} />
                <span>Locked r=0.022</span>
              </button>
              <button type="button" class="btn btn-active" onClick={() => setExportOpen(true)}>
                <Download size={13} />
                <span>Export JSON</span>
              </button>
            </div>
          </div>
        </header>

        <section class={`plate ${styles.presetBar}`} aria-label="16-icon set presets">
          <div class={styles.presetHead}>
            <span class="eyebrow">
              Preset Sets (updates both 4×4 matrix &amp; 8-card spread live)
            </span>
            <span class={`mono ${styles.activeSet}`}>
              Active: <strong>{activeSetId()}</strong>
            </span>
          </div>
          <div class={styles.presetStrip}>
            <button
              type="button"
              class={cx(styles.presetBtn, activeSetId() === 'LOCKED_CANONICAL' && styles.isActive)}
              onClick={resetToLockedCanonical}
            >
              <strong>Locked Production r=0.022</strong>
              <span class="mono">canonical-theme.json</span>
            </button>
            <Show when={Object.keys(mikeWorking()).length > 0}>
              <button
                type="button"
                class={cx(styles.presetBtn, activeSetId() === 'MIKE_WORKING' && styles.isActive)}
                onClick={() => applySet('MIKE_WORKING', mikeWorking())}
              >
                <strong>Mike&apos;s Working 16</strong>
                <span class="mono">v8 working selection</span>
              </button>
            </Show>
            <For each={rankedSets()}>
              {(rs) => (
                <button
                  type="button"
                  class={cx(styles.presetBtn, activeSetId() === rs.setId && styles.isActive)}
                  onClick={() => applySet(rs.setId, rs.iconsByPower)}
                  title={rs.description}
                >
                  <strong>
                    #{rs.rank} {rs.strategyTag}
                  </strong>
                  <span class="mono">
                    {rs.totalSetScore100 !== undefined ? rs.totalSetScore100.toFixed(1) : '—'}
                    <Show when={rs.maxPairwiseRotationalIou !== undefined}>
                      {` · IoU ${rs.maxPairwiseRotationalIou!.toFixed(2)}`}
                    </Show>
                  </span>
                </button>
              )}
            </For>
          </div>
        </section>

        <div class={styles.mainSplit}>
          <section class="plate">
            <PlateHeader
              number="#01"
              title="Matching OKLCH hues side-by-side at exact 120° geometry"
              caption="Click any corner pentagon to inspect and swap candidate glyphs"
            />
            <div class={styles.pentGrid}>
              <For each={HUE_PAIRED_ORDER}>
                {(power) => {
                  const meta = CANONICAL_POWER_META[power];
                  const isActive = () => activePower() === power;
                  const swapped = () => selectedByPower()[power];
                  return (
                    <button
                      type="button"
                      class={cx(styles.pentCell, isActive() && styles.isActive)}
                      onClick={() => setActivePower(power)}
                    >
                      <div class={styles.pentSvgWrap}>
                        <CornerPentagon
                          power={power}
                          iconPath={iconOverrides()[power]}
                          microRoundScale={microRound()}
                          selected={isActive()}
                        />
                      </div>
                      <div class={`${styles.pentMeta} mono`}>
                        <span>
                          {meta?.hueDeg}° {meta?.tone}
                        </span>
                        <span class={styles.swappedId}>
                          {swapped() ? swapped()!.split('__').slice(1).join('_') : 'locked'}
                        </span>
                      </div>
                    </button>
                  );
                }}
              </For>
            </div>
          </section>

          <section class="plate">
            <PlateHeader
              number="#02"
              title="All 16 powers rendered inside full micro-rounded Card_N geometry"
              caption="Paired by OKLCH hue family · mirrors live icon swaps and corner-fillet toggle"
            />
            <div class={styles.spreadGrid}>
              <For each={EIGHT_SHOWCASE_PAIRS}>
                {(pair, idx) => (
                  <div class={styles.spreadCard}>
                    <CardSvg
                      roleText={`${CANONICAL_POWER_META[pair[0]]?.displayName ?? pair[0]}\n&\n${CANONICAL_POWER_META[pair[1]]?.displayName ?? pair[1]}`}
                      powers={pair}
                      clipId={`spread-${idx()}`}
                      microRoundScale={microRound()}
                      iconOverrides={iconOverrides()}
                      corridorFill={CARD_N_CORRIDOR_COLOR}
                    />
                  </div>
                )}
              </For>
            </div>
          </section>
        </div>

        <section class="plate">
          <PlateHeader
            number="#03"
            title={`${activeCandidates().length} vetted glyphs for ${activeMeta()?.displayName ?? activePower()} — click to swap live`}
            caption={`Blurb: ${activeMeta()?.blurb ?? ''} · Ranked by composite multi-model + empirical BGG player score`}
          />
          <div class={styles.candGrid}>
            <For each={activeCandidates()}>
              {(cand) => {
                const isSel = () => activeSelectedId() === cand.id;
                const dPath = () =>
                  useBalancedPath() && cand.balancedSvgPathD
                    ? cand.balancedSvgPathD
                    : cand.svgPathD;
                return (
                  <button
                    type="button"
                    class={cx(styles.candCard, isSel() && styles.isSel)}
                    onClick={() => pickCandidate(cand)}
                  >
                    <div>
                      <CornerPentagon
                        power={cand.power}
                        iconPath={dPath()}
                        microRoundScale={microRound()}
                        compact
                        selected={isSel()}
                      />
                    </div>
                    <div class={styles.candInfo}>
                      <div class={`${styles.candTop} mono`}>
                        <strong>#{cand.rankWithinPower}</strong>
                        <span>{cand.totalScore100.toFixed(1)}</span>
                      </div>
                      <div class={styles.candTitle}>{cand.title}</div>
                      <div class={`${styles.candSub} mono`}>
                        {cand.authorModel}
                        <Show
                          when={cand.empiricalPlayerModel?.empiricalPlayerScore100 !== undefined}
                        >
                          {` · BGG ${cand.empiricalPlayerModel!.empiricalPlayerScore100!.toFixed(0)}`}
                        </Show>
                        <Show when={cand.decisionEval?.meanTruePowerPosterior !== undefined}>
                          {` · Dec2 ${(cand.decisionEval!.meanTruePowerPosterior! * 100).toFixed(0)}%`}
                        </Show>
                      </div>
                      <div class={`${styles.candJury} mono`}>
                        {`A:${cand.astraJury?.compositeRaw10?.toFixed(1) ?? '—'} F:${cand.fableJury?.compositeRaw10?.toFixed(1) ?? '—'} C:${cand.carbonJury?.compositeRaw10?.toFixed(1) ?? '—'}`}
                        <Show when={cand.opticalBalance?.balancedOpticalMass !== undefined}>
                          {` · M:${cand.opticalBalance!.balancedOpticalMass!.toFixed(2)}`}
                        </Show>
                      </div>
                    </div>
                  </button>
                );
              }}
            </For>
          </div>
        </section>
      </div>

      <Dialog.Root open={exportOpen()} onOpenChange={setExportOpen}>
        <Dialog.Portal>
          <Dialog.Overlay class="ll-overlay" />
          <Dialog.Content class="ll-dialog">
            <header class={styles.dlgHead}>
              <div>
                <span class="eyebrow">Icon Studio Export</span>
                <Dialog.Title class={styles.dlgTitle}>
                  Selected 16-power icon SVG paths JSON
                </Dialog.Title>
              </div>
              <Dialog.CloseButton class="btn btn-quiet" aria-label="Close export dialog">
                <X size={15} />
              </Dialog.CloseButton>
            </header>
            <div class={styles.dlgActions}>
              <button type="button" class="btn btn-active" onClick={() => void copyExport()}>
                <Show
                  when={copied()}
                  fallback={
                    <>
                      <Copy size={13} />
                      <span>Copy JSON</span>
                    </>
                  }
                >
                  <Check size={13} />
                  <span>Copied to clipboard</span>
                </Show>
              </button>
            </div>
            <pre class={`${styles.exportPre} mono`}>{exportPayload()}</pre>
          </Dialog.Content>
        </Dialog.Portal>
      </Dialog.Root>
    </>
  );
}
