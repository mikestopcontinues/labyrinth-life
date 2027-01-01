import fs from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import { describe, expect, test } from 'vitest';
import {
  checkRustCrateDag,
  computeTransitiveDeps,
  parseCargoTreeTransitiveDeps,
} from './lint-arch/cargo';
import {
  checkDisallowedTsStack,
  checkFileSizeCeilings,
  checkHardcodedPaths,
  collectSizedFiles,
  findHardcodedPathViolations,
  isDisallowedTsPackage,
  isSizedScriptFile,
  MAX_NEW_FILE_LINES,
} from './lint-arch/checks';
import {
  checkRustForbidUnsafe,
  checkRustTempDirFormat,
  checkRustWorkspaceLints,
  checkRustWorkspacePublishDisabled,
  findRustTempDirFormatViolations,
  hasPrivatePublishSetting,
  hasWorkspaceLintsInheritance,
  stripRustComments,
} from './lint-arch/rustPolicy';
import {
  checkWasmInputHashes,
  computeWasmInputHash,
  WASM_TARGETS,
  writeWasmInputHash,
} from './wasm-hash';

function withTempDir(run: (tmpRoot: string) => void): void {
  const tmpRoot = fs.mkdtempSync(path.join(os.tmpdir(), 'lablife-lint-arch-'));
  try {
    run(tmpRoot);
  } finally {
    fs.rmSync(tmpRoot, { recursive: true, force: true });
  }
}

function withCiEnv(value: string | undefined, run: () => void): void {
  const previous = process.env.CI;
  if (value === undefined) {
    delete process.env.CI;
  } else {
    process.env.CI = value;
  }
  try {
    run();
  } finally {
    if (previous === undefined) {
      delete process.env.CI;
    } else {
      process.env.CI = previous;
    }
  }
}

function writeTmpFile(root: string, rel: string, content: string): void {
  const abs = path.join(root, rel);
  fs.mkdirSync(path.dirname(abs), { recursive: true });
  fs.writeFileSync(abs, content, 'utf8');
}

describe('lint-arch scripts/ guardrails', () => {
  test('isSizedScriptFile includes production scripts/**/*.ts and excludes test/declaration files', () => {
    expect(isSizedScriptFile('scripts/lint-arch.ts')).toBe(true);
    expect(isSizedScriptFile('scripts/lint-arch/checks.ts')).toBe(true);
    expect(isSizedScriptFile('scripts/worker-local/helpers.ts')).toBe(true);

    expect(isSizedScriptFile('scripts/migrate-data.test.ts')).toBe(false);
    expect(isSizedScriptFile('scripts/lint-arch.test.ts')).toBe(false);
    expect(isSizedScriptFile('scripts/types.d.ts')).toBe(false);
    expect(isSizedScriptFile('scripts/fixture.mock.ts')).toBe(false);
    expect(isSizedScriptFile('apps/playtest/src/main.ts')).toBe(false);
  });

  test('enforces 650-LOC size ceiling and hardcoded-path bans inside scripts/**/*.ts', () => {
    withTempDir((tmpRoot) => {
      const oversizeContent = 'const x = 1;\n'.repeat(MAX_NEW_FILE_LINES + 1);
      writeTmpFile(tmpRoot, 'scripts/sub/too-big.ts', oversizeContent);
      // Test files in scripts/ are exempt from the 650-LOC ceiling just like packages/ and apps/
      writeTmpFile(tmpRoot, 'scripts/sub/too-big.test.ts', oversizeContent);

      const sizeResult = checkFileSizeCeilings(tmpRoot);
      expect(sizeResult.checkedCount).toBe(1);
      expect(sizeResult.violations).toHaveLength(1);
      expect(sizeResult.violations[0]).toContain('scripts/sub/too-big.ts');

      // Construct forbidden path strings dynamically so this test file itself stays clean
      const userHomePath = ['', 'Users', 'alice', 'repo'].join('/');
      const brainPath = ['.gemini', 'antigravity', 'brain', 'abc'].join('/');
      const siblingPath = ['..', 'labyrinth-life-wt-other'].join('/');

      writeTmpFile(
        tmpRoot,
        'scripts/sub/leaks.ts',
        `const a = "${userHomePath}";\nconst b = "${brainPath}";\nconst c = "${siblingPath}";\n`,
      );

      const pathViolations = checkHardcodedPaths(tmpRoot, []);
      expect(pathViolations).toHaveLength(3);
      expect(pathViolations.every((v) => v.includes('scripts/sub/leaks.ts'))).toBe(true);

      expect(findHardcodedPathViolations('scripts/clean.ts', 'const ok = "./relative";')).toEqual(
        [],
      );
    });
  });

  test('collectSizedFiles excludes Rust unit-test helper files (*_tests.rs and tests.rs)', () => {
    withTempDir((tmpRoot) => {
      writeTmpFile(tmpRoot, 'crates/lablife-core/src/lib.rs', 'pub fn ok() {}\n');
      writeTmpFile(tmpRoot, 'crates/lablife-core/src/calib_tests.rs', 'fn t() {}\n');
      writeTmpFile(tmpRoot, 'crates/lablife-core/src/mod_a/tests.rs', 'fn t() {}\n');
      writeTmpFile(tmpRoot, 'crates/lablife-core/tests/integration.rs', 'fn t() {}\n');
      writeTmpFile(tmpRoot, 'crates/lablife-core/src/proptest_invariants.rs', 'fn t() {}\n');

      const sized = collectSizedFiles(tmpRoot);
      expect(sized).toEqual(['crates/lablife-core/src/lib.rs']);
    });
  });
});

