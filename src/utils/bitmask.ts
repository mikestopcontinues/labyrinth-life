// types

type BitmaskFn<T> = (item: T) => number | bigint;

// vars

// is this right?
const numStrRx = /^(0b[01]+|0o[0-7]+|0x[0-9a-fA-F]+|[+-]?\d+)$/;

// fns

const asBigInt = (item: unknown): bigint => {
  switch (typeof item) {
    case 'bigint':
      return item;

    case 'number':
    case 'string':
    case 'boolean':
      return BigInt(item);

    default:
      if (numStrRx.test(String(item))) {
        return BigInt(String(item));
      }

      throw new TypeError(`Can't convert ${String(item)} to bigint`);
  }
};

// export

export class Bitmask<T = number | bigint> {
  private value: bigint;
  private parseBit: BitmaskFn<T>;

  constructor(
    parseBit: BitmaskFn<T> = asBigInt,
    initial: number | bigint = 0n,
  ) {
    this.parseBit = parseBit;
    this.value = BigInt(initial);
  }

  private asBit(item: T): bigint {
    return BigInt(this.parseBit(item));
  }

  add(item: T): void {
    this.value |= 1n << this.asBit(item);
  }

  remove(item: T): void {
    this.value &= ~(1n << this.asBit(item));
  }

  toggle(item: T): void {
    this.value ^= 1n << this.asBit(item);
  }

  has(item: T): boolean {
    return (this.value & (1n << this.asBit(item))) !== 0n;
  }

  getValue(): bigint {
    return this.value;
  }

  setValue(val: bigint): void {
    this.value = val;
  }

  reset(): void {
    this.value = 0n;
  }

  clone(): Bitmask<T> {
    return new Bitmask<T>(this.parseBit, this.value);
  }
}
