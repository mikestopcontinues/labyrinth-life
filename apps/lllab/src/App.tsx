import { useLocation, useNavigate } from '@solidjs/router';
import { Menu } from '@lucide/solid';
import { createDeferred, createEffect, createSignal, Loading, onSettled, untrack } from 'solid-js';
import type { JSX } from '@solidjs/web';
import * as v from 'valibot';
import { liveSync } from '~/lib/client/liveSync';
import { readStorage, writeStorage } from '~/lib/client/persisted';
import { getManifestQuery } from '~/lib/client/queries';
import { MetricGuideSheet } from '~/lib/components/MetricGuideSheet';
import { Sidebar } from '~/lib/components/Sidebar';
import './app.css';
import styles from './App.module.css';
import { Router } from './router';

const SIDEBAR_KEY = 'lllab-sidebar-collapsed-v1';
const LAST_ROUTE_KEY = 'lllab-last-route-v1';

function AppShell(props: { children?: JSX.Element }) {
  const manifest = createDeferred(() => getManifestQuery());
  const location = useLocation();
  const navigate = useNavigate();

  const [guideOpen, setGuideOpen] = createSignal(false);
  const [sidebarCollapsed, setSidebarCollapsed] = createSignal(false);
  const [mobileOpen, setMobileOpen] = createSignal(false);
  const [restored, setRestored] = createSignal(false);

  onSettled(() => {
    setSidebarCollapsed(readStorage(SIDEBAR_KEY, v.boolean(), false));
    setRestored(true);

    const current = window.location.pathname + window.location.search;
    const navEntries = performance.getEntriesByType('navigation');
    const navEntry = navEntries[0];
    const navType =
      navEntry && 'type' in navEntry && typeof navEntry.type === 'string'
        ? navEntry.type
        : undefined;
    const saved = readStorage(LAST_ROUTE_KEY, v.nullable(v.string()), null);
    if (
      navType === 'reload' &&
      current === '/' &&
      saved &&
      saved !== '/' &&
      saved.startsWith('/')
    ) {
      navigate(saved, { replace: true });
    }
  });

  createEffect(
    () => ({ ok: restored(), path: location.pathname, search: location.search }),
    ({ ok, path, search }) => {
      if (!ok || typeof window === 'undefined') return;
      writeStorage(LAST_ROUTE_KEY, path + search);
    },
  );

  createEffect(
    () => {
      const m = manifest();
      return {
        fp: m.fingerprint,
        ua: m.updatedAt,
        rules: m.rulesFingerprint,
        audience: m.audienceFingerprint,
        pages: m.pagesFingerprint,
      };
    },
    ({ fp, ua, rules, audience, pages }) => {
      untrack(() => {
        liveSync.seed(fp, ua, { rules, audience, pages });
        liveSync.start(8000);
      });
      return () => liveSync.stop();
    },
  );

  function toggleSidebar() {
    const next = !sidebarCollapsed();
    setSidebarCollapsed(next);
    writeStorage(SIDEBAR_KEY, next);
  }

  return (
    <>
      <div class={styles.shell}>
        <Sidebar
          pages={manifest().pages}
          collapsed={sidebarCollapsed()}
          mobileOpen={mobileOpen()}
          onToggleCollapse={toggleSidebar}
          onCloseMobile={() => setMobileOpen(false)}
          onOpenGuide={() => setGuideOpen(true)}
        />

        <div class={styles.contentCol}>
          <div class={styles.mobileBar}>
            <button
              type="button"
              class={`btn ${styles.mobileMenuBtn}`}
              aria-label="Open navigation menu"
              onClick={() => setMobileOpen(true)}
            >
              <Menu size={15} strokeWidth={1.8} />
              <span>LLLab</span>
            </button>
          </div>

          <main class={styles.mainWrap}>
            <Loading fallback={<div class={`plate ${styles.loadingPlate}`}>Loading…</div>}>
              {props.children}
            </Loading>
          </main>
        </div>
      </div>

      <MetricGuideSheet open={guideOpen()} onOpenChange={setGuideOpen} />
    </>
  );
}

export default function App() {
  return (
    <Router>
      {(props) => (
        <Loading fallback={<div class={`plate ${styles.loadingPlate}`}>Loading LLLab…</div>}>
          <AppShell>{props.children}</AppShell>
        </Loading>
      )}
    </Router>
  );
}
