<script lang="ts">
  import {
    ACTIVE_CHEVRON_HALO_POINTS,
    buildExtrudedPawnGeometry,
    computePieceParallaxOffset,
    SANCTUARY_COBALT,
    SHIELDED_CHEVRON_HALO_POINTS,
  } from './boardCraftGeometry';

  interface Props {
    readonly x: number;
    readonly y: number;
    readonly angleDeg: number;
    readonly color: string;
    readonly isActive: boolean;
    readonly isShielded?: boolean;
    readonly isPreview?: boolean;
    readonly hidden?: boolean;
    readonly scale?: number;
    readonly shieldDataPlayerId?: number;
    readonly screenX: number;
    readonly screenY: number;
    readonly vpW: number;
    readonly vpH: number;
  }

  let {
    x,
    y,
    angleDeg,
    color,
    isActive,
    isShielded = false,
    isPreview = false,
    hidden = false,
    scale = 1,
    shieldDataPlayerId,
    screenX,
    screenY,
    vpW,
    vpH,
  }: Props = $props();

  const parallax = $derived(computePieceParallaxOffset(screenX, screenY, vpW, vpH, isActive));
  const geom = $derived(
    buildExtrudedPawnGeometry(color, angleDeg, parallax.px, parallax.py, scale),
  );
  const groupOpacity = $derived(hidden ? '0' : isPreview ? '0.9' : '1');
</script>

<g
  transform={`translate(${x.toFixed(2)} ${y.toFixed(2)})`}
  style:opacity={groupOpacity}
  style:transition="opacity 180ms ease"
  pointer-events="none"
  data-explorer-hidden={hidden ? 'true' : undefined}
>
  <polygon
    points={geom.basePoints}
    transform={`translate(${parallax.shadowDx.toFixed(2)} ${parallax.shadowDy.toFixed(2)})`}
    fill="oklch(0.11 0.005 180)"
    fill-opacity={String(parallax.shadowOpacity)}
  />

  {#if isShielded}
    <g transform={`rotate(${String(angleDeg)})`} data-explorer-shield={shieldDataPlayerId}>
      <polygon
        points={SHIELDED_CHEVRON_HALO_POINTS}
        fill="none"
        stroke="#ffffff"
        stroke-width="2.4"
        stroke-linejoin="round"
        opacity="0.88"
      />
      <polygon
        points={SHIELDED_CHEVRON_HALO_POINTS}
        fill="none"
        stroke={SANCTUARY_COBALT}
        stroke-width="1.4"
        stroke-dasharray="3.2 2.4"
        stroke-linejoin="round"
      />
    </g>
  {/if}

  {#if isActive}
    <g transform={`rotate(${String(angleDeg)})`}>
      <polygon
        points={ACTIVE_CHEVRON_HALO_POINTS}
        fill="none"
        stroke="oklch(1 0 0 / 88%)"
        stroke-width="2.9"
        stroke-linejoin="round"
      />
      <polygon
        points={ACTIVE_CHEVRON_HALO_POINTS}
        fill="none"
        stroke={color}
        stroke-width="1.6"
        stroke-linejoin="round"
      />
    </g>
  {/if}

  <polygon
    points={geom.basePoints}
    fill={`color-mix(in oklch, ${color} 42%, #0e0e11)`}
    stroke={geom.edgeStroke}
    stroke-width="0.6"
    stroke-linejoin="round"
  />

  {#each geom.walls as wall, i (`${i}-${wall.fill}`)}
    <path
      d={wall.d}
      fill={wall.fill}
      stroke={geom.edgeStroke}
      stroke-width="0.45"
      stroke-linejoin="round"
    />
  {/each}

  <polygon points={geom.leftRidgePoints} fill={geom.leftFaceFill} />
  <polygon points={geom.rightRidgePoints} fill={geom.rightFaceFill} />
  <path
    d={geom.ridgeLineD}
    fill="none"
    stroke={geom.ridgeHighlight}
    stroke-width="0.6"
    stroke-linecap="round"
    opacity="0.82"
  />
  <polygon
    points={geom.topPoints}
    fill="none"
    stroke={geom.edgeStroke}
    stroke-width="0.75"
    stroke-linejoin="round"
  />
</g>
