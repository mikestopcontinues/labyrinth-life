import { THEME_CATALOG } from '@lablife/contract';
import {
  createRuleset,
  getCoordsWithinRadius,
  getDefaultTargetPoints,
  getPlaymatRimFeatures,
  hexToPixel,
  INFINITE_PLAYMAT_RADIUS,
  type EdgeIdx,
  type HexCoord,
  type SoloPresetId,
} from '@lablife/engine';
import { CARD_OUTER_R, CardSvgGroup, OUTER_HEX_PATH, STANDARD_CARD_LAYOUT } from '@lablife/ui';
import { useNavigate } from '@solidjs/router';
import { ArrowRight, BookOpen, Play, RotateCcw, SlidersHorizontal } from '@lucide/solid';
import { createMemo, createSignal, Errored, For, lazy, Loading, Show } from 'solid-js';
import { SoloModePicker } from '../components/SoloModePicker';
import ui from '../components/ui.module.css';
import { buildSoloSearchParams } from '../controllers/soloPowerHelpers';
import { PLAYTEST_CANONICAL_RULESET } from '../lockedRulesetAxes';
import { readResumeSummary, readSplashPrefs, writeSplashPrefs } from '../prefs';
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

const HowToPlayModal = lazy(() => import('../components/HowToPlayModal'));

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
  { coord: { q: -1, r: 1 }, role: 'spark-tongued\njester', powers: ['gusto', 'wit'], rotation: 2 },
  { coord: { q: 2, r: -1 }, role: 'guild\ntinkerer', powers: ['know-how', 'lust'], rotation: 1 },
  { coord: { q: -2, r: 1 }, role: 'quiet\narchivist', powers: ['faith', 'logic'], rotation: 0 },
  { coord: { q: 1, r: 1 }, role: 'gilded\ncontrarian', powers: ['deviance', 'greed'], rotation: 4 },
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

const rollFreshSeed = (): string => `game-${Math.floor(100_000 + Math.random() * 900_000)}`;

