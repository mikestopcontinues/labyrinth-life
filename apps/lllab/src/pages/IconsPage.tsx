import { useSearchParams } from '@solidjs/router';
import { Download, Eye } from '@lucide/solid';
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
import { CANONICAL_POWER_META, CornerPentagon, HUE_PAIRED_ORDER } from '@lablife/ui';
import { cx } from '~/lib/client/cx';
import {
  ICON_STUDIO_STORAGE_KEY,
  IconStorageSchema,
  resolvePresetIconsBySetId,
  useIconCandidateStore,
  type IconCandidate,
} from '~/lib/client/iconStudioState';
import { readStorage, writeStorage } from '~/lib/client/persisted';
import { getIconStudioQuery } from '~/lib/client/queries';
import { JsonExportDialog } from '~/lib/components/JsonExportDialog';
import { paths } from '~/router';
import { Button, LinkButton, PageHeader, PageShell, Plate, PlateHeader } from '~/ui';
import styles from './IconsPage.module.css';

export default function IconsPage() {
  const [searchParams, setSearchParams] = useSearchParams(paths.style.icons);
  const initialPowerParam = untrack(() =>
    searchParams.power && HUE_PAIRED_ORDER.includes(searchParams.power) ? searchParams.power : null,
  );
  const data = createDeferred(() => getIconStudioQuery(initialPowerParam));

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
  const [pendingDeepLinkSetId, setPendingDeepLinkSetId] = createSignal<string | null>(
    untrack(() => searchParams.set?.trim() || null),
  );
  const [selectedByPower, setSelectedByPower] = createSignal<Record<string, string>>({});
  const [exportOpen, setExportOpen] = createSignal(false);
  const [initialized, setInitialized] = createSignal(false);

  const store = useIconCandidateStore({
    permutations: () => data().permutations,
    selectedByPower,
    initialized,
    activePower,
  });

  onSettled(() => {
    const parsed = readStorage(ICON_STUDIO_STORAGE_KEY, v.nullable(IconStorageSchema), null);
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
    const deepLinkSet = searchParams.set?.trim();
    if (deepLinkSet) {
      setActiveSetId(deepLinkSet);
      setPendingDeepLinkSetId(deepLinkSet);
    }
    setInitialized(true);
  });

  // Apply the matched preset set's `iconsByPower` when deep-linking to `/style/icons?set=SOME_SET_ID`.
  createEffect(
    () => ({
      i: initialized(),
      targetSetId: pendingDeepLinkSetId(),
      rankedSets: store.rankedSets(),
      mikeWorking: store.mikeWorking(),
    }),
    ({ i, targetSetId, rankedSets, mikeWorking }) => {
      if (!i || !targetSetId) return;
      const icons = resolvePresetIconsBySetId(targetSetId, rankedSets, mikeWorking);
      if (icons === null) return;
      setActiveSetId(targetSetId);
      setSelectedByPower(icons);
      setPendingDeepLinkSetId(null);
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
      writeStorage(ICON_STUDIO_STORAGE_KEY, state);
      const nextPower = state.activePower === 'lust' ? undefined : state.activePower;
      const nextSet = state.activeSetId === 'LOCKED_CANONICAL' ? undefined : state.activeSetId;
      const cur = untrack(() => ({ power: searchParams.power, set: searchParams.set }));
      if (cur.power !== nextPower || cur.set !== nextSet) {
        setSearchParams({ power: nextPower, set: nextSet }, { replace: true, scroll: false });
      }
    },
  );

  function applySet(setId: string, icons: Record<string, string>) {
    setPendingDeepLinkSetId(null);
    setActiveSetId(setId);
    setSelectedByPower({ ...icons });
  }

  function resetToLockedCanonical() {
    setPendingDeepLinkSetId(null);
    setActiveSetId('LOCKED_CANONICAL');
    setSelectedByPower({});
  }

  function pickCandidate(cand: IconCandidate) {
    setPendingDeepLinkSetId(null);
    setActiveSetId('CUSTOM');
    setSelectedByPower((prev) => ({ ...prev, [cand.power]: cand.id }));
  }

  const activeCandidates = createMemo(() => store.candidatesByPower().get(activePower()) ?? []);
  const activeSelectedId = createMemo(
    () => selectedByPower()[activePower()] ?? store.productionDefaultIds()[activePower()] ?? null,
  );
  const activeMeta = createMemo(() => CANONICAL_POWER_META[activePower()]);

  const exportPayload = createMemo(() => {
    const icons: Record<string, { candidateId: string; title: string; svgPathD: string }> = {};
    const sel = selectedByPower();
    const byId = store.candidateById();
    for (const p of HUE_PAIRED_ORDER) {
      const cid = sel[p];
      const cand = cid ? byId.get(cid) : undefined;
      icons[p] = {
        candidateId: cand?.id ?? `locked_canonical_${p}`,
        title: cand?.title ?? `Locked r=0.022 canonical ${p}`,
        svgPathD: store.resolveIconPath(p),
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

  return (
    <>
      <PageShell class={styles.iconStudio}>
        <PageHeader
          title="Icon Config"
          actions={
            <>
              <LinkButton href={paths.style.overview()}>
                <Eye size={13} strokeWidth={1.8} />
                <span>Style Overview</span>
              </LinkButton>
              <Button variant="primary" onClick={() => setExportOpen(true)}>
                <Download size={13} />
                <span>Export JSON</span>
              </Button>
            </>
          }
        />

        <Plate class={styles.presetBar} aria-label="16-icon set presets">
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
            <Show when={Object.keys(store.mikeWorking()).length > 0}>
              <button
                type="button"
                class={cx(styles.presetBtn, activeSetId() === 'MIKE_WORKING' && styles.isActive)}
                onClick={() => applySet('MIKE_WORKING', store.mikeWorking())}
              >
                <strong>Mike&apos;s Working 16</strong>
                <span class="mono">working selection</span>
              </button>
            </Show>
            <For each={store.rankedSets()}>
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
        </Plate>

        <Plate>
          <PlateHeader number="#01" title="Powers" />
          <div class={styles.pentGrid}>
            <For each={HUE_PAIRED_ORDER}>
              {(power) => {
                const isActive = () => activePower() === power;
                return (
                  <button
                    type="button"
                    class={cx(styles.pentCell, isActive() && styles.isActive)}
                    aria-pressed={isActive() ? 'true' : 'false'}
                    aria-label={CANONICAL_POWER_META[power]?.displayName ?? power}
                    onClick={() => setActivePower(power)}
                  >
                    <CornerPentagon
                      power={power}
                      iconPath={store.iconOverrides()[power]}
                      selected={isActive()}
                    />
                  </button>
                );
              }}
            </For>
          </div>
        </Plate>

        <Plate>
          <PlateHeader
            number="#02"
            title={`${activeMeta()?.displayName ?? activePower()} Icons (${activeCandidates().length})`}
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
                    aria-pressed={isSel() ? 'true' : 'false'}
                    aria-label={`${cand.power} option #${cand.rankWithinPower}, score ${cand.totalScore100.toFixed(1)}${isSel() ? ', selected' : ''}`}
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
                        compact
                        selected={isSel()}
                      />
                    </div>
                  </button>
                );
              }}
            </For>
          </div>
        </Plate>
      </PageShell>

      <JsonExportDialog
        open={exportOpen()}
        onOpenChange={setExportOpen}
        eyebrow="Icon Studio Export"
        title="Selected 16-power icon SVG paths JSON"
        payload={exportPayload()}
      />
    </>
  );
}
