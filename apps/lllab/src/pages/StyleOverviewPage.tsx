import { ArrowRight } from '@lucide/solid';
import {
  CANONICAL_POWER_META,
  CardSvg,
  CornerPentagon,
  EIGHT_SHOWCASE_PAIRS,
  HUE_PAIRED_ORDER,
} from '@lablife/ui';
import { createDeferred, createSignal, For, onSettled } from 'solid-js';
import * as v from 'valibot';
import {
  ICON_STUDIO_STORAGE_KEY,
  IconStorageSchema,
  useIconCandidateStore,
} from '~/lib/client/iconStudioState';
import { readStorage } from '~/lib/client/persisted';
import { getIconStudioQuery } from '~/lib/client/queries';
import { IconReadabilityStudies } from '~/lib/components/IconReadabilityStudies';
import { resolveDeckCorridors } from '~/lib/domain/deckTiles';
import { paths } from '~/router';
import { Disclosure, LinkButton, PageHeader, PageShell, Plate, PlateHeader } from '~/ui';
import styles from './StyleOverviewPage.module.css';

export default function StyleOverviewPage() {
  const data = createDeferred(() => getIconStudioQuery(null));

  const [selectedByPower, setSelectedByPower] = createSignal<Record<string, string>>({});
  const [initialized, setInitialized] = createSignal(false);

  const store = useIconCandidateStore({
    permutations: () => data().permutations,
    selectedByPower,
    setSelectedByPower,
    initialized,
    pruneStale: true,
  });

  onSettled(() => {
    const parsed = readStorage(ICON_STUDIO_STORAGE_KEY, v.nullable(IconStorageSchema), null);
    if (parsed?.selectedByPower) {
      setSelectedByPower(parsed.selectedByPower);
    }
    setInitialized(true);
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
        <PlateHeader title="Power Icons" />
        <div class={styles.powerGrid}>
          <For each={HUE_PAIRED_ORDER}>
            {(power) => (
              <a
                href={paths.style.icons({ power })}
                class={styles.powerCell}
                aria-label={`Configure ${CANONICAL_POWER_META[power]?.displayName ?? power} icon`}
              >
                <CornerPentagon power={power} iconPath={store.iconOverrides()[power]} />
              </a>
            )}
          </For>
        </div>
      </Plate>

      <Plate>
        <PlateHeader title="Card Spread" />
        <div class={styles.spreadGrid}>
          <For each={EIGHT_SHOWCASE_PAIRS}>
            {(pair, idx) => (
              <div class={styles.spreadCard}>
                <CardSvg
                  roleText={`${CANONICAL_POWER_META[pair[0]]?.displayName ?? pair[0]}\n&\n${CANONICAL_POWER_META[pair[1]]?.displayName ?? pair[1]}`}
                  powers={pair}
                  corridors={resolveDeckCorridors(data().canonicalTileLoops, null, pair)}
                  clipId={`style-ov-spread-${idx()}`}
                  iconOverrides={store.iconOverrides()}
                />
              </div>
            )}
          </For>
        </div>
      </Plate>

      <Disclosure
        title="Card legibility, contrast & rotational audit"
        summary="WCAG · CVD · shape IoU · tilt angle"
      >
        <IconReadabilityStudies
          iconAudit={data().iconStudies.iconAudit}
          legibilityAudit={data().iconStudies.legibilityAudit}
        />
      </Disclosure>
    </PageShell>
  );
}
