const defaultMockUrl = new URL('http://127.0.0.1:4173/play');
let mockUrlGetter: (() => URL) | null = null;

export function setMockPageUrlGetter(getter: (() => URL) | null): void {
  mockUrlGetter = getter;
}

export const page = {
  get url(): URL {
    return mockUrlGetter ? mockUrlGetter() : defaultMockUrl;
  },
  get error(): { readonly message: string } | null {
    return null;
  },
};
