import { invokeEvent, invokeEventBatch } from '../events/useAppEvents';
import { socketRequest } from '~/api/socket';
import type { Comic, DownloadChapterInput } from '~/components/types/api';

export interface ChapterBundle {
  comic: Comic | null;
  sources: any[];
  history: any;
  sourceExtensions: any;
}

export async function fetchChapterBundle(
  extension_id: string,
  id: string,
): Promise<ChapterBundle> {
  const results = await invokeEventBatch<any[]>([
    { operation: 'get_comic_details', payload: { extension_id, id, include_manga: false } },
    { operation: 'get_settings', payload: { section: 'all', include: ['sources'] } },
    { operation: 'get_reading_history_ext', payload: { extension_id, id } },
    { operation: 'get_source_extensions', payload: {} },
  ]);
  const byOperation = new Map<string, any>();
  for (const result of results) {
    if (result?.operation) {
      byOperation.set(result.operation, result);
    }
  }
  return {
    comic: byOperation.get('get_comic_details')?.result?.comic ?? null,
    sources: byOperation.get('get_settings')?.result?.sources ?? [],
    history: byOperation.get('get_reading_history_ext')?.result ?? null,
    sourceExtensions: byOperation.get('get_source_extensions')?.result ?? null,
  };
}

export function fetchCachedChapterImages(data: DownloadChapterInput): Promise<any> {
  return invokeEvent<any>('get_cached_chapter_images', { input: data });
}

export function downloadChapter(data: DownloadChapterInput): Promise<any> {
  return socketRequest<any>('chapter.download', { input: data });
}

export interface DownloadedChapter {
  title: string;
  chapter_number: number | null;
  path: string;
  media_type: string;
  comic_title: string;
}

export function fetchDownloadedChapters(
  comicTitle?: string,
): Promise<{ success: boolean; comic_title: string; count: number; chapters: DownloadedChapter[] } | null> {
  return invokeEvent<any>('chapter.downloads', comicTitle ? { comic_title: comicTitle } : {}, 5_000);
}

export function deleteChapterDownload(data: DownloadChapterInput): Promise<any> {
  return invokeEvent<any>('delete_chapter_download', { input: data });
}
