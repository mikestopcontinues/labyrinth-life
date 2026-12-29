import { useLocation } from '@solidjs/router';
import {
  Activity,
  BarChart3,
  BookOpen,
  Compass,
  Eye,
  FileText,
  FolderOpen,
  GitBranch,
  LayoutDashboard,
  LineChart,
  PanelLeftClose,
  PanelLeftOpen,
  RefreshCw,
  Shapes,
  SlidersHorizontal,
  Star,
  X,
} from '@lucide/solid';
import { createMemo, Show } from 'solid-js';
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
    if (!liveSync.updatedAt) return 'Live';
    const dt = new Date(liveSync.updatedAt);
    if (!Number.isFinite(dt.getTime())) return 'Live';
    const time = dt.toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' });
    return `Live · ${time}`;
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
              title="Overview — active configuration across Rules, Roles, and Style"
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
              <div class={styles.groupLabel}>Multi</div>
            </Show>
            <a
              href={paths.rules()}
              class={cx(
                styles.navItem,
                showLabels() && styles.isChild,
                isActive('/rules', true) && styles.isActive,
              )}
              aria-current={isActive('/rules', true) ? 'page' : undefined}
              title="Multi Rules — explore, filter, and shortlist multiplayer rulesets"
              onClick={handleNavClick}
            >
              <SlidersHorizontal size={15} strokeWidth={1.75} />
              <Show when={showLabels()}>
                <span>Multi Rules</span>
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
              title="Multi Progress — search convergence and sweep grid"
              onClick={handleNavClick}
            >
              <GitBranch size={15} strokeWidth={1.75} />
              <Show when={showLabels()}>
                <span>Multi Progress</span>
              </Show>
            </a>
          </div>

          <div class={styles.navGroup}>
            <Show when={showLabels()}>
              <div class={styles.groupLabel}>Solo</div>
            </Show>
            <a
              href={paths.rules.solo()}
              class={cx(
                styles.navItem,
                showLabels() && styles.isChild,
                isActive('/rules/solo', true) && styles.isActive,
              )}
              aria-current={isActive('/rules/solo', true) ? 'page' : undefined}
              title="Solo Rules — compare 1P modes and shared-box impact"
              onClick={handleNavClick}
            >
              <Compass size={15} strokeWidth={1.75} />
              <Show when={showLabels()}>
                <span>Solo Rules</span>
              </Show>
            </a>
            <a
              href={paths.rules.solo.progress()}
              class={cx(
                styles.navItem,
                showLabels() && styles.isChild,
                isActive('/rules/solo/progress') && styles.isActive,
              )}
              aria-current={isActive('/rules/solo/progress') ? 'page' : undefined}
              title="Solo Progress — wave evolution, calibration, and tested configs"
              onClick={handleNavClick}
            >
              <LineChart size={15} strokeWidth={1.75} />
              <Show when={showLabels()}>
                <span>Solo Progress</span>
              </Show>
            </a>
          </div>

          <div class={styles.navGroup}>
            <Show when={showLabels()}>
              <div class={styles.groupLabel}>Roles</div>
            </Show>
            <a
              href={paths.roles.cards()}
              class={cx(
                styles.navItem,
                showLabels() && styles.isChild,
                isActive('/roles/cards') && styles.isActive,
              )}
              aria-current={isActive('/roles/cards') ? 'page' : undefined}
              title="Role Cards & Table"
              onClick={handleNavClick}
            >
              <FileText size={15} strokeWidth={1.75} />
              <Show when={showLabels()}>
                <span>Cards</span>
              </Show>
            </a>
            <a
              href={paths.roles.health()}
              class={cx(
                styles.navItem,
                showLabels() && styles.isChild,
                isActive('/roles/health') && styles.isActive,
              )}
              aria-current={isActive('/roles/health') ? 'page' : undefined}
              title="Deck Health & Calibration Studies"
              onClick={handleNavClick}
            >
              <Activity size={15} strokeWidth={1.75} />
              <Show when={showLabels()}>
                <span>Deck Health</span>
              </Show>
            </a>
            <a
              href={paths.roles.rater()}
              class={cx(
                styles.navItem,
                showLabels() && styles.isChild,
                isActive('/roles/rater') && styles.isActive,
              )}
              aria-current={isActive('/roles/rater') ? 'page' : undefined}
              title="Human Role Rater (1–5)"
              onClick={handleNavClick}
            >
              <Star size={15} strokeWidth={1.75} />
              <Show when={showLabels()}>
                <span>Role Rater</span>
              </Show>
            </a>
            <a
              href={paths.roles.insights()}
              class={cx(
                styles.navItem,
                showLabels() && styles.isChild,
                isActive('/roles/insights') && styles.isActive,
              )}
              aria-current={isActive('/roles/insights') ? 'page' : undefined}
              title="Human Rater Insights & Roster"
              onClick={handleNavClick}
            >
              <BarChart3 size={15} strokeWidth={1.75} />
              <Show when={showLabels()}>
                <span>Rater Insights</span>
              </Show>
            </a>
          </div>

          <div class={styles.navGroup}>
            <Show when={showLabels()}>
              <div class={styles.groupLabel}>Style</div>
            </Show>
            <a
              href={paths.style.overview()}
              class={cx(
                styles.navItem,
                showLabels() && styles.isChild,
                isActive('/style/overview') && styles.isActive,
              )}
              aria-current={isActive('/style/overview') ? 'page' : undefined}
              title="Style Overview — 16 powers, 8 cards, and table ergonomics"
              onClick={handleNavClick}
            >
              <Eye size={15} strokeWidth={1.75} />
              <Show when={showLabels()}>
                <span>Style Overview</span>
              </Show>
            </a>
            <a
              href={paths.style.icons()}
              class={cx(
                styles.navItem,
                showLabels() && styles.isChild,
                isActive('/style/icons') && styles.isActive,
              )}
              aria-current={isActive('/style/icons') ? 'page' : undefined}
              title="Icon Config — presets and per-power glyph selector"
              onClick={handleNavClick}
            >
              <Shapes size={15} strokeWidth={1.75} />
              <Show when={showLabels()}>
                <span>Icon Config</span>
              </Show>
            </a>
          </div>

          <div class={styles.navGroup}>
            <a
              href={paths.reports()}
              class={cx(styles.navItem, isActive('/reports') && styles.isActive)}
              aria-current={isActive('/reports') ? 'page' : undefined}
              title="Reports"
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
