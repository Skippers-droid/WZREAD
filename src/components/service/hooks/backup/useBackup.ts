import { invokeEvent } from '../events/useAppEvents';
import { invoke } from '@tauri-apps/api/core';
import { getStoredAccount } from '~/api/account';
import { apiFetch, isTauriRuntime, rawTauriInvoke } from '~/api/runtime';

export interface BackupData {
  sources?: any[];
  trackers?: any;
  comics?: any[];
  tags?: any[];
  tracked?: any[];
  reading_history?: any[];
  settings?: any;
}

export interface BackupOptions {
  include?: string[];
}

const SLOW_TIMEOUT_MS = 300000;

async function eventsIpc<T>(operation: string, payload: unknown): Promise<T> {
  const session = getStoredAccount()?.session ?? null;
  return rawTauriInvoke<T>('events', {
    operation,
    payload: payload ?? {},
    session,
  });
}

async function uploadBackupBytes(body: BodyInit): Promise<{ created: any[] }> {
  const response = await apiFetch('/api/upload/backup', {
    method: 'POST',
    headers: { 'Content-Type': 'application/octet-stream' },
    body,
  });
  const result = await response.json().catch(() => ({}));
  if (!response.ok) {
    throw new Error(result?.error || 'Failed to import backup');
  }
  return result as { created: any[] };
}

function base64ToBytes(base64: string): Uint8Array {
  const binary = atob(base64);
  const bytes = new Uint8Array(binary.length);
  for (let index = 0; index < binary.length; index += 1) {
    bytes[index] = binary.charCodeAt(index);
  }
  return bytes;
}

function blobToBase64(blob: Blob): Promise<string> {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => {
      const result = typeof reader.result === 'string' ? reader.result : '';
      const comma = result.indexOf(',');
      resolve(comma >= 0 ? result.slice(comma + 1) : result);
    };
    reader.onerror = () => reject(reader.error ?? new Error('Failed to read file'));
    reader.readAsDataURL(blob);
  });
}

export async function fetchBackupData(options?: BackupOptions): Promise<BackupData> {
  if (isTauriRuntime()) {
    const result: any = await eventsIpc(
      'get_backup_data',
      {
        include: options?.include ?? undefined,
      },
    );
    return result ?? {};
  }
  const include = (options?.include ?? []).filter(Boolean);
  const query = include.length > 0 ? `?include=${encodeURIComponent(include.join(','))}` : '';
  const response = await apiFetch(`/api/backup/export${query}`, { method: 'GET' });
  const result = await response.json().catch(() => ({}));
  if (!response.ok) {
    throw new Error(result?.error || 'Failed to create backup');
  }
  return result ?? {};
}

export async function restoreBackup(data: BackupData): Promise<void> {
  if (isTauriRuntime()) {
    await eventsIpc('restore_backup', { data });
    return;
  }
  await invokeEvent('restore_backup', { data }, SLOW_TIMEOUT_MS);
}

export async function importBackupManga(data: any): Promise<{ created: any[] }> {
  if (isTauriRuntime()) {
    return eventsIpc<{ created: any[] }>('import_backup_manga', { data });
  }
  const response = await apiFetch('/api/upload/backup', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify(data),
  });
  const result = await response.json().catch(() => ({}));
  if (!response.ok) {
    throw new Error(result?.error || 'Failed to import backup');
  }
  return result as { created: any[] };
}

export async function importTachibk(base64: string): Promise<{ created: any[] }> {
  if (isTauriRuntime()) {
    return eventsIpc<{ created: any[] }>('import_tachibk', { data: base64 });
  }
  return uploadBackupBytes(base64ToBytes(base64));
}

export async function importTachibkFile(file: Blob): Promise<{ created: any[] }> {
  if (isTauriRuntime()) {
    const base64 = await blobToBase64(file);
    return eventsIpc<{ created: any[] }>('import_tachibk', { data: base64 });
  }
  const bytes = await file.arrayBuffer();
  return uploadBackupBytes(bytes);
}

export async function fetchUnassignedComics(): Promise<any[]> {
  return invokeEvent<any[]>('get_unassigned_comics', null);
}

export async function autoMigrate(): Promise<any> {
  return invokeEvent<any>('auto_migrate', null, SLOW_TIMEOUT_MS);
}

export async function importBookmarks(htmlText: string): Promise<{ created: number }> {
  return await invokeEvent<{ created: number }>(
    'import_bookmarks',
    { html: htmlText },
    SLOW_TIMEOUT_MS,
  );
}

export async function deleteUnmigratedComic(comicId: number): Promise<void> {
  return await invokeEvent<void>('delete_unmigrated_comic', { comic_id: comicId });
}

export async function assignUnmigratedComic(comicId: number, extensionId: string): Promise<any> {
  return await invokeEvent<any>('assign_unmigrated_comic', {
    comic_id: comicId,
    extension_id: extensionId,
  });
}

export async function fetchMangabakaLibrary(): Promise<{ created: number }> {
  return invokeEvent<{ created: number }>('migrate_mangabaka_library', null, SLOW_TIMEOUT_MS);
}

export interface CloudflareCookie {
  name: string;
  value: string;
  domain: string;
  path: string;
}

export async function cloudflareOpenChallenge(url: string): Promise<void> {
  await invoke<void>('cloudflare_open_challenge', { url });
}

export async function cloudflareCloseChallenge(): Promise<void> {
  await invoke<void>('cloudflare_close_challenge', undefined);
}

export async function cloudflareStoreCookies(extensionId: string, domain: string, cookies: string[]): Promise<void> {
  await invoke<void>('cloudflare_store_cookies', { extension_id: extensionId, domain, cookies });
}

export async function cloudflareGetCookies(extensionId: string, domain: string): Promise<string[]> {
  return await invoke<string[]>('cloudflare_get_cookies', { extension_id: extensionId, domain });
}

export interface SupabaseStatus {
  registered: boolean;
  identification: string | null;
  auth_url: string | null;
}

export async function fetchSupabaseStatus(): Promise<SupabaseStatus> {
  return await invoke<SupabaseStatus>('supabase_status');
}

export async function registerSupabase(email: string, deviceName: string): Promise<any> {
  return await invoke<any>('supabase_register', { email, device_name: deviceName });
}

export async function syncSupabase(): Promise<any> {
  return await invoke<any>('supabase_sync');
}

export async function restoreSupabase(): Promise<any> {
  return await invoke<any>('supabase_restore');
}
