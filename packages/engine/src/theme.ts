import chroma from 'chroma-js';
import * as v from 'valibot';
import baseRolesJson from '../../../data/roles/base.json';
import canonicalThemeJson from '../../../data/themes/canonical.json';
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

// fns

export const parseBaseRolesFile = (raw: unknown): BaseRolesFile =>
  v.parse(baseRolesFileSchema, raw);

export const parseThemeFile = (raw: unknown): ThemeFile => v.parse(themeFileSchema, raw);

export const oklchToHex = (oklch: readonly [number, number, number]): string =>
  chroma.oklch(oklch[0], oklch[1], oklch[2]).hex();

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
): ResolvedTheme => {
  const theme = parseThemeFile(rawTheme);
  const baseRoles = options?.baseRoles ?? BASE_ROLES;
  const parent = theme.extends ? options?.parents?.[theme.extends] : undefined;

  if (theme.extends && !parent) {
    throw new Error(`Theme "${theme.id}" extends unknown parent theme "${theme.extends}".`);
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

  return {
    id: theme.id,
    name: theme.name,
    content: {
      rolePool: resolvedRolePool,
      powerOverrides: resolvedPowerOverrides,
    },
    style: resolvedStyle,
  };
};

/**
 * Returns the theme's bold power colors (used by maze chips and the Infinite Play Mat)
 * in canonical power order.
 */
export const getThemeBoldColors = (
  theme: ResolvedTheme = CANONICAL_THEME,
): readonly {
  readonly power: PowerName;
  readonly name: string;
  readonly oklch: readonly [number, number, number];
  readonly hex: string;
  readonly tone: ColorTone;
}[] =>
  POWER_NAMES.flatMap((power) => {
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

export const BASE_ROLES: readonly RoleCandidate[] = parseBaseRolesFile(baseRolesJson).roles;

export const CANONICAL_THEME: ResolvedTheme = resolveTheme(canonicalThemeJson, {
  baseRoles: BASE_ROLES,
});
