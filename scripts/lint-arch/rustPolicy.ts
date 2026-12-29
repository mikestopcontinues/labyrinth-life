import fs from 'node:fs';
import path from 'node:path';
import { stripTomlComment } from './cargo';

const UNSAFE_ALLOWED_CRATES = new Set(['lablife-nn', 'lablife-train', 'lablife-solo-train']);

const FORBID_UNSAFE_PATTERN = /^\s*#!\[forbid\(\s*unsafe_code\s*\)\]/m;
const TEMP_DIR_FORMAT_PATTERN = /\btemp_dir\s*\(\s*\)\s*\.\s*join\s*\(\s*format!/;

function listCrateDirs(repoRoot: string): { readonly name: string; readonly dir: string }[] {
  const cratesDir = path.join(repoRoot, 'crates');
  if (!fs.existsSync(cratesDir)) return [];
  const crates: { readonly name: string; readonly dir: string }[] = [];
  for (const entry of fs.readdirSync(cratesDir, { withFileTypes: true })) {
    if (!entry.isDirectory()) continue;
    const dir = path.join(cratesDir, entry.name);
    if (fs.existsSync(path.join(dir, 'Cargo.toml'))) {
      crates.push({ name: entry.name, dir });
    }
  }
  return crates;
}

export function checkRustForbidUnsafe(repoRoot: string): string[] {
  const violations: string[] = [];

  for (const { name, dir } of listCrateDirs(repoRoot)) {
    if (UNSAFE_ALLOWED_CRATES.has(name)) continue;

    const entrypoints = ['src/lib.rs', 'src/main.rs']
      .map((sub) => path.join(dir, sub))
      .filter((abs) => fs.existsSync(abs));

    if (entrypoints.length === 0) {
      violations.push(
        `[forbid-unsafe] Crate "${name}" has neither src/lib.rs nor src/main.rs to verify #![forbid(unsafe_code)].`,
      );
      continue;
    }

    for (const abs of entrypoints) {
      const content = fs.readFileSync(abs, 'utf8');
      if (!FORBID_UNSAFE_PATTERN.test(content)) {
        const rel = path.relative(repoRoot, abs).replaceAll('\\', '/');
        violations.push(
          `[forbid-unsafe] Crate "${name}" (${rel}) must declare #![forbid(unsafe_code)].`,
        );
      }
    }
  }

  return violations;
}

export function hasWorkspaceLintsInheritance(cargoTomlText: string): boolean {
  let inLintsTable = false;

  for (const rawLine of cargoTomlText.split('\n')) {
    const line = stripTomlComment(rawLine).trim();
    if (line.length === 0) continue;

    if (line.startsWith('[')) {
      inLintsTable = /^\[lints\]$/.test(line);
      continue;
    }

    if (inLintsTable && /^workspace\s*=\s*true$/.test(line)) {
      return true;
    }
    if (!inLintsTable && /^lints\.workspace\s*=\s*true$/.test(line)) {
      return true;
    }
  }

  return false;
}

export function hasPrivatePublishSetting(cargoTomlText: string): boolean {
  let inPackageTable = false;

  for (const rawLine of cargoTomlText.split('\n')) {
    const line = stripTomlComment(rawLine).trim();
    if (line.length === 0) continue;

    if (line.startsWith('[')) {
      inPackageTable = /^\[package\]$/.test(line);
      continue;
    }

    if (inPackageTable && /^publish(?:\.workspace\s*=\s*true|\s*=\s*false)$/.test(line)) {
      return true;
    }
  }

  return false;
}

export function checkRustWorkspacePublishDisabled(repoRoot: string): string[] {
  const violations: string[] = [];

  for (const { name, dir } of listCrateDirs(repoRoot)) {
    const cargoToml = path.join(dir, 'Cargo.toml');
    const content = fs.readFileSync(cargoToml, 'utf8');
    if (!hasPrivatePublishSetting(content)) {
      const rel = path.relative(repoRoot, cargoToml).replaceAll('\\', '/');
      violations.push(
        `[private-crate] Crate "${name}" (${rel}) must set \`publish.workspace = true\` or \`publish = false\` so cargo-deny allows internal path deps.`,
      );
    }
  }

  return violations;
}

export function checkRustWorkspaceLints(repoRoot: string): string[] {
  const violations: string[] = [];

  for (const { name, dir } of listCrateDirs(repoRoot)) {
    const cargoToml = path.join(dir, 'Cargo.toml');
    const content = fs.readFileSync(cargoToml, 'utf8');
    if (!hasWorkspaceLintsInheritance(content)) {
      const rel = path.relative(repoRoot, cargoToml).replaceAll('\\', '/');
      violations.push(
        `[workspace-lints] Crate "${name}" (${rel}) must inherit workspace lints via \`[lints]\` with \`workspace = true\`.`,
      );
    }
  }

  return violations;
}

export function findRustTempDirFormatViolations(rel: string, content: string): string[] {
  const uncommented = content
    .split('\n')
    .map((line) => {
      const commentIdx = line.indexOf('//');
      return commentIdx === -1 ? line : line.slice(0, commentIdx);
    })
    .join('\n');

  if (TEMP_DIR_FORMAT_PATTERN.test(uncommented)) {
    return [
      `[temp-dir] "${rel}" uses bare \`temp_dir().join(format!...)\`; use an RAII TestTempDir/atomic-counter helper instead.`,
    ];
  }
  return [];
}

export function checkRustTempDirFormat(repoRoot: string, rustFiles: readonly string[]): string[] {
  const violations: string[] = [];
  for (const rel of rustFiles) {
    const content = fs.readFileSync(path.join(repoRoot, rel), 'utf8');
    violations.push(...findRustTempDirFormatViolations(rel, content));
  }
  return violations;
}
