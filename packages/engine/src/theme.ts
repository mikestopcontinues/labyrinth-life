import { CANONICAL_SEAT_COLORS, isPower, THEME_CATALOG } from '@lablife/contract';
import * as v from 'valibot';
import baseRolesJson from '../../../data/roles/base.json';
import { err, ok, type Result } from './result';
import { POWER_NAMES, type ColorTone, type PowerName } from './types';

// schemas

export const roleCandidateSchema = v.object({
  id: v.string(),
  powers: v.tuple([v.string(), v.string()]),
  name: v.string(),
  canon: v.optional(v.boolean(), true),
});

export const baseRolesFileSchema = v.object({
  version: v.literal(1),
  roles: v.array(roleCandidateSchema),
});

export const powerColorSpecSchema = v.object({
  name: v.string(),
  oklch: v.tuple([v.number(), v.number(), v.number()]),
  tone: v.picklist(['bold', 'pastel']),
});

export const powerCopyOverrideSchema = v.object({
  displayName: v.optional(v.string()),
  blurb: v.optional(v.string()),
  description: v.optional(v.string()),
});

export const themeContentSchema = v.object({
  roles: v.optional(
    v.object({
      mode: v.picklist(['extend', 'replace']),
      pool: v.array(roleCandidateSchema),
    }),
  ),
  powerOverrides: v.optional(v.record(v.string(), powerCopyOverrideSchema)),
});

export const themeStylePatchSchema = v.object({
  colors: v.optional(v.record(v.string(), powerColorSpecSchema)),
  playerColors: v.optional(v.array(v.string())),
  grays: v.optional(v.record(v.string(), v.string())),
  fonts: v.optional(v.record(v.string(), v.string())),
});

export const themeFileSchema = v.object({
  version: v.literal(1),
  id: v.string(),
  name: v.string(),
  extends: v.optional(v.string()),
  content: v.optional(themeContentSchema),
  style: v.optional(themeStylePatchSchema),
});

// types

export type RoleCandidate = v.InferOutput<typeof roleCandidateSchema>;
export type BaseRolesFile = v.InferOutput<typeof baseRolesFileSchema>;
export type PowerColorSpec = v.InferOutput<typeof powerColorSpecSchema>;
export type PowerCopyOverride = v.InferOutput<typeof powerCopyOverrideSchema>;
export type ThemeFile = v.InferOutput<typeof themeFileSchema>;

export type ResolvedThemeStyle = {
  readonly colors: Readonly<Record<string, PowerColorSpec>>;
  readonly playerColors: readonly string[];
  readonly grays: Readonly<Record<string, string>>;
  readonly fonts: Readonly<Record<string, string>>;
};

export type ResolvedThemeContent = {
  readonly rolePool: readonly RoleCandidate[];
  readonly powerOverrides: Readonly<Record<string, PowerCopyOverride>>;
};

export type ResolvedTheme = {
  readonly id: string;
  readonly name: string;
  readonly content: ResolvedThemeContent;
  readonly style: ResolvedThemeStyle;
};

// Pure OKLCH -> sRGB hex conversion (Björn Ottosson Oklab matrix; zero external dependencies)

const linearToSrgbByte = (linear: number): number => {
  const clamped = Math.max(0, Math.min(1, linear));
  const encoded = clamped <= 0.0031308 ? 12.92 * clamped : 1.055 * clamped ** (1 / 2.4) - 0.055;
  return Math.round(Math.max(0, Math.min(1, encoded)) * 255);
};

export const oklchToHex = (oklch: readonly [number, number, number]): string => {
  const [L, C, H] = oklch;
  const hRad = (H * Math.PI) / 180;
  const a = C * Math.cos(hRad);
  const b = C * Math.sin(hRad);

  const lRoot = L + 0.3963377774 * a + 0.2158037573 * b;
  const mRoot = L - 0.1055613458 * a - 0.0638541728 * b;
  const sRoot = L - 0.0894841775 * a - 1.291485548 * b;

  const l = lRoot * lRoot * lRoot;
  const m = mRoot * mRoot * mRoot;
  const s = sRoot * sRoot * sRoot;

  const r = linearToSrgbByte(4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s);
  const g = linearToSrgbByte(-1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s);
  const bl = linearToSrgbByte(-0.0041960863 * l - 0.7034186147 * m + 1.707614701 * s);

  return `#${r.toString(16).padStart(2, '0')}${g.toString(16).padStart(2, '0')}${bl.toString(16).padStart(2, '0')}`;
};

const CANONICAL_GRAYS: Readonly<Record<string, string>> = {
  surface: 'oklch(100% 0 0)',
  surfaceSoft: 'oklch(97.8% 0.003 180)',
  appBg: 'oklch(95% 0.004 180)',
  boardBg: 'oklch(92.2% 0.005 180)',
  borderSubtle: 'oklch(87.5% 0.005 180)',
  borderStrong: 'oklch(76.75% 0.005 180)',
  inkMuted: 'oklch(42% 0.005 180)',
  inkPrimary: 'oklch(11% 0.005 180)',
};

