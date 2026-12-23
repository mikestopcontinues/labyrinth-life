import { useSearchParams } from '@solidjs/router';
import {
  ArrowLeft,
  ArrowRight,
  BarChart3,
  Check,
  Keyboard,
  Sparkles,
  UserPlus,
} from '@lucide/solid';
import { CardSvg, PowerPill } from '@labyrinth-life/ui';
import {
  createDeferred,
  createEffect,
  createMemo,
  createSignal,
  For,
  onSettled,
  Show,
  untrack,
} from 'solid-js';
import * as v from 'valibot';
import { cx } from '~/lib/client/cx';
import { readStorage, writeStorage } from '~/lib/client/persisted';
import { getHumanRoleRaterQuery } from '~/lib/client/queries';
import {
  computeHumanPpiCalibrationSummary,
  humanRaterCategory,
  humanSyntacticFrame,
  normalizeRaterSlug,
  RATING_SCALE_OPTIONS,
  selectSessionDeckForRater,
  type CalibrationPoolRole,
  type CategoryPpiShift,
  type HumanRoleRatingEntry,
  type HumanRoleRatingsStore,
  type RoleDisagreementItem,
} from '~/lib/domain/humanRoleRater';
import { humanCategory } from '~/lib/domain/roleHealth';
import { recordHumanRoleRating } from '~/lib/server/rpc';
import { paths } from '~/router';
import styles from './RoleRatePage.module.css';

const STORAGE_KEY = 'lllab-role-rater-state-v1';

const RaterStorageSchema = v.object({
  raterName: v.optional(v.string()),
  tab: v.optional(v.picklist(['rate', 'insights'])),
});

interface LocalSessionState {
  readonly raterSlug: string;
  readonly roles: readonly CalibrationPoolRole[];
  readonly sessionNumber: number;
}

function formatShortTime(iso: string): string {
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return '—';
  const now = Date.now();
  const diffMin = Math.round((now - d.getTime()) / 60_000);
  if (diffMin < 1) return 'Just now';
  if (diffMin < 60) return `${diffMin}m ago`;
  const diffHr = Math.round(diffMin / 60);
  if (diffHr < 24) return `${diffHr}h ago`;
  return d.toLocaleDateString(undefined, { month: 'short', day: 'numeric' });
}

function formatSigned(val: number, digits = 2): string {
  return `${val >= 0 ? '+' : ''}${val.toFixed(digits)}`;
}

function isEditableElement(el: Element | null): boolean {
  if (!el) return false;
  const tag = el.tagName;
  if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return true;
  return el instanceof HTMLElement && el.isContentEditable;
}

function renderPpiTable(
  title: string,
  subtitle: string,
  rows: readonly CategoryPpiShift[],
  labelFn: (cat: string) => string,
) {
  return (
    <section class={`plate ${styles.insightCard}`}>
      <div class={styles.insightCardHead}>
        <h3>{title}</h3>
        <p class="prose-muted">{subtitle}</p>
      </div>
      <Show
        when={rows.length > 0}
        fallback={
          <p class={`prose-muted ${styles.emptyNote}`}>No human ratings in this breakdown yet.</p>
        }
      >
        <div class={styles.tableWrap}>
          <table class="ledger">
            <thead>
              <tr>
                <th>Category</th>
                <th class="num">n</th>
                <th class="num">Human</th>
                <th class="num">Model</th>
                <th class="num">Shift (Δ ± 95% CI)</th>
              </tr>
            </thead>
            <tbody>
              <For each={rows}>
                {(row) => {
                  const deltaTone =
                    row.ppiResidualHumanMinusModel >= 0.2
                      ? styles.deltaPos
                      : row.ppiResidualHumanMinusModel <= -0.2
                        ? styles.deltaNeg
                        : styles.deltaNeutral;
                  return (
                    <tr>
                      <td>{labelFn(row.category)}</td>
                      <td class="num mono">{row.humanSampleCount}</td>
                      <td class="num mono">{row.meanNormalizedHuman1To5.toFixed(2)}</td>
                      <td class="num mono">{row.meanModelImplied1To5.toFixed(2)}</td>
                      <td class={cx('num mono', deltaTone)}>
                        {formatSigned(row.ppiResidualHumanMinusModel)} ±{' '}
                        {row.halfWidth95.toFixed(2)}
                      </td>
                    </tr>
                  );
                }}
              </For>
            </tbody>
          </table>
        </div>
      </Show>
    </section>
  );
}

