import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');

const MAX_NEW_FILE_LINES = 650;

/**
 * Shrink-only line ceilings for pre-Phase-3 legacy files exceeding 650 LOC.
 * New code must land in focused modules (<= 650 LOC) rather than growing these files.
 * Whenever a file shrinks to <= 650 LOC or is deleted, remove its entry from this map.
 */
const LEGACY_MAX_LINES: Readonly<Record<string, number>> = {
  'crates/lablife-solo-ai/src/agents.rs': 1955,
  'crates/lablife-solo-ai/src/encoder.rs': 6418,
  'crates/lablife-solo-ai/src/eval.rs': 1261,
  'crates/lablife-solo-ai/src/fast_net.rs': 670,
  'crates/lablife-solo-ai/src/gumbel.rs': 1235,
  'crates/lablife-solo-ai/src/lib.rs': 857,
  'crates/lablife-solo-train/src/main.rs': 1289,
  'crates/lablife-solo-train/src/matrix.rs': 4842,
  'crates/lablife-solo-train/src/selfplay.rs': 1420,
  'crates/lablife-solo-train/src/trainer.rs': 1134,
  'crates/lablife-solo/src/board.rs': 1066,
  'crates/lablife-solo/src/config.rs': 1085,
  'crates/lablife-solo/src/engine.rs': 3693,
  'crates/lablife-solo/src/modes/end_turn.rs': 953,
  'crates/lablife-solo/src/modes/entry.rs': 996,
  'crates/lablife-solo/src/modes/on_maze_rival.rs': 816,
  'crates/lablife-solo/src/types.rs': 681,
  'crates/lablife-train/src/bayes_explorer.rs': 5068,
  'crates/lablife-train/src/bayes_worker.rs': 2326,
  'crates/lablife-train/src/eval.rs': 2905,
  'crates/lablife-train/src/gpu_eval.rs': 3352,
  'crates/lablife-train/src/metal_eval.rs': 3249,
  'crates/lablife-train/src/selfplay.rs': 1398,
  'crates/lablife-train/src/trainer.rs': 910,
  'crates/lablife-train/src/v7_lab.rs': 2508,
};

const LEGACY_VERSIONED_RS_ALLOWLIST = new Set(['crates/lablife-train/src/v7_lab.rs']);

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
  'lablife-lab',
  'lablife-jury',
  'lablife-print',
  'lablife-labd',
  'lablife-worker',
]);

const FORBIDDEN_IN_PIPELINE_CRATES = new Set([
  'burn',
  'objc2',
  'objc2-metal',
  'objc2-foundation',
  'lablife-train',
  'lablife-solo-train',
  'lablife-codegen',
]);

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
    'lablife-rules',
    'lablife-solo',
    'lablife-solo-ai',
  ]),
};

const HARDCODED_PATH_PATTERNS: readonly { readonly re: RegExp; readonly label: string }[] = [
  { re: /\/Users\/[A-Za-z0-9._-]+\//, label: 'machine-local /Users/ path' },
  { re: /\.gemini\/antigravity\/brain/, label: 'agent brain path' },
  { re: /\.\.\/labyrinth-life-/, label: 'sibling worktree path' },
];

const ALWAYS_EXCLUDED_DIR_NAMES = new Set(['node_modules', 'target', '.git', '.wrangler']);

const EXCLUDED_REPO_RELATIVE_DIRS = new Set([
  'packages/contract/src/generated',
  'packages/engine/dist-wasm',
  'crates/lablife-worker/pkg',
  'apps/playtest/dist',
  'apps/lllab/dist',
]);

export function isExcludedWalkDir(rel: string, dirName: string): boolean {
  return ALWAYS_EXCLUDED_DIR_NAMES.has(dirName) || EXCLUDED_REPO_RELATIVE_DIRS.has(rel);
}

function walkFiles(dir: string, predicate: (rel: string) => boolean, out: string[] = []): string[] {
  if (!fs.existsSync(dir)) return out;
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    const rel = path.relative(repoRoot, full).replaceAll('\\', '/');
    if (entry.isDirectory()) {
      if (isExcludedWalkDir(rel, entry.name)) {
        continue;
      }
      walkFiles(full, predicate, out);
    } else if (predicate(rel)) {
      out.push(rel);
    }
  }
  return out;
}

