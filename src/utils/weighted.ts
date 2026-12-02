// import

import { sumItems, objKeys, descendSort, ascendSort } from './rambo';

// types

type Weights = Record<string, number>;

type WeightedSortOpts = {
  descend?: boolean;
};

type WeightedPickOpts = {
  unique?: boolean;
  random?: typeof Math.random;
};

interface WeightedPicker<T> {
  (): T | null;
  values: number;
}

// export

export function weightedSort<T>(
  items: readonly T[],
  weightFn: (item: T) => number | null,
  opts: WeightedSortOpts = {},
): T[] {
  const dirFn = opts.descend ? descendSort : ascendSort;
  const weighted: Array<[number, T]> = [];

  for (const item of items) {
    const weight = weightFn(item);
    if (typeof weight === 'number') {
      weighted.push([weight, item]);
    }
  }

  return weighted.toSorted(dirFn(([w]) => w)).map(([, item]) => item);
}

export function multiWeightedSort<T, U extends Weights>(
  items: readonly T[],
  weights: U,
  weightFn: (item: T) => U,
  opts: WeightedSortOpts = {},
): T[] {
  const dirFn = opts.descend ? descendSort : ascendSort;
  const keys = objKeys(weights);

  const scored = items.map((item): [number, T] => {
    const itemWeights = weightFn(item);
    let score = 0;

    for (const key of keys) {
      score += (itemWeights[key] ?? 0) * (weights[key] ?? 0);
    }

    return [score, item];
  });

  return scored.toSorted(dirFn(([score]) => score)).map(([, item]) => item);
}

export function weightedPick<T>(
  values: readonly T[],
  weightFn: readonly number[] | ((item: T) => number),
  opts: WeightedPickOpts = {},
): WeightedPicker<T> {
  const { unique = false, random = Math.random } = opts;
  const weights: number[] =
    typeof weightFn === 'function' ? values.map((v) => weightFn(v)) : [...weightFn];
  let total = sumItems(weights);

  const pick = (): T | null => {
    if (unique && !pick.values) {
      return null;
    }

    let target = random() * total;

    for (let i = 0; i < weights.length; i++) {
      const weight = weights[i]!;
      target -= weight;

      if (target < 0) {
        if (unique) {
          total -= weight;
          weights[i] = 0;
        }

        pick.values -= 1;
        return values[i]!;
      }
    }

    return null;
  };

  pick.values = values.length;

  return pick;
}
