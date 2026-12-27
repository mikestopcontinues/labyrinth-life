import { ArrowRight } from '@lucide/solid';
import {
  CANONICAL_POWER_META,
  CardSvg,
  CornerPentagon,
  EIGHT_SHOWCASE_PAIRS,
  HUE_PAIRED_ORDER,
} from '@lablife/ui';
import { createDeferred, createEffect, createMemo, createSignal, For, onSettled } from 'solid-js';
import * as v from 'valibot';
import { readStorage } from '~/lib/client/persisted';
import { getIconStudioQuery } from '~/lib/client/queries';
import { IconReadabilityStudies } from '~/lib/components/IconReadabilityStudies';
import { parseRecordArray } from '~/lib/domain/narrow';
import { fetchIconCandidatesForPower } from '~/lib/client/api';
import { paths } from '~/router';
import { LinkButton, PageHeader, PageShell, Plate, PlateHeader } from '~/ui';
import styles from './StyleOverviewPage.module.css';

interface IconCandidate {
  id: string;
  power: string;
  svgPathD: string;
  balancedSvgPathD?: string;
}

const STORAGE_KEY = 'lllab-icon-explorer-state-v1';

const IconSelectionStorageSchema = v.object({
  selectedByPower: v.optional(v.record(v.string(), v.string())),
});

export default function StyleOverviewPage() {
  const data = createDeferred(() => getIconStudioQuery(null));

  const [selectedByPower, setSelectedByPower] = createSignal<Record<string, string>>({});
  const [extraByPower, setExtraByPower] = createSignal<Record<string, readonly IconCandidate[]>>(
    {},
  );
  const [initialized, setInitialized] = createSignal(false);
  const inFlightPowers = new Set<string>();
  const attemptedPowers = new Set<string>();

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

  onSettled(() => {
    const parsed = readStorage(STORAGE_KEY, v.nullable(IconSelectionStorageSchema), null);
    if (parsed?.selectedByPower) {
      setSelectedByPower(parsed.selectedByPower);
    }
    setInitialized(true);
  });

  const candidates = createMemo(() => {
    const base = parseRecordArray<IconCandidate>(data().permutations?.candidates);
    const extras = Object.values(extraByPower());
    if (extras.length === 0) return base;
    const byId = new Map<string, IconCandidate>();
    for (const c of base) byId.set(c.id, c);
    for (const list of extras) {
      for (const c of list) byId.set(c.id, c);
    }
    return [...byId.values()];
  });

  const candidateById = createMemo(() => new Map(candidates().map((c) => [c.id, c])));

  function pruneStalePowerSelection(power: string, validIds: ReadonlySet<string>) {
    setSelectedByPower((prev) => {
      const cid = prev[power];
      if (!cid || validIds.has(cid)) return prev;
      const next = { ...prev };
      delete next[power];
      return next;
    });
  }

  function ensurePowerLoaded(power: string) {
    if (!HUE_PAIRED_ORDER.includes(power)) return;
    if (loadedPowers().has(power) || inFlightPowers.has(power) || attemptedPowers.has(power)) {
      return;
    }
    inFlightPowers.add(power);
    attemptedPowers.add(power);
    void fetchIconCandidatesForPower(power)
      .then((res) => {
        const list = parseRecordArray<IconCandidate>(res.candidates);
        setExtraByPower((prev) => ({ ...prev, [power]: list }));
        const validIds = new Set(list.map((c) => c.id));
        pruneStalePowerSelection(power, validIds);
      })
      .catch(() => {
        // Leave in attemptedPowers so transient failures do not spin an infinite refetch loop.
      })
      .finally(() => {
        inFlightPowers.delete(power);
      });
  }

  createEffect(
    () => ({
      init: initialized(),
      sel: selectedByPower(),
      byId: candidateById(),
      loaded: loadedPowers(),
    }),
    ({ init, sel, byId, loaded }) => {
      if (!init) return;
      const stalePowers: string[] = [];
      for (const [pow, cid] of Object.entries(sel)) {
        if (!cid || byId.has(cid)) continue;
        if (loaded.has(pow)) {
          stalePowers.push(pow);
        } else {
          ensurePowerLoaded(pow);
        }
      }
      if (stalePowers.length > 0) {
        setSelectedByPower((prev) => {
          const next = { ...prev };
          let changed = false;
          for (const pow of stalePowers) {
            const cid = prev[pow];
            if (cid && !byId.has(cid)) {
              delete next[pow];
              changed = true;
            }
          }
          return changed ? next : prev;
        });
      }
    },
  );

  const iconOverrides = createMemo(() => {
    const sel = selectedByPower();
    const byId = candidateById();
    const out: Record<string, string> = {};
    for (const p of HUE_PAIRED_ORDER) {
      const cid = sel[p];
      const cand = cid ? byId.get(cid) : undefined;
      out[p] = cand
        ? (cand.balancedSvgPathD ?? cand.svgPathD)
        : (CANONICAL_POWER_META[p]?.iconPath ?? '');
    }
    return out;
  });

  return (
    <PageShell>
      <PageHeader
        title="Style Overview"
        actions={
          <LinkButton href={paths.style.icons()} variant="primary">
            <span>Icon Config</span>
            <ArrowRight size={13} strokeWidth={1.8} />
          </LinkButton>
        }
      />

      <Plate>
        <PlateHeader number="#01" title="Power Icons" />
        <div class={styles.powerGrid}>
          <For each={HUE_PAIRED_ORDER}>
            {(power) => (
              <a
                href={paths.style.icons({ power })}
                class={styles.powerCell}
                aria-label={`Configure ${CANONICAL_POWER_META[power]?.displayName ?? power} icon`}
              >
                <CornerPentagon power={power} iconPath={iconOverrides()[power]} />
              </a>
            )}
          </For>
        </div>
      </Plate>

      <Plate>
        <PlateHeader number="#02" title="Card Spread" />
        <div class={styles.spreadGrid}>
          <For each={EIGHT_SHOWCASE_PAIRS}>
            {(pair, idx) => (
              <div class={styles.spreadCard}>
                <CardSvg
                  roleText={`${CANONICAL_POWER_META[pair[0]]?.displayName ?? pair[0]}\n&\n${CANONICAL_POWER_META[pair[1]]?.displayName ?? pair[1]}`}
                  powers={pair}
                  clipId={`style-ov-spread-${idx()}`}
                  iconOverrides={iconOverrides()}
                />
              </div>
            )}
          </For>
        </div>
      </Plate>

      <IconReadabilityStudies
        plateNumber="#03"
        iconAudit={data().iconStudies.iconAudit}
        legibilityAudit={data().iconStudies.legibilityAudit}
      />
    </PageShell>
  );
}
