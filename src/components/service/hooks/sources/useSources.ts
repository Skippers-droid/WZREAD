import { invokeEvent } from '../events/useAppEvents';
import { fetchAllSettings } from '../settings/useSettings';
import { useQuery } from '@tanstack/react-query';
import type { Source, SourceWithExtensions } from '~/components/types/api';

export function getActiveExtensionIds(source: SourceWithExtensions): string[] {
  if (!source.loaded_extension_ids || !source.loaded_extensions_active) {
    return [];
  }
  const ids = source.loaded_extension_ids.split(',');
  const activeStatus = source.loaded_extensions_active.split(',').map((s: string) => parseInt(s));
  return ids.filter((_: string, index: number) => activeStatus[index] === 1);
}

export async function fetchSources(): Promise<SourceWithExtensions[]> {
  const settings = await fetchAllSettings();
  return settings?.sources ?? [];
}

export function useSources() {
  return useQuery({
    queryKey: ['sources'],
    queryFn: fetchSources,
    staleTime: 5 * 60 * 1000,
  });
}

export function fetchActiveSource(): Promise<Source | null> {
  return invokeEvent<Source | null>('get_active_source', null);
}

export function saveSource(data: {
  source_name: string;
  source_link?: string;
  is_active: boolean;
}): Promise<Source> {
  return invokeEvent<Source>('save_source', data);
}

export function setActiveSource(source_id: number, is_active = true): Promise<void> {
  return invokeEvent<void>('set_active_source', { source_id, is_active });
}

export function deleteSource(id: number): Promise<void> {
  return invokeEvent<void>('delete_source', { id });
}

export function fetchSourceExtensions(
  page = 1,
  limit = 50,
  search?: string,
  kind?: string,
  nsfw?: boolean,
): Promise<any> {
  return invokeEvent<any>('get_source_extensions', {
    page,
    limit,
    search,
    kind,
    nsfw,
  });
}

export function fetchExtensionById(extensionId: string): Promise<any> {
  return invokeEvent<any>('get_extension_by_id', { extension_id: extensionId });
}

export function fetchActiveExtensions(): Promise<any> {
  return invokeEvent<any>('get_active_extensions', {});
}

export async function fetchAllExtensions(limit = 100): Promise<{
  extensions: any[];
  total: number;
}> {
  let page = 1;
  let total = 0;
  let totalPages = 1;
  const merged: any[] = [];
  const seen = new Set<string>();

  while (page <= totalPages) {
    const result = await fetchSourceExtensions(page, limit);
    const pageItems: any[] = result?.extensions ?? [];
    total = result?.total ?? pageItems.length;
    totalPages = result?.total_pages ?? 1;
    for (const ext of pageItems) {
      if (!seen.has(ext.id)) {
        seen.add(ext.id);
        merged.push(ext);
      }
    }
    page += 1;
  }

  return { extensions: merged, total };
}

export function setActiveExtension(extension_id: string, is_active: boolean): Promise<void> {
  return invokeEvent<void>('set_active_extension', { extension_id, is_active });
}

export function uninstallExtension(extension_id: string): Promise<void> {
  return invokeEvent<void>('uninstall_extension', { extension_id });
}
