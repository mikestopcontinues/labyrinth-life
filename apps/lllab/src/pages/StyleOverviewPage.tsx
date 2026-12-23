import { ArrowRight } from '@lucide/solid';
import {
  CANONICAL_POWER_META,
  CARD_N_CORRIDOR_COLOR,
  CardSvg,
  EIGHT_SHOWCASE_PAIRS,
  HUE_PAIRED_ORDER,
} from '@labyrinth-life/ui';
import { createDeferred, createEffect, createMemo, createSignal, For, onSettled } from 'solid-js';
import * as v from 'valibot';
import { readStorage } from '~/lib/client/persisted';
import { getIconStudioQuery } from '~/lib/client/queries';
import { CornerPentagon } from '~/lib/components/CornerPentagon';
import { IconReadabilityStudies } from '~/lib/components/IconReadabilityStudies';
import { PlateHeader } from '~/lib/components/PlateHeader';
import { parseRecordArray } from '~/lib/domain/narrow';
import { fetchIconCandidatesForPower } from '~/lib/server/rpc';
import { paths } from '~/router';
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

  function ensurePowerLoaded(power: string) {
    if (!HUE_PAIRED_ORDER.includes(power) || inFlightPowers.has(power)) return;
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

  createEffect(
    () => ({
      init: initialized(),
      sel: selectedByPower(),
      byId: candidateById(),
    }),
    ({ init, sel, byId }) => {
      if (!init) return;
      for (const [pow, cid] of Object.entries(sel)) {
        if (cid && !byId.has(cid)) {
          ensurePowerLoaded(pow);
        }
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
    <div class={styles.page}>
      <header class={styles.pageHead}>
        <h1 class={styles.pageTitle}>Style Overview</h1>
        <div class={styles.headActions}>
          <a href={paths.style.icons()} class="btn btn-active">
            <span>Icon Config</span>
            <ArrowRight size={13} strokeWidth={1.8} />
          </a>
        </div>
      </header>

      <section class="plate">
        <PlateHeader number="#01" title="All 16 powers" />
        <div class={styles.powerGrid}>
          <For each={HUE_PAIRED_ORDER}>
            {(power) => (
              <a
                href={paths.style.icons({ power })}
                class={styles.powerCell}
                aria-label={`Configure ${CANONICAL_POWER_META[power]?.displayName ?? power} icon`}
              >
                <CornerPentagon
                  power={power}
                  iconPath={iconOverrides()[power]}
                  microRoundScale={1}
                />
              </a>
            )}
          </For>
        </div>
      </section>

      <section class="plate">
        <PlateHeader number="#02" title="All 16 powers on 8 cards" />
        <div class={styles.spreadGrid}>
          <For each={EIGHT_SHOWCASE_PAIRS}>
            {(pair, idx) => (
              <div class={styles.spreadCard}>
                <CardSvg
                  roleText={`${CANONICAL_POWER_META[pair[0]]?.displayName ?? pair[0]}\n&\n${CANONICAL_POWER_META[pair[1]]?.displayName ?? pair[1]}`}
                  powers={pair}
                  clipId={`style-ov-spread-${idx()}`}
                  microRoundScale={1}
                  iconOverrides={iconOverrides()}
                  corridorFill={CARD_N_CORRIDOR_COLOR}
                />
              </div>
            )}
          </For>
        </div>
      </section>

      <IconReadabilityStudies
        plateNumber="#03"
        iconAudit={data().iconStudies.iconAudit}
        legibilityAudit={data().iconStudies.legibilityAudit}
      />
    </div>
  );
}
