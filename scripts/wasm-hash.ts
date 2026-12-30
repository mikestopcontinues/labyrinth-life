import { createHash } from 'node:crypto';
import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

type WasmTarget = 'playtest' | 'worker';

type WasmTargetSpec = {
  readonly target: WasmTarget;
  readonly label: string;
  readonly hashFileRel: string;
  readonly binaryFileRel: string;
  readonly buildCommand: string;
  readonly rootFiles: readonly string[];
  readonly crates: readonly string[];
};

export const WASM_TARGETS: Readonly<Record<WasmTarget, WasmTargetSpec>> = {
  playtest: {
    target: 'playtest',
    label: 'Playtest',
    hashFileRel: 'packages/engine/dist-wasm/wasm-input-hash.txt',
    binaryFileRel: 'packages/engine/dist-wasm/lablife_wasm_bg.wasm',
    buildCommand: 'pnpm wasm:build',
    rootFiles: ['Cargo.toml', 'Cargo.lock'],
    crates: [
      'lablife-nn',
      'lablife-core',
      'lablife-rules',
      'lablife-ai',
      'lablife-solo',
      'lablife-solo-ai',
      'lablife-wasm',
    ],
  },
  worker: {
    target: 'worker',
    label: 'Worker',
    hashFileRel: 'crates/lablife-worker/pkg/wasm-input-hash.txt',
    binaryFileRel: 'crates/lablife-worker/pkg/lablife_worker_bg.wasm',
    buildCommand: 'pnpm worker:wasm:build',
    rootFiles: ['Cargo.toml', 'Cargo.lock', 'data/roles/base.json', 'data/models/manifest.toml'],
    crates: ['lablife-core', 'lablife-rules', 'lablife-solo', 'lablife-worker'],
  },
};

const ALL_TARGETS: readonly WasmTarget[] = ['playtest', 'worker'];

function compareCodeUnits(a: string, b: string): number {
  if (a < b) return -1;
  if (a > b) return 1;
  return 0;
}

function walkRsFiles(repoRoot: string, dir: string, out: string[]): void {
  if (!fs.existsSync(dir)) return;
  for (const entry of fs.readdirSync(dir, { withFileTypes: true })) {
    const full = path.join(dir, entry.name);
    if (entry.isDirectory()) {
      walkRsFiles(repoRoot, full, out);
    } else if (entry.isFile() && entry.name.endsWith('.rs')) {
      out.push(path.relative(repoRoot, full).replaceAll('\\', '/'));
    }
  }
}

function collectTargetInputs(repoRoot: string, target: WasmTarget): string[] {
  const spec = WASM_TARGETS[target];
  const files = new Set<string>();

  for (const rel of spec.rootFiles) {
    if (fs.existsSync(path.join(repoRoot, rel))) {
      files.add(rel);
    }
  }

  for (const crateName of spec.crates) {
    const crateRel = `crates/${crateName}`;
    for (const topFile of ['Cargo.toml', 'build.rs']) {
      const rel = `${crateRel}/${topFile}`;
      if (fs.existsSync(path.join(repoRoot, rel))) {
        files.add(rel);
      }
    }
    const srcFiles: string[] = [];
    walkRsFiles(repoRoot, path.join(repoRoot, crateRel, 'src'), srcFiles);
    for (const rel of srcFiles) {
      files.add(rel);
    }
  }

  return [...files].toSorted(compareCodeUnits);
}

export function computeWasmInputHash(repoRoot: string, target: WasmTarget): string {
  const inputs = collectTargetInputs(repoRoot, target);
  const hash = createHash('sha256');

  for (const rel of inputs) {
    const content = fs.readFileSync(path.join(repoRoot, rel));
    hash.update(rel, 'utf8');
    hash.update('\0');
    hash.update(String(content.byteLength), 'utf8');
    hash.update('\0');
    hash.update(content);
    hash.update('\0');
  }

  return hash.digest('hex');
}

export function writeWasmInputHash(repoRoot: string, target: WasmTarget): string {
  const spec = WASM_TARGETS[target];
  const digest = computeWasmInputHash(repoRoot, target);
  const absPath = path.join(repoRoot, spec.hashFileRel);
  fs.mkdirSync(path.dirname(absPath), { recursive: true });
  fs.writeFileSync(absPath, `${digest}\n`, 'utf8');
  return digest;
}

export function checkWasmInputHashes(repoRoot: string): string[] {
  const violations: string[] = [];

  for (const target of ALL_TARGETS) {
    const spec = WASM_TARGETS[target];
    const absPath = path.join(repoRoot, spec.hashFileRel);
    const binPath = path.join(repoRoot, spec.binaryFileRel);
    const expected = computeWasmInputHash(repoRoot, target);

    if (!fs.existsSync(binPath) || fs.statSync(binPath).size === 0) {
      violations.push(
        `[wasm-freshness] Missing or empty ${spec.label} WASM binary "${spec.binaryFileRel}". Run \`${spec.buildCommand}\`.`,
      );
    }

    if (!fs.existsSync(absPath)) {
      violations.push(
        `[wasm-freshness] Missing ${spec.label} WASM input hash "${spec.hashFileRel}" (expected=${expected}). Run \`${spec.buildCommand}\`.`,
      );
      continue;
    }

    const recorded = fs.readFileSync(absPath, 'utf8').trim();
    if (recorded !== expected) {
      violations.push(
        `[wasm-freshness] Stale ${spec.label} WASM artifact (${spec.hashFileRel}): recorded=${recorded || '<empty>'}, expected=${expected}. Run \`${spec.buildCommand}\`.`,
      );
    }
  }

  return violations;
}

function parseTargetsArg(raw: string | undefined): readonly WasmTarget[] | null {
  if (!raw || raw === 'all') return ALL_TARGETS;
  if (raw === 'playtest' || raw === 'worker') return [raw];
  return null;
}

function runCli(): void {
  const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');
  const [flag, targetArg] = process.argv.slice(2);

  if (flag === '--write') {
    const targets = parseTargetsArg(targetArg);
    if (!targets) {
      console.error('Usage: tsx scripts/wasm-hash.ts --write <playtest|worker|all>');
      process.exit(1);
    }
    for (const target of targets) {
      const digest = writeWasmInputHash(repoRoot, target);
      console.log(`Wrote ${WASM_TARGETS[target].hashFileRel} (${digest})`);
    }
    return;
  }

  if (flag === '--check') {
    const violations = checkWasmInputHashes(repoRoot);
    if (violations.length > 0) {
      for (const v of violations) {
        console.error(v);
      }
      process.exit(1);
    }
    console.log('WASM input hashes OK.');
    return;
  }

  if (flag === 'playtest' || flag === 'worker') {
    console.log(computeWasmInputHash(repoRoot, flag));
    return;
  }

  console.error(
    'Usage: tsx scripts/wasm-hash.ts [--write <playtest|worker|all> | --check | <playtest|worker>]',
  );
  process.exit(1);
}

const isDirectRun =
  process.argv[1] !== undefined && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (isDirectRun) {
  runCli();
}
