import { createMemo, For, Show } from 'solid-js';
import {
  buildCardCorridorSvgData,
  computeCardNLayoutMetrics,
  type TileType,
} from '$lib/domain/cardLayout';
import { CANONICAL_POWER_META, corridorsForKey } from '$lib/domain/cardTheme';
import styles from './CardN.module.css';

export interface CardNProps {
  roleText: string;
  powers: readonly [string, string] | readonly string[];
  clipId: string;
  corridors?: readonly TileType[];
  microRoundScale?: number;
  iconOverrides?: Record<string, string>;
  showHighlight?: boolean;
  className?: string;
  ariaLabel?: string;
}

const FONT = 'Avenir, "Century Gothic", sans-serif';

export function CardN(props: CardNProps) {
  const layout = createMemo(() =>
    computeCardNLayoutMetrics({
      outerRadius: 100,
      innerRadius: 93.333333,
      microRoundScale: props.microRoundScale ?? 1,
    }),
  );

  const tiles = createMemo(
    () => props.corridors ?? corridorsForKey(`${props.roleText}:${props.powers.join(',')}`),
  );

  const tileData = createMemo(() =>
    buildCardCorridorSvgData(tiles(), layout().innerRadius, layout().microRoundScale),
  );

  const lines = createMemo(() =>
    props.roleText
      .split('\n')
      .map((l) => l.trim())
      .filter(Boolean),
  );

  const fontSize = createMemo(() => {
    const ls = lines();
    const longest = Math.max(1, ...ls.map((l) => l.length));
    let scale = 1;
    if (ls.length >= 5) scale *= 0.84;
    else if (ls.length === 4) scale *= 0.92;
    if (longest >= 14) scale *= 0.82;
    else if (longest >= 12) scale *= 0.9;
    return layout().roleFontSize * scale;
  });

  const lineHeight = createMemo(() => fontSize() * 1.125);
  const p0 = createMemo(() => (props.powers[0] ?? 'lust').toLowerCase());
  const p1 = createMemo(() => (props.powers[1] ?? 'deviance').toLowerCase());
  const ordered = createMemo(() => [p0(), p1()] as const);
  const safeId = createMemo(() => props.clipId.replace(/[^a-zA-Z0-9_-]/g, '-'));

  return (
    <svg
      class={`${styles.svg}${props.className ? ` ${props.className}` : ''}`}
      viewBox="-106 -94 212 188"
      xmlns="http://www.w3.org/2000/svg"
      role="img"
      aria-label={props.ariaLabel ?? `${props.roleText.replaceAll('\n', ' ')} (${p0()}, ${p1()})`}
    >
      <defs>
        <clipPath id={`cn-in-${safeId()}`}>
          <path d={layout().innerMaskPath} />
        </clipPath>
        <clipPath id={`cn-trim-${safeId()}`}>
          <path d={layout().trimOuterPath} />
        </clipPath>
      </defs>

      <g clip-path={`url(#cn-trim-${safeId()})`}>
        <path d={layout().trimOuterPath} fill="#000000" />
        <path d={layout().innerMaskPath} fill="#ffffff" />

        <g clip-path={`url(#cn-in-${safeId()})`}>
          <For each={tileData().paths}>
            {(d) => <path d={d} fill="oklch(66% 0.005 180)" />}
          </For>

          <For each={tileData().allWhiteLines}>
            {(seg) => (
              <line
                x1={seg[0][0]}
                y1={seg[0][1]}
                x2={seg[1][0]}
                y2={seg[1][1]}
                stroke="#ffffff"
                stroke-width={layout().dividerStrokeWidth}
                stroke-linecap="round"
              />
            )}
          </For>

          <path
            d={layout().roleHexPath}
            fill="#ffffff"
            stroke="#000000"
            stroke-width={layout().roleHexBorderWidth}
            stroke-linejoin="round"
          />

          <For each={lines()}>
            {(line, idx) => (
              <text
                x="0"
                y={(idx() - (lines().length - 1) / 2) * lineHeight() + fontSize() * 0.2}
                fill="#000000"
                text-anchor="middle"
                font-family={FONT}
                font-size={String(fontSize())}
              >
                {line}
              </text>
            )}
          </For>

          <For each={layout().cornerVertices}>
            {(pt, idx) => {
              const pName = () => ordered()[idx() % 2] ?? 'lust';
              const meta = () => CANONICAL_POWER_META[pName()];
              const iconD = () => props.iconOverrides?.[pName()] ?? meta()?.iconPath ?? '';
              return (
                <g transform={`translate(${pt[0]} ${pt[1]}) rotate(${150 + idx() * 60})`}>
                  <path
                    d={layout().powerPentagonPath}
                    fill={meta()?.hex ?? '#dddddd'}
                    stroke="#000000"
                    stroke-width={layout().roleHexBorderWidth}
                    stroke-linejoin="round"
                  />
                  <For each={layout().powerShoulderGussetPaths}>
                    {(gd) => <path d={gd} fill="#000000" />}
                  </For>
                  <text
                    x="0"
                    y={layout().powerTitleBaselineY}
                    fill="#000000"
                    text-anchor="middle"
                    font-family={FONT}
                    font-size={String(layout().powerTitleFontSize)}
                    font-weight="600"
                  >
                    {(meta()?.displayName ?? pName()).toUpperCase()}
                  </text>
                  <text
                    x="0"
                    y={layout().powerBlurbBaselineY}
                    fill="#000000"
                    text-anchor="middle"
                    font-family={FONT}
                    font-size={String(layout().powerBlurbFontSize)}
                  >
                    {(meta()?.blurb ?? '').toLowerCase()}
                  </text>
                  <Show when={iconD()}>
                    {(d) => (
                      <path
                        d={d()}
                        fill="#000000"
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

        <path
          d={layout().frontBorderPath}
          fill="none"
          stroke="#000000"
          stroke-width={layout().frontStrokeWidth}
          stroke-linejoin="round"
        />
      </g>

      <Show when={props.showHighlight}>
        <path
          d={layout().trimOuterPath}
          fill="none"
          stroke="#1b5e7a"
          stroke-width="3.2"
          pointer-events="none"
        />
      </Show>
    </svg>
  );
}
