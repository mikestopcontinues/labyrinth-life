import { useLocation } from '@solidjs/router';
import {
  BookOpen,
  Compass,
  FileText,
  FolderOpen,
  GitBranch,
  Layers,
  PanelLeftClose,
  PanelLeftOpen,
  RefreshCw,
  Shapes,
  SlidersHorizontal,
  Users,
  X,
} from '@lucide/solid';
import { createMemo, For, Show } from 'solid-js';
import { cx } from '~/lib/client/cx';
import { useLiveSync } from '~/lib/client/liveSync';
import type { ManifestPage } from '~/lib/domain/schemas';
import { paths } from '../../router';
import styles from './Sidebar.module.css';

export interface SidebarProps {
  pages: readonly ManifestPage[];
  collapsed: boolean;
  mobileOpen: boolean;
  onToggleCollapse: () => void;
  onCloseMobile: () => void;
  onOpenGuide: () => void;
}

export function Sidebar(props: SidebarProps) {
  const location = useLocation();
  const liveSync = useLiveSync();
  const pathname = () => location.pathname;
  const showLabels = () => !props.collapsed || props.mobileOpen;

  const syncLabel = createMemo(() => {
    if (liveSync.status === 'checking') return 'Checking…';
    if (liveSync.status === 'updated') return 'Updated';
    if (liveSync.status === 'offline') return 'Offline';
    return liveSync.updatedAt ? `${liveSync.updatedAt.slice(11, 16)}Z` : 'Live';
  });

  function isActive(href: string, exact = false): boolean {
    const p = pathname();
    if (exact) return p === href;
    return p === href || p.startsWith(`${href}/`);
  }

  function handleNavClick() {
    if (props.mobileOpen) props.onCloseMobile();
  }

  return (
    <>
      <Show when={props.mobileOpen}>
        <button
          type="button"
          class={styles.mobileBackdrop}
          aria-label="Close navigation menu"
          onClick={props.onCloseMobile}
        />
      </Show>

      <aside
        class={cx(
          styles.sidebar,
          props.collapsed && styles.isCollapsed,
          props.mobileOpen && styles.isMobileOpen,
        )}
        aria-label="Primary navigation"
      >
        <div class={styles.sbTop}>
          <a href={paths()} class={styles.brand} aria-label="LLLab home" onClick={handleNavClick}>
            <span class={styles.brandMark}>{showLabels() ? 'LLLab' : 'LL'}</span>
          </a>

          <button
            type="button"
            class={`${styles.iconBtn} ${styles.desktopOnly}`}
            onClick={props.onToggleCollapse}
            aria-label={props.collapsed ? 'Expand sidebar' : 'Collapse sidebar'}
            title={props.collapsed ? 'Expand sidebar' : 'Collapse sidebar'}
          >
            <Show when={props.collapsed} fallback={<PanelLeftClose size={15} strokeWidth={1.75} />}>
              <PanelLeftOpen size={15} strokeWidth={1.75} />
            </Show>
          </button>

          <button
            type="button"
            class={`${styles.iconBtn} ${styles.mobileOnly}`}
            onClick={props.onCloseMobile}
            aria-label="Close menu"
          >
            <X size={15} strokeWidth={1.75} />
          </button>
        </div>

        <nav class={styles.sbNav}>
          <div class={styles.navGroup}>
            <Show when={showLabels()}>
              <div class={styles.groupLabel}>Rules</div>
            </Show>
            <a
              href={paths()}
              class={cx(
                styles.navItem,
                showLabels() && styles.isChild,
                isActive('/', true) && styles.isActive,
              )}
              aria-current={isActive('/', true) ? 'page' : undefined}
              title="Top Rulesets"
              onClick={handleNavClick}
            >
              <Compass size={15} strokeWidth={1.75} />
              <Show when={showLabels()}>
                <span>Top Rulesets</span>
              </Show>
            </a>
            <a
              href={paths.tuner()}
              class={cx(
                styles.navItem,
                showLabels() && styles.isChild,
                isActive('/tuner') && styles.isActive,
              )}
              aria-current={isActive('/tuner') ? 'page' : undefined}
              title="Rule Tuner"
              onClick={handleNavClick}
            >
              <SlidersHorizontal size={15} strokeWidth={1.75} />
              <Show when={showLabels()}>
                <span>Rule Tuner</span>
              </Show>
            </a>
            <a
              href={paths.loops()}
              class={cx(
                styles.navItem,
                showLabels() && styles.isChild,
                isActive('/loops') && styles.isActive,
              )}
              aria-current={isActive('/loops') ? 'page' : undefined}
              title="Research Progress"
              onClick={handleNavClick}
            >
              <GitBranch size={15} strokeWidth={1.75} />
              <Show when={showLabels()}>
                <span>Progress</span>
              </Show>
            </a>
            <a
              href={paths.sweep()}
              class={cx(
                styles.navItem,
                showLabels() && styles.isChild,
                isActive('/sweep') && styles.isActive,
              )}
              aria-current={isActive('/sweep') ? 'page' : undefined}
              title="Sweep Designer — choose ruleset options for live GPU search"
              onClick={handleNavClick}
            >
              <Layers size={15} strokeWidth={1.75} />
              <Show when={showLabels()}>
                <span>Sweep</span>
              </Show>
            </a>
          </div>

          <div class={styles.navGroup}>
            <Show when={showLabels()}>
              <div class={styles.groupLabel}>Audience</div>
            </Show>
            <a
              href={paths.sims()}
              class={cx(
                styles.navItem,
                showLabels() && styles.isChild,
                isActive('/sims', true) && styles.isActive,
              )}
              aria-current={isActive('/sims', true) ? 'page' : undefined}
              title="Player Studies"
              onClick={handleNavClick}
            >
              <Users size={15} strokeWidth={1.75} />
              <Show when={showLabels()}>
                <span>Player Studies</span>
              </Show>
            </a>
            <a
              href={paths.sims.roles()}
              class={cx(
                styles.navItem,
                showLabels() && styles.isChild,
                isActive('/sims/roles') && styles.isActive,
              )}
              aria-current={isActive('/sims/roles') ? 'page' : undefined}
              title="Role Explorer (120)"
              onClick={handleNavClick}
            >
              <FileText size={15} strokeWidth={1.75} />
              <Show when={showLabels()}>
                <span>Roles (120)</span>
              </Show>
            </a>
            <a
              href={paths.sims.icons()}
              class={cx(
                styles.navItem,
                showLabels() && styles.isChild,
                isActive('/sims/icons') && styles.isActive,
              )}
              aria-current={isActive('/sims/icons') ? 'page' : undefined}
              title="Icons & Cards"
              onClick={handleNavClick}
            >
              <Shapes size={15} strokeWidth={1.75} />
              <Show when={showLabels()}>
                <span>Icons &amp; Cards</span>
              </Show>
            </a>
          </div>

          <div class={styles.navGroup}>
            <a
              href={paths.explore()}
              class={cx(styles.navItem, isActive('/explore', true) && styles.isActive)}
              aria-current={isActive('/explore', true) ? 'page' : undefined}
              title="Custom Reports"
              onClick={handleNavClick}
            >
              <FolderOpen size={15} strokeWidth={1.75} />
              <Show when={showLabels()}>
                <span>Reports</span>
                <Show when={props.pages.length > 0}>
                  <span class={`${styles.navCount} mono`}>{props.pages.length}</span>
                </Show>
              </Show>
            </a>

            <Show when={showLabels() && props.pages.length > 0}>
              <For each={props.pages}>
                {(p) => {
                  const href = paths.explore(p.slug);
                  return (
                    <a
                      href={href}
                      class={cx(
                        styles.navItem,
                        styles.isChild,
                        isActive(`/explore/${p.slug}`, true) && styles.isActive,
                      )}
                      aria-current={isActive(`/explore/${p.slug}`, true) ? 'page' : undefined}
                      onClick={handleNavClick}
                    >
                      <span class={styles.childLabel}>{p.title}</span>
                    </a>
                  );
                }}
              </For>
            </Show>
          </div>
        </nav>

        <div class={styles.sbFoot}>
          <button
            type="button"
            class={styles.footBtn}
            onClick={() => {
              props.onOpenGuide();
              handleNavClick();
            }}
            title="Metric Guide"
          >
            <BookOpen size={14} strokeWidth={1.75} />
            <Show when={showLabels()}>
              <span>Metric Guide</span>
            </Show>
          </button>

          <button
            type="button"
            class={styles.footBtn}
            onClick={() => void liveSync.check(true)}
            title="Check for fresh data updates"
          >
            <span
              class={cx(
                styles.syncDot,
                liveSync.status === 'updated' && styles.isUpdated,
                liveSync.status === 'offline' && styles.isOffline,
              )}
            />
            <Show when={showLabels()}>
              <span class={`mono ${styles.syncTxt}`}>{syncLabel()}</span>
              <RefreshCw size={12} strokeWidth={1.75} />
            </Show>
          </button>
        </div>
      </aside>
    </>
  );
}
