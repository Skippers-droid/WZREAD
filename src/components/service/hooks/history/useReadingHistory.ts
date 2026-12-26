import { invokeEvent } from '../events/useAppEvents';
import type { ChapterHistoryEntry, ReadingHistoryResponse } from '~/components/types/api';

export type SaveReadingHistoryInput = {
  extension_id: string;
  id: string;
  chapter_number: number;
  chapter_slug: string;
  title?: string;
  page_number: number;
  cover?: string;
};

/** POST via the unified `reading_history` operation (method: 'post'). */
export function postReadingHistory(data: SaveReadingHistoryInput): Promise<void> {
  return invokeEvent<void>('reading_history', { method: 'post', ...data });
}

export function saveReadingHistoryEvent(data: SaveReadingHistoryInput): Promise<any> {
  return invokeEvent<any>('save_reading_history_event', data);
}

export function fetchReadingHistory(
  extension_id: string,
  id: string,
): Promise<ReadingHistoryResponse> {
  return invokeEvent<ReadingHistoryResponse>('get_reading_history_ext', { extension_id, id });
}

export function fetchReadingHistoryEvent(extension_id: string, id: string): Promise<any> {
  return invokeEvent<any>('get_reading_history_event', { extension_id, id });
}

export function fetchLastRead(
  extension_id: string,
  id: string,
): Promise<ChapterHistoryEntry | null> {
  return invokeEvent<ChapterHistoryEntry | null>('get_last_read_ext', { extension_id, id });
}

export function fetchChapterHistory(
  extension_id: string,
  id: string,
  chapter_slug: string,
): Promise<ChapterHistoryEntry | null> {
  return invokeEvent<ChapterHistoryEntry | null>('get_chapter_history_ext', {
    extension_id,
    id,
    chapter_slug,
  });
}

export function deleteChapterHistory(
  extension_id: string,
  id: string,
  chapter_slug: string,
): Promise<void> {
  return invokeEvent<void>('delete_chapter_history_ext', { extension_id, id, chapter_slug });
}

/** DELETE via the unified `reading_history` operation: deletes the
 * requested row (extension_id + ext_id) from reading history. */
export function deleteReadingHistory(extension_id: string, ext_id: string): Promise<void> {
  return invokeEvent<void>('reading_history', { method: 'delete', extension_id, ext_id });
}

export function deleteAllReadingHistory(): Promise<void> {
  return invokeEvent<void>('delete_all_reading_history', null);
}

export function getReadingHistory(): Promise<any[]> {
  return invokeEvent<any[]>('get_reading_history', null);
}
