import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';

const PURE_WASM_CRATES = new Set([
  'lablife-nn',
  'lablife-core',
  'lablife-rules',
  'lablife-solo',
  'lablife-ai',
  'lablife-solo-ai',
  'lablife-wasm',
  'lablife-worker',
]);

const FORBIDDEN_IN_PURE_CRATES = new Set([
  'burn',
  'sqlx',
  'tokio',
  'reqwest',
  'rustls',
  'axum',
  'objc2',
  'objc2-metal',
  'objc2-foundation',
  'lablife-train',
  'lablife-solo-train',
  'lablife-codegen',
]);

const ZERO_BURN_PIPELINE_CRATES = new Set([
  'lablife-audience',
  'lablife-store',
  'lablife-lab',
  'lablife-jury',
  'lablife-print',
  'lablife-labd',
  'lablife-worker',
]);

const ZERO_IO_CRATES = new Set(['lablife-lab']);

const FORBIDDEN_IN_ZERO_IO_CRATES = new Set([
  'sqlx',
  'tokio',
  'reqwest',
  'rustls',
  'axum',
  'tracing',
  'jiff',
  'anyhow',
]);

const ZERO_HTTP_CLIENT_CRATES = new Set(['lablife-store']);

const STANDALONE_ZERO_HTTP_CLIENT_CRATES = new Set(['lablife-labd']);

const FORBIDDEN_IN_ZERO_HTTP_CLIENT_CRATES = new Set(['reqwest', 'rustls']);

const FORBIDDEN_IN_PIPELINE_CRATES = new Set([
  'burn',
  'objc2',
  'objc2-metal',
  'objc2-foundation',
  'lablife-train',
  'lablife-solo-train',
  'lablife-codegen',
]);

const BURN_TRAINER_CRATES = new Set(['lablife-train', 'lablife-solo-train']);

const FORBIDDEN_IN_NON_BURN_CRATES = new Set(['ring', 'openssl-sys', 'chrono']);

const ZERO_RAYON_CRATES = new Set(['lablife-solo-ai']);

const ALLOWED_INTERNAL_DEPS: Readonly<Record<string, ReadonlySet<string>>> = {
  'lablife-nn': new Set(),
  'lablife-core': new Set(),
  'lablife-rules': new Set(['lablife-core']),
  'lablife-solo': new Set(['lablife-core', 'lablife-rules']),
  'lablife-ai': new Set(['lablife-nn', 'lablife-core', 'lablife-rules']),
  'lablife-solo-ai': new Set(['lablife-nn', 'lablife-core', 'lablife-rules', 'lablife-solo']),
  'lablife-wasm': new Set(['lablife-nn', 'lablife-core', 'lablife-rules', 'lablife-ai']),
  'lablife-codegen': new Set(['lablife-core']),
  'lablife-audience': new Set(['lablife-core']),
  'lablife-store': new Set(['lablife-core']),
  'lablife-lab': new Set(['lablife-core', 'lablife-audience']),
  'lablife-jury': new Set(['lablife-core', 'lablife-audience', 'lablife-store']),
  'lablife-print': new Set(['lablife-core']),
  'lablife-labd': new Set([
    'lablife-core',
    'lablife-audience',
    'lablife-lab',
    'lablife-jury',
    'lablife-store',
  ]),
  'lablife-worker': new Set(['lablife-core']),
  'lablife-train': new Set([
    'lablife-nn',
    'lablife-core',
    'lablife-rules',
    'lablife-ai',
    'lablife-audience',
    'lablife-lab',
    'lablife-store',
  ]),
  'lablife-solo-train': new Set([
    'lablife-core',
    'lablife-store',
    'lablife-nn',
    'lablife-rules',
    'lablife-solo',
    'lablife-solo-ai',
  ]),
};

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null;
}

export function stripTomlComment(rawLine: string): string {
  let inDouble = false;
  let inSingle = false;
  let escaped = false;

  for (let i = 0; i < rawLine.length; i += 1) {
    const ch = rawLine[i];
    if (inDouble) {
      if (escaped) {
        escaped = false;
      } else if (ch === '\\') {
        escaped = true;
      } else if (ch === '"') {
        inDouble = false;
      }
      continue;
    }
    if (inSingle) {
      if (ch === "'") {
        inSingle = false;
      }
      continue;
    }
    if (ch === '"') {
      inDouble = true;
    } else if (ch === "'") {
      inSingle = true;
    } else if (ch === '#') {
      return rawLine.slice(0, i);
    }
  }
  return rawLine;
}

