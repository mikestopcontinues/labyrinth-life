<script lang="ts">
  import type { EdgeIdx } from '@lablife/engine';
  import {
    ROLE_HEX_PATH,
    SANCTUARY_COBALT,
    SANCTUARY_COBALT_DEEP,
    SANCTUARY_CREST_OUTLINE,
    SANCTUARY_SHIELD_GLYPH,
  } from './boardCraftGeometry';

  interface Props {
    readonly isAnchor: boolean;
    readonly rotation: EdgeIdx;
  }

  let { isAnchor, rotation }: Props = $props();

  const rotDeg = $derived(rotation * 60);
</script>

<g transform={rotDeg !== 0 ? `rotate(${String(rotDeg)})` : undefined}>
  <path
    d={ROLE_HEX_PATH}
    transform="scale(0.955)"
    fill={isAnchor ? SANCTUARY_COBALT : 'none'}
    fill-opacity={isAnchor ? '0.035' : undefined}
    stroke={SANCTUARY_COBALT}
    stroke-width={isAnchor ? '1.9' : '1.45'}
    stroke-opacity={isAnchor ? '0.78' : '0.48'}
    stroke-dasharray={isAnchor ? undefined : '4.5 3.5'}
    stroke-linejoin="round"
  />

  {#if isAnchor}
    <path
      d={SANCTUARY_CREST_OUTLINE}
      transform="translate(0 0.85)"
      fill="oklch(0.11 0.005 180 / 18%)"
    />
    <path
      d={SANCTUARY_CREST_OUTLINE}
      fill={SANCTUARY_COBALT}
      stroke={SANCTUARY_COBALT_DEEP}
      stroke-width="0.75"
      stroke-linejoin="round"
    />
    <path d={SANCTUARY_SHIELD_GLYPH} fill="#ffffff" />
  {:else}
    <path
      d="M 0 -37.2 L 2.7 -35.6 L 2.4 -33.7 C 2.2 -32.7 1.15 -32.1 0 -31.7 C -1.15 -32.1 -2.2 -32.7 -2.4 -33.7 L -2.7 -35.6 Z"
      fill={SANCTUARY_COBALT}
      fill-opacity="0.72"
      stroke="#ffffff"
      stroke-width="0.65"
      stroke-linejoin="round"
    />
  {/if}
</g>
