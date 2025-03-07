// import

import { type MazeChipSelect } from 'db';

// types

export type Chip = MazeChipSelect;
export type ChipPattern = [Chip, Chip, Chip, Chip, Chip, Chip];
export type ChipPatternInc = Array<Chip | undefined>;
export type Spin = 0 | 1 | 2 | 3 | 4 | 5;

// fns

const isFullChipLoop = (card: ChipPatternInc): card is ChipPattern => {
  return card.length === 6;
};

const getPatternFreq = (card: ChipPattern): number => {
  let freq = 0;

  for (const chip of card) {
    freq += (10 ** chip.id);
  }

  return freq;
};

const normalizeLoop = (loop: ChipPattern): ChipPattern => {
  let leastId = Infinity;
  let leastIx = Infinity;

  for (const [i, chip] of loop.entries()) {
    if (!chip) {
      continue;
    }

    if (chip.id < leastId) {
      leastId = chip.id;
      leastIx = i;
    }
  }

  return loop.slice(leastIx)
    .concat(loop.slice(0, leastIx)) as ChipPattern;
};

const permuteMazeChips = (mazeChips: Chip[]): ChipLoop[] => {
  const freqs = new Map<number, ChipLoop[]>();
  const work: Array<ChipPatternInc> = [[]];

  while (work.length > 0) {
    const current = work.pop()!;

    if (isFullChipLoop(current)) {
      const freq = getPatternFreq(current);
      const loop = new ChipLoop(current);
      const found = freqs.get(freq) ?? [];

      if (found.some(l => l.equals(loop))) continue;

      freqs.set(freq, [...found, loop]);
      continue;
    }

    for (const chip of mazeChips) {
      if (!current.includes(chip)) {
        work.push([...current, chip]);
      }
    }
  }

  return Array.from(freqs.values()).flat();
};

// classes

export class ChipLoop {
  readonly id: number = 0;
  readonly pattern: ChipPattern;
  available = true;

  constructor(pattern: ChipPattern) {
    this.pattern = normalizeLoop(pattern);

    for (const [i, chip] of this.pattern.entries()) {
      this.id += chip.id * (10 ** i);
    }
  }

  equals(other: ChipLoop) {
    return this.id === other.id;
  }

  asSpin(spin: number): ChipPattern {
    return this.pattern.slice(spin)
      .concat(this.pattern.slice(0, spin)) as ChipPattern;
  }

  getSpin(chip: Chip): Spin | undefined {
    const ix = this.pattern.indexOf(chip);

    return ix === -1 ? undefined : ix as Spin;
  }
}

export class ChipTreeRoot {
  nodes = new Map<number, ChipTreeNode>();
  loops = new Set<ChipLoop>();

  constructor(loops: ChipLoop[] = []) {
    for (const loop of loops) {
      this.insertLoop(loop);
    }
  }

  findNode(pattern: ChipPatternInc): ChipTreeNode | undefined {
    const [first, ...rest] = pattern;

    if (!first) return;

    const node = this.nodes.get(first.id);
    if (!node) return;

    return node.findNode(rest) ?? node;
  }

  matchNodes(pattern: ChipPatternInc): ChipTreeNode[] {
    const nodes: ChipTreeNode[] = [];
    const [first, ...rest] = pattern;

    for (const node of this.nodes.values()) {
      if (!first || first === node.chip) {
        nodes.push(node);
        nodes.push(...node.matchNodes(rest));
      }
    }

    return nodes;
  }

  matchLoops(pattern: ChipPatternInc, available?: boolean): ChipLoop[] {
    const nodes = this.matchNodes(pattern);
    const loops = [];

    for (const node of nodes) {
      for (const l of node.loops.values()) {
        if (
          !(typeof available === 'undefined')
          || available === l.available
        ) {
          loops.push(l);
        }
      }
    }

    return loops;
  }

  insertNode(pattern: [Chip, ...Chip[]]): ChipTreeNode {
    const [first, ...rest] = pattern;

    const node = this.nodes.get(first.id) ?? new ChipTreeNode(pattern);
    this.nodes.set(first.id, node);

    if (!rest.length) return node;
    return node.insertNode(rest as [Chip, ...Chip[]]);
  }

  insertLoop(loop: ChipLoop) {
    const path = loop.pattern;

    for (let i = 0; i < path.length; i++) {
      const spinPattern = loop.asSpin(i);
      const node = this.insertNode(spinPattern);
      node.loops.add(loop);
    }
  }

  traverseNodes(fn: (node: ChipTreeNode) => void) {
    for (const node of this.nodes.values()) {
      fn(node);
      node.traverseNodes(fn);
    }
  }

  traverseLoops(fn: (loop: ChipLoop) => void) {
    this.traverseNodes(() => {
      for (const loop of this.loops) {
        fn(loop);
      }
    });
  }

  reset(): void {
    this.traverseLoops((l) => {
      l.available = true;
    });
  }
}

export class ChipTreeNode extends ChipTreeRoot {
  chip: Chip;
  chipPath: [Chip, ...Chip[]];

  constructor(chipPath: [Chip, ...Chip[]]) {
    super();
    this.chip = chipPath.at(-1)!;
    this.chipPath = chipPath;
  }
}

// export

export const createChipTree = (mazeChips: Chip[]) => {
  return new ChipTreeRoot(permuteMazeChips(mazeChips));
};
