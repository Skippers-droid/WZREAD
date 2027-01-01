import { useEffect } from 'react';
import { isSocketTransportError, socket } from '~/api/socket';
import { getStoredAccount } from '~/api/account';
import { isAndroidPlatform, rawTauriInvoke } from '~/api/runtime';

export type AppEventType = 'save_comic' | 'created_tags' | 'reading_history' | 'extension_search_result' | 'extension_search_done' | 'comic_updated' | 'library.updated' | 'extension_installing';

function nativeEvent<T>(operation: string, payload: unknown = null, operations?: unknown[]): Promise<T> {
  return rawTauriInvoke<T>('events', {
    session: getStoredAccount()?.session ?? null,
    operation,
    payload: payload ?? {},
    operations,
  });
}

export async function invokeEvent<T>(operation: string, payload: unknown = null, timeoutMs?: number): Promise<T> {
  if (isAndroidPlatform()) {
    return nativeEvent<T>(operation, payload);
  }
  try {
    return (await socket.request<T>('events', { operation, payload: payload ?? {} }, timeoutMs)) as T;
  } catch (error) {
    if (isSocketTransportError(error)) return nativeEvent<T>(operation, payload);
    throw error;
  }
}

export interface EventBatchOperation {
  operation: string;
  payload?: unknown;
}

export interface EventBatchResult {
  operation: string;
  result?: any;
  error?: string;
}

export async function invokeEventBatch<T extends unknown[] = any[]>(
  ops: EventBatchOperation[],
  timeoutMs?: number,
): Promise<T> {
  const operations = ops.map((op) => ({ operation: op.operation, payload: op.payload ?? {} }));
  if (isAndroidPlatform()) {
    return nativeEvent<T>('', null, operations);
  }
  try {
    return (await socket.request<T>('events', { operations }, timeoutMs)) as T;
  } catch (error) {
    if (isSocketTransportError(error)) return nativeEvent<T>('', null, operations);
    throw error;
  }
}

let subscribePromise: Promise<any> | null = null;

function ensureSubscribed(): Promise<any> {
  if (!subscribePromise) {
    subscribePromise = invokeEvent('subscribe', {
      types: ['save_comic', 'created_tags', 'reading_history', 'comic_updated', 'library.updated', 'extension_installing'],
    }).catch((error) => {
      subscribePromise = null;
      throw error;
    });
  }
  return subscribePromise;
}

export function subscribeAppEvents(
  handler: (type: AppEventType, payload: any) => void,
): () => void {
  void ensureSubscribed().catch(() => {});
  return socket.onPush((frame) => {
    if (frame.type !== 'app:event') return;
    const message = frame.payload;
    if (message?.method) {
      handler(message.method, message.params);
    }
  });
}

export function subscribeSaveComicEvent(callback: (payload: any) => void): () => void {
  return subscribeAppEvents((type, payload) => {
    if (type === 'save_comic') callback(payload);
  });
}

export function subscribeCreatedTagsEvent(callback: (tags: any) => void): () => void {
  return subscribeAppEvents((type, payload) => {
    if (type === 'created_tags') callback(payload);
  });
}

export function subscribeReadingHistoryEvent(callback: (payload: any) => void): () => void {
  return subscribeAppEvents((type, payload) => {
    if (type === 'reading_history') callback(payload);
  });
}

export function subscribeExtensionInstallingEvent(callback: (payload: { extension_id: string; extension_name: string; is_update: boolean }) => void): () => void {
  return subscribeAppEvents((type, payload) => {
    if (type === 'extension_installing') callback(payload);
  });
}

export function useSaveComicEvent(callback: (payload: any) => void): void {
  useEffect(() => subscribeSaveComicEvent(callback), [callback]);
}

export function useCreatedTagsEvent(callback: (tags: any) => void): void {
  useEffect(() => subscribeCreatedTagsEvent(callback), [callback]);
}

export function useReadingHistoryEvent(callback: (payload: any) => void): void {
  useEffect(() => subscribeReadingHistoryEvent(callback), [callback]);
}

export function useExtensionInstallingEvent(callback: (payload: { extension_id: string; extension_name: string; is_update: boolean }) => void): void {
  useEffect(() => subscribeExtensionInstallingEvent(callback), [callback]);
}
