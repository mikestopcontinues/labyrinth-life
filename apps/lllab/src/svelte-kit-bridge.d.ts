// Temporary Wave 2B ambient bridge so `.svelte` and `.svelte.ts` files use real
// SvelteKit 3 imports while `apps/lllab/tsconfig.json` stays on SolidJS until Wave 2C.
// Wave 2C removes this file when switching `tsconfig.json` to `"extends": "$app/tsconfig"`.

declare module '$app/state' {
  export interface AppPage {
    readonly url: URL;
    readonly params: Readonly<Record<string, string>>;
    readonly route: { readonly id: string | null };
    readonly status: number;
    readonly error: unknown;
    readonly state: Readonly<Record<string, unknown>>;
  }
  export const page: AppPage;
}

declare module '$app/navigation' {
  export interface GotoOptions {
    replace?: boolean;
    reset?: boolean;
    refreshAll?: boolean;
    shallow?: boolean;
    persistState?: boolean;
    state?: Record<string, unknown>;
  }
  export interface NavigationTarget {
    readonly url: URL;
    readonly params: Readonly<Record<string, string>> | null;
    readonly route: { readonly id: string | null };
  }
  export interface BeforeNavigate {
    readonly from: NavigationTarget | null;
    readonly to: NavigationTarget | null;
    readonly type: 'enter' | 'form' | 'leave' | 'link' | 'goto' | 'popstate';
    readonly willUnload: boolean;
    readonly delta?: number;
    readonly cancel: () => void;
  }
  export interface AfterNavigate {
    readonly from: NavigationTarget | null;
    readonly to: NavigationTarget | null;
    readonly type: 'enter' | 'form' | 'link' | 'goto' | 'popstate';
    readonly willUnload: false;
  }
  export interface SnapshotRegistration<T = unknown> {
    readonly id: string;
    readonly capture: () => T;
    readonly restore: (value: T) => void;
    readonly reset?: () => void;
  }
  export function goto(url: string | URL, opts?: GotoOptions): Promise<void>;
  export function beforeNavigate(callback: (navigation: BeforeNavigate) => void): void;
  export function afterNavigate(callback: (navigation: AfterNavigate) => void): void;
  export function snapshot<T = unknown>(registration: SnapshotRegistration<T>): void;
}

declare module '$app/env' {
  export const browser: boolean;
  export const building: boolean;
  export const dev: boolean;
  export const version: string;
}