function SplashPage() {
  const navigate = useNavigate();
  const initialPrefs = readSplashPrefs();

  const [playMode, setPlayMode] = createSignal<'mp' | 'solo'>('mp');
  const [soloPreset, setSoloPreset] = createSignal<SoloPresetId>('shadow-hunt-clean');
  const [players, setPlayers] = createSignal(initialPrefs.players);
  const [opponentMode, setOpponentMode] = createSignal<OpponentMode>(initialPrefs.opponentMode);
  const [playmat, setPlaymat] = createSignal(initialPrefs.playmat);
  const [showHowToPlay, setShowHowToPlay] = createSignal(false);
  const resumeSummary = readResumeSummary();

  const activeRuleset = createMemo(() =>
    playmat()
      ? createRuleset({
          ...PLAYTEST_CANONICAL_RULESET,
          infinitePlaymat: true,
          playmatRimMode: 'half9-loops',
          boardRadiusLimit: INFINITE_PLAYMAT_RADIUS,
          placementOverflowMode: 'replace-to-discard',
        })
      : PLAYTEST_CANONICAL_RULESET,
  );

  const cardOverrides = createMemo(() => getCardFacePowerOverrides(activeRuleset()));
  const playmatRim = createMemo(() =>
    playmat() ? getPlaymatRimFeatures(INFINITE_PLAYMAT_RADIUS, 'half9-loops') : null,
  );
  const playmatCells = createMemo(() =>
    playmat() ? getCoordsWithinRadius(INFINITE_PLAYMAT_RADIUS) : [],
  );

  const savePrefs = (next: {
    players?: number;
    opponentMode?: OpponentMode;
    playmat?: boolean;
  }) => {
    const merged = {
      players: next.players ?? players(),
      opponentMode: next.opponentMode ?? opponentMode(),
      playmat: next.playmat ?? playmat(),
    };
    setPlayers(merged.players);
    setOpponentMode(merged.opponentMode);
    setPlaymat(merged.playmat);
    writeSplashPrefs(merged);
  };

  const settingsHref = createMemo(() => {
    if (playMode() === 'solo') {
      return paths.settings(buildSoloSearchParams(soloPreset()));
    }
    const rs = activeRuleset();
    const seats = buildPlayersForOpponentMode(players(), opponentMode());
    return paths.settings(
      serializePlaySearch({
        ruleset: rs,
        basePreset: PLAYTEST_CANONICAL_RULESET,
        players: seats,
        targetPoints: getDefaultTargetPoints(players(), rs),
      }),
    );
  });

  const handlePlay = () => {
    if (playMode() === 'solo') {
      navigate(paths.play(buildSoloSearchParams(soloPreset(), rollFreshSeed())));
      return;
    }
    const rs = activeRuleset();
    const seats = buildPlayersForOpponentMode(players(), opponentMode());
    const targetPoints = getDefaultTargetPoints(players(), rs);
    navigate(
      paths.play(
        serializePlaySearch({
          seed: rollFreshSeed(),
          ruleset: rs,
          basePreset: PLAYTEST_CANONICAL_RULESET,
          players: seats,
          targetPoints,
        }),
      ),
    );
  };

  return (
    <div class={styles.splashShell}>
      {/* Living hex tabletop backdrop built from real Card_N artwork */}
      <svg
        class={styles.backdropSvg}
        viewBox={playmat() ? '-820 -560 1640 1120' : '-620 -420 1240 840'}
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
        <g transform={playmat() ? 'translate(220, 0)' : 'translate(120, -10)'}>
          <Show when={playmat()}>
            <g>
              <For each={playmatCells()}>
                {(c) => {
                  const [px, py] = hexToPixel(c, CARD_OUTER_R);
                  return (
                    <g transform={`translate(${px.toFixed(1)} ${py.toFixed(1)})`}>
                      <path d={OUTER_HEX_PATH} class={styles.ghostHex} />
                    </g>
                  );
                }}
              </For>
            </g>
          </Show>

          <Show when={playmatRim()}>
            {(rim) => (
              <g>
                <For each={rim().loops}>
                  {(l) => {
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
                    const d = `M ${sx.toFixed(1)} ${sy.toFixed(1)} L ${ax.toFixed(1)} ${ay.toFixed(1)} A ${r.toFixed(1)} ${r.toFixed(1)} 0 0 ${sweep} ${bx.toFixed(1)} ${by.toFixed(1)} L ${ex.toFixed(1)} ${ey.toFixed(1)}`;
                    return (
                      <path
                        d={d}
                        fill="none"
                        stroke={PLAYMAT_BOLD_COLORS[l.colorIndex]}
                        stroke-width="15"
                        stroke-linecap="round"
                        opacity="0.88"
                      />
                    );
                  }}
                </For>
              </g>
            )}
          </Show>

          <g>
            <For each={SHOWCASE_TILES}>
              {(tile, idx) => {
                const [px, py] = hexToPixel(tile.coord, CARD_OUTER_R);
                return (
                  <g transform={`translate(${px.toFixed(1)} ${py.toFixed(1)})`}>
                    <path
                      d={OUTER_HEX_PATH}
                      transform="translate(0 5)"
                      class={styles.backdropCardShadow}
                    />
                    <CardSvgGroup
                      roleText={tile.role}
                      powers={tile.powers}
                      rotation={tile.rotation}
                      clipId={`splash-tile-${idx()}`}
                      sharedClipPrefix="ll-splash"
                      titleOverrides={cardOverrides().titleOverrides}
                      blurbOverrides={cardOverrides().blurbOverrides}
                    />
                  </g>
                );
              }}
            </For>
            {/* Subtle empty adjacent hex silhouettes hinting at expansion */}
            <For
              each={[
                { q: 1, r: -2 },
                { q: 2, r: -2 },
                { q: -2, r: 2 },
                { q: 0, r: 2 },
              ]}
            >
              {(c) => {
                const [px, py] = hexToPixel(c, CARD_OUTER_R);
                return (
                  <g transform={`translate(${px.toFixed(1)} ${py.toFixed(1)})`}>
                    <path d={OUTER_HEX_PATH} class={styles.ghostHex} />
                  </g>
                );
              }}
            </For>
          </g>
        </g>
      </svg>

      <div class={styles.vignette} aria-hidden="true" />

      {/* Quiet peripheral top-right utilities */}
      <nav class={styles.topNav} aria-label="Secondary navigation">
        <button type="button" class={styles.quietBtn} onClick={() => setShowHowToPlay(true)}>
          <BookOpen size={15} />
          <span>How to Play</span>
        </button>
      </nav>

      {/* Primary Start Panel */}
      <main class={styles.centerStage}>
        <div class={styles.startCard}>
          <header class={styles.wordmarkBlock}>
            <h1 class={styles.wordmark}>Labyrinth Life</h1>
            <p class={styles.tagline}>
              Build the shifting hex maze, chain sixteen powers, and race to your Goal.
            </p>
          </header>

          <div class={styles.controlStack}>
            {/* Multiplayer vs 1P Solo */}
            <div class={styles.segmented2} role="group" aria-label="Game format">
              <button
                type="button"
                class={`${styles.segBtn}${playMode() === 'mp' ? ` ${styles.isSelected}` : ''}`}
                aria-pressed={playMode() === 'mp' ? 'true' : 'false'}
                onClick={() => setPlayMode('mp')}
              >
                Multiplayer (2–6P)
              </button>
              <button
                type="button"
                class={`${styles.segBtn}${playMode() === 'solo' ? ` ${styles.isSelected}` : ''}`}
                aria-pressed={playMode() === 'solo' ? 'true' : 'false'}
                onClick={() => setPlayMode('solo')}
              >
                1P Solo
              </button>
            </div>

            <Show
              when={playMode() === 'mp'}
              fallback={
                <div class={styles.controlGroup}>
                  <div class={styles.labelRow}>
                    <span>Solo Mode</span>
                    <span class={styles.valueHint}>Top 4 solo modes</span>
                  </div>
                  <SoloModePicker value={soloPreset()} onChange={setSoloPreset} compact={true} />
                </div>
              }
            >
              {/* Players 2–6 */}
              <div class={styles.controlGroup}>
                <div class={styles.labelRow}>
                  <span>Players</span>
                  <span class={styles.valueHint}>
                    Target {getDefaultTargetPoints(players(), activeRuleset())} pts
                  </span>
                </div>
                <div class={styles.segmented5} role="group" aria-label="Player count">
                  <For each={[2, 3, 4, 5, 6]}>
                    {(n) => (
                      <button
                        type="button"
                        class={`${styles.segBtn}${players() === n ? ` ${styles.isSelected}` : ''}`}
                        aria-pressed={players() === n ? 'true' : 'false'}
                        onClick={() => savePrefs({ players: n })}
                      >
                        {n}
                      </button>
                    )}
                  </For>
                </div>
              </div>

              {/* Opponents */}
              <div class={styles.controlGroup}>
                <div class={styles.labelRow}>
                  <span>Opponents</span>
                  <span class={styles.valueHint}>{OPPONENT_MODE_META[opponentMode()].label}</span>
                </div>
                <div class={styles.opponentGrid} role="group" aria-label="Opponent difficulty">
                  <For each={OPPONENT_MODES}>
                    {(mode) => (
                      <button
                        type="button"
                        class={`${styles.segBtn}${opponentMode() === mode ? ` ${styles.isSelected}` : ''}`}
                        aria-pressed={opponentMode() === mode ? 'true' : 'false'}
                        onClick={() => savePrefs({ opponentMode: mode })}
                      >
                        {OPPONENT_MODE_META[mode].label}
                      </button>
                    )}
                  </For>
                </div>
                <p class={styles.helperText}>{OPPONENT_MODE_META[opponentMode()].hint}</p>
              </div>

              {/* Table Surface: Open Table vs 37-Hex Play Mat */}
              <div class={styles.controlGroup}>
                <div class={styles.labelRow}>
                  <span>Table</span>
                  <span class={styles.valueHint}>
                    {playmat() ? '37-hex bounded mat' : 'Unbounded maze'}
                  </span>
                </div>
                <div class={styles.segmented2} role="group" aria-label="Table mode">
                  <button
                    type="button"
                    class={`${styles.segBtn}${!playmat() ? ` ${styles.isSelected}` : ''}`}
                    aria-pressed={!playmat() ? 'true' : 'false'}
                    onClick={() => savePrefs({ playmat: false })}
                  >
                    Open Table
                  </button>
                  <button
                    type="button"
                    class={`${styles.segBtn}${playmat() ? ` ${styles.isSelected}` : ''}`}
                    aria-pressed={playmat() ? 'true' : 'false'}
                    onClick={() => savePrefs({ playmat: true })}
                  >
                    37-Hex Play Mat
                  </button>
                </div>
              </div>
            </Show>
          </div>

          <div class={styles.ctaStack}>
            <button type="button" class={styles.playBtn} onClick={handlePlay}>
              <Play size={18} />
              <span>{playMode() === 'solo' ? 'Play Solo' : 'Play Now'}</span>
            </button>

            <Show when={resumeSummary}>
              {(res) => (
                <a href={res().href} class={styles.resumeLink}>
                  <RotateCcw size={14} />
                  <span>
                    Resume {res().playerCount}P game (Turn {res().turn} · {res().boardCount} cards)
                  </span>
                </a>
              )}
            </Show>
          </div>

          <footer class={styles.cardFooter}>
            <span class={styles.canonicalNote}>Canonical rules</span>
            <a href={settingsHref()} class={styles.advancedLink}>
              <SlidersHorizontal size={14} />
              <span>Advanced Settings</span>
              <ArrowRight size={14} />
            </a>
          </footer>
        </div>
      </main>

      <Show when={showHowToPlay()}>
        <Errored
          fallback={(_err, reset) => (
            <div class={ui.modalFallbackBackdrop}>
              <div role="alert" class={ui.modalFallbackCard}>
                <p class={ui.modalFallbackText}>Could not load the How to Play guide.</p>
                <div class={ui.modalFallbackActions}>
                  <button type="button" class={ui.btnPrimary} onClick={reset}>
                    Retry
                  </button>
                  <button
                    type="button"
                    class={ui.btnSecondary}
                    onClick={() => setShowHowToPlay(false)}
                  >
                    Close
                  </button>
                </div>
              </div>
            </div>
          )}
        >
          <Loading fallback={null}>
            <HowToPlayModal
              ruleset={activeRuleset()}
              targetPoints={getDefaultTargetPoints(players(), activeRuleset())}
              onClose={() => setShowHowToPlay(false)}
            />
          </Loading>
        </Errored>
      </Show>
    </div>
  );
}

export default SplashPage;
