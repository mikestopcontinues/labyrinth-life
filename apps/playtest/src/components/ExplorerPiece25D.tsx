import { createMemo, For, Show } from 'solid-js';
import {
  ACTIVE_CHEVRON_HALO_POINTS,
  buildExtrudedPawnGeometry,
  computePieceParallaxOffset,
  SANCTUARY_COBALT,
  SHIELDED_CHEVRON_HALO_POINTS,
} from './boardCraftGeometry';

export interface ExplorerPiece25DProps {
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

/**
 * Pure-SVG sculpted 2.5D lacquered tabletop directional pawn with:
 * - ground contact shadow & cell-locked base footprint
 * - painter-sorted extruded side walls with top-left key lighting
 * - 2-facet beveled top face + hairline dark/specular edges (zero fat white borders)
 * - pan-aware perspective parallax clamped smoothly to keep pieces on their cell
 * - shape-matched chevron active & shield halos (zero circular rings around triangles)
 */
export function ExplorerPiece25D(props: ExplorerPiece25DProps) {
  const parallax = createMemo(() =>
    computePieceParallaxOffset(props.screenX, props.screenY, props.vpW, props.vpH, props.isActive),
  );

  const geom = createMemo(() =>
    buildExtrudedPawnGeometry(
      props.color,
      props.angleDeg,
      parallax().px,
      parallax().py,
      props.scale ?? 1,
    ),
  );

  const groupOpacity = () => {
    if (props.hidden) return '0';
    if (props.isPreview) return '0.9';
    return '1';
  };

  return (
    <g
      transform={`translate(${props.x.toFixed(2)} ${props.y.toFixed(2)})`}
      style={{
        opacity: groupOpacity(),
        transition: 'opacity 180ms ease',
      }}
      pointer-events="none"
      data-explorer-hidden={props.hidden ? 'true' : undefined}
    >
      {/* Grounded contact shadow resting directly on the stepping stone */}
      <polygon
        points={geom().basePoints}
        transform={`translate(${parallax().shadowDx.toFixed(2)} ${parallax().shadowDy.toFixed(2)})`}
        fill="oklch(0.11 0.005 180)"
        fill-opacity={String(parallax().shadowOpacity)}
      />

      {/* Shape-matched dashed chevron halo when shielded / protected in Sanctuary */}
      <Show when={props.isShielded}>
        <g transform={`rotate(${props.angleDeg})`} data-explorer-shield={props.shieldDataPlayerId}>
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
      </Show>

      {/* Shape-matched active directional halo anchored flush to the pawn base (never a circle!) */}
      <Show when={props.isActive}>
        <g transform={`rotate(${props.angleDeg})`}>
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
            stroke={props.color}
            stroke-width="1.6"
            stroke-linejoin="round"
          />
        </g>
      </Show>

      {/* Subtle grounded base rim anchoring pawn strictly to cell centroid */}
      <polygon
        points={geom().basePoints}
        fill={`color-mix(in oklch, ${props.color} 42%, #0e0e11)`}
        stroke={geom().edgeStroke}
        stroke-width="0.6"
        stroke-linejoin="round"
      />

      {/* Painter-sorted extruded 2.5D side-wall facets */}
      <For each={geom().walls}>
        {(wall) => (
          <path
            d={wall.d}
            fill={wall.fill}
            stroke={geom().edgeStroke}
            stroke-width="0.45"
            stroke-linejoin="round"
          />
        )}
      </For>

      {/* Raised sculpted 2-facet beveled top face + hairline specular ridge */}
      <polygon points={geom().leftRidgePoints} fill={geom().leftFaceFill} />
      <polygon points={geom().rightRidgePoints} fill={geom().rightFaceFill} />
      <path
        d={geom().ridgeLineD}
        fill="none"
        stroke={geom().ridgeHighlight}
        stroke-width="0.6"
        stroke-linecap="round"
        opacity="0.82"
      />
      <polygon
        points={geom().topPoints}
        fill="none"
        stroke={geom().edgeStroke}
        stroke-width="0.75"
        stroke-linejoin="round"
      />
    </g>
  );
}
