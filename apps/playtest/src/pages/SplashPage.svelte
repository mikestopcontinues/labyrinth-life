<script lang="ts">
  import { goto } from '$app/navigation';
  import { CANONICAL_RULESET_SPEC, THEME_CATALOG, type RulesetSpec } from '@lablife/contract';
  import {
    getCoordsWithinRadius,
    getDefaultTargetPoints,
    getPlaymatRimFeatures,
    hexToPixel,
    INFINITE_PLAYMAT_RADIUS,
    RULESET_PRESETS,
    type EdgeIdx,
    type HexCoord,
    type SoloPresetId,
  } from '@lablife/engine';
  import {
    CARD_OUTER_R,
    CardSvgGroup,
    OUTER_HEX_PATH,
    STANDARD_CARD_LAYOUT,
  } from '@lablife/ui/svelte';
  import ArrowRight from '@lucide/svelte/icons/arrow-right';
  import BookOpen from '@lucide/svelte/icons/book-open';
  import Play from '@lucide/svelte/icons/play';
  import RotateCcw from '@lucide/svelte/icons/rotate-ccw';
  import SlidersHorizontal from '@lucide/svelte/icons/sliders-horizontal';
  import { untrack } from 'svelte';
  import type HowToPlayModalType from '../components/HowToPlayModal.svelte';
  import SoloModePicker from '../components/SoloModePicker.svelte';
  import ui from '../components/ui.module.css';
  import { buildSoloSearchParams } from '../controllers/soloPowerHelpers';
  import {
    readResumeSummary,
    readSplashPrefs,
    writeSplashPrefs,
    type ResumeGameSummary,
  } from '../prefs';
  import { paths } from '../router';
  import { getCardFacePowerOverrides } from '../rulesetCardCopy';
  import {
    buildPlayersForOpponentMode,
    OPPONENT_MODE_META,
    OPPONENT_MODES,
    serializePlaySearch,
    type OpponentMode,
  } from '../search';
  import styles from './SplashPage.module.css';

  type ShowcaseTile = {
    readonly coord: HexCoord;
    readonly role: string;
    readonly powers: readonly [string, string];
    readonly rotation: EdgeIdx;
  };

  const SHOWCASE_TILES: readonly ShowcaseTile[] = [
    {
      coord: { q: 0, r: 0 },
      role: 'the labyrinth\narchitect',
      powers: ['logic', 'creativity'],
      rotation: 0,
    },
    {
      coord: { q: 1, r: 0 },
      role: 'velvet-gloved\ndiplomat',
      powers: ['charm', 'deviance'],
      rotation: 2,
    },
    {
      coord: { q: -1, r: 0 },
      role: 'midnight\ncartographer',
      powers: ['stealth', 'curiosity'],
      rotation: 4,
    },
    {
      coord: { q: 0, r: 1 },
      role: 'reckless\nfortune hunter',
      powers: ['greed', 'luck'],
      rotation: 1,
    },
    {
      coord: { q: 0, r: -1 },
      role: 'iron-willed\nherald',
      powers: ['brawn', 'command'],
      rotation: 5,
    },
    {
      coord: { q: 1, r: -1 },
      role: 'wandering\nphilosopher',
      powers: ['philosophy', 'faith'],
      rotation: 3,
    },
    {
      coord: { q: -1, r: 1 },
      role: 'spark-tongued\njester',
      powers: ['gusto', 'wit'],
      rotation: 2,
    },
    { coord: { q: 2, r: -1 }, role: 'guild\ntinkerer', powers: ['know-how', 'lust'], rotation: 1 },
    { coord: { q: -2, r: 1 }, role: 'quiet\narchivist', powers: ['faith', 'logic'], rotation: 0 },
    {
      coord: { q: 1, r: 1 },
      role: 'gilded\ncontrarian',
      powers: ['deviance', 'greed'],
      rotation: 4,
    },
    {
      coord: { q: -1, r: -1 },
      role: 'storm-chasing\ncourier',
      powers: ['gusto', 'stealth'],
      rotation: 5,
    },
    { coord: { q: 2, r: 0 }, role: 'silver-tongued\nenvoy', powers: ['charm', 'wit'], rotation: 3 },
    {
      coord: { q: -2, r: 0 },
      role: 'stone-mason\nwarden',
      powers: ['brawn', 'know-how'],
      rotation: 2,
    },
  ];

  const GHOST_COORDS: readonly HexCoord[] = [
    { q: 1, r: -2 },
    { q: 2, r: -2 },
    { q: -2, r: 2 },
    { q: 0, r: 2 },
  ];

  const PLAYMAT_BOLD_COLORS: readonly string[] = THEME_CATALOG.powers
    .filter((p) => p.tone === 'bold')
    .map((p) => p.hex);

  const edgeMidpoint = (coord: HexCoord, edge: EdgeIdx): readonly [number, number] => {
    const [cx, cy] = hexToPixel(coord, CARD_OUTER_R);
    const angleRad = ((-90 + edge * 60) * Math.PI) / 180;
    const apothem = (CARD_OUTER_R * Math.sqrt(3)) / 2;
    return [cx + Math.cos(angleRad) * apothem, cy + Math.sin(angleRad) * apothem];
  };

  const edgeOutNormal = (edge: EdgeIdx): readonly [number, number] => {
    const angleRad = ((-90 + edge * 60) * Math.PI) / 180;
    return [Math.cos(angleRad), Math.sin(angleRad)];
  };

  const rollFreshSeed = (): string =>
    `game-${String(Math.floor(100_000 + Math.random() * 900_000))}`;

  let playMode = $state<'mp' | 'solo'>('mp');
  let soloPreset = $state<SoloPresetId>('shadow-hunt-clean');
  let players = $state(3);
  let opponentMode = $state<OpponentMode>('standard');
  let playmat = $state(false);
  let resumeSummary = $state.raw<ResumeGameSummary | null>(null);
  let showHowToPlay = $state(false);
  let howToPlayPromise = $state.raw<Promise<{ default: typeof HowToPlayModalType }> | null>(null);

  $effect(() => {
    untrack(() => {
      const prefs = readSplashPrefs();
      players = prefs.players;
      opponentMode = prefs.opponentMode;
      playmat = prefs.playmat;
      resumeSummary = readResumeSummary();
    });
  });

  const activeRuleset = $derived<RulesetSpec>(
    playmat ? { ...CANONICAL_RULESET_SPEC, board: 'pm18' } : CANONICAL_RULESET_SPEC,
  );
  const activeTargetLadder = $derived(
    (playmat ? RULESET_PRESETS[1] : RULESET_PRESETS[0])!.targetPointsByPlayerCount,
  );
  const cardOverrides = $derived(getCardFacePowerOverrides(activeRuleset));
  const playmatCells = $derived(
    playmat
      ? getCoordsWithinRadius(INFINITE_PLAYMAT_RADIUS).map((c) => {
          const [px, py] = hexToPixel(c, CARD_OUTER_R);
          return { key: `${String(c.q)},${String(c.r)}`, px, py };
        })
      : [],
  );
  const playmatRimLoops = $derived.by(() => {
    if (!playmat) return [];
    const rim = getPlaymatRimFeatures(INFINITE_PLAYMAT_RADIUS, 'full18-loops');
    return rim.loops.map((l) => {
      const [ax, ay] = edgeMidpoint(l.coordA, l.edgeA);
      const [bx, by] = edgeMidpoint(l.coordB, l.edgeB);
      const [nax, nay] = edgeOutNormal(l.edgeA);
      const [nbx, nby] = edgeOutNormal(l.edgeB);
      const tuck = 8;
      const sx = ax - nax * tuck;
      const sy = ay - nay * tuck;
      const ex = bx - nbx * tuck;
      const ey = by - nby * tuck;
      const r = CARD_OUTER_R / 2;
      const cross = nax * (by - ay) - nay * (bx - ax);
      const sweep = cross > 0 ? 1 : 0;
      const d = `M ${sx.toFixed(1)} ${sy.toFixed(1)} L ${ax.toFixed(1)} ${ay.toFixed(1)} A ${r.toFixed(1)} ${r.toFixed(1)} 0 0 ${String(sweep)} ${bx.toFixed(1)} ${by.toFixed(1)} L ${ex.toFixed(1)} ${ey.toFixed(1)}`;
      return { id: l.id, d, stroke: PLAYMAT_BOLD_COLORS[l.colorIndex] };
    });
  });

  const showcaseItems = SHOWCASE_TILES.map((tile, idx) => {
    const [px, py] = hexToPixel(tile.coord, CARD_OUTER_R);
    return { idx, tile, px, py };
  });

  const ghostItems = GHOST_COORDS.map((c) => {
    const [px, py] = hexToPixel(c, CARD_OUTER_R);
    return { key: `${String(c.q)},${String(c.r)}`, px, py };
  });

  function savePrefs(next: {
    players?: number;
    opponentMode?: OpponentMode;
    playmat?: boolean;
  }): void {
    const merged = {
      players: next.players ?? players,
      opponentMode: next.opponentMode ?? opponentMode,
      playmat: next.playmat ?? playmat,
    };
    players = merged.players;
    opponentMode = merged.opponentMode;
    playmat = merged.playmat;
    writeSplashPrefs(merged);
  }

  function openHowToPlay(): void {
    showHowToPlay = true;
    howToPlayPromise = import('../components/HowToPlayModal.svelte');
  }

  function closeHowToPlay(): void {
    showHowToPlay = false;
    howToPlayPromise = null;
  }

  const settingsHref = $derived.by(() => {
    if (playMode === 'solo') {
      return paths.settings(buildSoloSearchParams(soloPreset));
    }
    const seats = buildPlayersForOpponentMode(players, opponentMode);
    return paths.settings(
      serializePlaySearch({
        ruleset: activeRuleset,
        basePresetId: RULESET_PRESETS[0]!.id,
        players: seats,
        targetPoints: getDefaultTargetPoints(players, activeTargetLadder),
      }),
    );
  });

  function handlePlay(): void {
    if (playMode === 'solo') {
      void goto(paths.play(buildSoloSearchParams(soloPreset, rollFreshSeed())));
      return;
    }
    const seats = buildPlayersForOpponentMode(players, opponentMode);
    const targetPoints = getDefaultTargetPoints(players, activeTargetLadder);
    void goto(
      paths.play(
        serializePlaySearch({
          seed: rollFreshSeed(),
          ruleset: activeRuleset,
          basePresetId: RULESET_PRESETS[0]!.id,
          players: seats,
          targetPoints,
        }),
      ),
    );
  }
