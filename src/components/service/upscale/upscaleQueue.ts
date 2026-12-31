import { invokeEvent } from '~/components/service/hooks/events/useAppEvents';
import { fetchSetting } from '~/components/service/hooks/settings/useSettings';
import type { WorkerRequest, WorkerResponse } from './upscaleWorker';

export type ResolvedUpscaleMode = 'off' | 'webgpu' | 'cpu';

export interface UpscaleOutcome {
  canvas: OffscreenCanvas;
  width: number;
  height: number;
  ms: number;
}

const CACHE_LIMIT = 5;

let worker: Worker | null = null;
let nextJobId = 1;
let currentChapterKey = '';
let devModeCache: { value: boolean; expires: number } | null = null;
const pending = new Map<number, PendingEntry>();
const cache = new Map<string, UpscaleOutcome>();
const queued = new Map<string, QueueEntry>();

// Developer mode can be toggled at any time from Settings > Advanced, so
// re-read it occasionally instead of caching the first answer forever.
async function isDevMode(): Promise<boolean> {
  if (devModeCache && devModeCache.expires > Date.now()) return devModeCache.value;
  try {
    const value = await fetchSetting('developer_mode');
    devModeCache = { value: value === true || value === 'true' || value === 1 || value === '1', expires: Date.now() + 15000 };
  } catch {
    devModeCache = { value: false, expires: Date.now() + 15000 };
  }
  return devModeCache.value;
}

interface PendingEntry {
  resolve: (outcome: UpscaleOutcome | null) => void;
}

interface QueueEntry {
  pageId: string;
  url?: string;
  bitmap?: ImageBitmap;
  mode: ResolvedUpscaleMode;
}

function resolveWorker(): Worker {
  if (worker) return worker;
  worker = new Worker(new URL('./upscaleWorker.ts', import.meta.url), { type: 'module' });
  worker.onmessage = (event: MessageEvent<WorkerResponse>) => {
    const data = event.data;
    const entry = pending.get(data.id);
    pending.delete(data.id);
    if (data.type === 'result' && entry) {
      entry.resolve({
        canvas: data.canvas,
        width: data.width,
        height: data.height,
        ms: data.ms,
      });
    } else {
      entry?.resolve(null);
    }
    void drain();
  };
  worker.onerror = () => {
    for (const [, entry] of pending) entry.resolve(null);
    pending.clear();
    void drain();
  };
  return worker;
}

export function resetUpscaleQueue(chapterKey: string): void {
  if (currentChapterKey === chapterKey) return;
  currentChapterKey = chapterKey;
  queued.clear();
  const ids: number[] = [];
  for (const id of pending.keys()) ids.push(id);
  for (const entry of pending.values()) entry.resolve(null);
  pending.clear();
  if (worker && ids.length > 0) {
    const message: WorkerRequest = { type: 'cancel', ids };
    worker.postMessage(message);
  }
  cache.clear();
}

export function cacheUpscale(pageId: string, outcome: UpscaleOutcome): void {
  cache.set(pageId, outcome);
  while (cache.size > CACHE_LIMIT) {
    const oldest = cache.keys().next().value;
    if (oldest === undefined) break;
    cache.delete(oldest);
  }
}

export function getCachedUpscale(pageId: string): UpscaleOutcome | undefined {
  const hit = cache.get(pageId);
  if (hit) {
    cache.delete(pageId);
    cache.set(pageId, hit);
  }
  return hit;
}

export function dropCachedUpscale(pageId: string): void {
  cache.delete(pageId);
}

async function fetchPageBitmap(url: string): Promise<ImageBitmap | null> {
  if (url.startsWith('data:')) {
    const response = await fetch(url);
    const blob = await response.blob();
    return createImageBitmap(blob);
  }
  try {
    const result = await invokeEvent<{ success: boolean; mime: string; data: string }>(
      'get_page_bytes',
      { extension_id: '', url },
    );
    if (!result?.success || !result.data) return null;
    const binary = atob(result.data);
    const bytes = new Uint8Array(binary.length);
    for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
    const blob = new Blob([bytes], { type: result.mime });
    return createImageBitmap(blob);
  } catch {
    return null;
  }
}

function enqueue(entry: QueueEntry): void {
  if (entry.mode === 'off') return;
  if (getCachedUpscale(entry.pageId)) return;
  if (queued.has(entry.pageId)) return;
  queued.set(entry.pageId, entry);
  void drain();
}

export function enqueueUpscale(pageId: string, url: string, mode: ResolvedUpscaleMode): void {
  enqueue({ pageId, url, mode });
}

export function enqueueUpscaleBitmap(
  pageId: string,
  bitmap: ImageBitmap,
  mode: ResolvedUpscaleMode,
): void {
  enqueue({ pageId, bitmap, mode });
}

async function drain(): Promise<void> {
  const job = queued.entries().next().value;
  if (!job) return;
  const [key, entry] = job;
  queued.delete(key);
  try {
    const bitmap = entry.bitmap ?? (entry.url ? await fetchPageBitmap(entry.url) : null);
    if (!bitmap) return;
    const w = resolveWorker();
    const id = nextJobId++;
    const promise = new Promise<UpscaleOutcome | null>((resolve) => {
      pending.set(id, { resolve });
    });
    const message: WorkerRequest = {
      type: 'job',
      id,
      bitmap,
      mode: entry.mode === 'cpu' ? 'cpu' : 'webgpu',
    };
    w.postMessage(message, [bitmap]);
    const outcome = await promise;
    if (outcome) {
      cacheUpscale(entry.pageId, outcome);
      // Per-page upscale timing log. Only shown when developer mode is enabled
      // (Settings > Advanced) so it stays quiet for normal users.
      if (await isDevMode()) {
        console.info(`[upscale] ${entry.pageId} ${entry.mode}: ${outcome.ms.toFixed(1)}ms ${outcome.width}x${outcome.height}`);
      }
    }
  } catch {
    return;
  } finally {
    void drain();
  }
}
