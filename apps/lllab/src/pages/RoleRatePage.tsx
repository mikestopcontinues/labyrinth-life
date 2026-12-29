import { revalidate, useSearchParams } from '@solidjs/router';
import { BarChart3 } from '@lucide/solid';
import {
  createDeferred,
  createEffect,
  createMemo,
  createSignal,
  onSettled,
  Show,
  untrack,
} from 'solid-js';
import * as v from 'valibot';
import { recordHumanRoleRating } from '~/lib/client/api';
import { readStorage, writeStorage } from '~/lib/client/persisted';
import { getHumanRoleRaterQuery } from '~/lib/client/queries';
import { createRoleRatingWriteQueue } from '~/lib/client/roleRatingQueue';
import {
  normalizeRaterSlug,
  selectSessionDeckForRater,
  type CalibrationPoolRole,
  type HumanPpiCalibrationSummary,
  type HumanRoleRatingEntry,
  type HumanRoleRatingsStore,
} from '~/lib/domain/humanRoleRater';
import { paths } from '~/router';
import { EmptyState, LinkButton, PageHeader, PageShell, Plate } from '~/ui';
import { RoleRaterRosterBar } from './roles/RoleRaterRosterBar';
import { RoleRaterStagePlate } from './roles/RoleRaterStagePlate';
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

