import { createMemo, For, Show } from 'solid-js';
import {
  CARD_INNER_R,
  CARD_OUTER_R,
  CARD_PATH_COLOR,
  computeCardNLayoutMetrics,
  getCachedCardCorridors,
  STANDARD_CARD_LAYOUT,
  type TileType,
} from './cardGeometry';
import { CANONICAL_POWER_META, corridorsForKey } from './cardTheme';
import styles from './CardSvg.module.css';

export type CardHighlight = 'selected' | 'target' | 'goal-match' | 'accent';

export type CardSvgGroupProps = {
  readonly roleText: string;
  readonly powers: readonly [string, string] | readonly string[];
  readonly clipId: string;
  readonly corridors?: readonly TileType[];
  readonly rotation?: 0 | 1 | 2 | 3 | 4 | 5;
  readonly roleSpin?: 0 | 1;
  readonly microRoundScale?: number;
  readonly iconOverrides?: Readonly<Record<string, string>>;
  readonly titleOverrides?: Readonly<Record<string, string>>;
  readonly blurbOverrides?: Readonly<Record<string, string>>;
  readonly showIcons?: boolean;
  readonly corridorFill?: string;
  readonly ghost?: boolean;
  readonly dimmed?: boolean;
  readonly highlight?: CardHighlight | null;
  readonly stackCount?: number;
  readonly ariaLabel?: string;
  readonly onClick?: () => void;
};

export type CardSvgProps = CardSvgGroupProps & {
  readonly class?: string;
};

const FONT = 'Avenir, "Century Gothic", sans-serif';

const highlightRingClass = (highlight: CardHighlight | null | undefined): string => {
  switch (highlight) {
    case 'selected':
      return styles.ringSelected ?? '';
    case 'target':
      return styles.ringTarget ?? '';
    case 'goal-match':
      return styles.ringGoalMatch ?? '';
    case 'accent':
      return styles.ringAccent ?? '';
    default:
      return '';
  }
};

/**
 * Canonical `Card_N` SVG `<g>` renderer shared across Labyrinth Life apps:
 * exact `84,084 / 90,090` print proportions, micro-rounded corridors + role hexagon + power
 * pentagons with concave `90°` rim-shoulder gussets, non-shrinking True Center role typography,
 * and the locked `r = 0.022` 16-icon set.
 */
