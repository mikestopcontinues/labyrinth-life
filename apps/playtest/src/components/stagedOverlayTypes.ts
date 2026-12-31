import type { Facing, HexCoord, TilePos } from '@lablife/engine';

export type StagedHexOverlay =
  | {
      readonly kind: 'card';
      readonly coord: HexCoord;
      readonly confirmLabel: string;
      readonly canRotate: boolean;
      readonly onRotateLeft?: () => void;
      readonly onRotateRight?: () => void;
      readonly onConfirm: () => void;
      readonly onCancel: () => void;
    }
  | {
      readonly kind: 'deviance';
      readonly coord: HexCoord;
      readonly canRotateA?: boolean;
      readonly canRotateB?: boolean;
      readonly onRotateA: () => void;
      readonly onRotateB: () => void;
      readonly onConfirm: () => void;
      readonly onCancel: () => void;
    }
  | {
      readonly kind: 'tile';
      readonly pos: TilePos;
      readonly facing: Facing;
      readonly confirmLabel: string;
      readonly canFlip?: boolean;
      readonly onFlip: () => void;
      readonly onConfirm: () => void;
      readonly onCancel: () => void;
    };

export type TileHighlight = {
  readonly pos: TilePos;
  readonly kind: 'branch' | 'stealth' | 'explorer-start' | 'next-step' | 'dead-end' | 'void';
  readonly label?: string;
  readonly onSelect: () => void;
};

export type PlacementPreview = {
  readonly cardId: number;
  readonly coord: HexCoord;
  readonly rotation: 0 | 1 | 2 | 3 | 4 | 5;
};
