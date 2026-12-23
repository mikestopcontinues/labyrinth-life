import { useLocation } from '@solidjs/router';
import {
  BookOpen,
  Compass,
  FileText,
  FolderOpen,
  GitBranch,
  Layers,
  LayoutDashboard,
  PanelLeftClose,
  PanelLeftOpen,
  RefreshCw,
  Shapes,
  SlidersHorizontal,
  X,
} from '@lucide/solid';
import { createMemo, Show } from 'solid-js';
import { cx } from '~/lib/client/cx';
import { useLiveSync } from '~/lib/client/liveSync';
import { resolveReportSection, type ManifestPage } from '~/lib/domain/schemas';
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

  const rulesReportCount = createMemo(
    () => props.pages.filter((p) => resolveReportSection(p) === 'rules').length,
  );
  const audienceReportCount = createMemo(
    () => props.pages.filter((p) => resolveReportSection(p) === 'audience').length,
  );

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
            <a
              href={paths()}
              class={cx(styles.navItem, isActive('/', true) && styles.isActive)}
              aria-current={isActive('/', true) ? 'page' : undefined}
              title="Overview — active configuration across Rules & Audience"
              onClick={handleNavClick}
            >
              <LayoutDashboard size={15} strokeWidth={1.75} />
              <Show when={showLabels()}>
                <span>Overview</span>
              </Show>
            </a>
          </div>

          <div class={styles.navGroup}>
            <Show when={showLabels()}>
              <div class={styles.groupLabel}>Rules</div>
            </Show>
            <a
              href={paths.rules.top()}
              class={cx(
                styles.navItem,
                showLabels() && styles.isChild,
                isActive('/rules/top') && styles.isActive,
              )}
              aria-current={isActive('/rules/top') ? 'page' : undefined}
              title="Top Rulesets"
              onClick={handleNavClick}
            >
              <Compass size={15} strokeWidth={1.75} />
              <Show when={showLabels()}>
                <span>Top Rulesets</span>
              </Show>
            </a>
            <a
              href={paths.rules.tuner()}
              class={cx(
                styles.navItem,
                showLabels() && styles.isChild,
                isActive('/rules/tuner') && styles.isActive,
              )}
              aria-current={isActive('/rules/tuner') ? 'page' : undefined}
              title="Rule Tuner"
              onClick={handleNavClick}
            >
              <SlidersHorizontal size={15} strokeWidth={1.75} />
              <Show when={showLabels()}>
                <span>Rule Tuner</span>
              </Show>
            </a>
            <a
              href={paths.rules.progress()}
              class={cx(
                styles.navItem,
                showLabels() && styles.isChild,
                isActive('/rules/progress') && styles.isActive,
              )}
              aria-current={isActive('/rules/progress') ? 'page' : undefined}
              title="Research Progress"
              onClick={handleNavClick}
            >
              <GitBranch size={15} strokeWidth={1.75} />
              <Show when={showLabels()}>
                <span>Progress</span>
              </Show>
            </a>
            <a
              href={paths.rules.sweep()}
              class={cx(
                styles.navItem,
                showLabels() && styles.isChild,
                isActive('/rules/sweep') && styles.isActive,
              )}
              aria-current={isActive('/rules/sweep') ? 'page' : undefined}
              title="Sweep Designer — choose ruleset options for live GPU search"
              onClick={handleNavClick}
            >
              <Layers size={15} strokeWidth={1.75} />
              <Show when={showLabels()}>
                <span>Sweep</span>
              </Show>
            </a>
            <a
              href={paths.rules.reports()}
              class={cx(
                styles.navItem,
                showLabels() && styles.isChild,
                isActive('/rules/reports') && styles.isActive,
              )}
              aria-current={isActive('/rules/reports') ? 'page' : undefined}
              title="Rules Reports"
              onClick={handleNavClick}
            >
              <FolderOpen size={15} strokeWidth={1.75} />
              <Show when={showLabels()}>
                <span>Reports</span>
                <Show when={rulesReportCount() > 0}>
                  <span class={`${styles.navCount} mono`}>{rulesReportCount()}</span>
                </Show>
              </Show>
            </a>
          </div>

          <div class={styles.navGroup}>
            <Show when={showLabels()}>
              <div class={styles.groupLabel}>Audience</div>
            </Show>
            <a
              href={paths.audience.roles()}
              class={cx(
                styles.navItem,
                showLabels() && styles.isChild,
                isActive('/audience/roles') && styles.isActive,
              )}
              aria-current={isActive('/audience/roles') ? 'page' : undefined}
              title="Role Explorer (120)"
              onClick={handleNavClick}
            >
              <FileText size={15} strokeWidth={1.75} />
              <Show when={showLabels()}>
                <span>Roles (120)</span>
              </Show>
            </a>
            <a
              href={paths.audience.icons()}
              class={cx(
                styles.navItem,
                showLabels() && styles.isChild,
                isActive('/audience/icons') && styles.isActive,
              )}
              aria-current={isActive('/audience/icons') ? 'page' : undefined}
              title="Icons & Cards"
              onClick={handleNavClick}
            >
              <Shapes size={15} strokeWidth={1.75} />
              <Show when={showLabels()}>
                <span>Icons &amp; Cards</span>
              </Show>
            </a>
            <a
              href={paths.audience.reports()}
              class={cx(
                styles.navItem,
                showLabels() && styles.isChild,
                isActive('/audience/reports') && styles.isActive,
              )}
              aria-current={isActive('/audience/reports') ? 'page' : undefined}
              title="Audience Reports"
              onClick={handleNavClick}
            >
              <FolderOpen size={15} strokeWidth={1.75} />
              <Show when={showLabels()}>
                <span>Reports</span>
                <Show when={audienceReportCount() > 0}>
                  <span class={`${styles.navCount} mono`}>{audienceReportCount()}</span>
                </Show>
              </Show>
            </a>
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
