<script lang="ts">
  import { page } from '$app/state';
  import BarChart3 from '@lucide/svelte/icons/bar-chart-3';
  import { untrack } from 'svelte';
  import * as v from 'valibot';
  import { recordHumanRoleRating } from '~/lib/client/api';
  import { readStorage, writeStorage } from '~/lib/client/persisted';
  import {
    humanRoleRaterQuerySpec,
    revalidateQueries,
    useQuery,
  } from '~/lib/client/queries.svelte';
  import { createRoleRatingWriteQueue } from '~/lib/client/roleRatingQueue';
  import {
    buildUpdatedSearchHref,
    parseRoleRateSearch,
    updateSearchParams,
  } from '~/lib/client/searchParams';
  import {
    normalizeRaterSlug,
    selectSessionDeckForRater,
    type CalibrationPoolRole,
    type HumanPpiCalibrationSummary,
    type HumanRoleRatingEntry,
    type HumanRoleRatingsStore,
  } from '~/lib/domain/humanRoleRater';
  import { EmptyState, LinkButton, PageHeader, PageShell, Plate } from '~/ui';
  import RoleRaterRosterBar from './roles/RoleRaterRosterBar.svelte';
  import RoleRaterStagePlate from './roles/RoleRaterStagePlate.svelte';
  import styles from './RoleRatePage.module.css';

  const STORAGE_KEY = 'lllab-role-rater-state-v1';

  const RaterStorageSchema = v.object({
    raterName: v.optional(v.string()),
  });

  interface LocalSessionState {
    readonly raterSlug: string;
    readonly roles: readonly CalibrationPoolRole[];
    readonly sessionNumber: number;
  }

  function isEditableElement(el: Element | null): boolean {
    if (!el) return false;
    const tag = el.tagName;
    if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return true;
    return el instanceof HTMLElement && el.isContentEditable;
  }

  const EMPTY_STORE: HumanRoleRatingsStore = { version: 1, updatedAt: '', ratings: [] };

  const raterQuery = useQuery(() => humanRoleRaterQuerySpec());

  let raterName = $state('');
  let draftRaterName = $state('');
  let optimisticMap = $state.raw<Record<string, HumanRoleRatingEntry>>({});
  let latestSummary = $state.raw<HumanPpiCalibrationSummary | null>(null);
  let pendingWrites = $state(0);
  let saveError = $state<string | null>(null);
  let nameAlert = $state(false);
  let session = $state.raw<LocalSessionState | null>(null);
  let cursor = $state(0);
  let flashedRating = $state<number | null>(null);
  let sessionRatedKeys = $state.raw<Record<string, number>>({});
  let sessionDurationsMs = $state.raw<number[]>([]);

  let cardShownAt = 0;
  let flashTimer: ReturnType<typeof setTimeout> | null = null;
  let nameInputEl: HTMLInputElement | undefined;
  let stageEl: HTMLElement | undefined;

  const writeQueue = createRoleRatingWriteQueue({
    persist: (input) => recordHumanRoleRating(input),
    onOptimistic: (compoundKey, entry) => {
      optimisticMap = { ...optimisticMap, [compoundKey]: entry };
      sessionRatedKeys = { ...sessionRatedKeys, [entry.roleKey]: entry.rating1To5 };
      saveError = null;
    },
    onCommitted: (compoundKey, entry, isLatest, committedSummary) => {
      if (isLatest) {
        optimisticMap = { ...optimisticMap, [compoundKey]: entry };
      }
      if (committedSummary) {
        latestSummary = committedSummary;
      }
      revalidateQueries(['lllab:role-rate']);
    },
    onRollback: (
      compoundKey,
      roleKey,
      restoredEntry,
      restoredSessionRating,
      message,
      isCurrentSession,
    ) => {
      saveError = message;
      const nextOpt = { ...optimisticMap };
      if (restoredEntry) {
        nextOpt[compoundKey] = restoredEntry;
      } else {
        delete nextOpt[compoundKey];
      }
      optimisticMap = nextOpt;
      if (isCurrentSession) {
        const nextSess = { ...sessionRatedKeys };
        if (restoredSessionRating !== undefined) {
          nextSess[roleKey] = restoredSessionRating;
        } else {
          delete nextSess[roleKey];
        }
        sessionRatedKeys = nextSess;
      }
    },
    onPendingDelta: (delta) => {
      pendingWrites = Math.max(0, pendingWrites + delta);
    },
  });

  const pool = $derived(raterQuery.data?.pool ?? null);
  const poolRoles = $derived(pool?.roles ?? []);

  const mergedStore = $derived.by<HumanRoleRatingsStore>(() => {
    const base = raterQuery.data?.store ?? EMPTY_STORE;
    const overrideEntries = Object.values(optimisticMap);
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

  const summary = $derived.by(() => {
    const srv = raterQuery.data?.summary;
    if (!srv) return latestSummary;
    if (latestSummary && latestSummary.totalRatingsCount >= srv.totalRatingsCount) {
      return latestSummary;
    }
    return srv;
  });

  const activeSlug = $derived(normalizeRaterSlug(raterName));

  const ratingsByActiveRater = $derived.by(() => {
    const map = new Map<string, HumanRoleRatingEntry>();
    if (!activeSlug) return map;
    for (const r of mergedStore.ratings) {
      if (r.raterSlug === activeSlug) {
        map.set(r.roleKey, r);
      }
    }
    return map;
  });

  const remainingUnratedForActive = $derived(
    poolRoles.filter((r) => !ratingsByActiveRater.has(r.roleKey)).length,
  );

  function dealAllRemainingForRater(name: string, sessionNumber = 1): void {
    const rolesList = untrack(() => poolRoles);
    const storeNow = untrack(() => mergedStore);
    const slug = normalizeRaterSlug(name) || 'guest';
    const dealt = selectSessionDeckForRater({
      pool: rolesList,
      store: storeNow,
      raterName: name || 'guest',
      batchSize: rolesList.length,
    });
    session = {
      raterSlug: slug,
      roles: dealt.sessionRoles,
      sessionNumber,
    };
    cursor = 0;
    writeQueue.resetSession();
    sessionRatedKeys = {};
    sessionDurationsMs = [];
    cardShownAt = typeof performance !== 'undefined' ? performance.now() : Date.now();
  }

  let lastPushedSearch: string | null = null;

  function syncRaterUrl(name: string): void {
    if (typeof window === 'undefined') return;
    const clean = name.trim();
    const cur = parseRoleRateSearch(page.url.search).rater;
    const next = clean || undefined;
    if (cur !== next) {
      const urlPatch = { rater: next };
      const nextHref = buildUpdatedSearchHref(page.url, urlPatch);
      const qIdx = nextHref.indexOf('?');
      lastPushedSearch = qIdx >= 0 ? (nextHref.slice(qIdx).split('#')[0] ?? '') : '';
      void updateSearchParams(page.url, urlPatch);
    }
  }

  function commitRaterName(rawName: string): string {
    const clean = rawName.trim();
    draftRaterName = clean;
    if (clean !== raterName) {
      raterName = clean;
      writeStorage(STORAGE_KEY, { raterName: clean });
      syncRaterUrl(clean);
    }
    if (clean) nameAlert = false;
    return clean;
  }

  function requireNameOrPrompt(): string | null {
    const clean = commitRaterName(draftRaterName);
    if (!clean || !normalizeRaterSlug(clean)) {
      nameAlert = true;
      nameInputEl?.focus();
      nameInputEl?.select();
      return null;
    }
    nameAlert = false;
    return clean;
  }

  function submitRating(rating1To5: number): void {
    const cleanName = requireNameOrPrompt();
    if (!cleanName) return;
    const role = currentRole;
    if (!role) return;
    nameInputEl?.blur();

    const nowMs = typeof performance !== 'undefined' ? performance.now() : Date.now();
    const responseMs = Math.max(0, Math.round(nowMs - cardShownAt));
    const nowIso = new Date().toISOString();
    const slug = normalizeRaterSlug(cleanName);

    if (session && session.raterSlug !== slug) {
      const dealt = selectSessionDeckForRater({
        pool: poolRoles,
        store: mergedStore,
        raterName: cleanName,
        batchSize: Math.max(1, poolRoles.length),
      });
      const remaining = dealt.sessionRoles.filter((r) => r.roleKey !== role.roleKey);
      session = {
        raterSlug: slug,
        sessionNumber: 1,
        roles: [role, ...remaining],
      };
      cursor = 0;
      writeQueue.resetSession();
      sessionRatedKeys = {};
      sessionDurationsMs = [];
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

    const shouldPersist = !(typeof navigator !== 'undefined' && navigator.webdriver);
    void writeQueue.enqueue(entry, shouldPersist);
    sessionDurationsMs = [...sessionDurationsMs, responseMs];

    if (flashTimer) clearTimeout(flashTimer);
    flashedRating = rating1To5;
    flashTimer = setTimeout(() => {
      flashedRating = null;
    }, 150);

    cursor = Math.min(session?.roles.length ?? 0, cursor + 1);
  }

  function stepBack(): void {
    if (cursor <= 0) return;
    cursor = Math.max(0, cursor - 1);
  }

  function stepSkip(): void {
    if (!session || cursor >= session.roles.length) return;
    cursor = Math.min(session.roles.length, cursor + 1);
  }

  function handleGlobalKeyDown(e: KeyboardEvent): void {
    if (e.metaKey || e.ctrlKey || e.altKey) return;
    if (isEditableElement(document.activeElement)) return;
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

  let lastSyncedSearch: string | null = null;
  $effect(() => {
    if (typeof window === 'undefined') return;
    const rawSearch = page.url.search;
    if (rawSearch === lastSyncedSearch) return;
    const isFirstHydration = lastSyncedSearch === null;
    lastSyncedSearch = rawSearch;
    if (!isFirstHydration && lastPushedSearch !== null && rawSearch === lastPushedSearch) {
      lastPushedSearch = null;
      return;
    }
    lastPushedSearch = null;
    untrack(() => {
      const fromUrl = parseRoleRateSearch(rawSearch).rater?.trim() ?? '';
      if (fromUrl) {
        raterName = fromUrl;
        draftRaterName = fromUrl;
      } else if (isFirstHydration) {
        const saved = readStorage(STORAGE_KEY, v.nullable(RaterStorageSchema), null);
        if (saved?.raterName) {
          const restored = saved.raterName.trim();
          raterName = restored;
          draftRaterName = restored;
        }
      } else {
        raterName = '';
        draftRaterName = '';
      }
    });
  });

  $effect(() => {
    if (typeof window === 'undefined') return undefined;
    window.addEventListener('keydown', handleGlobalKeyDown);
    return () => {
      window.removeEventListener('keydown', handleGlobalKeyDown);
      if (flashTimer) clearTimeout(flashTimer);
    };
  });

  // Deal all remaining unrated roles whenever the pool loads or the active rater changes.
  $effect(() => {
    const poolLen = poolRoles.length;
    const slug = activeSlug || 'guest';
    if (poolLen === 0) return;
    const cur = untrack(() => session);
    if (cur && cur.raterSlug === slug) return;
    untrack(() => dealAllRemainingForRater(raterName, 1));
  });

  // Reset response timer when displayed card changes.
  let lastTimedCursor = -1;
  $effect(() => {
    const idx = cursor;
    const len = session?.roles.length ?? 0;
    if (len >= 0 && idx !== lastTimedCursor) {
      lastTimedCursor = idx;
      cardShownAt = typeof performance !== 'undefined' ? performance.now() : Date.now();
    }
  });

  const currentRole = $derived<CalibrationPoolRole | null>(
    session && cursor >= 0 && cursor < session.roles.length
      ? (session.roles[cursor] ?? null)
      : null,
  );
  const isSessionComplete = $derived(
    session !== null && (session.roles.length === 0 || cursor >= session.roles.length),
  );
  const currentExistingRating = $derived<number | null>(
    currentRole ? (ratingsByActiveRater.get(currentRole.roleKey)?.rating1To5 ?? null) : null,
  );
  const totalInBurst = $derived(session?.roles.length ?? poolRoles.length);
  const cardIndex = $derived(cursor + 1);
  const progressPct = $derived(totalInBurst > 0 ? Math.min(100, (cursor / totalInBurst) * 100) : 0);

  const sessionStats = $derived.by(() => {
    const ratedVals = Object.values(sessionRatedKeys);
    const count = ratedVals.length;
    const avg = count > 0 ? ratedVals.reduce((a, b) => a + b, 0) / count : 0;
    const durs = [...sessionDurationsMs].toSorted((a, b) => a - b);
    const medianMs = durs.length > 0 ? (durs[Math.floor(durs.length / 2)] ?? null) : null;
    return { count, avg, medianMs };
  });

  function handleSelectExistingRater(name: string): void {
    nameAlert = false;
    draftRaterName = name;
    raterName = name;
    writeStorage(STORAGE_KEY, { raterName: name });
    syncRaterUrl(name);
    dealAllRemainingForRater(name, 1);
    stageEl?.focus();
  }

  function handleNewPerson(): void {
    nameAlert = false;
    draftRaterName = '';
    raterName = '';
    writeStorage(STORAGE_KEY, { raterName: '' });
    syncRaterUrl('');
    dealAllRemainingForRater('', 1);
    queueMicrotask(() => {
      nameInputEl?.focus();
    });
  }

  function handleDealSkippedRoles(): void {
    const cleanName = requireNameOrPrompt();
    if (!cleanName) return;
    dealAllRemainingForRater(cleanName, (session?.sessionNumber ?? 1) + 1);
    stageEl?.focus();
  }

  function handleNameKeyDown(e: KeyboardEvent): void {
    if (e.key === 'Enter') {
      e.preventDefault();
      const clean = commitRaterName(draftRaterName);
      if (clean) {
        nameInputEl?.blur();
        stageEl?.focus();
      }
    }
  }
</script>

<PageShell>
  <PageHeader title="Role Rater">
    {#snippet actions()}
      {#if pendingWrites > 0}
        <span class={['mono', styles.saveBadge]}>Saving…</span>
      {/if}
      <LinkButton href="/roles/insights">
        <BarChart3 size={13} strokeWidth={1.8} aria-hidden="true" />
        <span>Rater Insights ({summary?.distinctRatersCount ?? 0})</span>
      </LinkButton>
    {/snippet}
  </PageHeader>

  <RoleRaterRosterBar
    {draftRaterName}
    {nameAlert}
    raters={summary?.raters ?? []}
    {activeSlug}
    nameInputRef={(el) => {
      nameInputEl = el;
    }}
    onDraftNameInput={(val) => {
      draftRaterName = val;
      if (val.trim()) nameAlert = false;
    }}
    onNameBlur={() => {
      commitRaterName(draftRaterName);
    }}
    onNameKeyDown={handleNameKeyDown}
    onSelectExistingRater={handleSelectExistingRater}
    onNewPerson={handleNewPerson}
  />

  {#if saveError}
    <Plate variant="danger" class={styles.errorBanner} role="alert">
      <span>Could not save rating: {saveError}</span>
    </Plate>
  {/if}

  {#if raterQuery.error && !raterQuery.data}
    <EmptyState
      variant="danger"
      role="alert"
      title="Could not load calibration pool"
      description={
        raterQuery.error instanceof Error ? raterQuery.error.message : String(raterQuery.error)
      }
    />
  {:else if raterQuery.loading && !raterQuery.data}
    <EmptyState title="Loading calibration pool…" description="Fetching blind rating deck." />
  {:else if !pool}
    <EmptyState title="Calibration pool not found">
      {#snippet description()}
        Expected <code>audience/human-role-calibration-pool.json</code> in{' '}
        <code>lllab-data/</code>.
      {/snippet}
    </EmptyState>
  {:else}
    <RoleRaterStagePlate
      {isSessionComplete}
      {currentRole}
      canonicalTileLoops={raterQuery.data?.canonicalTileLoops ?? null}
      {raterName}
      ratedCountForActive={ratingsByActiveRater.size}
      poolTotalCount={poolRoles.length}
      {remainingUnratedForActive}
      sessionRolesLength={session?.roles.length ?? 0}
      {cursor}
      {cardIndex}
      {totalInBurst}
      {progressPct}
      {currentExistingRating}
      {flashedRating}
      {sessionStats}
      stageRef={(el) => {
        stageEl = el;
      }}
      onSubmitRating={submitRating}
      onStepBack={stepBack}
      onStepSkip={stepSkip}
      onDealSkippedRoles={handleDealSkippedRoles}
      onNewPerson={handleNewPerson}
    />
  {/if}
</PageShell>
