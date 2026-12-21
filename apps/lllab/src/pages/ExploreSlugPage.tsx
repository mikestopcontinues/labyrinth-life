import { useParams } from '@solidjs/router';
import { ArrowLeft } from '@lucide/solid';
import { createDeferred, For, Show } from 'solid-js';
import { getDynamicPageQuery } from '~/lib/client/queries';
import { DynamicBlock } from '~/lib/components/DynamicBlock';
import { paths } from '../router';
import styles from './ExplorePage.module.css';

export default function ExploreSlugPage() {
  const params = useParams();
  const data = createDeferred(() => getDynamicPageQuery(params.slug ?? ''));

  return (
    <div class={styles.dynPage}>
      <div class={styles.backRow}>
        <a href={paths.explore()} class="btn btn-quiet">
          <ArrowLeft size={13} />
          <span>All peer pages</span>
        </a>
      </div>

      <Show
        when={data().spec}
        fallback={
          <section class={`plate ${styles.emptyPages}`}>
            <span class="eyebrow">404</span>
            <h1 class={styles.pageTitle}>Peer page not found</h1>
            <p class="prose-muted">
              No dynamic peer page found for <code>{params.slug}</code>.
            </p>
          </section>
        }
      >
        {(spec) => (
          <>
            <header class={styles.pageHead}>
              <h1 class={styles.pageTitle}>{spec().title}</h1>
              <p class="prose-muted">{spec().lead}</p>
            </header>

            <div class={styles.blocks}>
              <For each={spec().blocks}>
                {(block, idx) => <DynamicBlock block={block} index={idx()} />}
              </For>
            </div>
          </>
        )}
      </Show>
    </div>
  );
}
