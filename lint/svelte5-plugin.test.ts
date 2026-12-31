import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { describe, expect, test } from 'vitest';

const REPO_ROOT = path.resolve(import.meta.dirname, '..');

function runVpLint(files: readonly string[]): {
  readonly status: number;
  readonly output: string;
} {
  const vpBin = path.join(REPO_ROOT, 'node_modules/.bin/vp');
  try {
    const stdout = execFileSync(vpBin, ['lint', '--deny-warnings', ...files], {
      cwd: REPO_ROOT,
      encoding: 'utf8',
      stdio: ['ignore', 'pipe', 'pipe'],
    });
    return { status: 0, output: stdout };
  } catch (err) {
    const e = err as { status?: number; message?: string; stdout?: string; stderr?: string };
    return {
      status: e.status ?? 1,
      output: `${e.message ?? ''}\n${e.stdout ?? ''}\n${e.stderr ?? ''}`,
    };
  }
}

function withFixtureDir(
  run: (dir: string, write: (rel: string, content: string) => string, ambientFile: string) => void,
): void {
  const base = path.join(REPO_ROOT, 'apps/playtest/src');
  // Test against a self-contained temp directory inside apps/playtest/src so root vite.config.ts
  // overrides match identically, then remove it unconditionally in `finally`.
  const dir = fs.mkdtempSync(path.join(base, '.svelte5-lint-fixture-'));
  const write = (rel: string, content: string): string => {
    const abs = path.join(dir, rel);
    fs.mkdirSync(path.dirname(abs), { recursive: true });
    fs.writeFileSync(abs, content, 'utf8');
    return abs;
  };
  const ambientFile = write(
    'ambient.d.ts',
    [
      'declare function $state<T>(v: T): T;',
      'declare function $derived<T>(v: T): T;',
      'declare function $props(): { readonly title: string };',
      'declare function $effect(fn: () => void | (() => void)): void;',
      'declare module "$app/navigation" { export function goto(url: string, opts?: { replace?: boolean; reset?: boolean; refreshAll?: boolean }): Promise<void>; }',
      'declare module "$app/state" { export const page: { readonly url: URL }; }',
      'declare module "runed" { export class PersistedState<T> { current: T; constructor(key: string, initial: T); } export class IsDocumentVisible { readonly current: boolean; } }',
      'declare module "*.svelte" { const Component: Record<string, unknown>; export default Component; }',
    ].join('\n'),
  );
  try {
    run(dir, write, ambientFile);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
}

function withTmpFixtureDir(
  run: (dir: string, write: (rel: string, content: string) => string) => void,
): void {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'lablife-svelte5-plugin-'));
  const write = (rel: string, content: string): string => {
    const abs = path.join(dir, rel);
    fs.mkdirSync(path.dirname(abs), { recursive: true });
    fs.writeFileSync(abs, content, 'utf8');
    return abs;
  };
  write(
    'tsconfig.json',
    JSON.stringify({
      compilerOptions: {
        target: 'es2023',
        module: 'preserve',
        moduleResolution: 'bundler',
        strict: true,
        skipLibCheck: true,
        noEmit: true,
        types: [],
      },
      include: ['./**/*'],
    }),
  );
  write(
    'runes.d.ts',
    [
      'declare function $state<T>(v: T): T;',
      'declare namespace $state { function raw<T>(v: T): T; }',
      'declare function $derived<T>(v: T): T;',
      'declare namespace $derived { function by<T>(fn: () => T): T; }',
      'declare function $effect(fn: () => void | (() => void)): void;',
      'declare namespace $effect { function pre(fn: () => void | (() => void)): void; function root(fn: () => void): () => void; }',
    ].join('\n'),
  );
  try {
    run(dir, write);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
}

