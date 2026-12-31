import { useEffect, useRef, useState, type CSSProperties, type ReactNode } from 'react';
import { Box, Chip } from '@mui/material';
import type { ComicDisplaySettings } from '~/components';

export interface TranslateBubble {
  x: number;
  y: number;
  w: number;
  h: number;
  original: string;
  translated: string;
}

export type PageTranslateStatus = 'idle' | 'working' | 'done' | 'error';

interface PageEntry {
  getEl: () => HTMLImageElement | null;
}

const pages = new Map<number, PageEntry>();
const results = new Map<string, TranslateBubble[]>();
const status = new Map<string, PageTranslateStatus>();
const listeners = new Set<() => void>();

let settings: ComicDisplaySettings | null = null;
let chapterKey = 'default';
let anchor = -1;
let queue: number[] = [];
let pumping = false;

function translationSignature(cfg: ComicDisplaySettings | null): string {
  if (!cfg) return '';
  return [cfg.translateFrom ?? '', cfg.translateApiUrl ?? '', cfg.translateApiKey ?? '', cfg.translateModel ?? ''].join('\u0000');
}

function pageId(index: number): string {
  return `${chapterKey}#${index}`;
}

function notify(): void {
  listeners.forEach((fn) => fn());
}

function setStatus(index: number, next: PageTranslateStatus): void {
  status.set(pageId(index), next);
  notify();
}

export function getPageStatus(index: number): PageTranslateStatus {
  return status.get(pageId(index)) ?? 'idle';
}

export function getPageBubbles(index: number): TranslateBubble[] {
  return results.get(pageId(index)) ?? [];
}

function imageToCanvas(el: HTMLImageElement, maxDim: number): HTMLCanvasElement {
  const ratio = Math.min(1, maxDim / Math.max(el.naturalWidth, el.naturalHeight));
  const canvas = document.createElement('canvas');
  canvas.width = Math.max(1, Math.round(el.naturalWidth * ratio));
  canvas.height = Math.max(1, Math.round(el.naturalHeight * ratio));
  const ctx = canvas.getContext('2d');
  if (ctx) ctx.drawImage(el, 0, 0, canvas.width, canvas.height);
  return canvas;
}

function pageDataUrl(el: HTMLImageElement): string {
  return imageToCanvas(el, 1400).toDataURL('image/jpeg', 0.85);
}

function apiUrlFor(raw: string): string {
  const base = raw.trim().replace(/\/+$/, '');
  if (/\/chat\/completions$/.test(base)) return base;
  return `${base}/chat/completions`;
}

async function chatCompletion(cfg: ComicDisplaySettings, content: unknown[]): Promise<string> {
  if (!cfg.translateApiUrl?.trim()) throw new Error('No translation API configured');
  if (!cfg.translateModel?.trim()) throw new Error('No translation model configured');
  const headers: Record<string, string> = { 'Content-Type': 'application/json' };
  if (cfg.translateApiKey) headers.Authorization = `Bearer ${cfg.translateApiKey}`;
  const response = await fetch(apiUrlFor(cfg.translateApiUrl), {
    method: 'POST',
    headers,
    body: JSON.stringify({
      model: cfg.translateModel,
      temperature: 0.1,
      max_tokens: 2048,
      messages: [{ role: 'user', content }],
    }),
  });
  if (!response.ok) {
    throw new Error(`API ${response.status}: ${(await response.text()).slice(0, 200)}`);
  }
  const json = await response.json();
  const text = json?.choices?.[0]?.message?.content;
  if (typeof text !== 'string') throw new Error('Empty API response');
  return text;
}

