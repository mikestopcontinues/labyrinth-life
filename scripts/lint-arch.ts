import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { checkRustCrateDag, parseCargoNormalDepsText } from './lint-arch/cargo';
import {
  checkDisallowedTsStack,
  checkDockerfileParity,
  checkFileSizeCeilings,
  checkHardcodedPaths,
  checkModelManifestIntegrity,
  checkRustModuleNaming,
  isExcludedWalkDir,
  walkFiles,
} from './lint-arch/checks';
import {
  checkRustForbidUnsafe,
  checkRustTempDirFormat,
  checkRustWorkspaceLints,
  checkRustWorkspacePublishDisabled,
} from './lint-arch/rustPolicy';
import { checkWasmInputHashes } from './wasm-hash';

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

  // 7. #![forbid(unsafe_code)] on every safe crate
  violations.push(...checkRustForbidUnsafe(repoRoot));

  // 8. [lints] workspace = true & publish = false on every workspace crate
  violations.push(...checkRustWorkspaceLints(repoRoot));
  violations.push(...checkRustWorkspacePublishDisabled(repoRoot));

  // 9. Ban bare temp_dir().join(format!...) in Rust code & tests
  violations.push(...checkRustTempDirFormat(repoRoot, rustFiles));

  // 10. Ban disallowed TS stack packages (zod, tailwindcss, sass, less) & preprocessor files
  violations.push(...checkDisallowedTsStack(repoRoot));

  // 11. Committed WASM binary input-hash freshness (Playtest + Worker)
  violations.push(...checkWasmInputHashes(repoRoot));

  if (violations.length > 0) {
    console.error(`lint:arch failed with ${String(violations.length)} violation(s):`);
    for (const v of violations) {
      console.error(`  - ${v}`);
    }
    process.exit(1);
  }

  console.log(
    `lint:arch OK: checked Rust crate DAG & transitive isolation, ${String(fileSizeResult.checkedCount)} file-size ceilings, naming, paths, model manifest, Dockerfile parity, unsafe/workspace-lints/temp-dir policies, TS stack policy, and WASM input hashes.`,
  );
}

const isDirectRun =
  process.argv[1] !== undefined && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (isDirectRun) {
  main();
}
