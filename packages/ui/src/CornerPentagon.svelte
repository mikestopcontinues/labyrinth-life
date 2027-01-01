<script lang="ts">
  import { CANONICAL_INK_COLOR, getPowerThemeMeta, STANDARD_CARD_LAYOUT } from '@lablife/contract';
  import styles from './CornerPentagon.module.css';
  import type { CornerPentagonProps } from './types';

  const FONT = 'Avenir, "Century Gothic", sans-serif';
  const TEXT_SEP = ' ';
  const layout = STANDARD_CARD_LAYOUT;

  let {
    power,
    iconPath,
    selected = false,
    compact = false,
    ariaLabel,
  }: CornerPentagonProps = $props();

  const meta = $derived(getPowerThemeMeta(power));
  const glyphD = $derived(iconPath ?? meta?.iconPath ?? '');
  const label = $derived(ariaLabel ?? `${meta?.displayName ?? power} corner pentagon`);
  const titleText = $derived((meta?.displayName ?? power).toUpperCase());
  const blurbText = $derived((meta?.blurb ?? '').toLowerCase());
  const glyphTransform = $derived(
    `translate(0 ${String(compact ? -18.5 : layout.powerGlyphCy)}) scale(${String(
      compact ? layout.powerGlyphScale * 1.55 : layout.powerGlyphScale,
    )})`,
  );
</script>

<svg
  class={styles.svg}
  viewBox="-42 -42 84 48"
  xmlns="http://www.w3.org/2000/svg"
  role="img"
  aria-label={label}
>
  <path
    d={layout.powerStandalonePentagonPath}
    fill={meta?.hex ?? '#dddddd'}
    stroke={selected ? '#1b5e7a' : CANONICAL_INK_COLOR}
    stroke-width={selected ? layout.roleHexBorderWidth * 1.85 : layout.roleHexBorderWidth}
    stroke-linejoin="round"
  />
  {#if !compact}
    <text
      x="0"
      y={layout.powerTitleBaselineY}
      fill={CANONICAL_INK_COLOR}
      text-anchor="middle"
      font-family={FONT}
      font-size={String(layout.powerTitleFontSize)}
      font-weight="600"
    >
      {titleText}
    </text>
    {TEXT_SEP}
    <text
      x="0"
      y={layout.powerBlurbBaselineY}
      fill={CANONICAL_INK_COLOR}
      text-anchor="middle"
      font-family={FONT}
      font-size={String(layout.powerBlurbFontSize)}
    >
      {blurbText}
    </text>
  {/if}
  {#if glyphD}
    <path d={glyphD} fill={CANONICAL_INK_COLOR} fill-rule="evenodd" transform={glyphTransform} />
  {/if}
</svg>