</script>

<div class={styles.splashShell}>
  <svg
    class={styles.backdropSvg}
    viewBox={playmat ? '-820 -560 1640 1120' : '-620 -420 1240 840'}
    preserveAspectRatio="xMidYMid slice"
    aria-hidden="true"
  >
    <defs>
      <clipPath id="ll-splash-in">
        <path d={STANDARD_CARD_LAYOUT.innerMaskPath} />
      </clipPath>
      <clipPath id="ll-splash-trim">
        <path d={STANDARD_CARD_LAYOUT.trimOuterPath} />
      </clipPath>
    </defs>
    <g transform={playmat ? 'translate(220, 0)' : 'translate(120, -10)'}>
      {#if playmat}
        <g>
          {#each playmatCells as cell (cell.key)}
            <g transform={`translate(${cell.px.toFixed(1)} ${cell.py.toFixed(1)})`}>
              <path d={OUTER_HEX_PATH} class={styles.ghostHex} />
            </g>
          {/each}
        </g>
        <g>
          {#each playmatRimLoops as l (l.id)}
            <path
              d={l.d}
              fill="none"
              stroke={l.stroke}
              stroke-width="15"
              stroke-linecap="round"
              opacity="0.88"
            />
          {/each}
        </g>
      {/if}

      <g>
        {#each showcaseItems as item (item.idx)}
          <g transform={`translate(${item.px.toFixed(1)} ${item.py.toFixed(1)})`}>
            <path d={OUTER_HEX_PATH} transform="translate(0 5)" class={styles.backdropCardShadow} />
            <CardSvgGroup
              roleText={item.tile.role}
              powers={item.tile.powers}
              rotation={item.tile.rotation}
              clipId={`splash-tile-${String(item.idx)}`}
              sharedClipPrefix="ll-splash"
              titleOverrides={cardOverrides.titleOverrides}
              blurbOverrides={cardOverrides.blurbOverrides}
            />
          </g>
        {/each}
        {#each ghostItems as g (g.key)}
          <g transform={`translate(${g.px.toFixed(1)} ${g.py.toFixed(1)})`}>
            <path d={OUTER_HEX_PATH} class={styles.ghostHex} />
          </g>
        {/each}
      </g>
    </g>
  </svg>

  <div class={styles.vignette} aria-hidden="true"></div>

  <nav class={styles.topNav} aria-label="Secondary navigation">
    <button type="button" class={styles.quietBtn} onclick={openHowToPlay}>
      <BookOpen size={15} />
      <span>How to Play</span>
    </button>
  </nav>

  <main class={styles.centerStage}>
    <div class={styles.startCard}>
      <header class={styles.wordmarkBlock}>
        <h1 class={styles.wordmark}>Labyrinth Life</h1>
        <p class={styles.tagline}>
          Build the shifting hex maze, chain sixteen powers, and race to your Goal.
        </p>
      </header>

      <div class={styles.controlStack}>
        <div class={styles.segmented2} role="group" aria-label="Game format">
          <button
            type="button"
            class={[styles.segBtn, { [styles.isSelected ?? '']: playMode === 'mp' }]}
            aria-pressed={playMode === 'mp' ? 'true' : 'false'}
            onclick={() => {
              playMode = 'mp';
            }}
          >
            Multiplayer (2–6P)
          </button>
          <button
            type="button"
            class={[styles.segBtn, { [styles.isSelected ?? '']: playMode === 'solo' }]}
            aria-pressed={playMode === 'solo' ? 'true' : 'false'}
            onclick={() => {
              playMode = 'solo';
            }}
          >
            1P Solo
          </button>
        </div>

        {#if playMode === 'mp'}
          <div class={styles.controlGroup}>
            <div class={styles.labelRow}>
              <span>Players</span>
              <span class={styles.valueHint}>
                Target {getDefaultTargetPoints(players, activeTargetLadder)} pts
              </span>
            </div>
            <div class={styles.segmented5} role="group" aria-label="Player count">
              {#each [2, 3, 4, 5, 6] as n (n)}
                <button
                  type="button"
                  class={[styles.segBtn, { [styles.isSelected ?? '']: players === n }]}
                  aria-pressed={players === n ? 'true' : 'false'}
                  onclick={() => savePrefs({ players: n })}
                >
                  {n}
                </button>
              {/each}
            </div>
          </div>

          <div class={styles.controlGroup}>
            <div class={styles.labelRow}>
              <span>Opponents</span>
              <span class={styles.valueHint}>{OPPONENT_MODE_META[opponentMode].label}</span>
            </div>
            <div class={styles.opponentGrid} role="group" aria-label="Opponent difficulty">
              {#each OPPONENT_MODES as mode (mode)}
                <button
                  type="button"
                  class={[styles.segBtn, { [styles.isSelected ?? '']: opponentMode === mode }]}
                  aria-pressed={opponentMode === mode ? 'true' : 'false'}
                  onclick={() => savePrefs({ opponentMode: mode })}
                >
                  {OPPONENT_MODE_META[mode].label}
                </button>
              {/each}
            </div>
            <p class={styles.helperText}>{OPPONENT_MODE_META[opponentMode].hint}</p>
          </div>

          <div class={styles.controlGroup}>
            <div class={styles.labelRow}>
              <span>Table</span>
              <span class={styles.valueHint}>
                {playmat ? '37-hex bounded mat' : 'Unbounded maze'}
              </span>
            </div>
            <div class={styles.segmented2} role="group" aria-label="Table mode">
              <button
                type="button"
                class={[styles.segBtn, { [styles.isSelected ?? '']: !playmat }]}
                aria-pressed={!playmat ? 'true' : 'false'}
                onclick={() => savePrefs({ playmat: false })}
              >
                Open Table
              </button>
              <button
                type="button"
                class={[styles.segBtn, { [styles.isSelected ?? '']: playmat }]}
                aria-pressed={playmat ? 'true' : 'false'}
                onclick={() => savePrefs({ playmat: true })}
              >
                37-Hex Play Mat
              </button>
            </div>
          </div>
        {:else}
          <div class={styles.controlGroup}>
            <div class={styles.labelRow}>
              <span>Solo Mode</span>
              <span class={styles.valueHint}>Top 4 solo modes</span>
            </div>
            <SoloModePicker
              value={soloPreset}
              onChange={(next) => {
                soloPreset = next;
              }}
              compact={true}
            />
          </div>
        {/if}
      </div>

      <div class={styles.ctaStack}>
        <button type="button" class={styles.playBtn} onclick={handlePlay}>
          <Play size={18} />
          <span>{playMode === 'solo' ? 'Play Solo' : 'Play Now'}</span>
        </button>

        {#if resumeSummary}
          <a href={resumeSummary.href} class={styles.resumeLink}>
            <RotateCcw size={14} />
            <span>
              Resume {resumeSummary.playerCount}P game (Turn {resumeSummary.turn} ·
              {resumeSummary.boardCount}
              cards)
            </span>
          </a>
        {/if}
      </div>

      <footer class={styles.cardFooter}>
        <span class={styles.canonicalNote}>Canonical rules</span>
        <a href={settingsHref} class={styles.advancedLink}>
          <SlidersHorizontal size={14} />
          <span>Advanced Settings</span>
          <ArrowRight size={14} />
        </a>
      </footer>
    </div>
  </main>

  {#if showHowToPlay && howToPlayPromise}
    {#await howToPlayPromise}
      <!-- loading guide chunk -->
    {:then mod}
      <mod.default
        ruleset={activeRuleset}
        targetPoints={getDefaultTargetPoints(players, activeTargetLadder)}
        onClose={closeHowToPlay}
      />
    {:catch}
      <div class={ui.modalFallbackBackdrop}>
        <div role="alert" class={ui.modalFallbackCard}>
          <p class={ui.modalFallbackText}>Could not load the How to Play guide.</p>
          <div class={ui.modalFallbackActions}>
            <button
              type="button"
              class={ui.btnPrimary}
              onclick={() => {
                howToPlayPromise = import('../components/HowToPlayModal.svelte');
              }}
            >
              Retry
            </button>
            <button type="button" class={ui.btnSecondary} onclick={closeHowToPlay}>Close</button>
          </div>
        </div>
      </div>
    {/await}
  {/if}
</div>
