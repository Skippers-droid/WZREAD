import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { invokeEvent } from '../events/useAppEvents';
import type { ChapterImagesResult, NovelChapterContent } from '~/components/types/api';

export interface DownloadExtensionResponse {
  success: boolean;
  worker_id: string;
  message: string;
  source_type?: string;
  source_id?: number | null;
  source_name?: string;
}

export interface ExtensionDownloadStatus {
  success: boolean;
  worker_id: string;
  extension_id: string;
  status: string;
  progress: number;
  message: string;
  completed: boolean;
  error?: string | null;
}

export interface ExtensionSearchProgress {
  search_id: string;
  extension_id: string;
  success: boolean;
  data: any[];
  total?: number;
  error?: string | null;
  result?: any;
  duration_ms?: number;
}

export function onExtensionSearchProgress(
  handler: (progress: ExtensionSearchProgress) => void,
  onDone?: (searchId: string) => void,
): Promise<() => void> {
  return listen<any>('app:event', (event) => {
    const message = event.payload;
    if (message?.jsonrpc !== '2.0') return;
    if (message.method === 'extension_search_result') {
      handler(message.params);
    } else if (message.method === 'extension_search_done') {
      onDone?.(message.params?.search_id);
    }
  }).then((unlisten) => () => unlisten());
}

export function startExtensionSearch(
  extension_id: string,
  query_type: string,
  query?: string,
  page?: number,
  kind?: string,
): Promise<string> {
  return invoke<string>('search_extensions_stream', {
    extensionId: extension_id,
    queryType: query_type,
    query: query ?? null,
    page: page ?? null,
    kind: kind ?? null,
  });
}

export function searchExtensions(
  extension_id: string,
  query_type: string,
  query?: string,
  page?: number,
): Promise<any> {
  return new Promise<any>((resolve, reject) => {
    let searchId: string | undefined;
    let settled = false;
    let unlistenPromise: Promise<() => void> | undefined;
    const finish = (settle: (value: any) => void, value: any) => {
      if (settled) return;
      settled = true;
      unlistenPromise?.then((fn) => fn()).catch(() => {});
      settle(value);
    };
    unlistenPromise = onExtensionSearchProgress(
      (progress) => {
        if (searchId && progress.search_id !== searchId) return;
        if (progress.result != null) {
          finish(resolve, progress.result);
        } else {
          finish(reject, new Error(progress.error || 'Extension search failed'));
        }
      },
      (doneId) => {
        if (!searchId || doneId === searchId) {
          finish(resolve, null);
        }
      },
    );
    startExtensionSearch(extension_id, query_type, query, page)
      .then((id) => {
        searchId = id;
      })
      .catch((error) => finish(reject, error));
  });
}

export function browseExtensions(
  extension_id: string,
  query_type: string,
  query?: string,
  page?: number,
  kind?: string,
): Promise<any> {
  return invokeEvent<any>('browse', {
      extension_id,
      query_type: query_type ?? null,
      queryType: query_type ?? null,
      query: query ?? null,
      page: page ?? 1,
      kind: kind ?? null,
    });
}

export function fetchExtensionPagination(
  extension_id: string,
  page?: number,
): Promise<any> {
  return invokeEvent<any>('get_pagination_extensions', { extension_id, page });
}

export interface EpisodeStream {
  url: string;
  label: string;
  type: 'sub' | 'dub' | string;
}

export interface EpisodeStreamsResult {
  streams: EpisodeStream[];
  total: number;
}

export function fetchEpisodeStreams(
  extension_id: string,
  id: string,
  chapter: string,
): Promise<EpisodeStreamsResult> {
  return invokeEvent<EpisodeStreamsResult>('get_episode_streams', {
    extension_id,
    id,
    chapter,
  });
}

export function fetchNovelChapter(
  extension_id: string,
  id: string,
  chapter: string,
): Promise<NovelChapterContent> {
  return invokeEvent<NovelChapterContent>('get_novel_chapter', {
    extension_id,
    id,
    chapter,
  });
}

export function fetchChapterImages(
  extension_id: string,
  id: string,
  chapter: string,
  page?: number,
  per_page?: number,
): Promise<ChapterImagesResult> {
  return invokeEvent<ChapterImagesResult>('get_chapter_data', {
    extension_id,
    id,
    chapter,
    page,
    per_page,
  });
}

export function fetchChapterData(
  extension_id: string,
  id: string,
  chapter: string,
  page?: number,
): Promise<ChapterImagesResult> {
  return invokeEvent<ChapterImagesResult>('get_chapter_data', {
    extension_id,
    id,
    chapter,
    page,
  });
}

export function downloadExtension(
  extension_id: string,
  source_id?: string | number,
  source_name?: string,
): Promise<DownloadExtensionResponse> {
  return invokeEvent<DownloadExtensionResponse>('download_extension', {
    extension_id,
    source_id,
    source_name,
  });
}

export function fetchExtensionDownloadStatus(
  worker_id: string,
): Promise<ExtensionDownloadStatus> {
  return invokeEvent<ExtensionDownloadStatus>('get_extension_download_status', { worker_id });
}
