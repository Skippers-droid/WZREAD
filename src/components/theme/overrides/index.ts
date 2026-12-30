import { createTheme } from '@mui/material/styles';
import { getPalette } from './palette';
import { breakpoints } from './breakpoints';
import { components as defaultComponents } from '../components';
import { ThemeColors, ThemeComponentOverrides, ThemeTypography, ThemeShadows } from '~/components';

export type AppFont = 'cosmic_neue' | 'arial' | 'open_dyslexic' | 'lexend' | 'atkinson';

export const FONT_FAMILIES: Record<AppFont, string> = {
  cosmic_neue: '"Comic Neue", "Inter", "Roboto", "Helvetica", "Arial", sans-serif',
  arial: 'Arial, sans-serif',
  open_dyslexic: '"Open-Dyslexic", "Comic Neue", "Inter", sans-serif',
  lexend: '"Lexend", "Inter", "Roboto", sans-serif',
  atkinson: '"Atkinson Hyperlegible", "Inter", "Roboto", sans-serif',
};

export const DEFAULT_FONT: AppFont = 'cosmic_neue';

/**
 * Deep merge two objects, with theme overrides taking precedence
 */
function deepMerge(base: Record<string, any>, override: Record<string, any>): Record<string, any> {
  const result = { ...base }
  
  for (const key of Object.keys(override)) {
    const baseValue = base[key]
    const overrideValue = override[key]
    
    if (
      overrideValue !== null &&
      typeof overrideValue === 'object' &&
      !Array.isArray(overrideValue) &&
      baseValue !== null &&
      typeof baseValue === 'object' &&
      !Array.isArray(baseValue)
    ) {
      result[key] = deepMerge(baseValue, overrideValue)
    } else if (overrideValue !== undefined) {
      result[key] = overrideValue
    }
  }
  
  return result
}

/**
 * Apply theme component overrides to default components
 */
function applyComponentOverrides(
  defaults: Record<string, any>,
  overrides?: ThemeComponentOverrides
): Record<string, any> {
  if (!overrides) return defaults
  
  const merged = { ...defaults }
  
  for (const [componentKey, componentOverrides] of Object.entries(overrides as Record<string, any>)) {
    if (componentOverrides) {
      merged[componentKey] = deepMerge(
        defaults[componentKey] || {},
        componentOverrides
      )
    }
  }
  
  return merged
}

/**
 * Apply typography overrides from theme
 */
function applyTypographyOverrides(
  baseTypography: any,
  overrides?: ThemeTypography
): any {
  if (!overrides) return baseTypography
  
  const merged = { ...baseTypography }
  
  // Apply font family overrides
  if (overrides.font_family) {
    merged.fontFamily = overrides.font_family
  }
  if (overrides.heading_font) {
    const headingFont = overrides.heading_font
    if (merged.h1) merged.h1 = { ...merged.h1, fontFamily: headingFont }
    if (merged.h2) merged.h2 = { ...merged.h2, fontFamily: headingFont }
    if (merged.h3) merged.h3 = { ...merged.h3, fontFamily: headingFont }
    if (merged.h4) merged.h4 = { ...merged.h4, fontFamily: headingFont }
    if (merged.h5) merged.h5 = { ...merged.h5, fontFamily: headingFont }
    if (merged.h6) merged.h6 = { ...merged.h6, fontFamily: headingFont }
  }
  
  // Apply individual typestyle overrides
  const styleKeys = [
    'h1', 'h2', 'h3', 'h4', 'h5', 'h6',
    'subtitle1', 'subtitle2', 'body1', 'body2', 'button', 'caption', 'overline'
  ]
  
  for (const key of styleKeys) {
    const overrideValue = overrides[key as keyof ThemeTypography]
    if (overrideValue) {
      const baseStyle = merged[key]
      merged[key] = baseStyle ? { ...baseStyle, ...(overrideValue as object) } : overrideValue
    }
  }
  
  return merged
}

/**
 * Apply custom shadows from theme
 */