const CANONICAL_FONTS: Readonly<Record<string, string>> = {
  sans: 'Avenir, "Century Gothic", ui-sans-serif, system-ui, -apple-system, sans-serif',
  mono: 'ui-monospace, SFMono-Regular, Menlo, monospace',
};

const buildCanonicalThemeStyle = (): ResolvedThemeStyle => {
  const colors: Record<string, PowerColorSpec> = {};
  for (const meta of THEME_CATALOG.powers) {
    colors[meta.id] = {
      name: meta.colorName,
      oklch: meta.oklch,
      tone: meta.tone,
    };
  }
  return {
    colors,
    playerColors: CANONICAL_SEAT_COLORS,
    grays: CANONICAL_GRAYS,
    fonts: CANONICAL_FONTS,
  };
};

// Lazy memoized base role pool & canonical theme (zero JSON/Valibot parsing at module import time)
let cachedBaseRoles: readonly RoleCandidate[] | null = null;
let cachedCanonicalTheme: ResolvedTheme | null = null;

export const parseBaseRolesFile = (raw: unknown): BaseRolesFile =>
  v.parse(baseRolesFileSchema, raw);

export const parseThemeFile = (raw: unknown): ThemeFile => v.parse(themeFileSchema, raw);

export const getBaseRoles = (): readonly RoleCandidate[] => {
  cachedBaseRoles ??= parseBaseRolesFile(baseRolesJson).roles;
  return cachedBaseRoles;
};

export const getCanonicalTheme = (): ResolvedTheme => {
  cachedCanonicalTheme ??= {
    id: 'canonical',
    name: 'Canonical',
    content: {
      rolePool: getBaseRoles(),
      powerOverrides: {},
    },
    style: buildCanonicalThemeStyle(),
  };
  return cachedCanonicalTheme;
};

/**
 * Resolves a theme JSON (including `"extends"` inheritance and two-layer `content` + `style`
 * composition) against a base role pool and optional parent theme registry.
 */
export const resolveTheme = (
  rawTheme: unknown,
  options?: {
    readonly baseRoles?: readonly RoleCandidate[];
    readonly parents?: Readonly<Record<string, ResolvedTheme>>;
  },
): Result<ResolvedTheme, string> => {
  const parsed = v.safeParse(themeFileSchema, rawTheme);
  if (!parsed.success) {
    const issue = parsed.issues[0];
    return err(`Invalid theme definition: ${issue ? issue.message : 'schema validation failed'}`);
  }
  const theme = parsed.output;
  const baseRoles = options?.baseRoles ?? getBaseRoles();
  const parent = theme.extends ? options?.parents?.[theme.extends] : undefined;

  if (theme.extends && !parent) {
    return err(`Theme "${theme.id}" extends unknown parent theme "${theme.extends}".`);
  }

  const inheritedRoles = parent ? parent.content.rolePool : baseRoles;
  const rolesPatch = theme.content?.roles;
  const resolvedRolePool: readonly RoleCandidate[] = rolesPatch
    ? rolesPatch.mode === 'replace'
      ? [...rolesPatch.pool]
      : [...inheritedRoles, ...rolesPatch.pool]
    : [...inheritedRoles];

  const resolvedPowerOverrides: Readonly<Record<string, PowerCopyOverride>> = {
    ...parent?.content.powerOverrides,
    ...theme.content?.powerOverrides,
  };

  const resolvedStyle: ResolvedThemeStyle = {
    colors: {
      ...parent?.style.colors,
      ...theme.style?.colors,
    },
    playerColors: theme.style?.playerColors ?? parent?.style.playerColors ?? [],
    grays: {
      ...parent?.style.grays,
      ...theme.style?.grays,
    },
    fonts: {
      ...parent?.style.fonts,
      ...theme.style?.fonts,
    },
  };

  return ok({
    id: theme.id,
    name: theme.name,
    content: {
      rolePool: resolvedRolePool,
      powerOverrides: resolvedPowerOverrides,
    },
    style: resolvedStyle,
  });
};

/**
 * Returns the theme's bold power colors (used by maze chips and the Infinite Play Mat)
 * in canonical power order. Reads directly from `THEME_CATALOG` when no custom theme is given.
 */
export const getThemeBoldColors = (
  theme?: ResolvedTheme,
): readonly {
  readonly power: PowerName;
  readonly name: string;
  readonly oklch: readonly [number, number, number];
  readonly hex: string;
  readonly tone: ColorTone;
}[] => {
  if (!theme) {
    return THEME_CATALOG.powers
      .filter((meta) => meta.tone === 'bold')
      .flatMap((meta) =>
        isPower(meta.id)
          ? [
              {
                power: meta.id,
                name: meta.colorName,
                oklch: meta.oklch,
                hex: meta.hex,
                tone: meta.tone,
              },
            ]
          : [],
      );
  }
  return POWER_NAMES.flatMap((power) => {
    const spec = theme.style.colors[power];
    if (!spec || spec.tone !== 'bold') {
      return [];
    }
    return [
      {
        power,
        name: spec.name,
        oklch: spec.oklch,
        hex: oklchToHex(spec.oklch),
        tone: spec.tone,
      },
    ];
  });
};
