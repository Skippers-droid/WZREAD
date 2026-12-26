import { invoke } from '@tauri-apps/api/core';
import type { Theme } from '~/components/types/api';

// User-selected custom theme directory (stored in localStorage)
export const CUSTOM_THEME_DIR_KEY = 'customThemeDir';
export const ACTIVE_THEME_KEY = 'activeTheme';

const THEME_BASE_URL = '/themes';

const themeCache = new Map<string, Theme>();
const customThemeCache = new Map<string, Theme>();
let loadedCustomDir: string | null = null;

const defaultThemes: Theme[] = [
  {
    name: 'Light Theme',
    folder: 'light',
    dark_mode: false,
    description: 'Clean and bright light theme',
  },
  {
    name: 'Dark Theme',
    folder: 'dark',
    dark_mode: true,
    description: 'Sleek dark theme with deep blacks',
  },
  {
    name: 'Galaxy Theme',
    folder: 'galaxy',
    dark_mode: true,
    description: 'Deep cosmic blue with vibrant accents',
  },
  {
    name: 'Apple Grey',
    folder: 'apple-grey',
    dark_mode: true,
    description: 'Elegant Apple-inspired grey theme with Space Grey aesthetics',
  },
];

export function getCustomThemeDir(): string | null {
  const dir = localStorage.getItem(CUSTOM_THEME_DIR_KEY);
  return dir && dir.trim() ? dir.trim() : null;
}

export function clearThemeCache(): void {
  themeCache.clear();
  customThemeCache.clear();
  loadedCustomDir = null;
}

function normalizeCustomTheme(raw: any): Theme | null {
  if (!raw || typeof raw !== 'object') return null;
  const folder = typeof raw.folder === 'string' ? raw.folder.trim() : '';
  if (!folder) return null;
  const name =
    typeof raw.name === 'string' && raw.name.trim()
      ? raw.name.trim()
      : folder.replace(/[-_]/g, ' ').replace(/\b\w/g, (c: string) => c.toUpperCase());
  return {
    ...raw,
    name,
    folder,
    dark_mode: Boolean(raw.dark_mode ?? raw.darkMode),
    custom: true,
  } as Theme;
}

/**
 * Ask the backend for all theme JSON files inside a directory.
 * Throws when the folder does not exist or cannot be read.
 */
export async function listCustomThemesInDirectory(dir: string): Promise<Theme[]> {
  const response: any = await invoke('list_custom_themes', { dir });
  const list: any[] = Array.isArray(response?.themes)
    ? response.themes
    : Array.isArray(response)
      ? response
      : [];

  const themes: Theme[] = [];
  const seen = new Set<string>();
  for (const raw of list) {
    const theme = normalizeCustomTheme(raw);
    if (!theme || seen.has(theme.folder)) continue;
    seen.add(theme.folder);
    themes.push(theme);
  }
  return themes;
}

async function loadCustomThemes(force = false): Promise<Theme[]> {
  const dir = getCustomThemeDir();
  if (!dir) {
    if (loadedCustomDir !== null) {
      for (const folder of customThemeCache.keys()) themeCache.delete(folder);
      customThemeCache.clear();
      loadedCustomDir = null;
    }
    return [];
  }

  if (!force && loadedCustomDir === dir) {
    return Array.from(customThemeCache.values());
  }

  if (loadedCustomDir !== dir) {
    for (const folder of customThemeCache.keys()) themeCache.delete(folder);
    customThemeCache.clear();
  }

  try {
    const themes = await listCustomThemesInDirectory(dir);
    for (const folder of customThemeCache.keys()) {
      if (!themes.some((t) => t.folder === folder)) themeCache.delete(folder);
    }
    customThemeCache.clear();
    for (const theme of themes) {
      customThemeCache.set(theme.folder, theme);
      themeCache.set(theme.folder, theme);
    }
    loadedCustomDir = dir;
    return themes;
  } catch (err) {
    console.warn('Failed to load custom themes from', dir, err);
    loadedCustomDir = dir;
    return Array.from(customThemeCache.values());
  }
}

async function fetchBuiltinTheme(folder: string): Promise<Theme | null> {
  try {
    const response = await fetch(`${THEME_BASE_URL}/${folder}.json`);
    if (!response.ok) return null;
    const theme = await response.json();
    return theme;
  } catch {
    return null;
  }
}

/**
 * Load theme from user directory first, then fall back to public directory
 */
export async function loadThemeFromFile(folder: string): Promise<Theme | null> {
  if (themeCache.has(folder)) {
    return themeCache.get(folder)!;
  }

  if (getCustomThemeDir() && loadedCustomDir !== getCustomThemeDir()) {
    await loadCustomThemes();
    if (themeCache.has(folder)) {
      return themeCache.get(folder)!;
    }
  } else if (customThemeCache.has(folder)) {
    return customThemeCache.get(folder)!;
  }

  // Legacy /user-themes static fallback
  try {
    const userResponse = await fetch(`/user-themes/${folder}.json`);
    if (userResponse.ok) {
      const theme = await userResponse.json();
      themeCache.set(folder, theme);
      return theme;
    }
  } catch {
    // Continue to public fallback
  }

  // Fall back to public directory
  const theme = await fetchBuiltinTheme(folder);
  if (theme) {
    themeCache.set(folder, theme);
    return theme;
  }
  return null;
}

/**
 * Load all themes, including user-installed ones
 */
export async function loadAllThemes(): Promise<Theme[]> {
  const themesByFolder = new Map<string, Theme>();

  // Load default themes
  for (const defaultTheme of defaultThemes) {
    const theme = await fetchBuiltinTheme(defaultTheme.folder);
    themesByFolder.set(defaultTheme.folder, theme || defaultTheme);
  }

  // Load custom themes from the user-selected directory (always refreshed)
  const customThemes = await loadCustomThemes(true);
  for (const customTheme of customThemes) {
    themesByFolder.set(customTheme.folder, customTheme);
  }

  return Array.from(themesByFolder.values());
}

/**
 * Get a default theme by folder name
 */
export function getDefaultTheme(folder: string): Theme | undefined {
  return defaultThemes.find((t) => t.folder === folder);
}

/**
 * Get the active theme folder from preference or system settings
 */
export function getThemeFolderFromPreference(): string {
  const saved = localStorage.getItem(ACTIVE_THEME_KEY);
  if (saved) return saved;
  const prefersDark = window.matchMedia('(prefers-color-scheme: dark)').matches;
  return prefersDark ? 'dark' : 'light';
}

/**
 * Save the active theme preference
 */
export async function saveActiveTheme(folder: string): Promise<void> {
  localStorage.setItem(ACTIVE_THEME_KEY, folder);
}