describe('lint-arch Rust policy guardrails', () => {
  test('checkRustForbidUnsafe enforces #![forbid(unsafe_code)] on all non-exempt crates including lablife-solo-train and strips block comments', () => {
    withTempDir((tmpRoot) => {
      // Safe crate with leading block comment + real forbid attribute passes
      writeTmpFile(tmpRoot, 'crates/lablife-core/Cargo.toml', '[package]\nname = "lablife-core"\n');
      writeTmpFile(
        tmpRoot,
        'crates/lablife-core/src/lib.rs',
        '/* header comment */\n#![forbid(unsafe_code)]\n',
      );

      // Exempt crates (nn, train only) pass without forbid attribute
      writeTmpFile(tmpRoot, 'crates/lablife-nn/Cargo.toml', '[package]\nname = "lablife-nn"\n');
      writeTmpFile(tmpRoot, 'crates/lablife-nn/src/lib.rs', 'pub fn simd() {}\n');
      writeTmpFile(
        tmpRoot,
        'crates/lablife-train/Cargo.toml',
        '[package]\nname = "lablife-train"\n',
      );
      writeTmpFile(tmpRoot, 'crates/lablife-train/src/main.rs', 'fn main() {}\n');

      // lablife-solo-train is NO LONGER exempt
      writeTmpFile(
        tmpRoot,
        'crates/lablife-solo-train/Cargo.toml',
        '[package]\nname = "lablife-solo-train"\n',
      );
      writeTmpFile(tmpRoot, 'crates/lablife-solo-train/src/main.rs', 'fn main() {}\n');

      // Safe crate with line-commented forbid attribute fails
      writeTmpFile(
        tmpRoot,
        'crates/lablife-rules/Cargo.toml',
        '[package]\nname = "lablife-rules"\n',
      );
      writeTmpFile(
        tmpRoot,
        'crates/lablife-rules/src/lib.rs',
        '// #![forbid(unsafe_code)]\npub fn bad() {}\n',
      );

      // Safe crate with block-commented (including nested) forbid attribute fails
      writeTmpFile(tmpRoot, 'crates/lablife-ai/Cargo.toml', '[package]\nname = "lablife-ai"\n');
      writeTmpFile(
        tmpRoot,
        'crates/lablife-ai/src/lib.rs',
        '/* outer /* #![forbid(unsafe_code)] */\n#![forbid(unsafe_code)]\n*/\npub fn bad() {}\n',
      );

      // Safe crate with both lib.rs (passing) and main.rs (missing) fails on main.rs
      writeTmpFile(tmpRoot, 'crates/lablife-jury/Cargo.toml', '[package]\nname = "lablife-jury"\n');
      writeTmpFile(tmpRoot, 'crates/lablife-jury/src/lib.rs', '#![forbid(unsafe_code)]\n');
      writeTmpFile(tmpRoot, 'crates/lablife-jury/src/main.rs', 'fn main() {}\n');

      const violations = checkRustForbidUnsafe(tmpRoot);
      expect(violations).toHaveLength(4);
      expect(violations.some((v) => v.includes('crates/lablife-solo-train/src/main.rs'))).toBe(
        true,
      );
      expect(violations.some((v) => v.includes('crates/lablife-rules/src/lib.rs'))).toBe(true);
      expect(violations.some((v) => v.includes('crates/lablife-ai/src/lib.rs'))).toBe(true);
      expect(violations.some((v) => v.includes('crates/lablife-jury/src/main.rs'))).toBe(true);
    });
  });

  test('checkRustWorkspaceLints enforces [lints] workspace = true on every crate', () => {
    expect(
      hasWorkspaceLintsInheritance('[package]\nname = "a"\n\n[lints]\nworkspace = true\n'),
    ).toBe(true);
    expect(hasWorkspaceLintsInheritance('[package]\nname = "a"\nlints.workspace = true\n')).toBe(
      true,
    );
    expect(
      hasWorkspaceLintsInheritance('[package]\nname = "a"\n[lints]\n# workspace = true\n'),
    ).toBe(false);
    expect(
      hasWorkspaceLintsInheritance('[package]\nname = "a"\n[dependencies]\nworkspace = true\n'),
    ).toBe(false);

    withTempDir((tmpRoot) => {
      writeTmpFile(
        tmpRoot,
        'crates/lablife-core/Cargo.toml',
        '[package]\nname = "lablife-core"\n\n[lints]\nworkspace = true\n',
      );
      writeTmpFile(
        tmpRoot,
        'crates/lablife-rules/Cargo.toml',
        '[package]\nname = "lablife-rules"\n',
      );

      const violations = checkRustWorkspaceLints(tmpRoot);
      expect(violations).toHaveLength(1);
      expect(violations[0]).toContain('crates/lablife-rules/Cargo.toml');
    });
  });

  test('checkRustWorkspacePublishDisabled enforces publish = false or publish.workspace = true', () => {
    expect(hasPrivatePublishSetting('[package]\nname = "a"\npublish.workspace = true\n')).toBe(
      true,
    );
    expect(hasPrivatePublishSetting('[package]\nname = "a"\npublish = false\n')).toBe(true);
    expect(hasPrivatePublishSetting('[package]\nname = "a"\npublish = true\n')).toBe(false);
    expect(hasPrivatePublishSetting('[package]\nname = "a"\n')).toBe(false);

    withTempDir((tmpRoot) => {
      writeTmpFile(
        tmpRoot,
        'crates/lablife-core/Cargo.toml',
        '[package]\nname = "lablife-core"\npublish.workspace = true\n',
      );
      writeTmpFile(
        tmpRoot,
        'crates/lablife-rules/Cargo.toml',
        '[package]\nname = "lablife-rules"\n',
      );
      const violations = checkRustWorkspacePublishDisabled(tmpRoot);
      expect(violations).toHaveLength(1);
      expect(violations[0]).toContain('crates/lablife-rules/Cargo.toml');
    });
  });

  test('checkRustTempDirFormat bans direct and variable-bound temp_dir().join(format!...) while ignoring comments', () => {
    expect(stripRustComments('let s = "/* keep */"; /* drop */ let x = 1; // tail\n')).toContain(
      '"/* keep */"',
    );
    expect(stripRustComments('/* outer /* inner */ still */ pub fn ok() {}')).not.toContain(
      'inner',
    );

    expect(
      findRustTempDirFormatViolations(
        'crates/lablife-lab/src/store.rs',
        'let p = std::env::temp_dir().join(format!("test-{}", std::process::id()));',
      ),
    ).toHaveLength(1);

    expect(
      findRustTempDirFormatViolations(
        'crates/lablife-lab/tests/db.rs',
        'let p = std::env::temp_dir()\n  .join(format!("foo-{}", id));',
      ),
    ).toHaveLength(1);

    // Variable-bound temp_dir() followed by .join(format!(...)) is caught
    expect(
      findRustTempDirFormatViolations(
        'crates/lablife-lab/src/store.rs',
        'let base = std::env::temp_dir();\nlet p = base.join(format!("job-{id}.json"));',
      ),
    ).toHaveLength(1);

    expect(
      findRustTempDirFormatViolations(
        'crates/lablife-lab/src/store.rs',
        'let mut tmp: PathBuf = env::temp_dir();\nlet p = tmp\n  .join(format!("job-{id}"));',
      ),
    ).toHaveLength(1);

    // String literal with // or /* before a real violation must not mask the violation
    expect(
      findRustTempDirFormatViolations(
        'crates/lablife-lab/src/store.rs',
        'let url = "https://example.com/*x"; let base = std::env::temp_dir(); base.join(format!("x"));',
      ),
    ).toHaveLength(1);

    // Line-commented and block-commented examples pass
    expect(
      findRustTempDirFormatViolations(
        'crates/lablife-lab/src/store.rs',
        '// Never use temp_dir().join(format!...) here\n/* let base = std::env::temp_dir(); base.join(format!("x")); */\nlet dir = TestTempDir::new("store");',
      ),
    ).toEqual([]);

    // Legitimate RAII helper passing pre-bound name into base.join(name) passes
    expect(
      findRustTempDirFormatViolations(
        'crates/lablife-lab/src/store.rs',
        'let base = std::env::temp_dir();\nlet name = format!("raii-{pid}-{nanos}-{seq}");\nlet path = base.join(name);',
      ),
    ).toEqual([]);

    withTempDir((tmpRoot) => {
      writeTmpFile(
        tmpRoot,
        'crates/lablife-lab/tests/bad.rs',
        'fn t() { let base = std::env::temp_dir(); let _ = base.join(format!("x-{}", 1)); }\n',
      );
      const violations = checkRustTempDirFormat(tmpRoot, ['crates/lablife-lab/tests/bad.rs']);
      expect(violations).toHaveLength(1);
      expect(violations[0]).toContain('crates/lablife-lab/tests/bad.rs');
    });
  });

  test('parseCargoTreeTransitiveDeps and computeTransitiveDeps resolve transitive edges', () => {
    const sampleTree = [
      '0lablife-jury v0.1.0 (/repo/crates/lablife-jury)',
      '1reqwest v0.13.5',
      '2rustls v0.23.48',
      '3ring v0.17.14',
      '',
      '0lablife-labd v0.1.0 (/repo/crates/lablife-labd)',
      '1lablife-jury v0.1.0 (/repo/crates/lablife-jury) (*)',
      '',
      '0lablife-solo-ai v0.1.0 (/repo/crates/lablife-solo-ai)',
      '1lablife-solo v0.1.0 (/repo/crates/lablife-solo)',
      '2rayon v1.12.0',
    ].join('\n');

    const treeDeps = parseCargoTreeTransitiveDeps(sampleTree);
    expect(treeDeps.get('lablife-jury')?.has('ring')).toBe(true);
    expect(treeDeps.get('lablife-labd')?.has('ring')).toBe(true);
    expect(treeDeps.get('lablife-solo-ai')?.has('rayon')).toBe(true);

    const directMap = new Map<string, string[]>([
      ['lablife-solo-ai', ['lablife-solo']],
      ['lablife-solo', ['rayon']],
      ['lablife-jury', ['chrono']],
    ]);
    const closure = computeTransitiveDeps(directMap);
    expect(closure.get('lablife-solo-ai')?.has('rayon')).toBe(true);
    expect(closure.get('lablife-jury')?.has('chrono')).toBe(true);
  });

  test('checkRustCrateDag enforces transitive isolation for pure WASM, solo-ai rayon, and non-Burn crypto/time crates', () => {
    withCiEnv(undefined, () => {
      withTempDir((tmpRoot) => {
        writeTmpFile(
          tmpRoot,
          'crates/lablife-core/Cargo.toml',
          '[package]\nname = "lablife-core"\n[dependencies]\nopenssl-sys = "0.9"\n',
        );
        writeTmpFile(
          tmpRoot,
          'crates/lablife-solo/Cargo.toml',
          '[package]\nname = "lablife-solo"\n[dependencies]\nlablife-core = { path = "../lablife-core" }\nrayon = "1"\n',
        );
        writeTmpFile(
          tmpRoot,
          'crates/lablife-solo-ai/Cargo.toml',
          '[package]\nname = "lablife-solo-ai"\n[dependencies]\nlablife-solo = { path = "../lablife-solo" }\n',
        );
        writeTmpFile(
          tmpRoot,
          'crates/lablife-jury/Cargo.toml',
          '[package]\nname = "lablife-jury"\n[dependencies]\nring = "0.17"\nchrono = "0.4"\n',
        );
        // Burn trainer crates are exempt from the ring/chrono/openssl-sys non-Burn check
        writeTmpFile(
          tmpRoot,
          'crates/lablife-train/Cargo.toml',
          '[package]\nname = "lablife-train"\n[dependencies]\nchrono = "0.4"\n',
        );

        const violations = checkRustCrateDag(tmpRoot);
        expect(
          violations.some((v) => v.includes('lablife-core') && v.includes('openssl-sys')),
        ).toBe(true);
        expect(violations.some((v) => v.includes('lablife-solo-ai') && v.includes('rayon'))).toBe(
          true,
        );
        expect(
          violations.some((v) => v.includes('lablife-solo-ai') && v.includes('openssl-sys')),
        ).toBe(true);
        expect(violations.some((v) => v.includes('lablife-jury') && v.includes('ring'))).toBe(true);
        expect(violations.some((v) => v.includes('lablife-jury') && v.includes('chrono'))).toBe(
          true,
        );
        expect(violations.some((v) => v.includes('lablife-train'))).toBe(false);
      });
    });
  });

  test('checkRustCrateDag falls back outside CI but fails loudly when CI=true or CI=1 and cargo tree fails', () => {
    withTempDir((tmpRoot) => {
      writeTmpFile(
        tmpRoot,
        'crates/lablife-core/Cargo.toml',
        '[package]\nname = "lablife-core"\n[dependencies]\nserde = "1"\n',
      );

      withCiEnv(undefined, () => {
        expect(checkRustCrateDag(tmpRoot)).toEqual([]);
      });

      withCiEnv('true', () => {
        const violations = checkRustCrateDag(tmpRoot);
        expect(violations).toHaveLength(1);
        expect(violations[0]).toContain('cargo tree --offline --locked');
        expect(violations[0]).toContain('CI');
      });

      withCiEnv('1', () => {
        const violations = checkRustCrateDag(tmpRoot);
        expect(violations).toHaveLength(1);
        expect(violations[0]).toContain('cargo tree --offline --locked');
      });
    });
  });
});

