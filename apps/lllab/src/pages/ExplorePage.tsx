import { ArrowRight } from '@lucide/solid';
import { createDeferred, For, Show } from 'solid-js';
import { getManifestQuery } from '~/lib/client/queries';
import { PlateHeader } from '~/lib/components/PlateHeader';
import { paths } from '../router';
import styles from './ExplorePage.module.css';

const EXAMPLE_MANIFEST = `{
  "schemaVersion": 1,
  "updatedAt": "2026-12-20T15:00:00Z",
  "datasets": [
    {
      "id": "loop1-showdown",
      "file": "v7-joint-rules-audience.json",
      "title": "Loop 1 Joint Matrix",
      "owner": "rules"
    }
  ],
  "pages": [
    {
      "slug": "tension-floor-study",
      "title": "Tension Floor Calibration",
      "owner": "sims",
      "summary": "Compares zero-stakes penalties against real player churn.",
      "specFile": "pages/tension-floor-study.json"
    }
  ]
}`;

export default function ExplorePage() {
  const manifest = createDeferred(() => getManifestQuery());

  return (
    <div class={styles.explorePage}>
      <header class={styles.pageHead}>
        <h1 class={styles.pageTitle}>Explore Peer Pages</h1>
      </header>

      <section class="plate">
        <PlateHeader
          title={`${manifest().pages.length} dynamic peer page${manifest().pages.length === 1 ? '' : 's'} registered`}
          caption={manifest().dataDir}
        />

        <Show
          when={manifest().pages.length > 0}
          fallback={
            <div class={styles.emptyPages}>
              <p class="prose-muted">
                No custom peer pages have been dropped into <code>lllab-data/pages/</code> yet. Both{' '}
                <strong>Labyrinth Life Rules</strong> and <strong>Labyrinth Life Sims</strong> can
                publish declarative plates using the schema below — or request dedicated Solid
                components for bespoke interactions.
              </p>
            </div>
          }
        >
          <div class={styles.pageList}>
            <For each={manifest().pages}>
              {(p) => (
                <a href={paths.explore(p.slug)} class={styles.pageRow}>
                  <div>
                    <strong>{p.title}</strong>
                    <Show when={p.summary}>
                      {(s) => <p class={`prose-muted ${styles.small}`}>{s()}</p>}
                    </Show>
                  </div>
                  <div class={styles.rowRight}>
                    <span class="mark-tag">{p.owner ?? 'peer'}</span>
                    <ArrowRight size={13} />
                  </div>
                </a>
              )}
            </For>
          </div>
        </Show>
      </section>

      <div class={styles.twoCol}>
        <section class="plate">
          <PlateHeader
            title="Optional manifest.json registry"
            caption="Auto-discovery still finds root *.json and pages/*.json without manifest.json"
          />
          <pre class={`${styles.codeBox} mono`}>{EXAMPLE_MANIFEST}</pre>
        </section>

        <section class="plate">
          <PlateHeader
            title="Supported dynamic page blocks"
            caption="Validated via Valibot before rendering"
          />
          <ul class={styles.blockGuide}>
            <li>
              <span class="mono">prose</span> — Editorial text block (
              <span class="mono">title?</span>, <span class="mono">body</span>)
            </li>
            <li>
              <span class="mono">callout</span> — Margin finding/caution (
              <span class="mono">tone</span>, <span class="mono">title</span>,{' '}
              <span class="mono">body</span>)
            </li>
            <li>
              <span class="mono">facts</span> — Structured key/value definitions (
              <span class="mono">items[]</span>)
            </li>
            <li>
              <span class="mono">table</span> — Aligned monograph table (
              <span class="mono">columns[]</span>, <span class="mono">rows[]</span>)
            </li>
            <li>
              <span class="mono">bar</span> — Horizontal ink/cobalt ECharts bar chart (
              <span class="mono">data[]</span>)
            </li>
            <li>
              <span class="mono">scatter</span> — Interactive ECharts XY scatter (
              <span class="mono">points[]</span>)
            </li>
          </ul>
        </section>
      </div>
    </div>
  );
}
