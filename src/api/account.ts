import { invoke } from '@tauri-apps/api/core';
import { clearCachedComics, clearCachedFeatured } from '~/components/service/cache/idb';

export interface StoredAccount {
  id: number;
  name: string;
  avatar: string;
  session: string;
}

export const ACCOUNT_KEY = 'wzreadAccount';
const NAMESPACE_PREFIX = 'wzreadAcct:';
const EXCLUDED_KEYS = new Set([ACCOUNT_KEY, 'wzreadDeviceToken']);

export function getStoredAccount(): StoredAccount | null {
  try {
    const raw = localStorage.getItem(ACCOUNT_KEY);
    if (!raw) return null;
    const parsed = JSON.parse(raw);
    if (!parsed?.id || !parsed?.session) return null;
    return parsed;
  } catch {
    return null;
  }
}

function isUserScopedKey(key: string): boolean {
  return !key.startsWith(NAMESPACE_PREFIX) && !EXCLUDED_KEYS.has(key);
}

function snapshotUserKeys(): Record<string, string> {
  const snapshot: Record<string, string> = {};
  for (let index = 0; index < localStorage.length; index += 1) {
    const key = localStorage.key(index);
    if (!key || !isUserScopedKey(key)) continue;
    const value = localStorage.getItem(key);
    if (value !== null) snapshot[key] = value;
  }
  return snapshot;
}

function clearUserKeys(): void {
  const keys: string[] = [];
  for (let index = 0; index < localStorage.length; index += 1) {
    const key = localStorage.key(index);
    if (key && isUserScopedKey(key)) keys.push(key);
  }
  for (const key of keys) localStorage.removeItem(key);
}

function saveNamespace(accountId: number): void {
  localStorage.setItem(`${NAMESPACE_PREFIX}${accountId}`, JSON.stringify(snapshotUserKeys()));
}

function restoreNamespace(accountId: number): void {
  let saved: Record<string, string> | null = null;
  try {
    const raw = localStorage.getItem(`${NAMESPACE_PREFIX}${accountId}`);
    saved = raw ? (JSON.parse(raw) as Record<string, string>) : null;
  } catch {
    saved = null;
  }
  clearUserKeys();
  if (!saved) return;
  for (const [key, value] of Object.entries(saved)) {
    if (isUserScopedKey(key)) localStorage.setItem(key, value);
  }
}

async function clearCaches(): Promise<void> {
  try {
    await clearCachedComics();
    await clearCachedFeatured();
  } catch {
    // ignore cache clearing failures
  }
}

export async function activateAccount(account: StoredAccount): Promise<void> {
  const previous = getStoredAccount();
  if (previous) saveNamespace(previous.id);
  if (previous && previous.id === account.id) {
    restoreNamespace(account.id);
  } else {
    restoreNamespace(account.id);
  }
  localStorage.setItem(ACCOUNT_KEY, JSON.stringify(account));
  await clearCaches();
  window.location.hash = '#/library';
  window.location.reload();
}

export async function logoutAccount(): Promise<void> {
  const previous = getStoredAccount();
  if (previous) saveNamespace(previous.id);
  try {
    await invoke('accounts_logout', { session: previous?.session });
  } catch {
    // server-side account database reset is best effort
  }
  localStorage.removeItem(ACCOUNT_KEY);
  clearUserKeys();
  await clearCaches();
  window.location.hash = '#/';
  window.location.reload();
}