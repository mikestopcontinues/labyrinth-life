import { createMemo, Show } from 'solid-js';
import { computeCardNLayoutMetrics } from '~/lib/domain/cardLayout';
import { CANONICAL_POWER_META } from '~/lib/domain/cardTheme';
import styles from './CardN.module.css';

export interface CornerPentagonProps {
  power: string;
  iconPath?: string;
  microRoundScale?: number;
  selected?: boolean;
  compact?: boolean;
  ariaLabel?: string;
}

const FONT = 'Avenir, "Century Gothic", sans-serif';

export function CornerPentagon(props: CornerPentagonProps) {
  const layout = createMemo(() =>
    computeCardNLayoutMetrics({
      outerRadius: 100,
      innerRadius: 93.333333,
      microRoundScale: props.microRoundScale ?? 1,
    }),
  );
  const meta = createMemo(() => CANONICAL_POWER_META[props.power.toLowerCase()]);
  const glyphD = createMemo(() => props.iconPath ?? meta()?.iconPath ?? '');

  return (
    <svg
      class={styles.svg}
      viewBox="-42 -42 84 48"
      xmlns="http://www.w3.org/2000/svg"
      role="img"
      aria-label={props.ariaLabel ?? `${meta()?.displayName ?? props.power} corner pentagon`}
    >
      <path
        d={layout().powerStandalonePentagonPath}
        fill={meta()?.hex ?? '#dddddd'}
        stroke={props.selected ? '#1b5e7a' : '#000000'}
        stroke-width={
          props.selected ? layout().roleHexBorderWidth * 1.85 : layout().roleHexBorderWidth
        }
        stroke-linejoin="round"
      />
      <Show when={!props.compact}>
        <text
          x="0"
          y={layout().powerTitleBaselineY}
          fill="#000000"
          text-anchor="middle"
          font-family={FONT}
          font-size={String(layout().powerTitleFontSize)}
          font-weight="600"
        >
          {(meta()?.displayName ?? props.power).toUpperCase()}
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
      </Show>
      <Show when={glyphD()}>
        {(d) => (
          <path
            d={d()}
            fill="#000000"
            fill-rule="evenodd"
            transform={`translate(0 ${props.compact ? -18.5 : layout().powerGlyphCy}) scale(${props.compact ? layout().powerGlyphScale * 1.55 : layout().powerGlyphScale})`}
          />
        )}
      </Show>
    </svg>
  );
}
