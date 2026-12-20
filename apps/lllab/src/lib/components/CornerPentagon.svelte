<script lang="ts">
  import { computeCardNLayoutMetrics } from '$lib/domain/cardLayout';
  import { CANONICAL_POWER_META } from '$lib/domain/cardTheme';

  interface Props {
    power: string;
    iconPath?: string;
    microRoundScale?: number;
    selected?: boolean;
    compact?: boolean;
    ariaLabel?: string;
  }

  let {
    power,
    iconPath,
    microRoundScale = 1,
    selected = false,
    compact = false,
    ariaLabel,
  }: Props = $props();

  const layout = $derived(
    computeCardNLayoutMetrics({
      outerRadius: 100,
      innerRadius: 93.333333,
      microRoundScale,
    }),
  );
  const meta = $derived(CANONICAL_POWER_META[power.toLowerCase()]);
  const glyphD = $derived(iconPath ?? meta?.iconPath ?? '');
  const font = 'Avenir, "Century Gothic", sans-serif';
</script>

<svg
  class="pent-svg"
  class:is-selected={selected}
  viewBox="-42 -42 84 48"
  xmlns="http://www.w3.org/2000/svg"
  role="img"
  aria-label={ariaLabel ?? `${meta?.displayName ?? power} corner pentagon`}
>
  <path
    d={layout.powerStandalonePentagonPath}
    fill={meta?.hex ?? '#dddddd'}
    stroke={selected ? '#1b5e7a' : '#000000'}
    stroke-width={selected ? layout.roleHexBorderWidth * 1.85 : layout.roleHexBorderWidth}
    stroke-linejoin="round"
  />
  {#if !compact}
    <text
      x="0"
      y={layout.powerTitleBaselineY}
      fill="#000000"
      text-anchor="middle"
      font-family={font}
      font-size={layout.powerTitleFontSize}
      font-weight="600"
    >
      {(meta?.displayName ?? power).toUpperCase()}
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
  {/if}
  {#if glyphD}
    <path
      d={glyphD}
      fill="#000000"
      fill-rule="evenodd"
      transform="translate(0 {compact ? -18.5 : layout.powerGlyphCy}) scale({compact ? layout.powerGlyphScale * 1.55 : layout.powerGlyphScale})"
    />
  {/if}
</svg>

<style>
  .pent-svg {
    display: block;
    width: 100%;
    height: auto;
  }
</style>