function unquoteTomlString(raw: string): string | null {
  const trimmed = raw.trim();
  if (trimmed.startsWith('"') && trimmed.endsWith('"') && trimmed.length >= 2) {
    let out = '';
    for (let i = 1; i < trimmed.length - 1; i += 1) {
      const ch = trimmed[i];
      if (ch === '\\' && i + 1 < trimmed.length - 1) {
        i += 1;
        out += trimmed[i] ?? '';
      } else {
        out += ch ?? '';
      }
    }
    return out;
  }
  if (trimmed.startsWith("'") && trimmed.endsWith("'") && trimmed.length >= 2) {
    return trimmed.slice(1, -1);
  }
  return null;
}

function parseTomlKeySegments(raw: string): string[] | null {
  const segments: string[] = [];
  let current = '';
  let inDouble = false;
  let inSingle = false;
  let escaped = false;

  const pushCurrent = (): boolean => {
    const trimmed = current.trim();
    current = '';
    if (trimmed.length === 0) return false;
    const unquoted = unquoteTomlString(trimmed);
    if (unquoted !== null) {
      segments.push(unquoted);
      return true;
    }
    if (/^[A-Za-z0-9_-]+$/.test(trimmed)) {
      segments.push(trimmed);
      return true;
    }
    return false;
  };

  for (let i = 0; i < raw.length; i += 1) {
    const ch = raw[i];
    if (inDouble) {
      current += ch;
      if (escaped) {
        escaped = false;
      } else if (ch === '\\') {
        escaped = true;
      } else if (ch === '"') {
        inDouble = false;
      }
      continue;
    }
    if (inSingle) {
      current += ch;
      if (ch === "'") {
        inSingle = false;
      }
      continue;
    }
    if (ch === '"') {
      inDouble = true;
      current += ch;
    } else if (ch === "'") {
      inSingle = true;
      current += ch;
    } else if (ch === '.') {
      if (!pushCurrent()) return null;
    } else {
      current += ch;
    }
  }

  if (inDouble || inSingle || !pushCurrent()) return null;
  return segments;
}

function findTomlEqualsIndex(line: string): number {
  let inDouble = false;
  let inSingle = false;
  let escaped = false;

  for (let i = 0; i < line.length; i += 1) {
    const ch = line[i];
    if (inDouble) {
      if (escaped) {
        escaped = false;
      } else if (ch === '\\') {
        escaped = true;
      } else if (ch === '"') {
        inDouble = false;
      }
      continue;
    }
    if (inSingle) {
      if (ch === "'") {
        inSingle = false;
      }
      continue;
    }
    if (ch === '"') {
      inDouble = true;
    } else if (ch === "'") {
      inSingle = true;
    } else if (ch === '=') {
      return i;
    }
  }
  return -1;
}

function extractInlineTablePackage(rhs: string): string | null {
  const trimmed = rhs.trim();
  if (!trimmed.startsWith('{')) return null;
  const match =
    /(?:^|[{,\s])(?:package|"package"|'package')\s*=\s*("(?:\\.|[^"\\])*"|'[^']*')/.exec(trimmed);
  return match?.[1] ? unquoteTomlString(match[1]) : null;
}

function resolveNormalDepPath(
  segments: readonly string[],
): { readonly depName: string; readonly rest: readonly string[] } | null {
  if (segments[0] === 'dependencies' && segments[1]) {
    return { depName: segments[1], rest: segments.slice(2) };
  }
  if (segments[0] === 'target' && segments[1] && segments[2] === 'dependencies' && segments[3]) {
    return { depName: segments[3], rest: segments.slice(4) };
  }
  return null;
}

