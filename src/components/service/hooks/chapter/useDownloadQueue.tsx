import { createContext, useCallback, useContext, useEffect, useRef, useState, type ReactNode } from 'react';
import { useQueryClient } from '@tanstack/react-query';
import type { DownloadChapterInput } from '~/components/types/api';

export type DownloadStatus = 'downloading' | 'done' | 'error';

export interface DownloadQueueItem {
  key: string;
  title: string;
  chapterTitle: string;
  chapterNumber: number;
  extensionId: string;
  status: DownloadStatus;
  progress: number;
  error?: string;
  mediaType?: string;
}

interface DownloadQueueContextValue {
  items: DownloadQueueItem[];
  getItem: (key: string) => DownloadQueueItem | undefined;
  startDownload: (
    input: DownloadChapterInput,
    run: () => Promise<any>,
  ) => Promise<any>;
  clearFinished: () => void;
}

const DownloadQueueContext = createContext<DownloadQueueContextValue | null>(null);

export function downloadKeyFor(input: DownloadChapterInput): string {
  return `${input.extension_id}:${input.id}:${input.chapter_slug}`;
}

const QUEUE_STORAGE_KEY = 'wzread_download_queue';

function loadStoredQueue(): DownloadQueueItem[] {
  try {
    const raw = localStorage.getItem(QUEUE_STORAGE_KEY);
    if (!raw) return [];
    const parsed = JSON.parse(raw);
    if (!Array.isArray(parsed)) return [];
    return parsed
      .filter((item) => item && typeof item.key === 'string')
      .map((item) =>
        item.status === 'downloading'
          ? { ...item, status: 'error', error: 'Interrupted before completion' }
          : item,
      ) as DownloadQueueItem[];
  } catch {
    return [];
  }
}

export function DownloadQueueProvider({ children }: { children: ReactNode }) {
  const [items, setItems] = useState<DownloadQueueItem[]>(() => loadStoredQueue());

  useEffect(() => {
    try {
      localStorage.setItem(QUEUE_STORAGE_KEY, JSON.stringify(items));
    } catch {}
  }, [items]);
  const intervalsRef = useRef<Map<string, number>>(new Map());
  const inFlightRef = useRef<Map<string, Promise<any>>>(new Map());
  const queryClient = useQueryClient();

  const getItem = useCallback(
    (key: string) => items.find((item) => item.key === key),
    [items],
  );

  const startDownload = useCallback(
    async (input: DownloadChapterInput, run: () => Promise<any>) => {
      const key = downloadKeyFor(input);
      const existing = inFlightRef.current.get(key);
      if (existing) return existing;

      const chapterTitle = input.chapter_title || `Chapter ${input.chapter_number}`;
      setItems((prev) => {
        const rest = prev.filter((item) => item.key !== key);
        return [
          {
            key,
            title: input.comic_title,
            chapterTitle,
            chapterNumber: input.chapter_number,
            extensionId: input.extension_id,
            status: 'downloading',
            progress: 0,
          },
          ...rest,
        ];
      });

      const intervalId = window.setInterval(() => {
        setItems((prev) =>
          prev.map((item) =>
            item.key === key && item.status === 'downloading'
              ? { ...item, progress: Math.min(90, item.progress + (90 - item.progress) * 0.08 + 1) }
              : item,
          ),
        );
      }, 200);
      intervalsRef.current.set(key, intervalId);

      const promise = (async () => {
        try {
          const result = await run();
          setItems((prev) =>
            prev.map((item) =>
              item.key === key
                ? { ...item, status: 'done', progress: 100, mediaType: result?.media_type }
                : item,
            ),
          );
          // Refresh any batch download-status queries (e.g. the details page
          // per-chapter download indicators).
          void queryClient.invalidateQueries({ queryKey: ['downloadedChapters'] });
          return result;
        } catch (error: any) {
          setItems((prev) =>
            prev.map((item) =>
              item.key === key
                ? { ...item, status: 'error', error: error?.message || String(error) }
                : item,
            ),
          );
          throw error;
        } finally {
          const id = intervalsRef.current.get(key);
          if (id !== undefined) {
            window.clearInterval(id);
            intervalsRef.current.delete(key);
          }
          inFlightRef.current.delete(key);
        }
      })();

      inFlightRef.current.set(key, promise);
      return promise;
    },
    [queryClient],
  );

  const clearFinished = useCallback(() => {
    setItems((prev) => prev.filter((item) => item.status === 'downloading'));
  }, []);

  return (
    <DownloadQueueContext.Provider value={{ items, getItem, startDownload, clearFinished }}>
      {children}
    </DownloadQueueContext.Provider>
  );
}

export function useDownloadQueue(): DownloadQueueContextValue {
  const ctx = useContext(DownloadQueueContext);
  if (!ctx) {
    throw new Error('useDownloadQueue must be used within DownloadQueueProvider');
  }
  return ctx;
}

export function useDownloadQueueOptional(): DownloadQueueContextValue | null {
  return useContext(DownloadQueueContext);
}
