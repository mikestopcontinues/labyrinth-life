import { revalidate, useLocation, useNavigate } from '@solidjs/router';
import { Menu } from '@lucide/solid';
import {
  createDeferred,
  createEffect,
  createSignal,
  Errored,
  Loading,
  onSettled,
  Show,
  untrack,
} from 'solid-js';
import type { JSX } from '@solidjs/web';
import * as v from 'valibot';
import { createLiveSyncController, LiveSyncContext } from '~/lib/client/liveSync';
import { readStorage, writeStorage } from '~/lib/client/persisted';
import { getManifestQuery } from '~/lib/client/queries';
import { MetricGuideSheet } from '~/lib/components/MetricGuideSheet';
import { Sidebar } from '~/lib/components/Sidebar';
import { Button, EmptyState, Plate } from '~/ui';
import './app.css';
import styles from './App.module.css';
import { Router } from './router';

const SIDEBAR_KEY = 'lllab-sidebar-collapsed-v1';
const LAST_ROUTE_KEY = 'lllab-last-route-v1';

function RouteErrorFallback(props: { error: () => unknown; reset: () => void }) {
  const location = useLocation();
  const initialPath = untrack(() => location.pathname + location.search);

  createEffect(
    () => location.pathname + location.search,
    (nextPath) => {
      if (nextPath !== initialPath) {
        props.reset();
      }
    },
  );

  const message = () => {
    const err = props.error();
    return err instanceof Error ? err.message : String(err);
  };

  return (
    <EmptyState
      variant="danger"
      role="alert"
      eyebrow="View error"
      title="This page ran into an unexpected error"
      description={<span class={`mono ${styles.errorMsg}`}>{message()}</span>}
      actions={
        <Button variant="primary" onClick={props.reset}>
          Retry
        </Button>
      }
    />
  );
}

function AppShell(props: { children?: JSX.Element }) {
  const manifest = createDeferred(() => getManifestQuery());
  const location = useLocation();
  const navigate = useNavigate();
  const liveSync = createLiveSyncController();

  const [guideOpen, setGuideOpen] = createSignal(false);
  const [sidebarCollapsed, setSidebarCollapsed] = createSignal(false);
  const [mobileOpen, setMobileOpen] = createSignal(false);
  const [restored, setRestored] = createSignal(false);

  onSettled(() => {
    setSidebarCollapsed(readStorage(SIDEBAR_KEY, v.boolean(), false));
    setRestored(true);

    const m = untrack(() => manifest());
    liveSync.seed(m.fingerprint, m.updatedAt, m.screens);
    liveSync.start(8000);

    const current = window.location.pathname + window.location.search;
    const navEntries = performance.getEntriesByType('navigation');
    const navEntry = navEntries[0];
    const navType =
      navEntry && 'type' in navEntry && typeof navEntry.type === 'string'
        ? navEntry.type
        : undefined;
    const saved = readStorage(LAST_ROUTE_KEY, v.nullable(v.string()), null);
    const isValidSavedRoute =
      typeof saved === 'string' &&
      !saved.startsWith('/rules/sweep') &&
      !saved.startsWith('/rules/top') &&
      !saved.startsWith('/rules/tuner') &&
      (saved === '/rules' ||
        saved.startsWith('/rules?') ||
        saved.startsWith('/rules/progress') ||
        saved.startsWith('/rules/ablations') ||
        saved.startsWith('/rules/solo') ||
        saved.startsWith('/roles/') ||
        saved.startsWith('/style/') ||
        saved === '/reports' ||
        saved.startsWith('/reports/'));
    if (navType === 'reload' && current === '/' && isValidSavedRoute) {
      navigate(saved, { replace: true });
    }

    return () => liveSync.stop();
  });

  createEffect(
    () => location.pathname,
    (pathname) => {
      liveSync.onNavigate(pathname);
    },
  );

  createEffect(
    () => ({ ok: restored(), path: location.pathname, search: location.search }),
    ({ ok, path, search }) => {
      if (!ok || typeof window === 'undefined') return;
      writeStorage(LAST_ROUTE_KEY, path + search);
    },
  );

  function toggleSidebar() {
    const next = !sidebarCollapsed();
    setSidebarCollapsed(next);
    writeStorage(SIDEBAR_KEY, next);
  }

  return (
    <LiveSyncContext value={liveSync}>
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
            <Button
              class={styles.mobileMenuBtn}
              aria-label="Open navigation menu"
              onClick={() => setMobileOpen(true)}
            >
              <Menu size={15} strokeWidth={1.8} />
              <span>LLLab</span>
            </Button>
          </div>

          <main class={styles.mainWrap}>
            <Errored fallback={(err, reset) => <RouteErrorFallback error={err} reset={reset} />}>
              <Loading fallback={<Plate class={styles.loadingPlate}>Loading…</Plate>}>
                {props.children}
              </Loading>
            </Errored>
          </main>
        </div>
      </div>

      <MetricGuideSheet open={guideOpen()} onOpenChange={setGuideOpen} />
    </LiveSyncContext>
  );
}

function ShellErrorFallback(props: { error: () => unknown; reset: () => void }) {
  const message = () => {
    const err = props.error();
    return err instanceof Error ? err.message : String(err);
  };
  const isBackendUnreachable = () => {
    const m = message();
    return m.includes('API 502') || m.includes('API 503') || m.includes('Failed to fetch');
  };

  return (
    <div class={styles.shellErrorWrap}>
      <EmptyState
        variant="danger"
        role="alert"
        eyebrow={isBackendUnreachable() ? 'Local API unreachable' : 'LLLab failed to load'}
        title={
          isBackendUnreachable()
            ? 'Could not reach the lablife-labd API server'
            : 'LLLab ran into an unexpected error'
        }
        description={
          <div class={styles.shellErrorBody}>
            <span class={`mono ${styles.errorMsg}`}>{message()}</span>
            <Show when={isBackendUnreachable()}>
              <p class={styles.shellErrorHint}>
                Start the local API daemon (<code>:4175</code>) alongside Vite (<code>:4174</code>)
                from the repo root with <code>pnpm dev</code> (or <code>pnpm lllab</code>).
              </p>
            </Show>
          </div>
        }
        actions={
          <Button
            variant="primary"
            onClick={() => {
              revalidate('lllab:manifest');
              props.reset();
            }}
          >
            Retry
          </Button>
        }
      />
    </div>
  );
}

export default function App() {
  return (
    <Router>
      {(props) => (
        <Errored fallback={(err, reset) => <ShellErrorFallback error={err} reset={reset} />}>
          <Loading fallback={<Plate class={styles.loadingPlate}>Loading LLLab…</Plate>}>
            <AppShell>{props.children}</AppShell>
          </Loading>
        </Errored>
      )}
    </Router>
  );
}