export function parseCargoNormalDepsText(text: string): string[] {
  const deps = new Set<string>();
  let currentTablePath: string[] = [];

  for (const rawLine of text.split('\n')) {
    const line = stripTomlComment(rawLine).trim();
    if (line.length === 0) continue;

    if (line.startsWith('[')) {
      if (line.startsWith('[[')) {
        currentTablePath = ['__array__'];
        continue;
      }
      const closeIdx = line.lastIndexOf(']');
      if (closeIdx === -1) continue;
      const parsedHeader = parseTomlKeySegments(line.slice(1, closeIdx));
      currentTablePath = parsedHeader ?? ['__invalid__'];
      const depInfo = resolveNormalDepPath(currentTablePath);
      if (depInfo) {
        deps.add(depInfo.depName);
      }
      continue;
    }

    const eqIdx = findTomlEqualsIndex(line);
    if (eqIdx === -1) continue;
    const keySegments = parseTomlKeySegments(line.slice(0, eqIdx));
    if (!keySegments) continue;
    const rhs = line.slice(eqIdx + 1).trim();

    const fullPath = [...currentTablePath, ...keySegments];
    const depInfo = resolveNormalDepPath(fullPath);
    if (!depInfo) continue;

    deps.add(depInfo.depName);
    if (depInfo.rest.length === 0) {
      const inlinePkg = extractInlineTablePackage(rhs);
      if (inlinePkg) {
        deps.add(inlinePkg);
      }
    } else if (depInfo.rest.length === 1 && depInfo.rest[0] === 'package') {
      const explicitPkg = unquoteTomlString(rhs);
      if (explicitPkg) {
        deps.add(explicitPkg);
      }
    }
  }

  return [...deps];
}

function tryLoadCargoMetadataDeps(repoRoot: string): Map<string, string[]> | null {
  try {
    const raw = execFileSync('cargo', ['metadata', '--no-deps', '--format-version', '1'], {
      cwd: repoRoot,
      encoding: 'utf8',
      stdio: ['ignore', 'pipe', 'pipe'],
      maxBuffer: 16 * 1024 * 1024,
    });
    const parsed: unknown = JSON.parse(raw);
    if (!isRecord(parsed) || !Array.isArray(parsed.packages)) {
      return null;
    }
    const result = new Map<string, string[]>();
    for (const pkg of parsed.packages) {
      if (!isRecord(pkg) || typeof pkg.name !== 'string' || !Array.isArray(pkg.dependencies)) {
        continue;
      }
      const depNames = new Set<string>();
      for (const dep of pkg.dependencies) {
        if (!isRecord(dep)) continue;
        // Normal dependencies (including target-specific normal deps) have kind === null.
        if (dep.kind !== null && dep.kind !== undefined) continue;
        if (typeof dep.name === 'string') depNames.add(dep.name);
        if (typeof dep.rename === 'string') depNames.add(dep.rename);
      }
      result.set(pkg.name, [...depNames]);
    }
    return result;
  } catch {
    return null;
  }
}

export function parseCargoTreeTransitiveDeps(output: string): Map<string, Set<string>> {
  const adj = new Map<string, Set<string>>();
  const rootKeys = new Map<string, string>();
  const stack: string[] = [];

  for (const rawLine of output.split('\n')) {
    const line = rawLine.trim();
    if (line.length === 0) continue;
    const match = /^(\d+)([A-Za-z0-9_-]+)\s+(v[^\s]+)/.exec(line);
    if (!match?.[1] || !match[2] || !match[3]) continue;

    const depth = Number(match[1]);
    const crateName = match[2];
    const nodeKey = `${crateName} ${match[3]}`;
    if (!adj.has(nodeKey)) {
      adj.set(nodeKey, new Set());
    }

    if (depth === 0) {
      rootKeys.set(crateName, nodeKey);
      stack.length = 0;
      stack.push(nodeKey);
    } else {
      stack.length = depth;
      const parent = stack[depth - 1];
      if (parent) {
        adj.get(parent)?.add(nodeKey);
      }
      stack[depth] = nodeKey;
    }
  }

  const transitive = new Map<string, Set<string>>();
  for (const [crateName, rootKey] of rootKeys) {
    const visitedNodes = new Set<string>();
    const depNames = new Set<string>();
    const queue = [...(adj.get(rootKey) ?? [])];
    while (queue.length > 0) {
      const current = queue.pop();
      if (!current || visitedNodes.has(current)) continue;
      visitedNodes.add(current);
      const depName = current.split(' ')[0];
      if (depName) {
        depNames.add(depName);
      }
      for (const next of adj.get(current) ?? []) {
        if (!visitedNodes.has(next)) {
          queue.push(next);
        }
      }
    }
    transitive.set(crateName, depNames);
  }

  return transitive;
}

