import { createDeferred, createMemo, For, Show } from 'solid-js';
import { getLoopsQuery } from '$lib/client/queries';
import { PlateHeader } from '$lib/components/PlateHeader';
import { paths } from '../router';
import styles from './LoopsPage.module.css';

export default function LoopsPage() {
  const data = createDeferred(() => getLoopsQuery());

  const sortedLoops = createMemo(() => {
    const loops = data().loops;
    return loops ? [...loops.loops].sort((a, b) => b.loop - a.loop) : [];
  });

  return (
    <div class={styles.loopsPage}>
      <header class={styles.pageHead}>
        <h1 class={styles.pageTitle}>Discovery Loops</h1>
      </header>

      <Show
        when={data().loops && sortedLoops().length > 0}
        fallback={
          <section class={`plate ${styles.emptyBox}`}>
            <span class="eyebrow">Waiting for Loop 0</span>
            <p class="prose-muted">
              No <code>loops.json</code> entries found yet in <code>{data().dataDir}</code>.
            </p>
          </section>
        }
      >
        <div class={styles.loopList}>
          <For each={sortedLoops()}>
            {(entry) => (
              <article class="plate">
                <header class={styles.loopHead}>
                  <div class={styles.loopId}>
                    <span class="mark-tag mark-tag-select">Loop {entry.loop}</span>
                    <h2>{entry.name}</h2>
                  </div>
                  <div class={`${styles.loopMeta} mono`}>
                    <span>{entry.totalConfigs.toLocaleString()} configs</span>
                    <span>·</span>
                    <span>{entry.cumulativeGames.toLocaleString()} cumulative games</span>
                    <span>·</span>
                    <span>{entry.completedAt.slice(0, 10)}</span>
                  </div>
                </header>

                <div class={styles.loopBody}>
                  <p class="prose">{entry.summary}</p>

                  <div class={styles.loopCols}>
                    <section class={styles.colBox}>
                      <span class="eyebrow">Key Discoveries ({entry.keyDiscoveries.length})</span>
                      <ul>
                        <For each={entry.keyDiscoveries}>{(item) => <li>{item}</li>}</For>
                      </ul>
                    </section>

                    <section class={`${styles.colBox} ${styles.colNext}`}>
                      <span class="eyebrow">
                        Next Opportunities ({entry.nextOpportunities.length})
                      </span>
                      <ul>
                        <For each={entry.nextOpportunities}>{(item) => <li>{item}</li>}</For>
                      </ul>
                    </section>
                  </div>
                </div>

                <Show when={entry.datasetFile}>
                  {(ds) => (
                    <footer class={styles.loopFoot}>
                      <span class="mono">Dataset: {ds()}</span>
                      <a href={paths.tuner()} class="btn">
                        Inspect in Tuner
                      </a>
                    </footer>
                  )}
                </Show>
              </article>
            )}
          </For>
        </div>
      </Show>

      <section class="plate">
        <PlateHeader
          title="Files currently served from lllab-data/"
          caption={data().dataDir}
        />
        <div class={styles.tblScroll}>
          <table class="ledger">
            <thead>
              <tr>
                <th>File</th>
                <th>Title</th>
                <th>Owner</th>
                <th class="num">Size</th>
                <th class="num">Updated (UTC)</th>
              </tr>
            </thead>
            <tbody>
              <For each={data().datasets}>
                {(d) => (
                  <tr>
                    <td class="mono">{d.file}</td>
                    <td>{d.title}</td>
                    <td class="mono">{d.owner ?? 'peer'}</td>
                    <td class="num">{d.sizeLabel}</td>
                    <td class="num">
                      {d.mtimeIso ? d.mtimeIso.replace('T', ' ').slice(0, 19) : '—'}
                    </td>
                  </tr>
                )}
              </For>
            </tbody>
          </table>
        </div>
      </section>
    </div>
  );
}
