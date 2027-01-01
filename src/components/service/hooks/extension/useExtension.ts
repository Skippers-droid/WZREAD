import { invokeEvent } from '../events/useAppEvents';
import { isSocketTransportError, socket } from '~/api/socket';
import { isAndroidPlatform } from '~/api/runtime';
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

export async function onExtensionSearchProgress(
  handler: (progress: ExtensionSearchProgress) => void,
  onDone?: (searchId: string) => void,
): Promise<() => void> {
  if (!(await socket.available())) {
    throw new Error('Search unavailable over WebSocket');
  }
  return socket.onPush((frame) => {
    if (frame.type === 'search.result') {
      handler(frame.payload as ExtensionSearchProgress);
    } else if (frame.type === 'search.done') {
      onDone?.(frame.payload?.search_id);
    }
  });
}

export function startExtensionSearch(
  extension_id: string,
  query_type: string,
  query?: string,
  page?: number,
  kind?: string,
): Promise<string> {
  const payload = {
    extension_id,
    query_type,
    query: query ?? null,
    page: page ?? null,
    kind: kind ?? null,
  };
  return socket.request<{ search_id: string }>('search.start', payload).then((result) => {
    if (!result?.search_id) {
      throw new Error('Search unavailable over WebSocket');
    }
    return result.search_id;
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
  const payload = {
    extension_id,
    query_type: query_type ?? null,
    query: query ?? null,
    page: page ?? 1,
    kind: kind ?? null,
  };
  if (isAndroidPlatform()) {
    return invokeEvent<any>('extension.browse', payload);
  }
  return socket
    .request<any>('extension.browse', payload, 120000)
    .then((result) => result ?? invokeEvent<any>('extension.browse', payload))
    .catch((error) => {
      if (isSocketTransportError(error)) return invokeEvent<any>('extension.browse', payload);
      throw error;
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

export async function downloadExtension(
  extension_id: string,
  source_id?: string | number,
  source_name?: string,
): Promise<DownloadExtensionResponse> {
  const payload = {
    extension_id,
    source_id: source_id ?? null,
    source_name: source_name ?? null,
  };
  if (isAndroidPlatform()) {
    return invokeEvent<DownloadExtensionResponse>('download_extension', payload, 300000);
  }
  try {
    const result = await socket.request<DownloadExtensionResponse>('extension.download', payload, 300000);
    if (result) return result;
  } catch (error) {
    if (!isSocketTransportError(error)) throw error;
  }
  return invokeEvent<DownloadExtensionResponse>('download_extension', payload, 300000);
}

export async function fetchExtensionDownloadStatus(
  worker_id: string,
): Promise<ExtensionDownloadStatus> {
  if (isAndroidPlatform()) {
    return invokeEvent<ExtensionDownloadStatus>('get_extension_download_status', { worker_id });
  }
  try {
    const result = await socket.request<ExtensionDownloadStatus>('extension.download.status', { worker_id });
    if (result) return result;
  } catch (error) {
    if (!isSocketTransportError(error)) throw error;
  }
  return invokeEvent<ExtensionDownloadStatus>('get_extension_download_status', { worker_id });
}
