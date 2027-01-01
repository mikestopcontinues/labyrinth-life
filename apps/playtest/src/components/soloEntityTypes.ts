import type { WireExplorerState } from '@lablife/contract';
import type { HexCoord } from '@lablife/engine';

export type SoloEntityToken =
  | {
      readonly kind: 'hunter';
      readonly id: string;
      readonly coord: HexCoord;
      readonly pos: WireExplorerState;
      readonly gazeEdge: number;
      readonly stunned: boolean;
      readonly isCommandMoving?: boolean;
    }
  | {
      readonly kind: 'rival';
      readonly id: string;
      readonly coord: HexCoord;
      readonly pos: WireExplorerState;
      readonly spotlightEdge: number;
      readonly stunned: boolean;
      readonly isCommandMoving?: boolean;
    }
  | {
      readonly kind: 'patron';
      readonly id: string;
      readonly coord: HexCoord;
      readonly pos: WireExplorerState;
      readonly sightlineEdge: number;
      readonly isCommandMoving?: boolean;
    }
  | {
      readonly kind: 'partner';
      readonly id: string;
      readonly pos: WireExplorerState;
      readonly label: string;
      readonly active?: boolean;
    };

export type SoloSightlineBeam = {
  readonly id: string;
  readonly origin: HexCoord;
  readonly edge: number;
  readonly coords: readonly HexCoord[];
  readonly color: string;
  readonly stunned?: boolean;
};

export type SoloBoardEntities = {
  readonly tokens: readonly SoloEntityToken[];
  readonly beams: readonly SoloSightlineBeam[];
  readonly dangerCoords: readonly HexCoord[];
};