describe('lint-arch WASM input-hash freshness', () => {
  test('checkWasmInputHashes detects missing and stale playtest/worker hashes and ignores unrelated crates', () => {
    withTempDir((tmpRoot) => {
      writeTmpFile(tmpRoot, 'Cargo.toml', '[workspace]\nmembers = []\n');
      writeTmpFile(tmpRoot, 'Cargo.lock', 'version = 4\n');
      writeTmpFile(tmpRoot, 'data/roles/base.json', '{"roles":[]}\n');
      writeTmpFile(tmpRoot, 'data/models/manifest.toml', '[models]\n');
      writeTmpFile(tmpRoot, 'crates/lablife-core/Cargo.toml', '[package]\nname = "lablife-core"\n');
      writeTmpFile(tmpRoot, 'crates/lablife-core/src/lib.rs', 'pub fn core() {}\n');
      writeTmpFile(
        tmpRoot,
        'crates/lablife-rules/Cargo.toml',
        '[package]\nname = "lablife-rules"\n',
      );
      writeTmpFile(tmpRoot, 'crates/lablife-rules/src/lib.rs', 'pub fn rules() {}\n');
      writeTmpFile(tmpRoot, 'crates/lablife-ai/Cargo.toml', '[package]\nname = "lablife-ai"\n');
      writeTmpFile(tmpRoot, 'crates/lablife-ai/src/lib.rs', 'pub fn ai() {}\n');
      writeTmpFile(
        tmpRoot,
        'crates/lablife-worker/Cargo.toml',
        '[package]\nname = "lablife-worker"\n',
      );
      writeTmpFile(tmpRoot, 'crates/lablife-worker/build.rs', 'fn main() {}\n');
      writeTmpFile(tmpRoot, 'crates/lablife-worker/src/lib.rs', 'pub fn worker() {}\n');
      writeTmpFile(tmpRoot, WASM_TARGETS.playtest.binaryFileRel, 'wasm-playtest-bytes');
      writeTmpFile(tmpRoot, WASM_TARGETS.worker.binaryFileRel, 'wasm-worker-bytes');

      // Missing hash files fail both targets
      const missingViolations = checkWasmInputHashes(tmpRoot);
      expect(missingViolations).toHaveLength(2);
      expect(missingViolations.some((v) => v.includes(WASM_TARGETS.playtest.hashFileRel))).toBe(
        true,
      );
      expect(missingViolations.some((v) => v.includes(WASM_TARGETS.worker.hashFileRel))).toBe(true);

      // Writing both hashes satisfies checkWasmInputHashes
      const playtestHash = writeWasmInputHash(tmpRoot, 'playtest');
      const workerHash = writeWasmInputHash(tmpRoot, 'worker');
      expect(playtestHash).toBe(computeWasmInputHash(tmpRoot, 'playtest'));
      expect(workerHash).toBe(computeWasmInputHash(tmpRoot, 'worker'));
      expect(checkWasmInputHashes(tmpRoot)).toEqual([]);

      // Unrelated crate edits do not invalidate either WASM target
      writeTmpFile(tmpRoot, 'crates/lablife-lab/src/lib.rs', 'pub fn lab() {}\n');
      expect(checkWasmInputHashes(tmpRoot)).toEqual([]);

      // Editing shared lablife-solo invalidates both Playtest and Worker targets
      writeTmpFile(tmpRoot, 'crates/lablife-solo/src/lib.rs', 'pub fn solo() {}\n');
      const soloStale = checkWasmInputHashes(tmpRoot);
      expect(soloStale).toHaveLength(2);
      expect(soloStale.some((v) => v.includes(WASM_TARGETS.playtest.hashFileRel))).toBe(true);
      expect(soloStale.some((v) => v.includes(WASM_TARGETS.worker.hashFileRel))).toBe(true);
      writeWasmInputHash(tmpRoot, 'playtest');
      writeWasmInputHash(tmpRoot, 'worker');
      expect(checkWasmInputHashes(tmpRoot)).toEqual([]);

      // Editing Playtest-only solo-ai invalidates only Playtest
      writeTmpFile(tmpRoot, 'crates/lablife-solo-ai/src/lib.rs', 'pub fn solo_ai() {}\n');
      const soloAiStale = checkWasmInputHashes(tmpRoot);
      expect(soloAiStale).toHaveLength(1);
      expect(soloAiStale[0]).toContain(WASM_TARGETS.playtest.hashFileRel);
      writeWasmInputHash(tmpRoot, 'playtest');
      expect(checkWasmInputHashes(tmpRoot)).toEqual([]);

      // Editing Playtest-only Rust source invalidates only Playtest
      writeTmpFile(tmpRoot, 'crates/lablife-ai/src/lib.rs', 'pub fn ai() { /* v2 */ }\n');
      const playtestStale = checkWasmInputHashes(tmpRoot);
      expect(playtestStale).toHaveLength(1);
      expect(playtestStale[0]).toContain(WASM_TARGETS.playtest.hashFileRel);
      writeWasmInputHash(tmpRoot, 'playtest');
      expect(checkWasmInputHashes(tmpRoot)).toEqual([]);

      // Editing shared lablife-rules invalidates both Playtest and Worker targets
      writeTmpFile(tmpRoot, 'crates/lablife-rules/src/lib.rs', 'pub fn rules() { /* v2 */ }\n');
      const rulesStale = checkWasmInputHashes(tmpRoot);
      expect(rulesStale).toHaveLength(2);
      writeWasmInputHash(tmpRoot, 'playtest');
      writeWasmInputHash(tmpRoot, 'worker');
      expect(checkWasmInputHashes(tmpRoot)).toEqual([]);

      // Editing Worker-embedded data file invalidates only Worker
      writeTmpFile(tmpRoot, 'data/roles/base.json', '{"roles":["new"]}\n');
      const workerStale = checkWasmInputHashes(tmpRoot);
      expect(workerStale).toHaveLength(1);
      expect(workerStale[0]).toContain(WASM_TARGETS.worker.hashFileRel);
      writeWasmInputHash(tmpRoot, 'worker');
      expect(checkWasmInputHashes(tmpRoot)).toEqual([]);

      // Editing shared lablife-core invalidates both targets
      writeTmpFile(tmpRoot, 'crates/lablife-core/src/lib.rs', 'pub fn core() { /* v2 */ }\n');
      expect(checkWasmInputHashes(tmpRoot)).toHaveLength(2);
    });
  });
});

