import { useEffect, useState } from 'react';
import { invoke } from '@tauri-apps/api/core';

export type ParagraphTranslateStatus = 'idle' | 'working' | 'done' | 'error';

export interface NovelTranslateApi {
  url: string;
  key: string;
  model: string;
  from: string;
  to?: string;
}

export interface NovelTranslateSettings {
  enabled: boolean;
  api: NovelTranslateApi | null;
  depth?: number;
}

const results = new Map<string, string>();
const status = new Map<string, ParagraphTranslateStatus>();
const queue: number[] = [];
const pages = new Map<number, { key: string; text: string }>();
const listeners = new Set<() => void>();

let settings: NovelTranslateSettings | null = null;
let chapterKey = '';
let pumping = false;
let anchor = 0;

function translateWindowSize(): number {
  const depth = settings?.depth ?? 3;
  return depth > 0 ? depth : 1;
}

function pageId(index: number): string {
  return `${chapterKey}#${index}`;
}

function notify(): void {
  for (const listener of listeners) {
    listener();
  }
}

function setStatus(index: number, value: ParagraphTranslateStatus): void {
  status.set(pageId(index), value);
  notify();
}

function apiUrlFor(raw: string): string {
  const base = raw.trim().replace(/\/+$/, '');
  if (/\/chat\/completions$/.test(base)) return base;
  return `${base}/chat/completions`;
}

async function translateParagraph(text: string, api: NovelTranslateApi): Promise<string> {
  if (!api.url?.trim()) throw new Error('No translation API configured');
  if (!api.model?.trim()) throw new Error('No translation model configured');
  const from = api.from?.trim() || '';
  const to = api.to?.trim() || 'English';
  try {
    const result: any = await invoke('translate_text', {
      text,
      from,
      to,
      api_url: api.url.trim(),
      api_key: api.key || '',
      model: api.model.trim(),
    });
    const translated = result?.translated;
    if (typeof translated === 'string' && translated.trim()) return translated.trim();
    throw new Error('Empty translation');
  } catch (error) {
    const message = String((error as any)?.message || error || '').toLowerCase();
    const missingCommand =
      message.includes('unknown command') ||
      message.includes('not found') ||
      message.includes('unsupported');
    if (!missingCommand) throw error;
  }
  const headers: Record<string, string> = { 'Content-Type': 'application/json' };
  if (api.key) headers.Authorization = `Bearer ${api.key}`;
  const instruction = from
    ? `Translate the following paragraph from ${from} to ${to}. Reply ONLY with the translated paragraph.`
    : `Translate the following paragraph to ${to}. Reply ONLY with the translated paragraph.`;
  const response = await fetch(apiUrlFor(api.url), {
    method: 'POST',
    headers,
    body: JSON.stringify({
      model: api.model,
      temperature: 0.1,
      max_tokens: 2048,
      messages: [
        { role: 'user', content: `${instruction}\n\n${text}` },
      ],
    }),
  });
  if (!response.ok) {
    throw new Error(`API ${response.status}`);
  }
  const json = await response.json();
  const translated = json?.choices?.[0]?.message?.content;
  if (typeof translated !== 'string' || !translated.trim()) {
    throw new Error('Empty translation');
  }
  return translated.trim();
}

async function pump(): Promise<void> {
  if (pumping) return;
  pumping = true;
  try {
    while (queue.length > 0) {
      const index = queue.shift();
      if (index === undefined) break;
      if (!pages.has(index)) continue;
      if (status.get(pageId(index)) === 'done' || status.get(pageId(index)) === 'working') continue;
      setStatus(index, 'working');
      try {
        const translated = await translateParagraph(pages.get(index)!.text, settings!.api!);
        results.set(pageId(index), translated);
        setStatus(index, 'done');
      } catch {
        setStatus(index, 'error');
      }
    }
  } finally {
    pumping = false;
  }
}

function enqueue(): void {
  if (!settings?.enabled || !settings.api?.url?.trim() || !settings.api.model?.trim()) return;
  const limit = anchor + translateWindowSize();
  for (const index of pages.keys()) {
    if (index < anchor || index >= limit) continue;
    const id = pageId(index);
    if (status.get(id) === 'done' || status.get(id) === 'working') continue;
    if (queue.includes(index)) continue;
    queue.push(index);
  }
  queue.sort((a, b) => a - b);
  void pump();
}

export const novelTranslateEngine = {
  setSettings(next: NovelTranslateSettings | null): void {
    const previousUrl = settings?.api?.url;
    settings = next;
    if (!next?.enabled) {
      queue.length = 0;
      return;
    }
    if (previousUrl !== next.api?.url) {
      results.clear();
      status.clear();
      notify();
    }
    const limit = anchor + translateWindowSize();
    for (let i = queue.length - 1; i >= 0; i--) {
      if (queue[i] < anchor || queue[i] >= limit) queue.splice(i, 1);
    }
    enqueue();
  },
  setAnchor(index: number): void {
    if (anchor === index) return;
    anchor = index;
    const limit = anchor + translateWindowSize();
    for (let i = queue.length - 1; i >= 0; i--) {
      if (queue[i] < anchor || queue[i] >= limit) queue.splice(i, 1);
    }
    enqueue();
  },
  setChapter(key: string): void {
    if (chapterKey === key) {
      enqueue();
      return;
    }
    chapterKey = key;
    anchor = 0;
    queue.length = 0;
    results.clear();
    status.clear();
    notify();
  },
  register(index: number, key: string, text: string): () => void {
    pages.set(index, { key, text });
    enqueue();
    return () => {
      if (pages.get(index)?.key === key) pages.delete(index);
    };
  },
  retry(index: number): void {
    const filtered = queue.filter((i) => i !== index);
    queue.length = 0;
    queue.push(...filtered, index);
    void pump();
  },
  subscribe(fn: () => void): () => void {
    listeners.add(fn);
    return () => {
      listeners.delete(fn);
    };
  },
  getTranslated(index: number): string | null {
    return results.get(pageId(index)) ?? null;
  },
  getStatus(index: number): ParagraphTranslateStatus {
    return status.get(pageId(index)) ?? 'idle';
  },
};

export function useNovelParagraphTranslation(
  index: number,
  key: string,
  text: string,
): { status: ParagraphTranslateStatus; translated: string | null } {
  const [, bump] = useState(0);
  useEffect(() => {
    const unsubscribe = novelTranslateEngine.subscribe(() => bump((v) => v + 1));
    return unsubscribe;
  }, []);
  useEffect(() => {
    const unregister = novelTranslateEngine.register(index, key, text);
    return () => {
      unregister();
    };
  }, [index, key, text]);
  return {
    status: status.get(`${chapterKey}#${index}`) ?? 'idle',
    translated: results.get(`${chapterKey}#${index}`) ?? null,
  };
}
