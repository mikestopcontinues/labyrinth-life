// import

import { sumItems, objKeys, descendSort, ascendSort, isNum } from './rambo';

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
  items: T[],
  weightFn: (item: T) => number | null,
  opts: WeightedSortOpts = {},
): T[] {
  const dirFn = opts?.descend ? descendSort : ascendSort;

  return items
    .map(item => [weightFn(item), item] as [number, T])
    .filter(([w]) => typeof w === 'number')
    .sort(dirFn(([w, item]) => w))
    .map(([, item]) => item);
}

export function multiWeightedSort<T, U extends Weights>(
  items: T[],
  weights: U,
  weightFn: (item: T) => U,
  opts: WeightedSortOpts = {},
): T[] {
  const dirFn = opts?.descend ? descendSort : ascendSort;
  const keys = objKeys(weights);

  return items.sort(dirFn((item: T) => {
    const weighted = weightFn(item);

    return keys.reduce<number>((acc, key) => {
      return acc + (
        (weighted[key] as number) * (weights[key] as number)
      );
    }, 0);
  }));
}

export function weightedPick<T>(
  values: T[],
  weightFn: number[] | ((item: T) => number),
  opts: WeightedPickOpts = {},
): WeightedPicker<T> {
  const { unique = false, random = Math.random } = opts;
  const weights: number[] = typeof weightFn === 'function'
    ? values.map(v => weightFn(v))
    : weightFn;
  let total = sumItems(weights);

  const resolve = (i: number) => {
    if (unique) {
      total -= weights[i] as number;
      weights[i] = 0;
    }

    if (values[i]) {
      pick.values -= 1;

      return values[i] as number;
    }

    return null;
  };

  const pick = () => {
    if (unique && !pick.values) {
      return null;
    }

    const res = weights.slice().reduce<T | number | null>((acc, w, i, arr) => {
      const val = (acc as number) - w;

      if (val < 0) {
        arr.splice(1);

        return resolve(i);
      }

      return val;
    }, random() * total);

    return isNum(res) ? null : res;
  };

  pick.values = values.length;

  return pick;
}
