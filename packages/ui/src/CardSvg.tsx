import {
  CANONICAL_CORRIDOR_COLOR,
  CANONICAL_INK_COLOR,
  corridorsForKey,
  getPowerThemeMeta,
  getStaticCardCorridorPaths,
  STANDARD_CARD_LAYOUT,
  type TileType,
} from '@lablife/contract';
import { createMemo, createUniqueId, For, Show } from 'solid-js';
import styles from './CardSvg.module.css';
import { svgButtonProps } from './svgButtonProps';

export type CardHighlight = 'selected' | 'target' | 'goal-match' | 'accent';

export type CardSvgGroupProps = {
  readonly roleText: string;
  readonly powers: readonly [string, string] | readonly string[];
  readonly clipId?: string;
  readonly sharedClipPrefix?: string;
  readonly corridors?: readonly TileType[];
  readonly rotation?: 0 | 1 | 2 | 3 | 4 | 5;
  readonly roleSpin?: 0 | 1;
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
  readonly shouldIgnoreClick?: () => boolean;
};

export type CardSvgProps = Omit<CardSvgGroupProps, 'sharedClipPrefix'> & {
  readonly class?: string;
};

const FONT = 'Avenir, "Century Gothic", sans-serif';
const COMBINED_GUSSET_PATH = STANDARD_CARD_LAYOUT.powerShoulderGussetPaths.join(' ');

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
    case null:
    case undefined:
      return '';
  }
  return highlight satisfies never;
};

/**
 * Canonical `Card_N` SVG `<g>` renderer shared across Labyrinth Life apps:
 * precomputed Rust-generated `84,084 / 90,090` print proportions, micro-rounded corridors,
 * role hexagon, power pentagons with concave `90°` rim-shoulder gussets, True Center role
 * typography, and the locked `r = 0.022` 16-icon set.
 */
