import fs from 'node:fs';
import path from 'node:path';
import { stripTomlComment } from './cargo';

const UNSAFE_ALLOWED_CRATES = new Set(['lablife-nn', 'lablife-train']);

const FORBID_UNSAFE_PATTERN = /^\s*#!\[forbid\(\s*unsafe_code\s*\)\]/m;
const TEMP_DIR_FORMAT_PATTERN = /\btemp_dir\s*\(\s*\)\s*\.\s*join\s*\(\s*format!/;
const TEMP_DIR_BINDING_PATTERN =
  /\blet\s+(?:mut\s+)?([A-Za-z_][A-Za-z0-9_]*)(?:\s*:\s*[^=;]+)?\s*=\s*(?:[A-Za-z_][A-Za-z0-9_]*::)*temp_dir\s*\(\s*\)\s*;/g;

export function stripRustComments(content: string): string {
  let out = '';
  let i = 0;
  let blockDepth = 0;

  while (i < content.length) {
    const ch = content[i] ?? '';
    const next = content[i + 1] ?? '';

    if (blockDepth > 0) {
      if (ch === '/' && next === '*') {
        blockDepth += 1;
        out += '  ';
        i += 2;
      } else if (ch === '*' && next === '/') {
        blockDepth -= 1;
        out += '  ';
        i += 2;
      } else if (ch === '\n') {
        out += '\n';
        i += 1;
      } else {
        out += ' ';
        i += 1;
      }
      continue;
    }

    if (ch === '/' && next === '/') {
      i += 2;
      while (i < content.length && content[i] !== '\n') {
        i += 1;
      }
      continue;
    }

    if (ch === '/' && next === '*') {
      blockDepth = 1;
      out += '  ';
      i += 2;
      continue;
    }

    if (
      (ch === 'r' || ((ch === 'b' || ch === 'c') && next === 'r')) &&
      (i === 0 || !/[A-Za-z0-9_]/.test(content[i - 1] ?? ''))
    ) {
      const rIdx = ch === 'r' ? i : i + 1;
      let hashes = 0;
      let j = rIdx + 1;
      while (content[j] === '#') {
        hashes += 1;
        j += 1;
      }
      if (content[j] === '"') {
        const start = i;
        j += 1;
        const closing = `"${'#'.repeat(hashes)}`;
        const closeIdx = content.indexOf(closing, j);
        if (closeIdx === -1) {
          out += content.slice(start);
          break;
        }
        const end = closeIdx + closing.length;
        out += content.slice(start, end);
        i = end;
        continue;
      }
    }

    if (ch === '"') {
      const start = i;
      i += 1;
      while (i < content.length) {
        if (content[i] === '\\') {
          i += 2;
          continue;
        }
        if (content[i] === '"') {
          i += 1;
          break;
        }
        i += 1;
      }
      out += content.slice(start, i);
      continue;
    }

    if (ch === "'") {
      if (next === '\\' && i + 2 < content.length) {
        let j = i + 2;
        if (content[j] === 'x' || content[j] === 'u') {
          while (j < content.length && content[j] !== "'" && content[j] !== '\n') {
            j += 1;
          }
          if (content[j] === "'") {
            out += content.slice(i, j + 1);
            i = j + 1;
            continue;
          }
        } else if (content[i + 3] === "'") {
          out += content.slice(i, i + 4);
          i += 4;
          continue;
        }
      } else if (next !== '\n' && next !== "'" && content[i + 2] === "'") {
        out += content.slice(i, i + 3);
        i += 3;
        continue;
      }
    }

    out += ch;
    i += 1;
  }

  return out;
}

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
      const content = stripRustComments(fs.readFileSync(abs, 'utf8'));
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
  const uncommented = stripRustComments(content);

  if (TEMP_DIR_FORMAT_PATTERN.test(uncommented)) {
    return [
      `[temp-dir] "${rel}" uses bare \`temp_dir().join(format!...)\`; use an RAII TestTempDir/atomic-counter helper instead.`,
    ];
  }

  for (const match of uncommented.matchAll(TEMP_DIR_BINDING_PATTERN)) {
    const varName = match[1];
    if (!varName) continue;
    const afterBinding = uncommented.slice((match.index ?? 0) + match[0].length);
    const joinFormatPattern = new RegExp(`\\b${varName}\\s*\\.\\s*join\\s*\\(\\s*format!`);
    if (joinFormatPattern.test(afterBinding)) {
      return [
        `[temp-dir] "${rel}" binds \`temp_dir()\` to \`${varName}\` and calls \`${varName}.join(format!...)\`; use an RAII TestTempDir/atomic-counter helper instead.`,
      ];
    }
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
