import * as Dialog from '@kobalte/core/dialog';
import { useSearchParams } from '@solidjs/router';
import { Check, Copy, Download, X } from '@lucide/solid';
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
import { IconReadabilityStudies } from '~/lib/components/IconReadabilityStudies';
import { PlateHeader } from '~/lib/components/PlateHeader';
import { parseRecordArray, parseStringRecord } from '~/lib/domain/narrow';
import { fetchIconCandidatesForPower } from '~/lib/server/rpc';
import { paths } from '~/router';
import styles from './IconsPage.module.css';

interface IconCandidate {
  id: string;
  power: string;
  title?: string;
  svgPathD: string;
  balancedSvgPathD?: string;
  totalScore100: number;
  rankWithinPower: number;
}

interface RankedSet {
  setId: string;
  name: string;
  strategyTag: string;
  description: string;
  rank: number;
  iconsByPower: Record<string, string>;
  totalSetScore100?: number;
  maxPairwiseRotationalIou?: number;
}

const STORAGE_KEY = 'lllab-icon-explorer-state-v1';

const IconStorageSchema = v.object({
  activePower: v.optional(v.string()),
  activeSetId: v.optional(v.string()),
  selectedByPower: v.optional(v.record(v.string(), v.string())),
});

export default function IconsPage() {
  const [searchParams, setSearchParams] = useSearchParams(paths.audience.icons);
  const initialPowerParam = untrack(() =>
    searchParams.power && HUE_PAIRED_ORDER.includes(searchParams.power) ? searchParams.power : null,
  );
  const data = createDeferred(() => getIconStudioQuery(initialPowerParam));

  const [extraByPower, setExtraByPower] = createSignal<Record<string, readonly IconCandidate[]>>(
    {},
  );
  const inFlightPowers = new Set<string>();

  const loadedPowers = createMemo(() => {
    const raw = data().permutations?.loadedPowers;
    const set = new Set<string>();
    if (Array.isArray(raw)) {
      for (const p of raw) {
        if (typeof p === 'string') set.add(p);
      }
    }
    for (const p of Object.keys(extraByPower())) {
      set.add(p);
    }
    return set;
  });

  const candidates = createMemo(() => {
    const base = parseRecordArray<IconCandidate>(data().permutations?.candidates);
    const extras = extraByPower();
    const extraLists = Object.values(extras);
    if (extraLists.length === 0) return base;
    const byId = new Map<string, IconCandidate>();
    for (const c of base) byId.set(c.id, c);
    for (const list of extraLists) {
      for (const c of list) byId.set(c.id, c);
    }
    return [...byId.values()];
  });
  const rankedSets = createMemo(() => parseRecordArray<RankedSet>(data().permutations?.rankedSets));
  const mikeWorking = createMemo(() =>
    parseStringRecord(data().permutations?.mikeWorkingSelection),
  );

  function ensurePowerLoaded(power: string) {
    if (!HUE_PAIRED_ORDER.includes(power)) return;
    if (untrack(() => loadedPowers().has(power)) || inFlightPowers.has(power)) return;
    inFlightPowers.add(power);
    void fetchIconCandidatesForPower(power)
      .then((res) => {
        const list = parseRecordArray<IconCandidate>(res.candidates);
        setExtraByPower((prev) => ({ ...prev, [power]: list }));
      })
      .catch(() => {})
      .finally(() => {
        inFlightPowers.delete(power);
      });
  }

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
    }
    if (searchParams.power && HUE_PAIRED_ORDER.includes(searchParams.power)) {
      setActivePower(searchParams.power);
    }
    if (searchParams.set) setActiveSetId(searchParams.set);
    setInitialized(true);
  });

  createEffect(
    () => ({
      p: activePower(),
      sel: selectedByPower(),
      byId: candidateById(),
      init: initialized(),
    }),
    ({ p, sel, byId, init }) => {
      if (!init) return;
      ensurePowerLoaded(p);
      for (const [pow, cid] of Object.entries(sel)) {
        if (cid && !byId.has(cid)) {
          ensurePowerLoaded(pow);
        }
      }
    },
  );

  createEffect(
    () => ({
      i: initialized(),
      activePower: activePower(),
      activeSetId: activeSetId(),
      selectedByPower: selectedByPower(),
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
        return cand.balancedSvgPathD ?? cand.svgPathD;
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
        microRoundScale: 1,
        useBalancedPath: true,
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
            <h1 class={styles.pageTitle}>Icons &amp; Cards</h1>
            <div class={styles.headActions}>
              <button type="button" class="btn btn-active" onClick={() => setExportOpen(true)}>
                <Download size={13} />
                <span>Export JSON</span>
              </button>
            </div>
          </div>
        </header>

        <section class={`plate ${styles.presetBar}`} aria-label="16-icon set presets">
          <div class={styles.presetHead}>
            <span class="eyebrow">Icon Set Presets</span>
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
              <strong>Production Default</strong>
              <span class="mono">base theme</span>
            </button>
            <Show when={Object.keys(mikeWorking()).length > 0}>
              <button
                type="button"
                class={cx(styles.presetBtn, activeSetId() === 'MIKE_WORKING' && styles.isActive)}
                onClick={() => applySet('MIKE_WORKING', mikeWorking())}
              >
                <strong>Mike&apos;s Working 16</strong>
                <span class="mono">working selection</span>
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
                      {` · overlap ${rs.maxPairwiseRotationalIou!.toFixed(2)}`}
                    </Show>
                  </span>
                </button>
              )}
            </For>
          </div>
        </section>

        <section class="plate">
          <PlateHeader
            number="#01"
            title="All 16 corner icons paired by color family"
            caption="Click any corner to inspect and swap icon options"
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
                        microRoundScale={1}
                        selected={isActive()}
                      />
                    </div>
                    <div class={`${styles.pentMeta} mono`}>
                      <span>
                        {meta?.hueDeg}° {meta?.tone}
                      </span>
                      <span class={styles.swappedId}>
                        {swapped() ? swapped()!.split('__').slice(1).join('_') : 'default'}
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
            title="All 16 powers previewed on full hex cards"
            caption="Paired by color family · updates live when you swap icons"
          />
          <div class={styles.spreadGrid}>
            <For each={EIGHT_SHOWCASE_PAIRS}>
              {(pair, idx) => (
                <div class={styles.spreadCard}>
                  <CardSvg
                    roleText={`${CANONICAL_POWER_META[pair[0]]?.displayName ?? pair[0]}\n&\n${CANONICAL_POWER_META[pair[1]]?.displayName ?? pair[1]}`}
                    powers={pair}
                    clipId={`spread-${idx()}`}
                    microRoundScale={1}
                    iconOverrides={iconOverrides()}
                    corridorFill={CARD_N_CORRIDOR_COLOR}
                  />
                </div>
              )}
            </For>
          </div>
        </section>

        <section class="plate">
          <PlateHeader
            number="#03"
            title={`${activeCandidates().length} icon options for ${activeMeta()?.displayName ?? activePower()}`}
            caption={activeMeta()?.blurb ?? ''}
          />
          <div class={styles.candGrid}>
            <For each={activeCandidates()}>
              {(cand) => {
                const isSel = () => activeSelectedId() === cand.id;
                const dPath = () => cand.balancedSvgPathD ?? cand.svgPathD;
                return (
                  <button
                    type="button"
                    class={cx(styles.candCard, isSel() && styles.isSel)}
                    aria-label={`${cand.power} option #${cand.rankWithinPower}, score ${cand.totalScore100.toFixed(1)}`}
                    onClick={() => pickCandidate(cand)}
                  >
                    <div class={`${styles.candTop} mono`}>
                      <strong>#{cand.rankWithinPower}</strong>
                      <span>{cand.totalScore100.toFixed(1)}</span>
                    </div>
                    <div class={styles.candGraphic}>
                      <CornerPentagon
                        power={cand.power}
                        iconPath={dPath()}
                        microRoundScale={1}
                        compact
                        selected={isSel()}
                      />
                    </div>
                  </button>
                );
              }}
            </For>
          </div>
        </section>

        <IconReadabilityStudies
          iconAudit={data().iconStudies.iconAudit}
          legibilityAudit={data().iconStudies.legibilityAudit}
        />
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
