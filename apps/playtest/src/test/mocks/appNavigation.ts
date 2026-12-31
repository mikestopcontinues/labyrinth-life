export interface MockGotoOptions {
  readonly replace?: boolean;
  readonly reset?: boolean;
  readonly refreshAll?: boolean;
  readonly shallow?: boolean;
}

let gotoHandler: ((url: string, opts?: MockGotoOptions) => void | Promise<void>) | null = null;

export function setMockGotoHandler(
  handler: ((url: string, opts?: MockGotoOptions) => void | Promise<void>) | null,
): void {
  gotoHandler = handler;
}

export async function goto(url: string | URL, opts?: MockGotoOptions): Promise<void> {
  const href = typeof url === 'string' ? url : url.toString();
  if (gotoHandler) {
    await gotoHandler(href, opts);
  }
}