describe('lint-arch TS stack policy guardrails', () => {
  test('isDisallowedTsPackage detects zod, tailwindcss, @tailwindcss/*, sass, less, and retired Solid/jsdom packages', () => {
    expect(isDisallowedTsPackage('zod')).toBe(true);
    expect(isDisallowedTsPackage('tailwindcss')).toBe(true);
    expect(isDisallowedTsPackage('@tailwindcss/vite')).toBe(true);
    expect(isDisallowedTsPackage('sass')).toBe(true);
    expect(isDisallowedTsPackage('less')).toBe(true);
    expect(isDisallowedTsPackage('solid-js')).toBe(true);
    expect(isDisallowedTsPackage('@solidjs/web')).toBe(true);
    expect(isDisallowedTsPackage('@solidjs/router')).toBe(true);
    expect(isDisallowedTsPackage('@solidjs/vite-plugin')).toBe(true);
    expect(isDisallowedTsPackage('@kobalte/core')).toBe(true);
    expect(isDisallowedTsPackage('@lucide/solid')).toBe(true);
    expect(isDisallowedTsPackage('jsdom')).toBe(true);

    expect(isDisallowedTsPackage('valibot')).toBe(false);
    expect(isDisallowedTsPackage('vite-plus')).toBe(false);
    expect(isDisallowedTsPackage('svelte')).toBe(false);
    expect(isDisallowedTsPackage('@sveltejs/kit')).toBe(false);
    expect(isDisallowedTsPackage('bits-ui')).toBe(false);
    expect(isDisallowedTsPackage('runed')).toBe(false);
    expect(isDisallowedTsPackage('svelte-sonner')).toBe(false);
    expect(isDisallowedTsPackage('@lucide/svelte')).toBe(false);
    expect(isDisallowedTsPackage('happy-dom')).toBe(false);
  });

  test('collectSizedFiles and checkHardcodedPaths cover .svelte and .svelte.ts while excluding test/d.ts files', () => {
    withTempDir((tmpRoot) => {
      const oversize = 'let x = 1;\n'.repeat(MAX_NEW_FILE_LINES + 1);
      writeTmpFile(tmpRoot, 'packages/ui/src/svelte/Big.svelte', oversize);
      writeTmpFile(tmpRoot, 'apps/playtest/src/state.svelte.ts', oversize);
      writeTmpFile(tmpRoot, 'packages/ui/src/svelte/env.d.ts', oversize);
      writeTmpFile(tmpRoot, 'packages/ui/src/svelte/Big.svelte.test.ts', oversize);

      const sized = collectSizedFiles(tmpRoot);
      expect(sized).toContain('packages/ui/src/svelte/Big.svelte');
      expect(sized).toContain('apps/playtest/src/state.svelte.ts');
      expect(sized).not.toContain('packages/ui/src/svelte/env.d.ts');
      expect(sized).not.toContain('packages/ui/src/svelte/Big.svelte.test.ts');

      const sizeResult = checkFileSizeCeilings(tmpRoot);
      expect(sizeResult.violations).toHaveLength(2);

      const userHomePath = ['', 'Users', 'alice', 'repo'].join('/');
      writeTmpFile(
        tmpRoot,
        'packages/ui/src/svelte/BadPath.svelte',
        `<script lang="ts">\nconst p = '${userHomePath}';\n</script>\n<p>{p}</p>\n`,
      );
      const pathViolations = checkHardcodedPaths(tmpRoot, []);
      expect(pathViolations).toHaveLength(1);
      expect(pathViolations[0]).toContain('packages/ui/src/svelte/BadPath.svelte');
    });
  });

  test('checkDisallowedTsStack catches disallowed packages and .scss/.sass/.less files', () => {
    withTempDir((tmpRoot) => {
      writeTmpFile(
        tmpRoot,
        'package.json',
        JSON.stringify({
          name: 'root',
          dependencies: { valibot: '1.6.0' },
          devDependencies: { tailwindcss: '^4.0.0' },
        }),
      );
      writeTmpFile(
        tmpRoot,
        'apps/playtest/package.json',
        JSON.stringify({
          name: '@lablife/playtest',
          dependencies: { zod: '^3.0.0' },
          devDependencies: { '@tailwindcss/postcss': '^4.0.0', sass: '^1.0.0' },
        }),
      );
      writeTmpFile(
        tmpRoot,
        'packages/ui/package.json',
        JSON.stringify({
          name: '@lablife/ui',
          peerDependencies: { less: '^4.0.0' },
        }),
      );
      writeTmpFile(tmpRoot, 'apps/playtest/src/App.scss', '.a { color: red; }\n');
      writeTmpFile(tmpRoot, 'packages/ui/src/Button.less', '.b { color: blue; }\n');
      writeTmpFile(tmpRoot, 'packages/ui/src/Button.module.css', '.c { color: green; }\n');

      const violations = checkDisallowedTsStack(tmpRoot);
      expect(violations).toHaveLength(7);
      expect(violations.some((v) => v.includes('tailwindcss') && v.includes('package.json'))).toBe(
        true,
      );
      expect(
        violations.some((v) => v.includes('zod') && v.includes('apps/playtest/package.json')),
      ).toBe(true);
      expect(violations.some((v) => v.includes('@tailwindcss/postcss'))).toBe(true);
      expect(violations.some((v) => v.includes('"sass"'))).toBe(true);
      expect(violations.some((v) => v.includes('"less"'))).toBe(true);
      expect(violations.some((v) => v.includes('apps/playtest/src/App.scss'))).toBe(true);
      expect(violations.some((v) => v.includes('packages/ui/src/Button.less'))).toBe(true);
    });
  });
});
