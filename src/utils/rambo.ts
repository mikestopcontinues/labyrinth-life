// fns

export const mapToObj = <T extends string, U>(
  list: readonly T[],
  fn: (item: T) => U,
): Record<T, U> => {
  const entries = list.map((item): [T, U] => [item, fn(item)]);
  // Object.fromEntries widens keys to string even though every key in `list` is populated.
  // oxlint-disable-next-line typescript/no-unsafe-type-assertion
  return Object.fromEntries(entries) as Record<T, U>;
};

export type ObjIndex<T, U extends string | number | symbol = string> = Record<U, T>;
export const indexBy = <T, U extends string | number | symbol = string>(
  list: readonly T[],
  keyFn: keyof T | ((item: T) => U),
): ObjIndex<T, U> => {
  const obj: Partial<Record<U, T>> = {};
  const isFn = typeof keyFn === 'function';

  for (const item of list) {
    // Property key lookup matches caller-specified index key type U.
    // oxlint-disable-next-line typescript/no-unsafe-type-assertion
    const key: U = isFn ? keyFn(item) : (item[keyFn] as unknown as U);
    obj[key] = item;
  }

  // oxlint-disable-next-line typescript/no-unsafe-type-assertion
  return obj as Record<U, T>;
};

export type ObjGroup<T, U extends string | number | symbol = string> = Record<U, T[]>;
export const groupBy = <T, U extends string | number | symbol = string>(
  list: readonly T[],
  keyFn: keyof T | ((item: T) => U),
): ObjGroup<T, U> => {
  const obj: Partial<Record<U, T[]>> = {};
  const isFn = typeof keyFn === 'function';

  for (const item of list) {
    // Property key lookup matches caller-specified group key type U.
    // oxlint-disable-next-line typescript/no-unsafe-type-assertion
    const key: U = isFn ? keyFn(item) : (item[keyFn] as unknown as U);
    const group = obj[key];
    if (group) {
      group.push(item);
    } else {
      obj[key] = [item];
    }
  }

  // oxlint-disable-next-line typescript/no-unsafe-type-assertion
  return obj as Record<U, T[]>;
};

export const isNull = (value: unknown): value is null => {
  return value === null;
};

export const uniqueItems = <T>(items: readonly T[]): T[] => {
  return Array.from(new Set(items));
};

export const uniqueItemsBy = <T>(items: readonly T[], keyFn: (item: T) => unknown): T[] => {
  const seen = new Set<unknown>();
  const unique: T[] = [];

  for (const item of items) {
    const key = keyFn(item);
    if (!seen.has(key)) {
      seen.add(key);
      unique.push(item);
    }
  }

  return unique;
};

export const repeatTimes = <T>(times: number, fn: (i: number) => T): T[] => {
  return Array.from({ length: times }, (_, i) => fn(i));
};

export const isDefined = <T>(value: T | undefined): value is T => {
  return value !== undefined;
};

export const ensure = <T>(value: T | undefined, message = 'Value is undefined'): T => {
  if (value === undefined) {
    throw new Error(message);
  }
  return value;
};

export const sumItems = (arr: readonly number[]): number => {
  let acc = 0;

  for (const n of arr) {
    acc += n;
  }

  return acc;
};

type UnknownObj = Record<string, unknown>;
export const objKeys = <T extends UnknownObj>(obj: T): Array<keyof T> => {
  return Object.keys(obj);
};

export const descendSort = <T>(sortFn: (v: T) => number) => {
  return (a: T, b: T): number => {
    const aa = sortFn(a);
    const bb = sortFn(b);

    return aa > bb ? -1 : aa < bb ? 1 : 0;
  };
};

export const ascendSort = <T>(sortFn: (v: T) => number) => {
  return (a: T, b: T): number => {
    const aa = sortFn(a);
    const bb = sortFn(b);

    return aa > bb ? 1 : aa < bb ? -1 : 0;
  };
};

export const isNum = (x: unknown): x is number => {
  return typeof x === 'number';
};

export const once = <R>(fn: () => R): (() => R) => {
  let called = false;
  let value: R;

  return () => {
    if (!called) {
      value = fn();
      called = true;
    }
    return value;
  };
};