export function CardSvgGroup(props: CardSvgGroupProps) {
  const layout = createMemo(() => {
    const scale = props.microRoundScale ?? 1;
    if (scale === 1) return STANDARD_CARD_LAYOUT;
    return computeCardNLayoutMetrics({
      outerRadius: CARD_OUTER_R,
      innerRadius: CARD_INNER_R,
      microRoundScale: scale,
    });
  });

  const rotDeg = () => (props.rotation ?? 0) * 60;
  const tiles = createMemo(
    () => props.corridors ?? corridorsForKey(`${props.roleText}:${props.powers.join(',')}`),
  );
  const tileData = createMemo(() =>
    getCachedCardCorridors(tiles(), layout().innerRadius, layout().microRoundScale),
  );
  const roleLines = createMemo(() =>
    props.roleText
      .split('\n')
      .map((l) => l.trim())
      .filter(Boolean),
  );

  const orderedPowers = createMemo(() => {
    const p0 = (props.powers[0] ?? 'lust').toLowerCase();
    const p1 = (props.powers[1] ?? 'deviance').toLowerCase();
    return (props.roleSpin ?? 0) === 0 ? ([p0, p1] as const) : ([p1, p0] as const);
  });

  const safeId = createMemo(() => props.clipId.replace(/[^a-zA-Z0-9_-]/g, '-'));
  const showIcons = () => props.showIcons ?? true;
  const corridorFill = () => props.corridorFill ?? CARD_PATH_COLOR;

  const groupClass = () =>
    [
      styles.cardSvgGroup,
      props.ghost ? styles.isGhost : '',
      props.dimmed ? styles.isDimmed : '',
      props.highlight === 'target' ? styles.isTarget : '',
    ]
      .filter(Boolean)
      .join(' ');

  return (
    <g
      class={groupClass()}
      role={props.onClick ? 'button' : undefined}
      aria-label={props.onClick ? props.ariaLabel : undefined}
      onClick={(e) => {
        if (props.onClick) {
          e.stopPropagation();
          props.onClick();
        }
      }}
    >
      <defs>
        <clipPath id={`ll-in-${safeId()}`}>
          <path d={layout().innerMaskPath} />
        </clipPath>
        <clipPath id={`ll-trim-${safeId()}`}>
          <path d={layout().trimOuterPath} />
        </clipPath>
      </defs>

      <g transform={rotDeg() !== 0 ? `rotate(${rotDeg()})` : undefined}>
        <g clip-path={`url(#ll-trim-${safeId()})`}>
          {/* Outer black border shell + white face */}
          <path d={layout().trimOuterPath} fill="#0e0e11" />
          <path d={layout().innerMaskPath} fill="#ffffff" />

          {/* Clipped interior */}
          <g clip-path={`url(#ll-in-${safeId()})`}>
            {/* Gray stepping-stone corridor polygons */}
            <For each={tileData().paths}>{(d) => <path d={d} fill={corridorFill()} />}</For>

            {/* White tile-to-tile gutters (sharp microRoundScale <= 0 mode only) */}
            <For each={tileData().allWhiteLines}>
              {([a, b]) => (
                <line
                  x1={a[0]}
                  y1={a[1]}
                  x2={b[0]}
                  y2={b[1]}
                  stroke="#ffffff"
                  stroke-width={layout().dividerStrokeWidth}
                  stroke-linecap="round"
                />
              )}
            </For>

            {/* Center role hexagon */}
            <path
              d={layout().roleHexPath}
              fill="#ffffff"
              stroke="#0e0e11"
              stroke-width={layout().roleHexBorderWidth}
              stroke-linejoin="round"
            />
            <For each={roleLines()}>
              {(line, idx) => (
                <text
                  x="0"
                  y={
                    (idx() - (roleLines().length - 1) / 2) * layout().roleLineHeight +
                    layout().roleBaselineShift
                  }
                  fill="#0e0e11"
                  text-anchor="middle"
                  font-family={FONT}
                  font-size={String(layout().roleFontSize)}
                >
                  {line}
                </text>
              )}
            </For>

            {/* 6 outer power corner pentagons with concave rim-shoulder gussets + icons */}
            <For each={layout().cornerVertices}>
              {(pt, idx) => {
                const powerName = () => orderedPowers()[idx() % 2] ?? 'lust';
                const meta = () => CANONICAL_POWER_META[powerName()];
                const title = () =>
                  (
                    props.titleOverrides?.[powerName()] ??
                    meta()?.displayName ??
                    powerName()
                  ).toUpperCase();
                const blurb = () =>
                  props.blurbOverrides?.[powerName()] ?? (meta()?.blurb ?? '').toLowerCase();
                const iconD = () =>
                  showIcons() ? (props.iconOverrides?.[powerName()] ?? meta()?.iconPath ?? '') : '';
                return (
                  <g transform={`translate(${pt[0]} ${pt[1]}) rotate(${150 + idx() * 60})`}>
                    <path
                      d={layout().powerPentagonPath}
                      fill={meta()?.hex ?? '#dddddd'}
                      stroke="#0e0e11"
                      stroke-width={layout().roleHexBorderWidth}
                      stroke-linejoin="round"
                    />
                    <For each={layout().powerShoulderGussetPaths}>
                      {(gd) => <path d={gd} fill="#0e0e11" />}
                    </For>
                    <text
                      x="0"
                      y={layout().powerTitleBaselineY}
                      fill="#0e0e11"
                      text-anchor="middle"
                      font-family={FONT}
                      font-size={String(layout().powerTitleFontSize)}
                      font-weight="600"
                    >
                      {title()}
                    </text>
                    <text
                      x="0"
                      y={layout().powerBlurbBaselineY}
                      fill="#0e0e11"
                      text-anchor="middle"
                      font-family={FONT}
                      font-size={String(layout().powerBlurbFontSize)}
                    >
                      {blurb()}
                    </text>
                    <Show when={iconD()}>
                      {(d) => (
                        <path
                          d={d()}
                          fill="#0e0e11"
                          fill-rule="evenodd"
                          transform={`translate(0 ${layout().powerGlyphCy}) scale(${layout().powerGlyphScale})`}
                        />
                      )}
                    </Show>
                  </g>
                );
              }}
            </For>
          </g>

          {/* Crisp front border ring */}
          <path
            d={layout().frontBorderPath}
            fill="none"
            stroke="#0e0e11"
            stroke-width={layout().frontStrokeWidth}
            stroke-linejoin="round"
          />
        </g>
      </g>

      {/* Optional highlight ring */}
      <Show when={props.highlight}>
        <path
          d={layout().trimOuterPath}
          fill="none"
          class={`${styles.cardHighlightRing} ${highlightRingClass(props.highlight)}`}
          pointer-events="none"
        />
      </Show>

      {/* Skyscraper stack indicator */}
      <Show when={(props.stackCount ?? 0) > 0}>
        <g transform="translate(62, -62)" pointer-events="none">
          <circle r="11" fill="#18181b" stroke="#ffffff" stroke-width="2" />
          <text
            x="0"
            y="0.5"
            fill="#ffffff"
            text-anchor="middle"
            dominant-baseline="middle"
            font-size="10"
            font-weight="700"
          >
            +{(props.stackCount ?? 0) + 1}
          </text>
        </g>
      </Show>
    </g>
  );
}

/** Standalone `<svg>` wrapper for rendering canonical `Card_N` cards outside a board SVG. */
export function CardSvg(props: CardSvgProps) {
  const defaultAriaLabel = () => {
    const p0 = (props.powers[0] ?? 'lust').toLowerCase();
    const p1 = (props.powers[1] ?? 'deviance').toLowerCase();
    return `${props.roleText.replaceAll('\n', ' ')} (${p0}, ${p1})`;
  };

  return (
    <svg
      class={`${styles.cardSvgStandalone}${props.class ? ` ${props.class}` : ''}`}
      viewBox="-106 -94 212 188"
      xmlns="http://www.w3.org/2000/svg"
      role="img"
      aria-label={props.ariaLabel ?? defaultAriaLabel()}
    >
      <CardSvgGroup
        roleText={props.roleText}
        powers={props.powers}
        clipId={props.clipId}
        corridors={props.corridors}
        rotation={props.rotation}
        roleSpin={props.roleSpin}
        microRoundScale={props.microRoundScale}
        iconOverrides={props.iconOverrides}
        titleOverrides={props.titleOverrides}
        blurbOverrides={props.blurbOverrides}
        showIcons={props.showIcons}
        corridorFill={props.corridorFill}
        ghost={props.ghost}
        dimmed={props.dimmed}
        highlight={props.highlight}
        stackCount={props.stackCount}
        onClick={props.onClick}
      />
    </svg>
  );
}