export function CardSvgGroup(props: CardSvgGroupProps) {
  const autoId = createUniqueId();
  const layout = STANDARD_CARD_LAYOUT;

  const rotDeg = () => (props.rotation ?? 0) * 60;
  const tiles = createMemo(
    () => props.corridors ?? corridorsForKey(`${props.roleText}:${props.powers.join(',')}`),
  );
  const corridorPaths = createMemo(() => getStaticCardCorridorPaths(tiles()));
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

  const safeId = createMemo(() => (props.clipId ?? autoId).replace(/[^a-zA-Z0-9_-]/g, '-'));
  const innerClipId = () =>
    props.sharedClipPrefix ? `${props.sharedClipPrefix}-in` : `ll-in-${safeId()}`;
  const trimClipId = () =>
    props.sharedClipPrefix ? `${props.sharedClipPrefix}-trim` : `ll-trim-${safeId()}`;
  const showIcons = () => props.showIcons ?? true;
  const corridorFill = () => props.corridorFill ?? CANONICAL_CORRIDOR_COLOR;

  const groupClass = () =>
    [
      styles.cardSvgGroup,
      props.ghost ? styles.isGhost : '',
      props.dimmed ? styles.isDimmed : '',
      props.highlight === 'target' ? styles.isTarget : '',
    ]
      .filter(Boolean)
      .join(' ');

  const interactiveAttrs = () =>
    props.onClick
      ? svgButtonProps({
          label: props.ariaLabel,
          onActivate: () => props.onClick?.(),
          shouldIgnoreClick: props.shouldIgnoreClick,
        })
      : {
          role: undefined,
          tabindex: undefined,
          'aria-label': undefined,
          onClick: undefined,
          onKeyDown: undefined,
        };

  return (
    <g class={groupClass()} {...interactiveAttrs()}>
      <Show when={!props.sharedClipPrefix}>
        <defs>
          <clipPath id={innerClipId()}>
            <path d={layout.innerMaskPath} />
          </clipPath>
          <clipPath id={trimClipId()}>
            <path d={layout.trimOuterPath} />
          </clipPath>
        </defs>
      </Show>

      <g transform={rotDeg() !== 0 ? `rotate(${rotDeg()})` : undefined}>
        <g clip-path={`url(#${trimClipId()})`}>
          {/* Outer black border shell + white face */}
          <path d={layout.trimOuterPath} fill={CANONICAL_INK_COLOR} />
          <path d={layout.innerMaskPath} fill="#ffffff" />

          {/* Clipped interior */}
          <g clip-path={`url(#${innerClipId()})`}>
            {/* Precomputed micro-rounded stepping-stone corridor polygons */}
            <For each={corridorPaths()}>{(d) => <path d={d} fill={corridorFill()} />}</For>

            {/* Center role hexagon */}
            <path
              d={layout.roleHexPath}
              fill="#ffffff"
              stroke={CANONICAL_INK_COLOR}
              stroke-width={layout.roleHexBorderWidth}
              stroke-linejoin="round"
            />
            <For each={roleLines()}>
              {(line, idx) => (
                <text
                  x="0"
                  y={
                    (idx() - (roleLines().length - 1) / 2) * layout.roleLineHeight +
                    layout.roleBaselineShift
                  }
                  fill={CANONICAL_INK_COLOR}
                  text-anchor="middle"
                  font-family={FONT}
                  font-size={String(layout.roleFontSize)}
                >
                  {line}
                </text>
              )}
            </For>

            {/* 6 outer power corner pentagons with concave rim-shoulder gussets + icons */}
            <For each={layout.cornerVertices}>
              {(pt, idx) => {
                const powerName = () => orderedPowers()[idx() % 2] ?? 'lust';
                const meta = () => getPowerThemeMeta(powerName());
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
                      d={layout.powerPentagonPath}
                      fill={meta()?.hex ?? '#dddddd'}
                      stroke={CANONICAL_INK_COLOR}
                      stroke-width={layout.roleHexBorderWidth}
                      stroke-linejoin="round"
                    />
                    <path d={COMBINED_GUSSET_PATH} fill={CANONICAL_INK_COLOR} />
                    <text
                      x="0"
                      y={layout.powerTitleBaselineY}
                      fill={CANONICAL_INK_COLOR}
                      text-anchor="middle"
                      font-family={FONT}
                      font-size={String(layout.powerTitleFontSize)}
                      font-weight="600"
                    >
                      {title()}
                    </text>
                    <text
                      x="0"
                      y={layout.powerBlurbBaselineY}
                      fill={CANONICAL_INK_COLOR}
                      text-anchor="middle"
                      font-family={FONT}
                      font-size={String(layout.powerBlurbFontSize)}
                    >
                      {blurb()}
                    </text>
                    <Show when={iconD()}>
                      {(d) => (
                        <path
                          d={d()}
                          fill={CANONICAL_INK_COLOR}
                          fill-rule="evenodd"
                          transform={`translate(0 ${layout.powerGlyphCy}) scale(${layout.powerGlyphScale})`}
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
            d={layout.frontBorderPath}
            fill="none"
            stroke={CANONICAL_INK_COLOR}
            stroke-width={layout.frontStrokeWidth}
            stroke-linejoin="round"
          />
        </g>
      </g>

      {/* Optional highlight ring */}
      <Show when={props.highlight}>
        <path
          d={layout.trimOuterPath}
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

  const label = () => props.ariaLabel ?? defaultAriaLabel();

  const svgInteractiveAttrs = () =>
    props.onClick
      ? svgButtonProps({
          label: label(),
          onActivate: () => props.onClick?.(),
          shouldIgnoreClick: props.shouldIgnoreClick,
        })
      : {
          role: 'img' as const,
          tabindex: undefined,
          'aria-label': label(),
          onClick: undefined,
          onKeyDown: undefined,
        };

  return (
    <svg
      class={`${styles.cardSvgStandalone}${props.class ? ` ${props.class}` : ''}`}
      viewBox="-106 -94 212 188"
      xmlns="http://www.w3.org/2000/svg"
      {...svgInteractiveAttrs()}
    >
      <CardSvgGroup
        roleText={props.roleText}
        powers={props.powers}
        clipId={props.clipId}
        corridors={props.corridors}
        rotation={props.rotation}
        roleSpin={props.roleSpin}
        iconOverrides={props.iconOverrides}
        titleOverrides={props.titleOverrides}
        blurbOverrides={props.blurbOverrides}
        showIcons={props.showIcons}
        corridorFill={props.corridorFill}
        ghost={props.ghost}
        dimmed={props.dimmed}
        highlight={props.highlight}
        stackCount={props.stackCount}
      />
    </svg>
  );
}
