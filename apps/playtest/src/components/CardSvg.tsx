import { POWER_META, type CardDef, type EdgeIdx } from '@labyrinth-life/engine';
import { For, Show } from 'solid-js';
import {
  buildCardTileSvgData,
  CARD_INNER_R,
  CARD_PATH_COLOR,
  CARD_STROKE_RATIO,
  HEX_CORNER_POINTS,
  INNER_HEX_PATH,
  OUTER_HEX_PATH,
  POWER_HEX_POINTS_STR,
  ROLE_HEX_BORDER,
  ROLE_HEX_POINTS_STR,
  ROLE_HEX_RADIUS,
} from '../cardGeometry';
import styles from './CardSvg.module.css';

export type CardSvgProps = {
  readonly card: CardDef;
  readonly rotation?: EdgeIdx;
  readonly clipId: string;
  readonly ghost?: boolean;
  readonly dimmed?: boolean;
  readonly highlight?: 'selected' | 'target' | 'goal-match' | null;
  readonly stackCount?: number;
  readonly ariaLabel?: string;
  readonly onClick?: () => void;
};

const tileStrokeW = CARD_INNER_R * CARD_STROKE_RATIO;
const powerFontSize = ROLE_HEX_RADIUS * 0.21875 * 0.71875;
const powerLineH = powerFontSize * 1.125;
const powerOffset = powerLineH * -3.45;
const blurbFontSize = ROLE_HEX_RADIUS * 0.21875 * 0.75 * 0.875;
const blurbLineH = blurbFontSize * 1.125;
const blurbOffset = blurbLineH * -2.69;
const roleFontSize = ROLE_HEX_RADIUS * 0.21875;
const roleLineH = roleFontSize * 1.125;

const highlightRingClass = (highlight: CardSvgProps['highlight']): string => {
  switch (highlight) {
    case 'selected':
      return styles.ringSelected ?? '';
    case 'target':
      return styles.ringTarget ?? '';
    case 'goal-match':
      return styles.ringGoalMatch ?? '';
    default:
      return '';
  }
};

/**
 * Pure SVG rendering of a Labyrinth Life card matching the repo's exact visual spec:
 * 1× rounded inner border + concentric outer cut, 125% path spacing, True Center role text,
 * single-line power blurbs, and exact OKLCH power colors.
 */
export function CardSvgGroup(props: CardSvgProps) {
  const rotDeg = () => (props.rotation ?? 0) * 60;
  const tileData = () => buildCardTileSvgData(props.card);
  const roleLines = () => props.card.roleName.split('\n').map((l) => l.trim());
  const orderedPowers = () =>
    props.card.roleSpin === 0
      ? props.card.powers
      : ([props.card.powers[1], props.card.powers[0]] as const);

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
        <clipPath id={props.clipId}>
          <path d={INNER_HEX_PATH} />
        </clipPath>
      </defs>

      <g transform={`rotate(${rotDeg()})`}>
        {/* Outer black border shell + white face */}
        <path d={OUTER_HEX_PATH} fill="#0e0e11" />
        <path d={INNER_HEX_PATH} fill="#ffffff" />

        {/* Clipped interior */}
        <g clip-path={`url(#${props.clipId})`}>
          {/* Gray stepping-stone path polygons */}
          <For each={tileData().paths}>{(d) => <path d={d} fill={CARD_PATH_COLOR} />}</For>
          {/* White tile-to-tile gutters */}
          <For each={tileData().whiteLines}>
            {([a, b]) => (
              <line
                x1={a[0]}
                y1={a[1]}
                x2={b[0]}
                y2={b[1]}
                stroke="#ffffff"
                stroke-width={tileStrokeW}
                stroke-linecap="round"
              />
            )}
          </For>

          {/* 6 outer power hexes */}
          <For each={HEX_CORNER_POINTS}>
            {(pt, idx) => {
              const powerName = () => orderedPowers()[idx() % 2]!;
              const meta = () => POWER_META[powerName()];
              const transform = () =>
                `rotate(${30 + 120 + idx() * 60} ${pt[0]} ${pt[1]}) translate(${pt[0]} ${pt[1]})`;
              return (
                <g transform={transform()}>
                  <polygon
                    points={POWER_HEX_POINTS_STR}
                    fill={meta().hex}
                    stroke="#0e0e11"
                    stroke-width={ROLE_HEX_BORDER}
                    stroke-linejoin="round"
                  />
                  <text
                    x="0"
                    y={powerOffset}
                    fill="#0e0e11"
                    text-anchor="middle"
                    dominant-baseline="middle"
                    font-size={String(powerFontSize)}
                    font-weight="600"
                  >
                    {meta().name.toUpperCase()}
                  </text>
                  <text
                    x="0"
                    y={blurbOffset}
                    fill="#0e0e11"
                    text-anchor="middle"
                    dominant-baseline="middle"
                    font-size={String(blurbFontSize)}
                  >
                    {meta().blurb}
                  </text>
                </g>
              );
            }}
          </For>

          {/* Center role hexagon */}
          <polygon
            points={ROLE_HEX_POINTS_STR}
            fill="#ffffff"
            stroke="#0e0e11"
            stroke-width={ROLE_HEX_BORDER}
            stroke-linejoin="round"
          />
          <For each={roleLines()}>
            {(line, idx) => {
              const cy = () => (idx() - (roleLines().length - 1) / 2) * roleLineH;
              return (
                <text
                  x="0"
                  y={cy()}
                  fill="#0e0e11"
                  text-anchor="middle"
                  dominant-baseline="middle"
                  font-size={String(roleFontSize)}
                >
                  {line}
                </text>
              );
            }}
          </For>
        </g>

        {/* Crisp inner contour */}
        <path d={INNER_HEX_PATH} fill="none" stroke="#0e0e11" stroke-width="0.6" />
      </g>

      {/* Optional highlight ring */}
      <Show when={props.highlight}>
        <path
          d={OUTER_HEX_PATH}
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

/** Standalone SVG wrapper for rendering cards in Hand Dock, Goal cards, or Inspect popovers. */
export function MiniCardSvg(props: {
  readonly card: CardDef;
  readonly clipId: string;
  readonly class?: string;
  readonly rotation?: EdgeIdx;
}) {
  return (
    <svg
      class={`${styles.miniCardSvg} ${props.class ?? ''}`}
      viewBox="-106 -94 212 188"
      xmlns="http://www.w3.org/2000/svg"
    >
      <CardSvgGroup card={props.card} rotation={props.rotation ?? 0} clipId={props.clipId} />
    </svg>
  );
}
