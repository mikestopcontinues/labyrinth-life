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

export const indexBy = <T, U extends string | number>(
  list: T[],
  fn: (item: T) => U,
): Record<U, T> => {
  const obj = {} as Record<U, T>;

  for (const item of list) {
    const key = fn(item);
    obj[key] = item;
  }

  return obj;
};

export const randomItem = <T extends unknown[]>(
  list: T,
): T[number] | undefined => {
  return list[Math.floor(Math.random() * list.length)];
};

export const removeItems = <T>(
  index: number,
  count: number,
  items: T[],
): T[] => {
  const result = items.slice();
  result.splice(index, count);
  return result;
};

export const isNull = (value: unknown): value is null => {
  return value === null;
};

export const uniqueItems = <T>(items: T[]): T[] => {
  return Array.from(new Set(items));
};

export const repeatTimes = <T>(
  times: number,
  fn: (i: number) => T,
): T[] => {
  return Array.from({ length: times }, (_, i) => fn(i));
};