function applyCustomShadows(baseTheme: ReturnType<typeof createTheme>, customShadows?: ThemeShadows): ReturnType<typeof createTheme> {
  if (!customShadows) return baseTheme
  
  const customShadowsArray = [...baseTheme.shadows] as string[]
  
  // Map custom shadows to MUI shadow indices
  const shadowMap: Record<string, number> = {
    sm: 1,
    md: 3,
    lg: 5,
    xl: 8,
  }
  
  if (customShadows.sm) customShadowsArray[shadowMap.sm] = customShadows.sm
  if (customShadows.md) customShadowsArray[shadowMap.md] = customShadows.md
  if (customShadows.lg) customShadowsArray[shadowMap.lg] = customShadows.lg
  if (customShadows.xl) customShadowsArray[shadowMap.xl] = customShadows.xl
  
  // Add custom shadows as named properties
  return {
    ...baseTheme,
    shadows: customShadowsArray as any,
    customShadows: {
      sm: customShadows.sm || baseTheme.customShadows?.sm,
      md: customShadows.md || baseTheme.customShadows?.md,
      lg: customShadows.lg || baseTheme.customShadows?.lg,
      xl: customShadows.xl || baseTheme.customShadows?.xl,
      glass: customShadows.glass || baseTheme.customShadows?.glass,
      neon: customShadows.neon || baseTheme.customShadows?.neon,
    },
  }
}

export const createCustomTheme = (
  mode: 'light' | 'dark',
  customColors?: ThemeColors,
  fontFamily?: AppFont,
  themeOverrides?: {
    components?: ThemeComponentOverrides
    typography?: ThemeTypography
    shadows?: ThemeShadows
  }
): ReturnType<typeof createTheme> => {
  // Build base theme with defaults
  let baseTheme = createTheme({
    breakpoints,
    palette: getPalette(mode, customColors),
    typography: {
      fontFamily: fontFamily ? FONT_FAMILIES[fontFamily] : FONT_FAMILIES[DEFAULT_FONT],
    },
    shape: {
      borderRadius: 12,
    },
    components: defaultComponents,
  })

  // Apply typography overrides
  if (themeOverrides?.typography) {
    baseTheme = createTheme(baseTheme, {
      typography: applyTypographyOverrides(baseTheme.typography, themeOverrides.typography),
    })
  }

  // Apply component overrides
  if (themeOverrides?.components) {
    baseTheme = createTheme(baseTheme, {
      components: applyComponentOverrides(defaultComponents, themeOverrides.components),
    })
  }

  // Apply custom shadows
  if (themeOverrides?.shadows) {
    baseTheme = applyCustomShadows(baseTheme, themeOverrides.shadows)
  }

  publishThemeVariables(baseTheme)

  return baseTheme
}

export function publishThemeVariables(theme: any): void {
  if (typeof document === 'undefined' || !theme) return;
  const palette = theme.palette || {};
  const radius = theme.shape?.borderRadius;
  const entries: Record<string, unknown> = {
    '--wz-primary': palette.primary?.main,
    '--wz-primary-light': palette.primary?.light,
    '--wz-primary-dark': palette.primary?.dark,
    '--wz-secondary': palette.secondary?.main,
    '--wz-error': palette.error?.main,
    '--wz-warning': palette.warning?.main,
    '--wz-info': palette.info?.main,
    '--wz-success': palette.success?.main,
    '--wz-background': palette.background?.default,
    '--wz-surface': palette.background?.paper,
    '--wz-text': palette.text?.primary,
    '--wz-text-secondary': palette.text?.secondary,
    '--wz-text-disabled': palette.text?.disabled,
    '--wz-divider': palette.divider,
    '--wz-font-family': theme.typography?.fontFamily,
    '--wz-heading-font-family':
      theme.typography?.h1?.fontFamily || theme.typography?.fontFamily,
    '--wz-radius': typeof radius === 'number' ? `${radius}px` : radius,
    '--wz-spacing': '8px',
  };
  const style = document.documentElement.style;
  for (const [key, value] of Object.entries(entries)) {
    if (typeof value === 'string' && value) style.setProperty(key, value);
  }
}