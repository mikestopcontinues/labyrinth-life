import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';

export const MAX_NEW_FILE_LINES = 650;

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

export function walkFiles(
  repoRoot: string,
  dir: string,
  predicate: (rel: string) => boolean,
  out: string[] = [],
): string[] {
  if (!fs.existsSync(dir)) return out;
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    const rel = path.relative(repoRoot, full).replaceAll('\\', '/');
    if (entry.isDirectory()) {
      if (isExcludedWalkDir(rel, entry.name)) {
        continue;
      }
      walkFiles(repoRoot, full, predicate, out);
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

export function isSizedScriptFile(rel: string): boolean {
  if (!rel.startsWith('scripts/') || !rel.endsWith('.ts')) return false;
  if (rel.endsWith('.d.ts') || rel.endsWith('.test.ts') || rel.endsWith('.mock.ts')) {
    return false;
  }
  return true;
}

export function collectSizedFiles(repoRoot: string): string[] {
  return [
    ...walkFiles(repoRoot, path.join(repoRoot, 'crates'), (rel) => {
      if (rel.endsWith('.rs')) {
        if (
          rel.includes('/tests/') ||
          rel.endsWith('/proptest_invariants.rs') ||
          rel.endsWith('_tests.rs') ||
          rel.endsWith('/tests.rs')
        ) {
          return false;
        }
        return true;
      }
      if (rel.startsWith('crates/lablife-worker/worker/') && rel.endsWith('.ts')) {
        return !rel.endsWith('.d.ts') && !rel.endsWith('.test.ts');
      }
      return false;
    }),
    ...walkFiles(repoRoot, path.join(repoRoot, 'packages'), (rel) => {
      if (!rel.endsWith('.ts') && !rel.endsWith('.tsx')) return false;
      if (rel.includes('/scripts/') || rel.endsWith('.test.ts') || rel.endsWith('.test.tsx')) {
        return false;
      }
      if (rel.endsWith('.mock.ts')) return false;
      return true;
    }),
    ...walkFiles(repoRoot, path.join(repoRoot, 'apps'), (rel) => {
      if (!rel.includes('/src/') && !rel.includes('/e2e/')) return false;
      if (!rel.endsWith('.ts') && !rel.endsWith('.tsx')) return false;
      if (
        rel.endsWith('.d.ts') ||
        rel.endsWith('.test.ts') ||
        rel.endsWith('.test.tsx') ||
        rel.endsWith('.spec.ts') ||
        rel.endsWith('.mock.ts')
      ) {
        return false;
      }
      return true;
    }),
    ...walkFiles(repoRoot, path.join(repoRoot, 'scripts'), isSizedScriptFile),
  ];
}

export function checkFileSizeCeilings(repoRoot: string): {
  readonly violations: string[];
  readonly checkedCount: number;
} {
  const sizedFiles = collectSizedFiles(repoRoot);
  const violations: string[] = [];

  for (const rel of sizedFiles) {
    const lines = countLines(path.join(repoRoot, rel));
    if (lines > MAX_NEW_FILE_LINES) {
      violations.push(
        `[file-size] File "${rel}" is ${String(lines)} lines (limit: ${String(MAX_NEW_FILE_LINES)}). Split into focused submodules.`,
      );
    }
  }

  return { violations, checkedCount: sizedFiles.length };
}

export function checkRustModuleNaming(rustFiles: readonly string[]): string[] {
  const violations: string[] = [];
  for (const rel of rustFiles) {
    if (/\/v\d+_[^/]+(\/|\.rs$)/.test(rel)) {
      violations.push(
        `[naming] Versioned Rust module path "${rel}" is forbidden; name modules by domain role instead of version numbers.`,
      );
    }
  }
  return violations;
}

export function findHardcodedPathViolations(rel: string, content: string): string[] {
  const violations: string[] = [];
  for (const { re, label } of HARDCODED_PATH_PATTERNS) {
    if (re.test(content)) {
      violations.push(`[hardcoded-path] "${rel}" contains a hardcoded ${label}.`);
    }
  }
  return violations;
}

export function checkHardcodedPaths(repoRoot: string, rustFiles: readonly string[]): string[] {
  const sourceFiles = [
    ...rustFiles,
    ...walkFiles(repoRoot, path.join(repoRoot, 'crates/lablife-worker/worker'), (rel) => {
      return rel.endsWith('.ts') && !rel.endsWith('/worker-configuration.d.ts');
    }),
    ...walkFiles(repoRoot, path.join(repoRoot, 'packages'), (rel) => {
      if (!rel.endsWith('.ts') && !rel.endsWith('.tsx')) return false;
      return !rel.includes('/scripts/');
    }),
    ...walkFiles(
      repoRoot,
      path.join(repoRoot, 'apps'),
      (rel) => rel.endsWith('.ts') || rel.endsWith('.tsx'),
    ),
    ...walkFiles(repoRoot, path.join(repoRoot, 'scripts'), (rel) => rel.endsWith('.ts')),
  ];

  const violations: string[] = [];
  for (const rel of sourceFiles) {
    const content = fs.readFileSync(path.join(repoRoot, rel), 'utf8');
    violations.push(...findHardcodedPathViolations(rel, content));
  }
  return violations;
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

export function checkModelManifestIntegrity(repoRoot: string): string[] {
  const violations: string[] = [];
  const manifestPath = path.join(repoRoot, 'data/models/manifest.toml');
  if (!fs.existsSync(manifestPath)) {
    return ['[models] Missing data/models/manifest.toml.'];
  }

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
    if (!byPath.has(modelRel)) {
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

  return violations;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null;
}

export function checkDockerfileParity(repoRoot: string): string[] {
  const violations: string[] = [];
  const dockerfilePath = path.join(repoRoot, 'Dockerfile');
  if (!fs.existsSync(dockerfilePath)) {
    return ['[dockerfile] Missing root Dockerfile.'];
  }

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

  return violations;
}

const DISALLOWED_TS_PACKAGES = new Set(['zod', 'tailwindcss', 'sass', 'less']);
const DISALLOWED_CSS_PREPROCESSOR_EXTS = ['.scss', '.sass', '.less'] as const;
const DEP_SECTIONS = [
  'dependencies',
  'devDependencies',
  'optionalDependencies',
  'peerDependencies',
] as const;

export function isDisallowedTsPackage(pkgName: string): boolean {
  return DISALLOWED_TS_PACKAGES.has(pkgName) || pkgName.startsWith('@tailwindcss/');
}

function collectWorkspacePackageJsonPaths(repoRoot: string): string[] {
  const results: string[] = [];
  const rootPkg = path.join(repoRoot, 'package.json');
  if (fs.existsSync(rootPkg)) {
    results.push('package.json');
  }
  for (const workspaceDir of ['packages', 'apps']) {
    const absWorkspaceDir = path.join(repoRoot, workspaceDir);
    if (!fs.existsSync(absWorkspaceDir)) continue;
    for (const entry of fs.readdirSync(absWorkspaceDir, { withFileTypes: true })) {
      if (!entry.isDirectory()) continue;
      const rel = `${workspaceDir}/${entry.name}/package.json`;
      if (fs.existsSync(path.join(repoRoot, rel))) {
        results.push(rel);
      }
    }
  }
  return results;
}

export function checkDisallowedTsStack(repoRoot: string): string[] {
  const violations: string[] = [];

  for (const relPkg of collectWorkspacePackageJsonPaths(repoRoot)) {
    const raw: unknown = JSON.parse(fs.readFileSync(path.join(repoRoot, relPkg), 'utf8'));
    if (!isRecord(raw)) continue;
    for (const section of DEP_SECTIONS) {
      const deps = raw[section];
      if (!isRecord(deps)) continue;
      for (const depName of Object.keys(deps)) {
        if (isDisallowedTsPackage(depName)) {
          violations.push(
            `[ts-stack] Disallowed package "${depName}" in ${relPkg} (${section}); use Valibot and native CSS Modules instead.`,
          );
        }
      }
    }
  }

  for (const rootDir of ['apps', 'packages']) {
    const badStyles = walkFiles(repoRoot, path.join(repoRoot, rootDir), (rel) =>
      DISALLOWED_CSS_PREPROCESSOR_EXTS.some((ext) => rel.endsWith(ext)),
    );
    for (const rel of badStyles) {
      violations.push(
        `[ts-stack] Disallowed CSS preprocessor file "${rel}"; use native CSS Modules (.module.css / .css) instead.`,
      );
    }
  }

  return violations;
}