function countLines(filePath: string): number {
  const content = fs.readFileSync(filePath, 'utf8');
  if (content.length === 0) return 0;
  const parts = content.split('\n');
  return content.endsWith('\n') ? parts.length - 1 : parts.length;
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

function parseCargoNormalDeps(cargoTomlPath: string): string[] {
  return parseCargoNormalDepsText(fs.readFileSync(cargoTomlPath, 'utf8'));
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null;
}

function tryLoadCargoMetadataDeps(): Map<string, string[]> | null {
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

type ManifestEntry = {
  readonly id: string;
  readonly path: string;
  readonly sha256: string;
};

function parseModelManifest(manifestPath: string): ManifestEntry[] {
  const text = fs.readFileSync(manifestPath, 'utf8');
  const entries: ManifestEntry[] = [];
  let currentId: string | null = null;
  let currentPath: string | null = null;
  let currentSha: string | null = null;

  const flush = () => {
    if (currentId && currentPath && currentSha) {
      entries.push({ id: currentId, path: currentPath, sha256: currentSha });
    }
  };

  for (const rawLine of text.split('\n')) {
    const line = rawLine.replace(/#.*$/, '').trim();
    if (line.length === 0) continue;
    const headerMatch = /^\[models\."([^"]+)"\]$/.exec(line);
    if (headerMatch?.[1]) {
      flush();
      currentId = headerMatch[1];
      currentPath = null;
      currentSha = null;
      continue;
    }
    if (line.startsWith('[')) {
      flush();
      currentId = null;
      continue;
    }
    if (!currentId) continue;
    const pathMatch = /^path\s*=\s*"([^"]+)"$/.exec(line);
    if (pathMatch?.[1]) currentPath = pathMatch[1];
    const shaMatch = /^sha256\s*=\s*"([^"]+)"$/.exec(line);
    if (shaMatch?.[1]) currentSha = shaMatch[1];
  }
  flush();
  return entries;
}

function sha256File(absPath: string): string {
  const hash = createHash('sha256');
  hash.update(fs.readFileSync(absPath));
  return hash.digest('hex');
}

