import { invokeEvent } from '../events/useAppEvents';
import { invoke } from '@tauri-apps/api/core';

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

export async function fetchBackupData(options?: BackupOptions): Promise<BackupData> {
  const result: any = await invokeEvent(
    'get_backup_data',
    {
      include: options?.include ?? undefined,
    },
    SLOW_TIMEOUT_MS,
  );
  return result ?? {};
}

export async function restoreBackup(data: BackupData): Promise<void> {
  await invokeEvent('restore_backup', { data }, SLOW_TIMEOUT_MS);
}

export async function importBackupManga(data: any): Promise<{ created: any[] }> {
  return invokeEvent<{ created: any[] }>('import_backup_manga', { data }, SLOW_TIMEOUT_MS);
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