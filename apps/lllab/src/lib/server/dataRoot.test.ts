import { describe, expect, it } from 'vitest';
import { safeResolve } from './dataRoot';

describe('safeResolve traversal guard', () => {
  it('allows normal relative json files inside root', () => {
    expect(safeResolve('/tmp/lllab-data', 'loops.json')).toBe('/tmp/lllab-data/loops.json');
    expect(safeResolve('/tmp/lllab-data', 'pages/foo.json')).toBe('/tmp/lllab-data/pages/foo.json');
  });

  it('rejects parent traversal, root itself, absolute escapes, and null bytes', () => {
    expect(safeResolve('/tmp/lllab-data', '../secret.json')).toBeNull();
    expect(safeResolve('/tmp/lllab-data', '/etc/passwd')).toBeNull();
    expect(safeResolve('/tmp/lllab-data', '.')).toBeNull();
    expect(safeResolve('/tmp/lllab-data', 'a\0b.json')).toBeNull();
  });
});
