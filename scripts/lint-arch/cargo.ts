import { execFileSync } from 'node:child_process';
import fs from 'node:fs';
import path from 'node:path';

export const PURE_WASM_CRATES = new Set([
  'lablife-nn',
  'lablife-core',
  'lablife-rules',
  'lablife-solo',
  'lablife-ai',
  'lablife-solo-ai',
  'lablife-wasm',
  'lablife-worker',
]);

export const FORBIDDEN_IN_PURE_CRATES = new Set([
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

export const ZERO_BURN_PIPELINE_CRATES = new Set([
  'lablife-audience',
  'lablife-lab',
  'lablife-jury',
  'lablife-print',
  'lablife-labd',
  'lablife-worker',
]);

export const FORBIDDEN_IN_PIPELINE_CRATES = new Set([
  'burn',
  'objc2',
  'objc2-metal',
  'objc2-foundation',
  'lablife-train',
  'lablife-solo-train',
  'lablife-codegen',
]);

export const ALLOWED_INTERNAL_DEPS: Readonly<Record<string, ReadonlySet<string>>> = {
  'lablife-nn': new Set(),
  'lablife-core': new Set(),
  'lablife-rules': new Set(['lablife-core']),
  'lablife-solo': new Set(['lablife-core', 'lablife-rules']),
  'lablife-ai': new Set(['lablife-nn', 'lablife-core', 'lablife-rules']),
  'lablife-solo-ai': new Set(['lablife-nn', 'lablife-core', 'lablife-rules', 'lablife-solo']),
  'lablife-wasm': new Set(['lablife-nn', 'lablife-core', 'lablife-rules', 'lablife-ai']),
  'lablife-codegen': new Set(['lablife-core']),
  'lablife-audience': new Set(['lablife-core']),
  'lablife-lab': new Set(['lablife-core', 'lablife-audience']),
  'lablife-jury': new Set(['lablife-core', 'lablife-audience']),
  'lablife-print': new Set(['lablife-core']),
  'lablife-labd': new Set(['lablife-core', 'lablife-audience', 'lablife-lab', 'lablife-jury']),
  'lablife-worker': new Set(['lablife-core']),
  'lablife-train': new Set([
    'lablife-core',
    'lablife-rules',
    'lablife-ai',
    'lablife-audience',
    'lablife-lab',
  ]),
  'lablife-solo-train': new Set([
    'lablife-core',
    'lablife-lab',
    'lablife-nn',
    'lablife-rules',
    'lablife-solo',
    'lablife-solo-ai',
  ]),
};

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null;
}

function stripTomlComment(rawLine: string): string {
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

export function checkRustCrateDag(repoRoot: string): string[] {
  const violations: string[] = [];
  const metadataDeps = tryLoadCargoMetadataDeps(repoRoot);
  const cratesDir = path.join(repoRoot, 'crates');

  for (const entry of fs.readdirSync(cratesDir, { withFileTypes: true })) {
    if (!entry.isDirectory()) continue;
    const crateName = entry.name;
    const cargoToml = path.join(cratesDir, crateName, 'Cargo.toml');
    if (!fs.existsSync(cargoToml)) continue;

    const allowedInternal = ALLOWED_INTERNAL_DEPS[crateName];
    if (!allowedInternal) {
      violations.push(
        `[crate-dag] Unregistered crate "${crateName}" is missing from ALLOWED_INTERNAL_DEPS in scripts/lint-arch/cargo.ts.`,
      );
    }

    const deps =
      metadataDeps?.get(crateName) ?? parseCargoNormalDepsText(fs.readFileSync(cargoToml, 'utf8'));
    for (const dep of deps) {
      if (PURE_WASM_CRATES.has(crateName) && FORBIDDEN_IN_PURE_CRATES.has(dep)) {
        violations.push(
          `[crate-dag] Pure/WASM crate "${crateName}" must not depend on "${dep}" (${path.relative(repoRoot, cargoToml)}).`,
        );
      }
      if (ZERO_BURN_PIPELINE_CRATES.has(crateName) && FORBIDDEN_IN_PIPELINE_CRATES.has(dep)) {
        violations.push(
          `[crate-dag] Zero-Burn pipeline crate "${crateName}" must not depend on "${dep}" (${path.relative(repoRoot, cargoToml)}).`,
        );
      }
      if (allowedInternal && dep.startsWith('lablife-') && !allowedInternal.has(dep)) {
        violations.push(
          `[crate-dag] Crate "${crateName}" cannot depend on internal crate "${dep}" (allowed: ${[...allowedInternal].join(', ') || 'none'}).`,
        );
      }
    }
  }

  return violations;
}