export function computeTransitiveDeps(
  directDeps: ReadonlyMap<string, readonly string[]>,
): Map<string, Set<string>> {
  const result = new Map<string, Set<string>>();

  for (const [crateName, deps] of directDeps) {
    const visited = new Set<string>();
    const queue = [...deps];
    while (queue.length > 0) {
      const dep = queue.pop();
      if (!dep || visited.has(dep)) continue;
      visited.add(dep);
      const nextDeps = directDeps.get(dep);
      if (nextDeps) {
        for (const next of nextDeps) {
          if (!visited.has(next)) {
            queue.push(next);
          }
        }
      }
    }
    result.set(crateName, visited);
  }

  return result;
}

function isCiEnvironment(): boolean {
  return process.env.CI === 'true' || process.env.CI === '1';
}

function summarizeExecError(err: unknown): string {
  if (isRecord(err)) {
    const stderr = err.stderr;
    if (typeof stderr === 'string' && stderr.trim().length > 0) {
      return stderr.trim().split('\n')[0] ?? 'cargo tree failed';
    }
    if (Buffer.isBuffer(stderr)) {
      const text = stderr.toString('utf8').trim();
      if (text.length > 0) {
        return text.split('\n')[0] ?? 'cargo tree failed';
      }
    }
    if (typeof err.message === 'string' && err.message.trim().length > 0) {
      return err.message.trim().split('\n')[0] ?? 'cargo tree failed';
    }
  }
  return err instanceof Error ? err.message : String(err);
}

type CargoTreeLoadResult =
  | { readonly ok: true; readonly deps: Map<string, Set<string>> }
  | { readonly ok: false; readonly error: string };

function tryLoadCargoTreeTransitiveDeps(
  repoRoot: string,
  excludedCrates: readonly string[],
): CargoTreeLoadResult {
  try {
    const args = ['tree', '--offline', '--locked', '--workspace'];
    for (const crate of excludedCrates) {
      args.push('--exclude', crate);
    }
    args.push('--edges', 'normal', '--target', 'all', '--prefix', 'depth', '--format', '{p}');
    const raw = execFileSync('cargo', args, {
      cwd: repoRoot,
      encoding: 'utf8',
      stdio: ['ignore', 'pipe', 'pipe'],
      maxBuffer: 64 * 1024 * 1024,
    });
    return { ok: true, deps: parseCargoTreeTransitiveDeps(raw) };
  } catch (err: unknown) {
    return { ok: false, error: summarizeExecError(err) };
  }
}

function tryLoadSingleCrateTreeTransitiveDeps(
  repoRoot: string,
  crateName: string,
): CargoTreeLoadResult {
  try {
    const args = [
      'tree',
      '--offline',
      '--locked',
      '-p',
      crateName,
      '--edges',
      'normal',
      '--target',
      'all',
      '--prefix',
      'depth',
      '--format',
      '{p}',
    ];
    const raw = execFileSync('cargo', args, {
      cwd: repoRoot,
      encoding: 'utf8',
      stdio: ['ignore', 'pipe', 'pipe'],
      maxBuffer: 64 * 1024 * 1024,
    });
    return { ok: true, deps: parseCargoTreeTransitiveDeps(raw) };
  } catch (err: unknown) {
    return { ok: false, error: summarizeExecError(err) };
  }
}

