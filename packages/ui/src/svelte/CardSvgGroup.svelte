<script lang="ts">
  import {
    CANONICAL_CORRIDOR_COLOR,
    CANONICAL_INK_COLOR,
    corridorsForKey,
    getPowerThemeMeta,
    getStaticCardCorridorPaths,
    STANDARD_CARD_LAYOUT,
  } from '@lablife/contract';
  import styles from '../CardSvg.module.css';
  import { svgButtonAttrs } from './svgButtonAttrs';
  import type { CardHighlight, CardSvgGroupProps } from './types';

  const FONT = 'Avenir, "Century Gothic", sans-serif';
  const layout = STANDARD_CARD_LAYOUT;
  const COMBINED_GUSSET_PATH = layout.powerShoulderGussetPaths.join(' ');

  function highlightRingClass(kind: CardHighlight | null | undefined): string {
    switch (kind) {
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
    return kind satisfies never;
  }

  let {
    roleText,
    powers,
    clipId,
    sharedClipPrefix,
    corridors,
    rotation = 0,
    roleSpin = 0,
    iconOverrides,
    titleOverrides,
    blurbOverrides,
    showIcons = true,
    corridorFill = CANONICAL_CORRIDOR_COLOR,
    ghost = false,
    dimmed = false,
    highlight = null,
    stackCount = 0,
    ariaLabel,
    onClick,
    shouldIgnoreClick,
  }: CardSvgGroupProps = $props();

  const autoId = $props.id();

  const rotDeg = $derived(rotation * 60);
  const tiles = $derived(corridors ?? corridorsForKey(`${roleText}:${powers.join(',')}`));
  const corridorPaths = $derived(getStaticCardCorridorPaths(tiles));
  const roleLines = $derived(
    roleText
      .split('\n')
      .map((line) => line.trim())
      .filter(Boolean),
  );
  const orderedPowers = $derived.by(() => {
    const p0 = (powers[0] ?? 'lust').toLowerCase();
    const p1 = (powers[1] ?? 'deviance').toLowerCase();
    return roleSpin === 0 ? ([p0, p1] as const) : ([p1, p0] as const);
  });

  const safeId = $derived((clipId ?? autoId).replaceAll(/[^a-zA-Z0-9_-]/g, '-'));
  const innerClipId = $derived(sharedClipPrefix ? `${sharedClipPrefix}-in` : `ll-in-${safeId}`);
  const trimClipId = $derived(sharedClipPrefix ? `${sharedClipPrefix}-trim` : `ll-trim-${safeId}`);

  const cornerItems = $derived.by(() =>
    layout.cornerVertices.map((pt, idx) => {
      const powerName = orderedPowers[idx % 2] ?? 'lust';
      const meta = getPowerThemeMeta(powerName);
      return {
        key: `${idx}-${powerName}`,
        transform: `translate(${String(pt[0])} ${String(pt[1])}) rotate(${String(150 + idx * 60)})`,
        fill: meta?.hex ?? '#dddddd',
        title: (titleOverrides?.[powerName] ?? meta?.displayName ?? powerName).toUpperCase(),
        blurb: blurbOverrides?.[powerName] ?? (meta?.blurb ?? '').toLowerCase(),
        iconD: showIcons ? (iconOverrides?.[powerName] ?? meta?.iconPath ?? '') : '',
      };
    }),
  );

  const groupClass = $derived(
    [
      styles.cardSvgGroup,
      ghost ? styles.isGhost : '',
      dimmed ? styles.isDimmed : '',
      highlight === 'target' ? styles.isTarget : '',
    ]
      .filter(Boolean)
      .join(' '),
  );

  const interactiveAttrs = $derived(
    onClick
      ? svgButtonAttrs({
          label: ariaLabel,
          onActivate: () => onClick?.(),
          shouldIgnoreClick,
        })
      : {},
  );
</script>

<g class={groupClass} {...interactiveAttrs}>
  {#if !sharedClipPrefix}
    <defs>
      <clipPath id={innerClipId}>
        <path d={layout.innerMaskPath} />
      </clipPath>
      <clipPath id={trimClipId}>
        <path d={layout.trimOuterPath} />
      </clipPath>
    </defs>
  {/if}

  <g transform={rotDeg !== 0 ? `rotate(${String(rotDeg)})` : undefined}>
    <g clip-path={`url(#${trimClipId})`}>
      <path d={layout.trimOuterPath} fill={CANONICAL_INK_COLOR} />
      <path d={layout.innerMaskPath} fill="#ffffff" />

      <g clip-path={`url(#${innerClipId})`}>
        {#each corridorPaths as d, i (`${i}-${d}`)}
          <path {d} fill={corridorFill} />
        {/each}

        <path
          d={layout.roleHexPath}
          fill="#ffffff"
          stroke={CANONICAL_INK_COLOR}
          stroke-width={layout.roleHexBorderWidth}
          stroke-linejoin="round"
        />

        {#each roleLines as line, idx (`${idx}-${line}`)}
          <text
            x="0"
            y={
              (idx - (roleLines.length - 1) / 2) * layout.roleLineHeight + layout.roleBaselineShift
            }
            fill={CANONICAL_INK_COLOR}
            text-anchor="middle"
            font-family={FONT}
            font-size={String(layout.roleFontSize)}
          >
            {line}
          </text>
        {/each}

        {#each cornerItems as item (item.key)}
          <g transform={item.transform}>
            <path
              d={layout.powerPentagonPath}
              fill={item.fill}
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
              {item.title}
            </text>
            <text
              x="0"
              y={layout.powerBlurbBaselineY}
              fill={CANONICAL_INK_COLOR}
              text-anchor="middle"
              font-family={FONT}
              font-size={String(layout.powerBlurbFontSize)}
            >
              {item.blurb}
            </text>
            {#if item.iconD}
              <path
                d={item.iconD}
                fill={CANONICAL_INK_COLOR}
                fill-rule="evenodd"
                transform={`translate(0 ${String(layout.powerGlyphCy)}) scale(${String(layout.powerGlyphScale)})`}
              />
            {/if}
          </g>
        {/each}
      </g>

      <path
        d={layout.frontBorderPath}
        fill="none"
        stroke={CANONICAL_INK_COLOR}
        stroke-width={layout.frontStrokeWidth}
        stroke-linejoin="round"
      />
    </g>
  </g>

  {#if highlight}
    <path
      d={layout.trimOuterPath}
      fill="none"
      class={`${styles.cardHighlightRing ?? ''} ${highlightRingClass(highlight)}`}
      pointer-events="none"
    />
  {/if}

  {#if stackCount > 0}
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
        +{stackCount + 1}
      </text>
    </g>
  {/if}
</g>
