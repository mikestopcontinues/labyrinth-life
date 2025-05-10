// fns

export const mapToObj = <T extends string, U>(
  list: T[] | readonly T[],
  fn: (item: T) => U
): Record<T, U> => {
  const acc = {} as Record<T, U>;

  for (const item of list) {
    acc[item] = fn(item);
  }

  return acc;
};

export type ObjIndex<T, U extends string | number | symbol = string> = Record<U, T>;
export const indexBy = <T, U extends string | number | symbol = string>(
  list: T[],
  keyFn: keyof T | ((item: T) => U),
): ObjIndex<T, U> => {
  const obj = {} as Record<U, T>;
  const isFn = typeof keyFn === 'function';

  for (const item of list) {
    const key = isFn ? keyFn(item) : item[keyFn] as U;
    obj[key] = item;
  }

  return obj;
};

export type ObjGroup<T, U extends string | number | symbol = string> = Record<U, T[]>;
export const groupBy = <T, U extends string | number | symbol = string>(
  list: T[],
  keyFn: keyof T | ((item: T) => U),
): ObjGroup<T, U> => {
  const obj = {} as Record<U, T[]>;
  const isFn = typeof keyFn === 'function';

  for (const item of list) {
    const key = isFn ? keyFn(item) : item[keyFn] as U;

    if (!obj[key]) {
      obj[key] = [];
    }

    obj[key].push(item);
  }

  return obj;
};

export const isNull = (value: unknown): value is null => {
  return value === null;
};

export const uniqueItems = <T>(items: T[]): T[] => {
  return Array.from(new Set(items));
};

export const uniqueItemsBy = <T, U>(
  items: T[],
  keyFn: (item: T) => U,
): T[] => {
  const seen = new Set<U>();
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

export const repeatTimes = <T>(
  times: number,
  fn: (i: number) => T,
): T[] => {
  return Array.from({ length: times }, (_, i) => fn(i));
};

export const isDefined = <T>(value: T | undefined): value is T => {
  return value !== undefined;
};

export const ensure = <T>(
  value: T | undefined,
  message: string = 'Value is undefined',
): T => {
  if (value === undefined) {
    throw new Error(message);
  }
  return value;
};

export const sumItems = (arr: number[]): number => {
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
  return (a: T, b: T) => {
    const aa = sortFn(a);
    const bb = sortFn(b);

    return aa > bb ? -1 : aa < bb ? 1 : 0;
  };
};

export const ascendSort = <T>(sortFn: (v: T) => number) => {
  return (a: T, b: T) => {
    const aa = sortFn(a);
    const bb = sortFn(b);

    return aa > bb ? 1 : aa < bb ? -1 : 0;
  };
};

export const isNum = (x: unknown): x is number => {
  return typeof x === 'number';
};

export const once = <
  T extends (...args: never[]) => R,
  R,
>(fn: T): T => {
  const cache: { value?: R } = {};

  return (() => {
    if (cache?.value) {
      return cache.value;
    }

    cache.value = fn();
    return cache.value;
  }) as T;
};
