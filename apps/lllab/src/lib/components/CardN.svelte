<script lang="ts">
  import {
    buildCardCorridorSvgData,
    computeCardNLayoutMetrics,
    type TileType,
  } from '$lib/domain/cardLayout';
  import { CANONICAL_POWER_META, corridorsForKey } from '$lib/domain/cardTheme';

  interface Props {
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

  let {
    roleText,
    powers,
    clipId,
    corridors,
    microRoundScale = 1,
    iconOverrides = {},
    showHighlight = false,
    className = '',
    ariaLabel,
  }: Props = $props();

  const layout = $derived(
    computeCardNLayoutMetrics({
      outerRadius: 100,
      innerRadius: 93.333333,
      microRoundScale,
    }),
  );

  const tiles = $derived(corridors ?? corridorsForKey(`${roleText}:${powers.join(',')}`));
  const tileData = $derived(
    buildCardCorridorSvgData(tiles, layout.innerRadius, layout.microRoundScale),
  );

  const lines = $derived(
    roleText
      .split('\n')
      .map((l) => l.trim())
      .filter(Boolean),
  );

  const fontSize = $derived.by(() => {
    const longest = Math.max(1, ...lines.map((l) => l.length));
    let scale = 1;
    if (lines.length >= 5) scale *= 0.84;
    else if (lines.length === 4) scale *= 0.92;
    if (longest >= 14) scale *= 0.82;
    else if (longest >= 12) scale *= 0.9;
    return layout.roleFontSize * scale;
  });

  const lineHeight = $derived(fontSize * 1.125);
  const p0 = $derived((powers[0] ?? 'lust').toLowerCase());
  const p1 = $derived((powers[1] ?? 'deviance').toLowerCase());
  const ordered = $derived([p0, p1] as const);
  const font = 'Avenir, "Century Gothic", sans-serif';
  const safeId = $derived(clipId.replace(/[^a-zA-Z0-9_-]/g, '-'));
</script>

<svg
  class="card-n-svg {className}"
  viewBox="-106 -94 212 188"
  xmlns="http://www.w3.org/2000/svg"
  role="img"
  aria-label={ariaLabel ?? `${roleText.replaceAll('\n', ' ')} (${p0}, ${p1})`}
>
  <defs>
    <clipPath id="cn-in-{safeId}">
      <path d={layout.innerMaskPath} />
    </clipPath>
    <clipPath id="cn-trim-{safeId}">
      <path d={layout.trimOuterPath} />
    </clipPath>
  </defs>

  <g clip-path="url(#cn-trim-{safeId})">
    <path d={layout.trimOuterPath} fill="#000000" />
    <path d={layout.innerMaskPath} fill="#ffffff" />

    <g clip-path="url(#cn-in-{safeId})">
      {#each tileData.paths as d, ti (ti)}
        <path {d} fill="oklch(66% 0.005 180)" />
      {/each}

      {#each tileData.allWhiteLines as seg, li (li)}
        <line
          x1={seg[0][0]}
          y1={seg[0][1]}
          x2={seg[1][0]}
          y2={seg[1][1]}
          stroke="#ffffff"
          stroke-width={layout.dividerStrokeWidth}
          stroke-linecap="round"
        />
      {/each}

      <path
        d={layout.roleHexPath}
        fill="#ffffff"
        stroke="#000000"
        stroke-width={layout.roleHexBorderWidth}
        stroke-linejoin="round"
      />

      {#each lines as line, idx (idx)}
        {@const cy = (idx - (lines.length - 1) / 2) * lineHeight + fontSize * 0.2}
        <text
          x="0"
          y={cy}
          fill="#000000"
          text-anchor="middle"
          font-family={font}
          font-size={fontSize}
        >
          {line}
        </text>
      {/each}

      {#each layout.cornerVertices as pt, idx (idx)}
        {@const pName = ordered[idx % 2] ?? 'lust'}
        {@const meta = CANONICAL_POWER_META[pName]}
        {@const iconD = iconOverrides[pName] ?? meta?.iconPath ?? ''}
        <g transform="translate({pt[0]} {pt[1]}) rotate({150 + idx * 60})">
          <path
            d={layout.powerPentagonPath}
            fill={meta?.hex ?? '#dddddd'}
            stroke="#000000"
            stroke-width={layout.roleHexBorderWidth}
            stroke-linejoin="round"
          />
          {#each layout.powerShoulderGussetPaths as gd, gi (gi)}
            <path d={gd} fill="#000000" />
          {/each}
          <text
            x="0"
            y={layout.powerTitleBaselineY}
            fill="#000000"
            text-anchor="middle"
            font-family={font}
            font-size={layout.powerTitleFontSize}
            font-weight="600"
          >
            {(meta?.displayName ?? pName).toUpperCase()}
          </text>
          <text
            x="0"
            y={layout.powerBlurbBaselineY}
            fill="#000000"
            text-anchor="middle"
            font-family={font}
            font-size={layout.powerBlurbFontSize}
          >
            {(meta?.blurb ?? '').toLowerCase()}
          </text>
          {#if iconD}
            <path
              d={iconD}
              fill="#000000"
              fill-rule="evenodd"
              transform="translate(0 {layout.powerGlyphCy}) scale({layout.powerGlyphScale})"
            />
          {/if}
        </g>
      {/each}
    </g>

    <path
      d={layout.frontBorderPath}
      fill="none"
      stroke="#000000"
      stroke-width={layout.frontStrokeWidth}
      stroke-linejoin="round"
    />
  </g>

  {#if showHighlight}
    <path
      d={layout.trimOuterPath}
      fill="none"
      stroke="#1b5e7a"
      stroke-width="3.2"
      pointer-events="none"
    />
  {/if}
</svg>

<style>
  .card-n-svg {
    display: block;
    width: 100%;
    height: auto;
  }
</style>