export function checkRustCrateDag(repoRoot: string): string[] {
  const violations: string[] = [];
  const cratesDir = path.join(repoRoot, 'crates');
  if (!fs.existsSync(cratesDir)) return violations;

  const metadataDeps = tryLoadCargoMetadataDeps(repoRoot);
  const crateEntries: { readonly name: string; readonly cargoToml: string }[] = [];
  const directDepsMap = new Map<string, string[]>();

  for (const entry of fs.readdirSync(cratesDir, { withFileTypes: true })) {
    if (!entry.isDirectory()) continue;
    const crateName = entry.name;
    const cargoToml = path.join(cratesDir, crateName, 'Cargo.toml');
    if (!fs.existsSync(cargoToml)) continue;

    crateEntries.push({ name: crateName, cargoToml });
    const deps =
      metadataDeps?.get(crateName) ?? parseCargoNormalDepsText(fs.readFileSync(cargoToml, 'utf8'));
    directDepsMap.set(crateName, deps);
  }

  const excludedTrainers = crateEntries
    .map((entry) => entry.name)
    .filter((name) => BURN_TRAINER_CRATES.has(name));
  const cargoTreeResult = tryLoadCargoTreeTransitiveDeps(repoRoot, excludedTrainers);
  if (!cargoTreeResult.ok && isCiEnvironment()) {
    violations.push(
      `[crate-dag] Failed to resolve transitive Rust dependencies via \`cargo tree --offline --locked\` in CI (${cargoTreeResult.error}). Warm/fetch the Cargo registry before running lint:arch so transitive isolation cannot silently fall back to direct Cargo.toml deps.`,
    );
  }
  const resolvedTransitive = cargoTreeResult.ok ? cargoTreeResult.deps : null;
  const fallbackTransitive = computeTransitiveDeps(directDepsMap);

  for (const { name: crateName, cargoToml } of crateEntries) {
    const relCargoToml = path.relative(repoRoot, cargoToml).replaceAll('\\', '/');
    const allowedInternal = ALLOWED_INTERNAL_DEPS[crateName];
    if (!allowedInternal) {
      violations.push(
        `[crate-dag] Unregistered crate "${crateName}" is missing from ALLOWED_INTERNAL_DEPS in scripts/lint-arch/cargo.ts.`,
      );
    }

    const directDeps = directDepsMap.get(crateName) ?? [];
    for (const dep of directDeps) {
      if (allowedInternal && dep.startsWith('lablife-') && !allowedInternal.has(dep)) {
        violations.push(
          `[crate-dag] Crate "${crateName}" cannot depend on internal crate "${dep}" (allowed: ${[...allowedInternal].join(', ') || 'none'}).`,
        );
      }
    }

    const effectiveDeps = new Set<string>(directDeps);
    for (const dep of resolvedTransitive?.get(crateName) ??
      fallbackTransitive.get(crateName) ??
      []) {
      effectiveDeps.add(dep);
    }

    for (const dep of effectiveDeps) {
      if (PURE_WASM_CRATES.has(crateName) && FORBIDDEN_IN_PURE_CRATES.has(dep)) {
        violations.push(
          `[crate-dag] Pure/WASM crate "${crateName}" must not transitively depend on "${dep}" (${relCargoToml}).`,
        );
      }
      if (ZERO_RAYON_CRATES.has(crateName) && dep === 'rayon') {
        violations.push(
          `[crate-dag] Zero-Rayon crate "${crateName}" must not transitively depend on "rayon" (${relCargoToml}).`,
        );
      }
      if (ZERO_BURN_PIPELINE_CRATES.has(crateName) && FORBIDDEN_IN_PIPELINE_CRATES.has(dep)) {
        violations.push(
          `[crate-dag] Zero-Burn pipeline crate "${crateName}" must not transitively depend on "${dep}" (${relCargoToml}).`,
        );
      }
      if (ZERO_IO_CRATES.has(crateName) && FORBIDDEN_IN_ZERO_IO_CRATES.has(dep)) {
        violations.push(
          `[crate-dag] Pure zero-I/O crate "${crateName}" must not transitively depend on "${dep}" (${relCargoToml}).`,
        );
      }
      if (ZERO_HTTP_CLIENT_CRATES.has(crateName) && FORBIDDEN_IN_ZERO_HTTP_CLIENT_CRATES.has(dep)) {
        violations.push(
          `[crate-dag] Crate "${crateName}" must not transitively depend on runtime HTTP/TLS crate "${dep}" (${relCargoToml}).`,
        );
      }
      if (!BURN_TRAINER_CRATES.has(crateName) && FORBIDDEN_IN_NON_BURN_CRATES.has(dep)) {
        violations.push(
          `[crate-dag] Non-Burn crate "${crateName}" must not transitively depend on "${dep}" (${relCargoToml}).`,
        );
      }
    }

    if (STANDALONE_ZERO_HTTP_CLIENT_CRATES.has(crateName)) {
      const standalone = tryLoadSingleCrateTreeTransitiveDeps(repoRoot, crateName);
      if (standalone.ok) {
        const standaloneDeps = standalone.deps.get(crateName) ?? new Set<string>();
        for (const dep of FORBIDDEN_IN_ZERO_HTTP_CLIENT_CRATES) {
          if (standaloneDeps.has(dep)) {
            violations.push(
              `[crate-dag] Crate "${crateName}" must not transitively depend on runtime HTTP/TLS crate "${dep}" when built standalone (${relCargoToml}).`,
            );
          }
        }
      } else if (isCiEnvironment()) {
        violations.push(
          `[crate-dag] Failed to resolve standalone transitive Rust dependencies for "${crateName}" in CI (${standalone.error}).`,
        );
      }
    }
  }

  return violations;
}
