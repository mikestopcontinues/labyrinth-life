import type { EdgeIdx } from '@lablife/engine';
import { Show } from 'solid-js';
import {
  ROLE_HEX_PATH,
  SANCTUARY_COBALT,
  SANCTUARY_COBALT_DEEP,
  SANCTUARY_CREST_OUTLINE,
  SANCTUARY_SHIELD_GLYPH,
} from './boardCraftGeometry';

export interface SanctuaryCrestProps {
  readonly isAnchor: boolean;
  readonly rotation: EdgeIdx;
}

/**
 * Integrated Sanctuary protection mark designed directly into the card's
 * Role Hexagon: a whisper-thin cobalt inner rim around the Role Hex edge and,
 * on the anchor card, a tailored cobalt-and-white faceted shield crest rotated
 * with the card so it always nests cleanly inside the Role Hex top crown above
 * line 1 of that card's role title across all 6 orientations.
 */
export function SanctuaryCrest(props: SanctuaryCrestProps) {
  const rotDeg = () => props.rotation * 60;
  return (
    <g transform={rotDeg() !== 0 ? `rotate(${rotDeg()})` : undefined}>
      {/* Subtle whisper-thin cobalt rim hugging the card's own Role Hexagon */}
      <path
        d={ROLE_HEX_PATH}
        transform="scale(0.955)"
        fill={props.isAnchor ? SANCTUARY_COBALT : 'none'}
        fill-opacity={props.isAnchor ? '0.035' : undefined}
        stroke={SANCTUARY_COBALT}
        stroke-width={props.isAnchor ? '1.9' : '1.45'}
        stroke-opacity={props.isAnchor ? '0.78' : '0.48'}
        stroke-dasharray={props.isAnchor ? undefined : '4.5 3.5'}
        stroke-linejoin="round"
      />

      <Show
        when={props.isAnchor}
        fallback={
          /* Quiet nested crown pip on surrounding ring cards */
          <path
            d="M 0 -37.2 L 2.7 -35.6 L 2.4 -33.7 C 2.2 -32.7 1.15 -32.1 0 -31.7 C -1.15 -32.1 -2.2 -32.7 -2.4 -33.7 L -2.7 -35.6 Z"
            fill={SANCTUARY_COBALT}
            fill-opacity="0.72"
            stroke="#ffffff"
            stroke-width="0.65"
            stroke-linejoin="round"
          />
        }
      >
        {/* Built-in cobalt crest medallion + crisp white shield nestled into Role Hex peak */}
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
      </Show>
    </g>
  );
}