function renderDisagreementList(
  title: string,
  subtitle: string,
  items: readonly RoleDisagreementItem[],
  emptyText: string,
  tone: 'pos' | 'neg',
) {
  return (
    <section class={`plate ${styles.insightCard}`}>
      <div class={styles.insightCardHead}>
        <h3>{title}</h3>
        <p class="prose-muted">{subtitle}</p>
      </div>
      <Show
        when={items.length > 0}
        fallback={<p class={`prose-muted ${styles.emptyNote}`}>{emptyText}</p>}
      >
        <ul class={styles.disagreeList}>
          <For each={items}>
            {(item) => (
              <li class={styles.disagreeItem}>
                <div class={styles.disagreeMain}>
                  <span class={styles.disagreeName}>{item.flatName}</span>
                  <div class={styles.disagreeMeta}>
                    <span class="mono">{item.cardId}</span>
                    <PowerPill power={item.powers[0]} size="sm" />
                    <PowerPill power={item.powers[1]} size="sm" />
                  </div>
                </div>
                <div class={styles.disagreeScores}>
                  <span class={cx('mono', tone === 'pos' ? styles.deltaPos : styles.deltaNeg)}>
                    Human {item.humanMean1To5.toFixed(2)}/5
                  </span>
                  <span class={`mono ${styles.modelMuted}`}>
                    Model {item.modelComposite100.toFixed(1)} · n={item.raterCount}
                  </span>
                </div>
              </li>
            )}
          </For>
        </ul>
      </Show>
    </section>
  );
}