export default function RoleRatePage() {
  const data = createDeferred(() => getHumanRoleRaterQuery());
  const [searchParams, setSearchParams] = useSearchParams(paths.roles.rater);

  const initialRaterName = untrack(() => searchParams.rater?.trim() ?? '');
  const [raterName, setRaterName] = createSignal(initialRaterName);
  const [draftRaterName, setDraftRaterName] = createSignal(initialRaterName);
  const [hydrated, setHydrated] = createSignal(false);

  // Optimistic overlay keyed by `${raterSlug}::${roleKey}` so rapid keyboard ratings
  // never drop or jitter while background RPCs / liveSync refreshes settle.
  const [optimisticMap, setOptimisticMap] = createSignal<Record<string, HumanRoleRatingEntry>>({});
  const [latestSummary, setLatestSummary] = createSignal<HumanPpiCalibrationSummary | null>(null);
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

  const writeQueue = createRoleRatingWriteQueue({
    persist: (input) => recordHumanRoleRating(input),
    onOptimistic: (compoundKey, entry) => {
      setOptimisticMap((prev) => ({ ...prev, [compoundKey]: entry }));
      setSessionRatedKeys((prev) => ({ ...prev, [entry.roleKey]: entry.rating1To5 }));
      setSaveError(null);
    },
    onCommitted: (compoundKey, entry, isLatest, committedSummary) => {
      if (isLatest) {
        setOptimisticMap((prev) => ({ ...prev, [compoundKey]: entry }));
      }
      if (committedSummary) {
        setLatestSummary(committedSummary);
      }
      revalidate(getHumanRoleRaterQuery.key);
    },
    onRollback: (
      compoundKey,
      roleKey,
      restoredEntry,
      restoredSessionRating,
      message,
      isCurrentSession,
    ) => {
      setSaveError(message);
      setOptimisticMap((prev) => {
        const next = { ...prev };
        if (restoredEntry) {
          next[compoundKey] = restoredEntry;
        } else {
          delete next[compoundKey];
        }
        return next;
      });
      if (isCurrentSession) {
        setSessionRatedKeys((prev) => {
          const next = { ...prev };
          if (restoredSessionRating !== undefined) {
            next[roleKey] = restoredSessionRating;
          } else {
            delete next[roleKey];
          }
          return next;
        });
      }
    },
    onPendingDelta: (delta) => {
      setPendingWrites((n) => Math.max(0, n + delta));
    },
  });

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

  const summary = createMemo(() => {
    const srv = data().summary;
    const latest = latestSummary();
    if (latest && latest.totalRatingsCount >= srv.totalRatingsCount) {
      return latest;
    }
    return srv;
  });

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
    writeQueue.resetSession();
    setSessionRatedKeys({});
    setSessionDurationsMs([]);
    cardShownAt = typeof performance !== 'undefined' ? performance.now() : Date.now();
  }

  function handleGlobalKeyDown(e: KeyboardEvent) {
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

  onSettled(() => {
    const saved = readStorage(STORAGE_KEY, v.nullable(RaterStorageSchema), null);
    if (!searchParams.rater && saved?.raterName) {
      const restored = saved.raterName.trim();
      setRaterName(restored);
      setDraftRaterName(restored);
    }
    setHydrated(true);

    window.addEventListener('keydown', handleGlobalKeyDown);
    return () => {
      window.removeEventListener('keydown', handleGlobalKeyDown);
      if (flashTimer) clearTimeout(flashTimer);
    };
  });

  // Sync rater name to localStorage + URL search params
  createEffect(
    () => ({ h: hydrated(), name: raterName().trim() }),
    ({ h, name }) => {
      if (!h) return;
      writeStorage(STORAGE_KEY, { raterName: name });
      const nextRater = name || undefined;
      const cur = untrack(() => searchParams.rater);
      if (cur !== nextRater) {
        setSearchParams({ rater: nextRater }, { replace: true, scroll: false });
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

  function commitRaterName(rawName: string): string {
    const clean = rawName.trim();
    setDraftRaterName(clean);
    if (clean !== untrack(raterName)) {
      setRaterName(clean);
    }
    if (clean) {
      setNameAlert(false);
    }
    return clean;
  }

  function requireNameOrPrompt(): string | null {
    const clean = commitRaterName(draftRaterName());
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

    // Optimistic state update + serialized per-(raterSlug, roleKey) write queue with rollback
    const shouldPersist = !(typeof navigator !== 'undefined' && navigator.webdriver);
    void writeQueue.enqueue(entry, shouldPersist);
    setSessionDurationsMs((prev) => [...prev, responseMs]);

    if (flashTimer) clearTimeout(flashTimer);
    setFlashedRating(rating1To5);
    flashTimer = setTimeout(() => setFlashedRating(null), 150);

    setCursor((c) => Math.min(session()?.roles.length ?? 0, c + 1));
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
    setDraftRaterName(name);
    setRaterName(name);
    dealAllRemainingForRater(name, 1);
    stageEl?.focus();
  }

  function handleNewPerson() {
    setNameAlert(false);
    setDraftRaterName('');
    setRaterName('');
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
      const clean = commitRaterName(draftRaterName());
      if (clean) {
        nameInputEl?.blur();
        stageEl?.focus();
      }
    }
  }

  return (
    <PageShell>
      <PageHeader
        title="Role Rater"
        actions={
          <>
            <Show when={pendingWrites() > 0}>
              <span class={`mono ${styles.saveBadge}`}>Saving…</span>
            </Show>
            <LinkButton href={paths.roles.insights()}>
              <BarChart3 size={13} strokeWidth={1.8} />
              <span>Rater Insights ({summary().distinctRatersCount})</span>
            </LinkButton>
          </>
        }
      />

      <RoleRaterRosterBar
        draftRaterName={draftRaterName()}
        nameAlert={nameAlert()}
        raters={summary().raters}
        activeSlug={activeSlug()}
        nameInputRef={(el) => {
          nameInputEl = el;
        }}
        onDraftNameInput={(val) => {
          setDraftRaterName(val);
          if (val.trim()) setNameAlert(false);
        }}
        onNameBlur={() => {
          commitRaterName(draftRaterName());
        }}
        onNameKeyDown={handleNameKeyDown}
        onSelectExistingRater={handleSelectExistingRater}
        onNewPerson={handleNewPerson}
      />

      <Show when={saveError()}>
        {(err) => (
          <Plate variant="danger" class={styles.errorBanner} role="alert">
            <span>Could not save rating: {err()}</span>
          </Plate>
        )}
      </Show>

      <Show
        when={pool()}
        fallback={
          <EmptyState
            title="Calibration pool not found"
            description={
              <>
                Expected <code>audience/human-role-calibration-pool.json</code> in{' '}
                <code>lllab-data/</code>.
              </>
            }
          />
        }
      >
        <RoleRaterStagePlate
          isSessionComplete={isSessionComplete()}
          currentRole={currentRole()}
          canonicalTileLoops={data().canonicalTileLoops}
          raterName={raterName()}
          ratedCountForActive={ratingsByActiveRater().size}
          poolTotalCount={poolRoles().length}
          remainingUnratedForActive={remainingUnratedForActive()}
          sessionRolesLength={session()?.roles.length ?? 0}
          cursor={cursor()}
          cardIndex={cardIndex()}
          totalInBurst={totalInBurst()}
          progressPct={progressPct()}
          currentExistingRating={currentExistingRating()}
          flashedRating={flashedRating()}
          sessionStats={sessionStats()}
          stageRef={(el) => {
            stageEl = el;
          }}
          onSubmitRating={submitRating}
          onStepBack={stepBack}
          onStepSkip={stepSkip}
          onDealSkippedRoles={handleDealSkippedRoles}
          onNewPerson={handleNewPerson}
        />
      </Show>
    </PageShell>
  );
}
