// import

import type { Joint } from 'db';
import { type MazeSelect, type LayoutCardSelect, joints, jointToDirs, HEX_JOINTS } from 'db';
import { defineHex, Grid, Orientation } from 'honeycomb-grid';
import { type Chip, type ChipLoop, type ChipLoopInc, type Spin } from 'maze/chipLoopRegistry';

// fns

const spinChipLoop = (loop: ChipLoop, spin: Spin): ChipLoop => {
  return loop.slice(spin).concat(loop.slice(0, spin)) as ChipLoop;
};

// classes

export class MazeCardHex extends defineHex({
  orientation: Orientation.FLAT,
}) {
  grid!: MazeCardGrid;
  maze!: MazeSelect;
  layout!: LayoutCardSelect;

  private joints = new Map<Joint, Chip>();

  loop: ChipLoop | undefined;
  spin: Spin | undefined;

  static create(
    grid: MazeCardGrid,
    maze: MazeSelect,
    layout: LayoutCardSelect,
  ) {
    const hex = new MazeCardHex({
      q: layout.qrs_q,
      r: layout.qrs_r,
      s: layout.qrs_s,
    });

    hex.grid = grid;
    hex.maze = maze;
    hex.layout = layout;

    return hex;
  }

  setChipLoop(loop: ChipLoop, spin: Spin) {
    this.loop = loop;
    this.spin = spin;
  }

  getJoint(joint: Joint): Chip | undefined {
    if (this.loop && this.spin !== undefined) {
      return spinChipLoop(this.loop, this.spin).at(joints.indexOf(joint));
    }

    return this.joints.get(joint);
  }

  getChipPattern(): ChipLoopInc {
    const pattern = Array.from(
      { length: HEX_JOINTS },
      () => undefined,
    ) as ChipLoopInc;

    for (const [i, joint] of joints.entries()) {
      if (this.getJoint(joint)) {
        pattern[i] = this.getJoint(joint);
        continue;
      }

      for (const [dir, j] of jointToDirs(joint)) {
        const found = this.grid
          .neighborOf(this, dir, { allowOutside: false })
          ?.getJoint(j);
        if (!found) continue;

        this.joints.set(joint, found);
        break;
      }

      pattern[i] = this.getJoint(joint);
    }

    return pattern;
  }

  reset() {
    this.loop = undefined;
    this.spin = undefined;
  }
}

export class MazeCardGrid extends Grid<MazeCardHex> {
  reset() {
    this.forEach(hex => hex.reset());
  }
}