export default function RoleRatePage() {
  const data = createDeferred(() => getHumanRoleRaterQuery());
  const [searchParams, setSearchParams] = useSearchParams(paths.audience.roles.rate);

  const [raterName, setRaterName] = createSignal(untrack(() => searchParams.rater?.trim() ?? ''));
  const [tab, setTab] = createSignal<'rate' | 'insights'>(
    untrack(() => searchParams.tab ?? 'rate'),
  );
  const [hydrated, setHydrated] = createSignal(false);

  // Optimistic overlay keyed by `${raterSlug}::${roleKey}` so rapid keyboard ratings
  // never drop or jitter while background RPCs / liveSync refreshes settle.
  const [optimisticMap, setOptimisticMap] = createSignal<Record<string, HumanRoleRatingEntry>>({});
  const [pendingWrites, setPendingWrites] = createSignal(0);
  const [saveError, setSaveError] = createSignal<string | null>(null);
  const [nameAlert, setNameAlert] = createSignal(false);

  // Active locked session burst + cursor + per-session timing stats
  const [session, setSession] = createSignal<LocalSessionState | null>(null);
  const [cursor, setCursor] = createSignal(0);
  const [flashedRating, setFlashedRating] = createSignal<number | null>(null);
  const [sessionRatedKeys, setSessionRatedKeys] = createSignal<Record<string, number>>({});
  const [sessionDurationsMs, setSessionDurationsMs] = createSignal<number[]>([]);
  let cardShownAt = 0;
  let flashTimer: ReturnType<typeof setTimeout> | null = null;
  let nameInputEl: HTMLInputElement | undefined;
  let stageEl: HTMLElement | undefined;

  const pool = createMemo(() => data().pool);
  const poolRoles = createMemo(() => pool()?.roles ?? []);

  const mergedStore = createMemo<HumanRoleRatingsStore>(() => {
    const base = data().store;
    const overrides = optimisticMap();
    const overrideEntries = Object.values(overrides);
    if (overrideEntries.length === 0) return base;

    const byCompound = new Map<string, HumanRoleRatingEntry>();
    for (const r of base.ratings) {
      byCompound.set(`${r.raterSlug}::${r.roleKey}`, r);
    }
    let latestAt = base.updatedAt;
    for (const ov of overrideEntries) {
      const k = `${ov.raterSlug}::${ov.roleKey}`;
      const existing = byCompound.get(k);
      if (!existing || ov.ratedAt >= existing.ratedAt) {
        byCompound.set(k, ov);
        if (ov.ratedAt > latestAt) latestAt = ov.ratedAt;
      }
    }
    return {
      version: 1,
      updatedAt: latestAt,
      ratings: [...byCompound.values()],
    };
  });

  const summary = createMemo(() =>
    computeHumanPpiCalibrationSummary({
      pool: poolRoles(),
      store: mergedStore(),
    }),
  );

  const activeSlug = createMemo(() => normalizeRaterSlug(raterName()));

  const ratingsByActiveRater = createMemo(() => {
    const slug = activeSlug();
    const map = new Map<string, HumanRoleRatingEntry>();
    if (!slug) return map;
    for (const r of mergedStore().ratings) {
      if (r.raterSlug === slug) {
        map.set(r.roleKey, r);
      }
    }
    return map;
  });

  const remainingUnratedForActive = createMemo(() => {
    const rated = ratingsByActiveRater();
    return poolRoles().filter((r) => !rated.has(r.roleKey)).length;
  });

  function dealAllRemainingForRater(name: string, sessionNumber = 1) {
    const rolesList = untrack(poolRoles);
    const storeNow = untrack(mergedStore);
    const slug = normalizeRaterSlug(name) || 'guest';
    const dealt = selectSessionDeckForRater({
      pool: rolesList,
      store: storeNow,
      raterName: name || 'guest',
      batchSize: rolesList.length,
    });
    setSession({
      raterSlug: slug,
      roles: dealt.sessionRoles,
      sessionNumber,
    });
    setCursor(0);
    setSessionRatedKeys({});
    setSessionDurationsMs([]);
    cardShownAt = typeof performance !== 'undefined' ? performance.now() : Date.now();
  }

  function handleGlobalKeyDown(e: KeyboardEvent) {
    if (e.metaKey || e.ctrlKey || e.altKey) return;
    if (isEditableElement(document.activeElement)) return;
    if (untrack(tab) !== 'rate') return;

    if (e.key >= '1' && e.key <= '5') {
      e.preventDefault();
      submitRating(Number(e.key));
    } else if (e.key === 'Backspace' || e.key === 'ArrowLeft') {
      e.preventDefault();
      stepBack();
    } else if (e.key === 'ArrowRight' || e.key === '0') {
      e.preventDefault();
      stepSkip();
    }
  }

  onSettled(() => {
    const saved = readStorage(STORAGE_KEY, v.nullable(RaterStorageSchema), null);
    if (!searchParams.rater && saved?.raterName) {
      setRaterName(saved.raterName);
    }
    if (!searchParams.tab && saved?.tab) {
      setTab(saved.tab);
    }
    setHydrated(true);

    window.addEventListener('keydown', handleGlobalKeyDown);
    return () => {
      window.removeEventListener('keydown', handleGlobalKeyDown);
      if (flashTimer) clearTimeout(flashTimer);
    };
  });

  // Sync rater name & tab to localStorage + URL search params
  createEffect(
    () => ({ h: hydrated(), name: raterName().trim(), t: tab() }),
    ({ h, name, t }) => {
      if (!h) return;
      writeStorage(STORAGE_KEY, { raterName: name, tab: t });
      const nextRater = name || undefined;
      const nextTab = t === 'rate' ? undefined : t;
      const cur = untrack(() => ({ rater: searchParams.rater, tab: searchParams.tab }));
      if (cur.rater !== nextRater || cur.tab !== nextTab) {
        setSearchParams({ rater: nextRater, tab: nextTab }, { replace: true, scroll: false });
      }
    },
  );

  // Deal all remaining unrated roles in one continuous stream whenever the pool loads or the active rater changes
  createEffect(
    () => ({
      poolLen: poolRoles().length,
      slug: activeSlug() || 'guest',
    }),
    ({ poolLen, slug }) => {
      if (poolLen === 0) return;
      const cur = untrack(session);
      if (cur && cur.raterSlug === slug) return;
      const name = untrack(raterName);
      dealAllRemainingForRater(name, 1);
    },
  );

  // Reset response timer when the displayed card changes
  createEffect(
    () => ({ idx: cursor(), rolesLen: session()?.roles.length ?? 0 }),
    () => {
      cardShownAt = typeof performance !== 'undefined' ? performance.now() : Date.now();
    },
  );

  const currentRole = createMemo<CalibrationPoolRole | null>(() => {
    const s = session();
    if (!s) return null;
    const idx = cursor();
    return idx >= 0 && idx < s.roles.length ? (s.roles[idx] ?? null) : null;
  });

  const isSessionComplete = createMemo(() => {
    const s = session();
    if (!s) return false;
    return s.roles.length === 0 || cursor() >= s.roles.length;
  });

  const currentExistingRating = createMemo<number | null>(() => {
    const role = currentRole();
    if (!role) return null;
    return ratingsByActiveRater().get(role.roleKey)?.rating1To5 ?? null;
  });

  const totalInBurst = () => session()?.roles.length ?? poolRoles().length;
  const cardIndex = () => cursor() + 1;
  const progressPct = () => {
    const total = totalInBurst();
    return total > 0 ? Math.min(100, (cursor() / total) * 100) : 0;
  };

  const sessionStats = createMemo(() => {
    const ratedVals = Object.values(sessionRatedKeys());
    const count = ratedVals.length;
    const avg = count > 0 ? ratedVals.reduce((a, b) => a + b, 0) / count : 0;
    const durs = [...sessionDurationsMs()].toSorted((a, b) => a - b);
    const medianMs = durs.length > 0 ? durs[Math.floor(durs.length / 2)]! : null;
    return { count, avg, medianMs };
  });

  function requireNameOrPrompt(): string | null {
    const clean = raterName().trim();
    if (!clean || !normalizeRaterSlug(clean)) {
      setNameAlert(true);
      nameInputEl?.focus();
      nameInputEl?.select();
      return null;
    }
    setNameAlert(false);
    return clean;
  }

  function submitRating(rating1To5: number) {
    const cleanName = requireNameOrPrompt();
    if (!cleanName) return;
    const role = currentRole();
    if (!role) return;

    const nowMs = typeof performance !== 'undefined' ? performance.now() : Date.now();
    const responseMs = Math.max(0, Math.round(nowMs - cardShownAt));
    const nowIso = new Date().toISOString();
    const slug = normalizeRaterSlug(cleanName);

    // Ensure session matches this rater slug (e.g. if they just typed their name into an empty box)
    const curSess = session();
    if (curSess && curSess.raterSlug !== slug) {
      setSession({ ...curSess, raterSlug: slug });
    }

    const entry: HumanRoleRatingEntry = {
      raterName: cleanName,
      raterSlug: slug,
      roleKey: role.roleKey,
      cardId: role.cardId,
      flatName: role.flatName,
      rating1To5,
      responseMs,
      ratedAt: nowIso,
    };

    // Optimistic state update + instant advance
    setOptimisticMap((prev) => ({
      ...prev,
      [`${slug}::${role.roleKey}`]: entry,
    }));
    setSessionRatedKeys((prev) => ({ ...prev, [role.roleKey]: rating1To5 }));
    setSessionDurationsMs((prev) => [...prev, responseMs]);
    setSaveError(null);

    if (flashTimer) clearTimeout(flashTimer);
    setFlashedRating(rating1To5);
    flashTimer = setTimeout(() => setFlashedRating(null), 150);

    setCursor((c) => Math.min(session()?.roles.length ?? 0, c + 1));

    // Never write synthetic ratings to live disk during automated WebDriver / Playwright runs
    if (typeof navigator !== 'undefined' && navigator.webdriver) {
      return;
    }

    setPendingWrites((n) => n + 1);
    void recordHumanRoleRating({
      raterName: cleanName,
      roleKey: role.roleKey,
      cardId: role.cardId,
      flatName: role.flatName,
      rating1To5,
      responseMs,
    })
      .then((res) => {
        // Keep optimistic overlay aligned with server timestamp
        setOptimisticMap((prev) => ({
          ...prev,
          [`${res.entry.raterSlug}::${res.entry.roleKey}`]: res.entry,
        }));
      })
      .catch((err: unknown) => {
        setSaveError(err instanceof Error ? err.message : 'Failed to save rating to disk.');
      })
      .finally(() => {
        setPendingWrites((n) => Math.max(0, n - 1));
      });
  }

  function stepBack() {
    if (cursor() <= 0) return;
    setCursor((c) => Math.max(0, c - 1));
  }

  function stepSkip() {
    const s = session();
    if (!s || cursor() >= s.roles.length) return;
    setCursor((c) => Math.min(s.roles.length, c + 1));
  }

  function handleSelectExistingRater(name: string) {
    setNameAlert(false);
    setRaterName(name);
    setTab('rate');
    dealAllRemainingForRater(name, 1);
    stageEl?.focus();
  }

  function handleNewPerson() {
    setNameAlert(false);
    setRaterName('');
    setTab('rate');
    dealAllRemainingForRater('', 1);
    queueMicrotask(() => {
      nameInputEl?.focus();
    });
  }

  function handleDealSkippedRoles() {
    const cleanName = requireNameOrPrompt();
    if (!cleanName) return;
    const nextNum = (session()?.sessionNumber ?? 1) + 1;
    dealAllRemainingForRater(cleanName, nextNum);
    stageEl?.focus();
  }

  function handleNameKeyDown(e: KeyboardEvent) {
    if (e.key === 'Enter') {
      e.preventDefault();
      const clean = raterName().trim();
      setRaterName(clean);
      if (clean) {
        setNameAlert(false);
        nameInputEl?.blur();
        stageEl?.focus();
      }
    }
  }

  function renderInsightsSection() {
    const s = summary();
    return (
      <div class={styles.insightsWrap} id="human-role-insights">
        <div class={styles.kpiGrid}>
          <div class={`plate ${styles.kpiCard}`}>
            <span class="eyebrow">Human ratings</span>
            <strong class="mono">{s.totalRatingsCount}</strong>
            <span class={styles.kpiSub}>
              across {s.distinctRolesRatedCount}/{poolRoles().length} roles
            </span>
          </div>
          <div class={`plate ${styles.kpiCard}`}>
            <span class="eyebrow">People asked</span>
            <strong class="mono">{s.distinctRatersCount}</strong>
            <span class={styles.kpiSub}>tracked in roster</span>
          </div>
          <div class={`plate ${styles.kpiCard}`}>
            <span class="eyebrow">Human–Model agreement</span>
            <strong class="mono">
              {s.overallHumanModelPairwiseConcordancePct !== null
                ? `${s.overallHumanModelPairwiseConcordancePct.toFixed(1)}%`
                : '—'}
            </strong>
            <span class={styles.kpiSub}>pairwise rank concordance</span>
          </div>
          <div class={`plate ${styles.kpiCard}`}>
            <span class="eyebrow">Inter-rater anchors</span>
            <strong class="mono">
              {s.sharedAnchorInterRaterCorrelation !== null
                ? `r = ${s.sharedAnchorInterRaterCorrelation.toFixed(2)}`
                : '—'}
            </strong>
            <span class={styles.kpiSub}>needs ≥ 2 raters on shared anchors</span>
          </div>
        </div>

        <section class={`plate ${styles.insightCard}`}>
          <div class={styles.insightCardHead}>
            <h3>Who&apos;s Been Asked (Roster)</h3>
            <p class="prose-muted">
              Click any person to view or resume their unrated roles in the 120-role pool. Scale
              offset measures generous (+) vs. strict (−) scoring on the 8 shared anchor cards.
            </p>
          </div>
          <Show
            when={s.raters.length > 0}
            fallback={
              <p class={`prose-muted ${styles.emptyNote}`}>
                Nobody has completed a rating yet. Enter a name above and press 1–5 on the first
                card to start the roster.
              </p>
            }
          >
            <div class={styles.tableWrap}>
              <table class="ledger">
                <thead>
                  <tr>
                    <th>Name</th>
                    <th class="num">Rated</th>
                    <th class="num">Avg (1–5)</th>
                    <th class="num">Scale Offset</th>
                    <th class="num">Model Agree</th>
                    <th>Top Comedy Tone</th>
                    <th>Last Active</th>
                  </tr>
                </thead>
                <tbody>
                  <For each={s.raters}>
                    {(r) => (
                      <tr
                        class={cx(
                          styles.rosterRow,
                          r.raterSlug === activeSlug() && styles.rosterRowActive,
                        )}
                        onClick={() => handleSelectExistingRater(r.raterName)}
                      >
                        <td>
                          <strong>{r.raterName}</strong>
                        </td>
                        <td class="num mono">
                          {r.ratingsCount}/{poolRoles().length}
                        </td>
                        <td class="num mono">{r.meanRating1To5.toFixed(2)}</td>
                        <td class="num mono">{formatSigned(r.anchorOffsetVsGroup)}</td>
                        <td class="num mono">{r.modelPairwiseAgreementPct.toFixed(1)}%</td>
                        <td>{r.favoriteTone ? humanCategory(r.favoriteTone) : '—'}</td>
                        <td class="mono">{formatShortTime(r.lastRatedAt)}</td>
                      </tr>
                    )}
                  </For>
                </tbody>
              </table>
            </div>
          </Show>
        </section>

        <div class={styles.twoCol}>
          {renderPpiTable(
            'Comedy Tone Shifts (PPI++)',
            'Positive Δ means humans love this tone more than the AI jury predicted.',
            s.ppiByRegister,
            humanRaterCategory,
          )}
          {renderPpiTable(
            'Syntactic Shape Shifts (PPI++)',
            'Tests whether concise titles beat wordier action clauses with real players.',
            s.ppiBySyntacticFrame,
            humanSyntacticFrame,
          )}
        </div>

        <div class={styles.twoCol}>
          {renderPpiTable(
            'Who You Play (Ontology Shifts)',
            'Everyday vocations & relationships vs. mythic oddities.',
            s.ppiByOntology,
            humanRaterCategory,
          )}
          {renderPpiTable(
            'World & Setting Shifts',
            'Universal humanity vs. Labyrinth lore vs. life metaphor.',
            s.ppiByWorldLayer,
            humanRaterCategory,
          )}
        </div>

        <div class={styles.twoCol}>
          {renderDisagreementList(
            'Human-Loved Sleepers',
            'Roles scoring ≥ 3.9/5 with humans despite lower AI jury scores.',
            s.humanLovedSleepers,
            'No sleepers detected yet — rate more cards to surface hidden gems.',
            'pos',
          )}
          {renderDisagreementList(
            'Model-Overrated False Positives',
            'Roles scoring ≤ 2.6/5 with humans despite high AI jury enthusiasm.',
            s.modelOverratedFalsePositives,
            'No false positives detected yet — rate more cards to catch LLM blind spots.',
            'neg',
          )}
        </div>
      </div>
    );
  }

  return (
    <div class={styles.page}>
      <header class={styles.pageHead}>
        <div class={styles.headLeft}>
          <a href={paths.audience.roles()} class={`btn ${styles.backLink}`}>
            <ArrowLeft size={13} strokeWidth={1.8} />
            <span>Back to Role Explorer</span>
          </a>
          <h1 class={styles.pageTitle}>Human Role Rater</h1>
        </div>

        <div class={styles.headRight}>
          <Show when={pendingWrites() > 0}>
            <span class={`mono ${styles.saveBadge}`}>Saving…</span>
          </Show>
          <div class="seg" role="tablist" aria-label="Role rater view">
            <button
              type="button"
              role="tab"
              aria-selected={tab() === 'rate' ? 'true' : 'false'}
              class={cx('seg-btn', tab() === 'rate' && 'is-active')}
              onClick={() => setTab('rate')}
            >
              <Keyboard size={13} strokeWidth={1.8} />
              <span>Rate</span>
            </button>
            <button
              type="button"
              role="tab"
              aria-selected={tab() === 'insights' ? 'true' : 'false'}
              class={cx('seg-btn', tab() === 'insights' && 'is-active')}
              onClick={() => setTab('insights')}
            >
              <BarChart3 size={13} strokeWidth={1.8} />
              <span>Insights &amp; Roster ({summary().distinctRatersCount})</span>
            </button>
          </div>
        </div>
      </header>

      <section class={`plate ${styles.raterBar}`} aria-label="Rater identity and roster">
        <div class={styles.nameFieldWrap}>
          <label for="human-rater-name" class={styles.nameLabel}>
            Rater name
          </label>
          <input
            ref={(el) => {
              nameInputEl = el;
            }}
            id="human-rater-name"
            name="raterName"
            type="text"
            autocomplete="name"
            class={cx(styles.nameInput, nameAlert() && styles.nameInputAlert)}
            value={raterName()}
            placeholder="Type your name, press Enter…"
            onInput={(e) => {
              setRaterName(e.currentTarget.value);
              if (e.currentTarget.value.trim()) setNameAlert(false);
            }}
            onKeyDown={handleNameKeyDown}
          />
          <Show when={nameAlert()}>
            <span class={styles.nameError} role="alert">
              Enter your name first, then press 1–5.
            </span>
          </Show>
        </div>

        <div class={styles.rosterStrip} aria-label="Asked so far">
          <span class={styles.rosterLabel}>Asked so far:</span>
          <For each={summary().raters}>
            {(r) => (
              <button
                type="button"
                class={cx(styles.raterPill, r.raterSlug === activeSlug() && styles.raterPillActive)}
                onClick={() => handleSelectExistingRater(r.raterName)}
                title={`Switch to ${r.raterName} (${r.ratingsCount} rated)`}
              >
                <span>{r.raterName}</span>
                <span class={`mono ${styles.pillCount}`}>({r.ratingsCount})</span>
              </button>
            )}
          </For>
          <button
            type="button"
            class={cx(styles.raterPill, styles.newPersonBtn)}
            onClick={handleNewPerson}
          >
            <UserPlus size={12} strokeWidth={1.9} />
            <span>New person</span>
          </button>
        </div>
      </section>

      <Show when={saveError()}>
        {(err) => (
          <div class={`plate ${styles.errorBanner}`} role="alert">
            <span>Could not save rating: {err()}</span>
          </div>
        )}
      </Show>

      <Show
        when={pool()}
        fallback={
          <section class={`plate ${styles.emptyPlate}`}>
            <h2>Calibration pool not found</h2>
            <p class="prose-muted">
              Expected <code>audience/human-role-calibration-pool.json</code> in{' '}
              <code>lllab-data/</code>.
            </p>
          </section>
        }
      >
        <Show when={tab() === 'rate'} fallback={renderInsightsSection()}>
          <Show
            when={!isSessionComplete() && currentRole()}
            fallback={
              <div class={styles.completeStack}>
                <section class={`plate ${styles.completeCard}`}>
                  <div class={styles.completeBadge}>
                    <Check size={16} strokeWidth={2.2} />
                    <span>
                      {remainingUnratedForActive() === 0
                        ? 'Full 120-role pool complete!'
                        : `Session complete${raterName().trim() ? ` for ${raterName().trim()}` : ''}`}
                    </span>
                  </div>
                  <h2 class={styles.completeTitle}>
                    <Show
                      when={sessionStats().count > 0}
                      fallback={
                        <>
                          {raterName().trim() || 'This rater'} has rated{' '}
                          {ratingsByActiveRater().size} of {poolRoles().length} roles.
                        </>
                      }
                    >
                      Rated {sessionStats().count} role{sessionStats().count === 1 ? '' : 's'} · avg{' '}
                      {sessionStats().avg.toFixed(2)} / 5
                      <Show when={sessionStats().medianMs !== null}>
                        {' '}
                        · median {(sessionStats().medianMs! / 1000).toFixed(1)}s/card
                      </Show>
                    </Show>
                  </h2>
                  <p class="prose-muted">
                    {remainingUnratedForActive() > 0
                      ? `${remainingUnratedForActive()} skipped or unrated role${remainingUnratedForActive() === 1 ? '' : 's'} remain in the ${poolRoles().length}-role calibration pool.`
                      : `Every role in the ${poolRoles().length}-role calibration pool has been rated by this person.`}
                  </p>
                  <div class={styles.completeActions}>
                    <Show when={remainingUnratedForActive() > 0}>
                      <button type="button" class="btn btn-active" onClick={handleDealSkippedRoles}>
                        <ArrowRight size={14} strokeWidth={2} />
                        <span>
                          Rate {remainingUnratedForActive()} skipped role
                          {remainingUnratedForActive() === 1 ? '' : 's'}
                        </span>
                      </button>
                    </Show>
                    <button type="button" class="btn" onClick={handleNewPerson}>
                      <UserPlus size={14} strokeWidth={1.9} />
                      <span>Hand off to next person</span>
                    </button>
                    <Show when={(session()?.roles.length ?? 0) > 0 && cursor() > 0}>
                      <button type="button" class="btn" onClick={stepBack}>
                        <ArrowLeft size={14} strokeWidth={1.9} />
                        <span>Review last card</span>
                      </button>
                    </Show>
                  </div>
                </section>

                {renderInsightsSection()}
              </div>
            }
          >
            {(role) => (
              <section
                ref={(el) => {
                  stageEl = el;
                }}
                tabindex={-1}
                class={`plate ${styles.stage}`}
                aria-label="Blind role rating stage"
              >
                <div class={styles.stageTop}>
                  <div class={styles.progressMeta}>
                    <span class={`mono ${styles.progressCount}`}>
                      Card {cardIndex()} of {totalInBurst()}
                    </span>
                    <span class={styles.blindPill}>
                      <Sparkles size={11} strokeWidth={2} />
                      <span>Blind rating</span>
                    </span>
                  </div>
                  <span class={`mono ${styles.poolMeta}`}>
                    <Show
                      when={raterName().trim()}
                      fallback={<span>Enter name to save ratings</span>}
                    >
                      <span>
                        {raterName().trim()}: {ratingsByActiveRater().size}/{poolRoles().length}{' '}
                        pool
                      </span>
                    </Show>
                  </span>
                </div>

                <div class={styles.progressTrack} aria-hidden="true">
                  <div class={styles.progressFill} style={{ width: `${progressPct()}%` }} />
                </div>

                <div class={styles.cardStage}>
                  <CardSvg
                    roleText={role().printName}
                    powers={role().powers}
                    clipId={`rate-${role().cardId}-${cursor()}`}
                    class={styles.cardSvg}
                    ariaLabel={`Role card: ${role().flatName}`}
                  />
                </div>

                <div class={styles.ratingRow} role="group" aria-label="Rate this role from 1 to 5">
                  <For each={RATING_SCALE_OPTIONS}>
                    {(opt) => {
                      const isSelected = () => currentExistingRating() === opt.value;
                      const isFlashed = () => flashedRating() === opt.value;
                      return (
                        <button
                          type="button"
                          class={cx(
                            styles.rateBtn,
                            styles[`rate${opt.value}` as keyof typeof styles],
                            isSelected() && styles.rateBtnSelected,
                            isFlashed() && styles.rateBtnFlash,
                          )}
                          aria-pressed={isSelected() ? 'true' : 'false'}
                          onClick={() => submitRating(opt.value)}
                        >
                          <kbd class={styles.keycap}>{opt.keycap}</kbd>
                          <span class={styles.rateLabel}>{opt.label}</span>
                        </button>
                      );
                    }}
                  </For>
                </div>

                <div class={styles.stageFoot}>
                  <button
                    type="button"
                    class="btn"
                    disabled={cursor() === 0}
                    onClick={stepBack}
                    title="Step back and revise (Backspace or Left Arrow)"
                  >
                    <ArrowLeft size={13} strokeWidth={1.8} />
                    <span>Back</span>
                    <kbd class={styles.miniKbd}>←</kbd>
                  </button>

                  <div class={styles.shortcutsHint}>
                    <span>
                      <kbd class={styles.miniKbd}>1</kbd>–<kbd class={styles.miniKbd}>5</kbd> rate
                      &amp; advance
                    </span>
                    <span>·</span>
                    <span>
                      <kbd class={styles.miniKbd}>Backspace</kbd> revise
                    </span>
                    <span>·</span>
                    <span>
                      <kbd class={styles.miniKbd}>0</kbd> / <kbd class={styles.miniKbd}>→</kbd> skip
                    </span>
                  </div>

                  <button
                    type="button"
                    class="btn"
                    onClick={stepSkip}
                    title="Skip without rating (0 or Right Arrow)"
                  >
                    <span>Skip</span>
                    <kbd class={styles.miniKbd}>→</kbd>
                    <ArrowRight size={13} strokeWidth={1.8} />
                  </button>
                </div>
              </section>
            )}
          </Show>
        </Show>
      </Show>
    </div>
  );
}