describe('svelte5 Oxlint plugin (all 13 rules)', () => {
  test('flags every negative fixture and accepts every positive fixture across all 13 rules', () => {
    withTmpFixtureDir((_dir, write) => {
      // Quick smoke check verifying os.tmpdir() self-contained tsconfig + runes.d.ts pattern works
      const clean = write('ok.ts', 'export const count = $state(0);\n');
      const res = runVpLint([clean]);
      expect(res.status === 0 ? 'ok' : res.output).toBe('ok');
    });

    withFixtureDir((_dir, write, ambientFile) => {
      const badFiles: readonly { readonly rule: string; readonly file: string }[] = [
        {
          rule: 'svelte5/no-svelte4-legacy',
          file: write(
            'bad-legacy.svelte',
            '<script lang="ts">\nexport let title = "hi";\n</script>\n<p>{title}</p>\n',
          ),
        },
        {
          rule: 'svelte5/no-pushstate-in-effect',
          file: write(
            'bad-pushstate.svelte',
            '<script lang="ts">\n$effect(() => {\n  window.history.pushState({}, "", "/x");\n});\n</script>\n',
          ),
        },
        {
          rule: 'svelte5/no-lucide-barrel-import',
          file: write(
            'bad-lucide.ts',
            'import { Play } from "@lucide/svelte";\nexport const icon = Play;\n',
          ),
        },
        {
          rule: 'svelte5/no-uncleaned-timer-in-effect',
          file: write(
            'bad-timer.svelte',
            '<script lang="ts">\n$effect(() => {\n  setInterval(() => {}, 1000);\n});\n</script>\n',
          ),
        },
        {
          rule: 'svelte5/no-derived-before-state-field',
          file: write(
            'bad-derived-order.svelte.ts',
            'export class Store {\n  readonly doubled = $derived(this.count * 2);\n  count = $state(1);\n}\n',
          ),
        },
        {
          rule: 'svelte5/no-legacy-app-stores',
          file: write(
            'bad-app-stores.ts',
            'import { page } from "$app/stores";\nexport const p = page;\n',
          ),
        },
        {
          rule: 'svelte5/no-goto-in-effect',
          file: write(
            'bad-goto-effect.svelte',
            '<script lang="ts">\nimport { goto } from "$app/navigation";\n$effect(() => {\n  void goto("/next");\n});\n</script>\n',
          ),
        },
        {
          rule: 'svelte5/no-deprecated-goto-options',
          file: write(
            'bad-goto-opts.ts',
            'import { goto } from "$app/navigation";\nexport function go() { return goto("/next", { replaceState: true }); }\n',
          ),
        },
        {
          rule: 'svelte5/no-module-scope-runed-effect',
          file: write(
            'bad-runed-module.svelte.ts',
            'import { IsDocumentVisible } from "runed";\nexport const vis = new IsDocumentVisible();\n',
          ),
        },
        {
          rule: 'svelte5/no-named-import-from-svelte',
          file: write(
            'bad-named-svelte.ts',
            'import { Foo } from "./Card.svelte";\nexport const x = Foo;\n',
          ),
        },
        {
          rule: 'svelte5/no-object-entries-on-snippet-props',
          file: write(
            'bad-snippet-props.svelte',
            '<script lang="ts">\nimport { Tooltip } from "bits-ui";\nexport function clean(props: Record<string, unknown>) { return Object.entries(props); }\nexport const T = Tooltip;\n</script>\n',
          ),
        },
        {
          rule: 'svelte5/no-rune-shadowing',
          file: write(
            'bad-rune-shadow.svelte',
            '<script lang="ts">\nconst state = 1;\n</script>\n<p>{state}</p>\n',
          ),
        },
        {
          rule: 'svelte5/no-state-effect-guard',
          file: write(
            'bad-state-guard.svelte',
            '<script lang="ts">\nlet seen = $state(false);\n$effect(() => {\n  if (!seen) { seen = true; }\n});\n</script>\n',
          ),
        },
      ];

      const goodFiles: readonly string[] = [
        write(
          'good-runes.svelte',
          [
            '<script lang="ts">',
            '  let { title }: { readonly title: string } = $props();',
            '  let initialized = false;',
            '  $effect(() => {',
            '    if (!initialized) {',
            '      initialized = true;',
            '    }',
            '    const id = setInterval(() => {}, 1000);',
            '    return () => clearInterval(id);',
            '  });',
            '  function sanitize(rawProps: Record<string, unknown>) {',
            '    const { type: _type, ...rest } = rawProps;',
            '    return rest;',
            '  }',
            '  export const s = sanitize({});',
            '</script>',
            '<p>{title}</p>',
          ].join('\n'),
        ),
        write(
          'good-derived-order.svelte.ts',
          'export class GoodStore {\n  count = $state(1);\n  readonly doubled = $derived(this.count * 2);\n}\n',
        ),
        write(
          'good-navigation.ts',
          'import { goto } from "$app/navigation";\nexport function go() { return goto("/next", { replace: true, reset: false }); }\n',
        ),
        write('good-app-state.ts', 'import { page } from "$app/state";\nexport const p = page;\n'),
        write(
          'good-lucide.ts',
          'import Play from "@lucide/svelte/icons/play";\nexport const icon = Play;\n',
        ),
        write(
          'good-runed.ts',
          'import { PersistedState } from "runed";\nexport const pref = new PersistedState("k", "v");\n',
        ),
        write(
          'good-svelte-default.ts',
          'import Card from "./Card.svelte";\nexport const c = Card;\n',
        ),
        write(
          'good-history.ts',
          'export function push(url: string) { window.history.pushState({}, "", url); }\n',
        ),
      ];

      const badRes = runVpLint(badFiles.map((entry) => entry.file));
      expect(badRes.status).not.toBe(0);
      for (const entry of badFiles) {
        const expectedDiagnostic = `${entry.rule.replace('/', '(')})`;
        const hasRule = badRes.output.includes(expectedDiagnostic);
        expect(hasRule ? entry.rule : `${expectedDiagnostic} missing in:\n${badRes.output}`).toBe(
          entry.rule,
        );
      }

      const goodRes = runVpLint([...goodFiles, ambientFile]);
      expect(goodRes.status === 0 ? 'ok' : goodRes.output).toBe('ok');
    });
  });
});
