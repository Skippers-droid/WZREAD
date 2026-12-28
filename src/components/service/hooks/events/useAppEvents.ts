import { useEffect } from 'react';
import { listen } from '@tauri-apps/api/event';
import { invoke } from '@tauri-apps/api/core';
import { socket } from '~/api/socket';

export type AppEventType = 'save_comic' | 'created_tags' | 'reading_history' | 'extension_search_result' | 'extension_search_done' | 'comic_updated';

export async function invokeEvent<T>(operation: string, payload: unknown = null, timeoutMs?: number): Promise<T> {
  try {
    return (await socket.request<T>('events', { operation, payload: payload ?? {} }, timeoutMs)) as T;
  } catch {
    return invoke<T>('events', { operation, payload: payload ?? {} });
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
  try {
    return (await socket.request<T>('events', { operations }, timeoutMs)) as T;
  } catch {
    return invoke<T>('events', { operations });
  }
}

let subscribePromise: Promise<any> | null = null;

function ensureSubscribed(): Promise<any> {
  if (!subscribePromise) {
    subscribePromise = invokeEvent('subscribe', {
      types: ['save_comic', 'created_tags', 'reading_history', 'comic_updated'],
    }).catch((error) => {
      subscribePromise = null;
      throw error;
    });
  }
  return subscribePromise;
}

interface JsonRpcNotification {
  jsonrpc: string;
  method: AppEventType;
  params: any;
}

export function subscribeAppEvents(
  handler: (type: AppEventType, payload: any) => void,
): () => void {
  void ensureSubscribed().catch(() => {});
  const unlisten = listen<JsonRpcNotification>('app:event', (event) => {
    const message = event.payload;
    if (message?.method) {
      handler(message.method, message.params);
    }
  });
  return () => {
    unlisten.then((fn) => fn());
  };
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

export function useSaveComicEvent(callback: (payload: any) => void): void {
  useEffect(() => subscribeSaveComicEvent(callback), [callback]);
}

export function useCreatedTagsEvent(callback: (tags: any) => void): void {
  useEffect(() => subscribeCreatedTagsEvent(callback), [callback]);
}

export function useReadingHistoryEvent(callback: (payload: any) => void): void {
  useEffect(() => subscribeReadingHistoryEvent(callback), [callback]);
}
