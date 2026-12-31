import { invokeEvent, invokeEventBatch } from '../events/useAppEvents';
import { socketRequest } from '~/api/socket';
import { fetchAllSettings } from '../settings/useSettings';
import type { Comic, SaveComicInput } from '~/components/types/api';

export async function fetchComics(): Promise<any[]> {
  const data = await invokeEvent<any[]>('get_all_comics', null);
  const allComics: any[] = [];
  for (const item of data) {
    const keys = Object.keys(item);
    const values = Object.values(item);
    if (keys.length > 0 && keys[0] === 'tags') {
      continue;
    }
    if (values.length > 0 && Array.isArray(values[0])) {
      allComics.push(...values[0]);
    }
  }
  return allComics;
}

export async function fetchComicsWithTags(): Promise<{
  tags: string[];
  groups: Record<string, any[]>;
  comics: any[];
}> {
  const data = await invokeEvent<any[]>('get_all_comics', null);
  let tags: string[] = [];
  const groups: Record<string, any[]> = {};

  for (const item of data) {
    const keys = Object.keys(item);
    const values = Object.values(item);
    if (keys.length > 0 && keys[0] === 'tags') {
      tags = values[0] as string[];
    } else if (values.length > 0 && Array.isArray(values[0])) {
      groups[keys[0]] = values[0];
    }
  }

  const allComics: any[] = [];
  for (const groupComics of Object.values(groups)) {
    allComics.push(...groupComics);
  }

  return { tags, groups, comics: allComics };
}

export function parseLibraryComics(data: any[] | null | undefined): {
  tags: string[];
  groups: Record<string, any[]>;
  comics: any[];
} | null {
  if (!Array.isArray(data)) return null;
  let tags: string[] = [];
  const groups: Record<string, any[]> = {};
  for (const item of data) {
    const keys = Object.keys(item);
    const values = Object.values(item);
    if (keys.length > 0 && keys[0] === 'tags') {
      tags = values[0] as string[];
    } else if (values.length > 0 && Array.isArray(values[0])) {
      groups[keys[0]] = values[0];
    }
  }
  const allComics: any[] = [];
  for (const groupComics of Object.values(groups)) {
    allComics.push(...groupComics);
  }
  return { tags, groups, comics: allComics };
}

export async function fetchLibraryComics(): Promise<{
  tags: string[];
  groups: Record<string, any[]>;
  comics: any[];
}> {
  const data = await invokeEvent<any[]>('get_library_comics', null);
  return parseLibraryComics(data) ?? { tags: [], groups: {}, comics: [] };
}

export async function fetchComicDetails(
  extension_id: string,
  id: string,
  includeManga = true,
): Promise<{ comic: Comic | null; manga: any }> {
  const result: any = await invokeEvent<any>('get_comic_details', {
    extension_id,
    id,
    include_manga: includeManga,
  });
  return {
    comic: result?.comic ?? null,
    manga: result?.manga ?? null,
  };
}

export async function fetchComic(
  extension_id: string,
  id: string,
): Promise<Comic | null> {
  const result = await fetchComicDetails(extension_id, id, false);
  return result.comic;
}

export async function saveComic(data: SaveComicInput): Promise<void> {
  await invokeEvent<any>('save_comic', { input: data });
}

export function deleteComic(comic_id: number): Promise<void> {
  return invokeEvent<void>('delete_comic', { id: comic_id });
}

export function fetchLatestUpdates(): Promise<any[]> {
  return socketRequest<any[]>('updates.latest').then((result) => result ?? []);
}

export interface DetailsBundle {
  sourceExtensions: any;
  sources: any[];
  readingHistory: any;
  trackerStatus: any;
  trackedInfo: any;
  tags: any[];
}

export async function fetchDetailsBundle(
  extension_id: string,
  id: string,
): Promise<DetailsBundle> {
  const trackedKey = 'tracked_manga_' + extension_id + '_' + id;
  const [settings, results] = await Promise.all([
    fetchAllSettings().catch(() => null),
    invokeEventBatch<any[]>([
      { operation: 'get_trackers', payload: { section: 'trackers' } },
      { operation: 'get_reading_history_ext', payload: { extension_id, id } },
    ]),
  ]);
  const trackedInfo = (settings as any)?.[trackedKey] ?? null;
  const byOperation = new Map<string, any>();
  for (const result of results) {
    if (result?.operation) {
      byOperation.set(result.operation, result);
    }
  }
  const trackerStatus = byOperation.get('get_trackers')?.result ?? null;
  return {
    sourceExtensions: { extensions: settings?.active_extensions ?? [] },
    sources: settings?.sources ?? [],
    readingHistory: byOperation.get('get_reading_history_ext')?.result ?? null,
    trackerStatus,
    trackedInfo,
    tags: settings?.tags ?? [],
  };
}
