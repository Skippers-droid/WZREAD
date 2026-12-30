import { invoke } from '@tauri-apps/api/core';
import type { Theme, ThemeFrame, ThemeLevel } from '~/components/types/api';

export const STYLE_ELEMENT_ID = 'theme-pack';

const PACK_ORIGIN = (() => {
  const tauriRuntime =
    typeof window !== 'undefined' &&
    ('__TAURI_INTERNALS__' in window || '__TAURI__' in window);
  if (!tauriRuntime) return '';
  const ua = typeof navigator !== 'undefined' ? navigator.userAgent : '';
  return /Windows|Android/i.test(ua) ? 'http://theme.localhost' : 'theme://localhost';
})();

const URL_PATTERN = /url\(\s*(['"]?)([^)'"]*)\1\s*\)/gi;

export function themeLevel(theme?: Theme | null): ThemeLevel {
  const raw = String(theme?.level ?? 'basic').toLowerCase();
  if (raw === 'custom' || raw === 'high') return raw;
  return 'basic';
}

export function isPackTheme(theme?: Theme | null): boolean {
  return Boolean(theme?.custom) && themeLevel(theme) !== 'basic';
}

export function themePackBase(theme: Theme): string {
  const folder = encodeURIComponent(theme.folder);
  if (!PACK_ORIGIN) return `/theme/${folder}/`;
  return `${PACK_ORIGIN}/${folder}/`;
}

export function themeFrameUrl(theme: Theme, frame: ThemeFrame): string {
  const encoded = frame.entry
    .split('/')
    .map((part) => encodeURIComponent(part))
    .join('/');
  return `${themePackBase(theme)}${encoded}`;
}

function resolvePackUrl(raw: string, packBase: string): string | null {
  const value = raw.trim().replace(/^['"]|['"]$/g, '');
  if (!value) return null;
  if (value.startsWith('#')) return value;
  if (/^data:/i.test(value)) return null;
  try {
    const resolved = new URL(value, packBase);
    if (resolved.href.startsWith(packBase)) return resolved.href;
    return null;
  } catch {
    return null;
  }
}

export function sanitizePackCss(
  css: string,
  packBase: string,
): { css: string; rejected: number } {
  let rejected = 0;

  let out = css.replace(/@import\s+(?:url\()?[^;]*;?/gi, () => {
    rejected += 1;
    return '';
  });

  out = out.replace(URL_PATTERN, (_match, _quote, rawUrl: string) => {
    const resolved = resolvePackUrl(rawUrl, packBase);
    if (resolved) return `url("${resolved}")`;
    rejected += 1;
    return 'none';
  });

  return { css: out, rejected };
}

export function sanitizeThemeJsonValue(value: any, packBase: string): any {
  if (typeof value === 'string') {
    if (!/url\(/i.test(value)) return value;
    return value.replace(URL_PATTERN, (_match, _quote, rawUrl: string) => {
      const resolved = resolvePackUrl(rawUrl, packBase);
      return resolved ? `url("${resolved}")` : 'none';
    });
  }
  if (Array.isArray(value)) {
    return value.map((item) => sanitizeThemeJsonValue(item, packBase));
  }
  if (value && typeof value === 'object') {
    const out: Record<string, any> = {};
    for (const [key, item] of Object.entries(value)) {
      if (key.startsWith('__')) continue;
      out[key] = sanitizeThemeJsonValue(item, packBase);
    }
    return out;
  }
  return value;
}

export function applyThemePackStyle(css: string | null): void {
  const existing = document.getElementById(STYLE_ELEMENT_ID);
  if (css === null) {
    existing?.remove();
    return;
  }
  let element = existing as HTMLStyleElement | null;
  if (!element) {
    element = document.createElement('style');
    element.id = STYLE_ELEMENT_ID;
  }
  element.textContent = css;
  document.head.appendChild(element);
}

export function clearThemePackStyle(): void {
  applyThemePackStyle(null);
}

export async function fetchPackCss(theme: Theme): Promise<string | null> {
  if (!theme.style) return null;
  try {
    const url = `${themePackBase(theme)}${theme.style
      .split('/')
      .map((part) => encodeURIComponent(part))
      .join('/')}`;
    const response = await fetch(url);
    if (!response.ok) return null;
    return await response.text();
  } catch {
    return null;
  }
}

const GRANTS_KEY = 'wzreadThemePackGrants';

export interface PackGrant {
  name: string;
  permissions: string[];
}

export function getPackGrants(): Record<string, PackGrant> {
  try {
    const raw = localStorage.getItem(GRANTS_KEY);
    const parsed = raw ? JSON.parse(raw) : {};
    return parsed && typeof parsed === 'object' ? parsed : {};
  } catch {
    return {};
  }
}

export function hasPackGrant(theme: Theme): boolean {
  const granted = getPackGrants()[theme.folder];
  if (!granted) return false;
  const needed = theme.permissions ?? [];
  return needed.every((perm) => granted.permissions.includes(perm));
}

export function grantPack(theme: Theme): void {
  const grants = getPackGrants();
  grants[theme.folder] = {
    name: theme.name,
    permissions: Array.from(new Set(theme.permissions ?? [])),
  };
  localStorage.setItem(GRANTS_KEY, JSON.stringify(grants));
}

export function revokePack(folder: string): void {
  const grants = getPackGrants();
  delete grants[folder];
  localStorage.setItem(GRANTS_KEY, JSON.stringify(grants));
}

export const PERMISSION_LABELS: Record<string, string> = {
  'library.read': 'Read your library and reading history counts',
  'navigation.open': 'Open pages inside WZREAD',
  storage: 'Store small data for this theme on this device',
};

const PACK_STORAGE_KEY = 'wzreadThemePackStorage';
const PACK_STORAGE_LIMIT = 64 * 1024;

function readPackStorage(): Record<string, Record<string, string>> {
  try {
    const raw = localStorage.getItem(PACK_STORAGE_KEY);
    const parsed = raw ? JSON.parse(raw) : {};
    return parsed && typeof parsed === 'object' ? parsed : {};
  } catch {
    return {};
  }
}

export function packStorageGet(folder: string, key: string): string | null {
  const store = readPackStorage();
  const bucket = store[folder];
  if (!bucket || typeof bucket[key] !== 'string') return null;
  return bucket[key];
}

export function packStorageSet(
  folder: string,
  key: string,
  value: string,
): boolean {
  if (key.length > 128 || value.length > PACK_STORAGE_LIMIT) return false;
  const store = readPackStorage();
  const bucket = store[folder] ?? {};
  bucket[key] = value;
  store[folder] = bucket;
  const serialized = JSON.stringify(store);
  if (serialized.length > PACK_STORAGE_LIMIT) return false;
  localStorage.setItem(PACK_STORAGE_KEY, serialized);
  return true;
}

let safeModeCache: boolean | null = null;

export async function isSafeMode(): Promise<boolean> {
  if (safeModeCache !== null) return safeModeCache;
  try {
    safeModeCache = await invoke<boolean>('theme_safe_mode');
  } catch {
    safeModeCache = false;
  }
  return safeModeCache;
}

export function isSafeModeSync(): boolean {
  return safeModeCache === true;
}