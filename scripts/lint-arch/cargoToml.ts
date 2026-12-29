/**
 * Pure Cargo.toml text-parsing helpers used by `scripts/lint-arch/cargo.ts` and
 * `scripts/lint-arch/rustPolicy.ts` (comment stripping, dotted/quoted key parsing,
 * and fallback normal-dependency extraction when `cargo metadata` is unavailable).
 */

export function stripTomlComment(rawLine: string): string {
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