function parseJsonPayload(text: string): any {
  const cleaned = text.replace(/```json|```/gi, '').trim();
  try {
    return JSON.parse(cleaned);
  } catch {}
  const start = cleaned.search(/[[{]/);
  const end = Math.max(cleaned.lastIndexOf(']'), cleaned.lastIndexOf('}'));
  if (start >= 0 && end > start) {
    return JSON.parse(cleaned.slice(start, end + 1));
  }
  throw new Error('API did not return JSON');
}

function normalizedBoxes(raw: any, el: HTMLImageElement): TranslateBubble[] {
  const list = Array.isArray(raw) ? raw : Array.isArray(raw?.bubbles) ? raw.bubbles : [];
  const bubbles: TranslateBubble[] = [];
  for (const item of list) {
    let x: number;
    let y: number;
    let w: number;
    let h: number;
    if (Array.isArray(item?.box)) {
      const [a, b, c, d] = item.box.map(Number);
      if ([a, b, c, d].some((v) => !isFinite(v))) continue;
      x = a;
      y = b;
      w = c > a ? c - a : c;
      h = d > b ? d - b : d;
    } else if (item && typeof item === 'object') {
      x = Number(item.x ?? item.left ?? 0);
      y = Number(item.y ?? item.top ?? 0);
      w = Number(item.w ?? item.width ?? 0);
      h = Number(item.h ?? item.height ?? 0);
    } else {
      continue;
    }
    if (Math.max(x, y, w, h) > 1.01) {
      x /= el.naturalWidth;
      w /= el.naturalWidth;
      y /= el.naturalHeight;
      h /= el.naturalHeight;
    }
    x = Math.max(0, Math.min(1, x));
    y = Math.max(0, Math.min(1, y));
    w = Math.max(0.002, Math.min(1 - x, w));
    h = Math.max(0.002, Math.min(1 - y, h));
    bubbles.push({
      x,
      y,
      w,
      h,
      original: String(item?.original ?? item?.text ?? ''),
      translated: String(item?.translated ?? item?.translation ?? item?.text ?? ''),
    });
  }
  return bubbles;
}

function cfgOf(): ComicDisplaySettings {
  return (
    settings ?? {
      brightness: 100,
      colorFilter: 'none',
      oneScreenScroll: false,
      autoScroll: false,
      autoScrollSpeed: 60,
      autoNextChapter: false,
      preloadDepth: 3,
      translateEnabled: false,
      translateApiUrl: '',
      translateApiKey: '',
      translateModel: '',
      translateFrom: '',
      translateTo: 'English',
      translateDepth: 2,
      upscaleMode: 'off',
    }
  );
}

function sourceLanguagePhrase(cfg: ComicDisplaySettings): string {
  const from = cfg.translateFrom?.trim();
  const to = cfg.translateTo?.trim() || 'English';
  return from ? `Translate the text from ${from} to ${to}` : `Translate the text to ${to}`;
}

async function translatePage(index: number): Promise<void> {
  const entry = pages.get(index);
  const el = entry?.getEl();
  const cfg = cfgOf();
  if (!el || !el.complete || !el.naturalWidth) throw new Error('Image not ready');
  if (!cfg.translateApiUrl) throw new Error('No translation API configured');
  if (!cfg.translateModel?.trim()) throw new Error('No translation model configured');
  const text = await chatCompletion(cfg, [
    {
      type: 'text',
      text: `This is a comic page. Detect every speech bubble and text area. For each one, ${sourceLanguagePhrase(cfg).charAt(0).toLowerCase()}${sourceLanguagePhrase(cfg).slice(1)}. Respond ONLY with minified JSON: {"bubbles":[{"box":[x1,y1,x2,y2],"original":"...","translated":"..."}]} where box coordinates are normalized 0..1 relative to the image size, in reading order. If there is no text reply {"bubbles":[]}.`,
    },
    { type: 'image_url', image_url: { url: pageDataUrl(el) } },
  ]);
  results.set(pageId(index), normalizedBoxes(parseJsonPayload(text), el));
}

async function pump(): Promise<void> {
  if (pumping) return;
  pumping = true;
  try {
    while (queue.length > 0) {
      const index = queue.shift();
      if (index === undefined) break;
      const id = pageId(index);
      if (!pages.has(index)) continue;
      if (status.get(id) === 'working') continue;
      setStatus(index, 'working');
      try {
        await translatePage(index);
        setStatus(index, 'done');
      } catch {
        setStatus(index, 'error');
      }
    }
  } finally {
    pumping = false;
  }
}

function scheduleWindow(): void {
  const cfg = cfgOf();
  if (!cfg?.translateEnabled || !cfg.translateApiUrl?.trim() || !cfg.translateModel?.trim() || anchor < 0) return;
  const depth = Math.max(0, Math.min(20, Math.round(cfg.translateDepth ?? 2)));
  for (let i = anchor; i <= anchor + depth; i += 1) {
    if (!pages.has(i) || queue.includes(i)) continue;
    if (status.get(pageId(i)) === 'done' || status.get(pageId(i)) === 'working') continue;
    queue.push(i);
  }
  void pump();
}

export const comicTranslateEngine = {
  setSettings(next: ComicDisplaySettings | null): void {
    const previous = translationSignature(settings);
    settings = next;
    const changed = previous !== translationSignature(next);
    if (!next?.translateEnabled) queue = [];
    if (changed) {
      queue = [];
      for (const id of [...results.keys()]) {
        if (id.startsWith(`${chapterKey}#`)) {
          results.delete(id);
          status.delete(id);
        }
      }
      notify();
    }
    scheduleWindow();
  },
  setChapter(key: string): void {
    if (chapterKey === key) {
      scheduleWindow();
      return;
    }
    chapterKey = key;
    queue = [];
    for (const id of [...results.keys()]) {
      if (!id.startsWith(`${key}#`)) {
        results.delete(id);
        status.delete(id);
      }
    }
    notify();
    scheduleWindow();
  },
  setAnchor(index: number): void {
    if (index === anchor) return;
    anchor = index;
    scheduleWindow();
  },
  register(index: number, getEl: () => HTMLImageElement | null): () => void {
    pages.set(index, { getEl });
    scheduleWindow();
    return () => {
      if (pages.get(index)?.getEl === getEl) pages.delete(index);
    };
  },
  retry(index: number): void {
    queue = queue.filter((i) => i !== index);
    queue.unshift(index);
    void pump();
  },
  subscribe(fn: () => void): () => void {
    listeners.add(fn);
    return () => {
      listeners.delete(fn);
    };
  },
};

export function useComicPageTranslation(
  index: number,
  getEl: () => HTMLImageElement | null,
  forceActive: boolean,
): { status: PageTranslateStatus; bubbles: TranslateBubble[] } {
  const [, bump] = useState(0);
  useEffect(() => {
    const unsubscribe = comicTranslateEngine.subscribe(() => bump((v) => v + 1));
    const unregister = comicTranslateEngine.register(index, getEl);
    return () => {
      unregister();
      unsubscribe();
    };
  }, [index, getEl]);

  useEffect(() => {
    if (forceActive) comicTranslateEngine.setAnchor(index);
  }, [forceActive, index]);

  return { status: getPageStatus(index), bubbles: getPageBubbles(index) };
}

interface OverlayProps {
  index: number;
  enabled: boolean;
  active: boolean;
}

function BubbleBox({ bubble }: { bubble: TranslateBubble }): ReactNode {
  const [showOriginal, setShowOriginal] = useState(false);
  const style: CSSProperties = {
    position: 'absolute',
    left: `${bubble.x * 100}%`,
    top: `${bubble.y * 100}%`,
    width: `${bubble.w * 100}%`,
    height: `${bubble.h * 100}%`,
    display: 'flex',
    alignItems: 'center',
    justifyContent: 'center',
    textAlign: 'center',
    padding: '2% 3%',
    overflow: 'hidden',
    background: 'rgba(255,255,255,0.94)',
    color: '#111',
    border: '1px solid rgba(0,0,0,0.35)',
    borderRadius: 6,
    fontSize: `calc(${Math.max(bubble.h * 100, 5)}cqh)`,
    lineHeight: 1.15,
    cursor: 'pointer',
    userSelect: 'none',
    WebkitUserSelect: 'none',
    pointerEvents: 'auto',
    boxSizing: 'border-box',
  };
  return (
    <Box
      style={style}
      onClick={(event) => {
        event.stopPropagation();
        setShowOriginal((v) => !v);
      }}
    >
      {showOriginal && bubble.original ? bubble.original : bubble.translated}
    </Box>
  );
}

export function ComicPageOverlay({ index, enabled, active }: OverlayProps): ReactNode {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const getEl = useRef(() => containerRef.current?.parentElement?.querySelector('img') ?? null).current;
  const { status: pageStatus, bubbles } = useComicPageTranslation(index, getEl, active && enabled);

  useEffect(() => {
    if (!enabled) return;
    const node = containerRef.current;
    if (!node) return;
    const observer = new IntersectionObserver(
      (entries) => {
        if (entries.some((entry) => entry.isIntersecting)) comicTranslateEngine.setAnchor(index);
      },
      { rootMargin: '120% 0px 200% 0px' },
    );
    observer.observe(node);
    return () => observer.disconnect();
  }, [enabled, index]);

  if (!enabled) return null;
  return (
    <Box
      ref={containerRef}
      style={{ position: 'absolute', inset: 0, zIndex: 2, containerType: 'size', pointerEvents: 'none' }}
    >
      {bubbles.map((bubble, i) => (
        <BubbleBox key={i} bubble={bubble} />
      ))}
      {pageStatus === 'working' && (
        <Chip
          size="small"
          label="Translating..."
          sx={{ position: 'absolute', top: 8, right: 8, pointerEvents: 'none', opacity: 0.85 }}
        />
      )}
      {pageStatus === 'error' && (
        <Chip
          size="small"
          color="warning"
          label="Translate failed"
          onClick={() => comicTranslateEngine.retry(index)}
          sx={{ position: 'absolute', top: 8, right: 8, pointerEvents: 'auto', opacity: 0.9 }}
        />
      )}
    </Box>
  );
}