function main() {
  const violations: string[] = [];

  // 1. Rust crate layer DAG (Cargo-authoritative via `cargo metadata`, with TOML 1.0 fallback)
  const metadataDeps = tryLoadCargoMetadataDeps();
  const cratesDir = path.join(repoRoot, 'crates');
  for (const entry of fs.readdirSync(cratesDir, { withFileTypes: true })) {
    if (!entry.isDirectory()) continue;
    const crateName = entry.name;
    const cargoToml = path.join(cratesDir, crateName, 'Cargo.toml');
    if (!fs.existsSync(cargoToml)) continue;

    const allowedInternal = ALLOWED_INTERNAL_DEPS[crateName];
    if (!allowedInternal) {
      violations.push(
        `[crate-dag] Unregistered crate "${crateName}" is missing from ALLOWED_INTERNAL_DEPS in scripts/lint-arch.ts.`,
      );
    }

    const deps = metadataDeps?.get(crateName) ?? parseCargoNormalDeps(cargoToml);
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

  // 2. Shrink-only 650-LOC file-size ratchet across crates/, worker/, packages/, and apps/
  const sizedFiles = [
    ...walkFiles(path.join(repoRoot, 'crates'), (rel) => {
      if (rel.endsWith('.rs')) {
        if (rel.includes('/tests/') || rel.endsWith('/proptest_invariants.rs')) return false;
        return true;
      }
      if (rel.startsWith('crates/lablife-worker/worker/') && rel.endsWith('.ts')) {
        return !rel.endsWith('.d.ts') && !rel.endsWith('.test.ts');
      }
      return false;
    }),
    ...walkFiles(path.join(repoRoot, 'packages'), (rel) => {
      if (!rel.endsWith('.ts') && !rel.endsWith('.tsx')) return false;
      if (rel.includes('/scripts/') || rel.endsWith('.test.ts') || rel.endsWith('.test.tsx')) {
        return false;
      }
      if (rel.endsWith('.mock.ts')) return false;
      return true;
    }),
    ...walkFiles(path.join(repoRoot, 'apps'), (rel) => {
      if (!rel.includes('/src/')) return false;
      if (!rel.endsWith('.ts') && !rel.endsWith('.tsx')) return false;
      if (
        rel.endsWith('.d.ts') ||
        rel.endsWith('.test.ts') ||
        rel.endsWith('.test.tsx') ||
        rel.endsWith('.mock.ts')
      ) {
        return false;
      }
      return true;
    }),
  ];

  const seenLegacy = new Set<string>();
  for (const rel of sizedFiles) {
    const lines = countLines(path.join(repoRoot, rel));
    const legacyMax = LEGACY_MAX_LINES[rel];
    if (legacyMax !== undefined) {
      seenLegacy.add(rel);
      if (lines > legacyMax) {
        violations.push(
          `[file-size] Legacy file "${rel}" grew to ${String(lines)} lines (shrink-only ceiling: ${String(legacyMax)}). Extract a new focused module instead.`,
        );
      } else if (lines <= MAX_NEW_FILE_LINES) {
        violations.push(
          `[file-size] Legacy file "${rel}" shrank to ${String(lines)} lines (<= ${String(MAX_NEW_FILE_LINES)}) — remove it from LEGACY_MAX_LINES in scripts/lint-arch.ts to lock in the gain.`,
        );
      }
    } else if (lines > MAX_NEW_FILE_LINES) {
      violations.push(
        `[file-size] File "${rel}" is ${String(lines)} lines (limit: ${String(MAX_NEW_FILE_LINES)}). Split into focused submodules.`,
      );
    }
  }
  for (const rel of Object.keys(LEGACY_MAX_LINES)) {
    if (!seenLegacy.has(rel)) {
      violations.push(
        `[file-size] Stale entry "${rel}" in LEGACY_MAX_LINES no longer exists — remove it from scripts/lint-arch.ts.`,
      );
    }
  }

  // 3. No versioned Rust filenames (v<N>_*.rs)
  const rustFiles = walkFiles(path.join(repoRoot, 'crates'), (rel) => rel.endsWith('.rs'));
  for (const rel of rustFiles) {
    if (/\/v\d+_[^/]+\.rs$/.test(rel) && !LEGACY_VERSIONED_RS_ALLOWLIST.has(rel)) {
      violations.push(
        `[naming] Versioned Rust filename "${rel}" is forbidden; name modules by domain role instead of version numbers.`,
      );
    }
  }

  // 4. No hardcoded developer/worktree/brain paths in production source
  const sourceFiles = [
    ...rustFiles,
    ...walkFiles(path.join(repoRoot, 'crates/lablife-worker/worker'), (rel) => {
      return rel.endsWith('.ts') && !rel.endsWith('/worker-configuration.d.ts');
    }),
    ...walkFiles(path.join(repoRoot, 'packages'), (rel) => {
      if (!rel.endsWith('.ts') && !rel.endsWith('.tsx')) return false;
      return !rel.includes('/scripts/');
    }),
    ...walkFiles(path.join(repoRoot, 'apps'), (rel) => rel.endsWith('.ts') || rel.endsWith('.tsx')),
  ];

  for (const rel of sourceFiles) {
    const content = fs.readFileSync(path.join(repoRoot, rel), 'utf8');
    for (const { re, label } of HARDCODED_PATH_PATTERNS) {
      if (re.test(content)) {
        violations.push(`[hardcoded-path] "${rel}" contains a hardcoded ${label}.`);
      }
    }
  }

  // 5. Model manifest & SHA-256 integrity for Git-tracked neural binaries
  const manifestPath = path.join(repoRoot, 'data/models/manifest.toml');
  if (!fs.existsSync(manifestPath)) {
    violations.push('[models] Missing data/models/manifest.toml.');
  } else {
    const manifestEntries = parseModelManifest(manifestPath);
    const byPath = new Map(manifestEntries.map((e) => [e.path, e]));

    const trackedModels = execFileSync('git', ['ls-files', '*.laz', '*.slz', '*.llnn'], {
      cwd: repoRoot,
      encoding: 'utf8',
    })
      .split('\n')
      .map((s) => s.trim())
      .filter((s) => s.length > 0);

    for (const modelRel of trackedModels) {
      const entry = byPath.get(modelRel);
      if (!entry) {
        violations.push(
          `[models] Git-tracked weight binary "${modelRel}" is missing from data/models/manifest.toml.`,
        );
      }
    }

    for (const entry of manifestEntries) {
      const abs = path.join(repoRoot, entry.path);
      if (!fs.existsSync(abs)) continue;
      const actualSha = sha256File(abs);
      if (actualSha !== entry.sha256) {
        violations.push(
          `[models] SHA-256 mismatch for "${entry.id}" (${entry.path}): manifest=${entry.sha256}, actual=${actualSha}.`,
        );
      }
    }
  }

  // 6. Dockerfile workspace package manifest parity (prevents `pnpm install --frozen-lockfile` Docker breaks)
  const dockerfilePath = path.join(repoRoot, 'Dockerfile');
  if (!fs.existsSync(dockerfilePath)) {
    violations.push('[dockerfile] Missing root Dockerfile.');
  } else {
    const dockerfileText = fs.readFileSync(dockerfilePath, 'utf8');
    const installIdx = dockerfileText.indexOf('RUN pnpm install --frozen-lockfile');
    if (installIdx === -1) {
      violations.push('[dockerfile] Dockerfile is missing `RUN pnpm install --frozen-lockfile`.');
    } else {
      const preInstallSection = dockerfileText.slice(0, installIdx);
      const copiedManifests = new Set<string>();
      for (const rawLine of preInstallSection.split('\n')) {
        const match = /^COPY\s+((?:packages|apps)\/[^/\s]+\/package\.json)\s+/.exec(rawLine.trim());
        if (match?.[1]) {
          copiedManifests.add(match[1]);
        }
      }

      const trackedWorkspaceManifests = execFileSync(
        'git',
        ['ls-files', 'packages/*/package.json', 'apps/*/package.json'],
        { cwd: repoRoot, encoding: 'utf8' },
      )
        .split('\n')
        .map((s) => s.trim())
        .filter((s) => s.length > 0);
      const trackedSet = new Set(trackedWorkspaceManifests);

      for (const manifestRel of trackedWorkspaceManifests) {
        if (!copiedManifests.has(manifestRel)) {
          const dir = path.posix.dirname(manifestRel);
          violations.push(
            `[dockerfile] Workspace package "${manifestRel}" is missing \`COPY ${manifestRel} ${dir}/\` before \`RUN pnpm install --frozen-lockfile\` in Dockerfile.`,
          );
        }
      }
      for (const copiedRel of copiedManifests) {
        if (!trackedSet.has(copiedRel)) {
          violations.push(
            `[dockerfile] Dockerfile copies retired/untracked manifest "${copiedRel}" before \`RUN pnpm install --frozen-lockfile\`.`,
          );
        }
      }
    }

    const rootPkgJsonPath = path.join(repoRoot, 'package.json');
    if (fs.existsSync(rootPkgJsonPath)) {
      const rootPkg: unknown = JSON.parse(fs.readFileSync(rootPkgJsonPath, 'utf8'));
      const pkgMgr =
        isRecord(rootPkg) && typeof rootPkg.packageManager === 'string'
          ? rootPkg.packageManager
          : null;
      if (pkgMgr && pkgMgr.startsWith('pnpm@')) {
        const dockerPnpmMatch = /\bpnpm@([0-9]+(?:\.[0-9]+)*)\b/.exec(dockerfileText);
        if (!dockerPnpmMatch || `pnpm@${dockerPnpmMatch[1]}` !== pkgMgr) {
          violations.push(
            `[dockerfile] Dockerfile pnpm version (${dockerPnpmMatch ? `pnpm@${dockerPnpmMatch[1]}` : 'missing'}) does not match package.json packageManager (${pkgMgr}).`,
          );
        }
      }
    }
  }

  if (violations.length > 0) {
    console.error(`lint:arch failed with ${String(violations.length)} violation(s):`);
    for (const v of violations) {
      console.error(`  - ${v}`);
    }
    process.exit(1);
  }

  console.log(
    `lint:arch OK: checked Rust crate DAG, ${String(sizedFiles.length)} file-size ceilings, naming, paths, model manifest, and Dockerfile parity.`,
  );
}

const isDirectRun =
  process.argv[1] !== undefined && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (isDirectRun) {
  main();
}
