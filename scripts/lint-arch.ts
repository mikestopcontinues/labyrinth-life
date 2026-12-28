import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { checkRustCrateDag, parseCargoNormalDepsText } from './lint-arch/cargo';
import {
  checkDockerfileParity,
  checkFileSizeCeilings,
  checkHardcodedPaths,
  checkModelManifestIntegrity,
  checkRustModuleNaming,
  isExcludedWalkDir,
  walkFiles,
} from './lint-arch/checks';

export { isExcludedWalkDir, parseCargoNormalDepsText };

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..');

function main() {
  const violations: string[] = [];

  // 1. Rust crate layer DAG (Cargo-authoritative via `cargo metadata`, with TOML 1.0 fallback)
  violations.push(...checkRustCrateDag(repoRoot));

  // 2. Shrink-only 650-LOC file-size ratchet across crates/, worker/, packages/, apps/, and scripts/
  const fileSizeResult = checkFileSizeCeilings(repoRoot);
  violations.push(...fileSizeResult.violations);

  // 3. No versioned Rust module paths (v<N>_*.rs or v<N>_*/)
  const rustFiles = walkFiles(repoRoot, path.join(repoRoot, 'crates'), (rel) =>
    rel.endsWith('.rs'),
  );
  violations.push(...checkRustModuleNaming(rustFiles));

  // 4. No hardcoded developer/worktree/brain paths in production source and scripts/
  violations.push(...checkHardcodedPaths(repoRoot, rustFiles));

  // 5. Model manifest & SHA-256 integrity for Git-tracked neural binaries
  violations.push(...checkModelManifestIntegrity(repoRoot));

  // 6. Dockerfile workspace package manifest parity
  violations.push(...checkDockerfileParity(repoRoot));

  if (violations.length > 0) {
    console.error(`lint:arch failed with ${String(violations.length)} violation(s):`);
    for (const v of violations) {
      console.error(`  - ${v}`);
    }
    process.exit(1);
  }

  console.log(
    `lint:arch OK: checked Rust crate DAG, ${String(fileSizeResult.checkedCount)} file-size ceilings, naming, paths, model manifest, and Dockerfile parity.`,
  );
}

const isDirectRun =
  process.argv[1] !== undefined && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (isDirectRun) {
  main();
}
