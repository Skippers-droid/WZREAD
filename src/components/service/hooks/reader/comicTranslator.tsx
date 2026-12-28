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

type OrtSession = {
  inputNames?: string[];
  run: (feeds: Record<string, unknown>) => Promise<Record<string, { dims: number[]; data: Float32Array | BigInt64Array }>>;
};

interface PageEntry {
  getEl: () => HTMLImageElement | null;
}

const ortLoad: { current: Promise<any> | null } = { current: null };
const sessions = new Map<string, Promise<OrtSession>>();
const pages = new Map<number, PageEntry>();
const results = new Map<string, TranslateBubble[]>();
const status = new Map<string, PageTranslateStatus>();
const listeners = new Set<() => void>();

let settings: ComicDisplaySettings | null = null;
let chapterKey = 'default';
let anchor = -1;
let queue: number[] = [];
let pumping = false;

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

const BUBBLE_CONF = 0.45;
const BUBBLE_CLASS = 0;

function bundledDetectorUrl(): string {
  return `${import.meta.env.BASE_URL || '/'}models/comic-bubble-detector.onnx`;
}

function ort(): Promise<any> {
  if (!ortLoad.current) {
    ortLoad.current = import('onnxruntime-web/webgpu')
      .catch(async () => {
        const version = '1.20.1';
        const mod: any = await import(/* @vite-ignore */ `https://esm.sh/onnxruntime-web@${version}/dist/ort.webgpu.min.mjs`);
        const lib = mod.ort ?? mod;
        lib.env.wasm.wasmPaths = `https://cdn.jsdelivr.net/npm/onnxruntime-web@${version}/dist/`;
        return lib;
      })
      .then((lib: any) => {
        lib.env.wasm.numThreads = self.crossOriginIsolated ? Math.min(4, navigator.hardwareConcurrency || 2) : 1;
        lib.env.wasm.simd = true;
        return lib;
      });
  }
  return ortLoad.current;
}

async function detectorSession(url: string): Promise<OrtSession> {
  let existing = sessions.get(url);
  if (!existing) {
    existing = ort()
      .then((lib) => lib.InferenceSession.create(url, { executionProviders: ['webgpu', 'wasm'] }))
      .catch((err) => {
        sessions.delete(url);
        throw err;
      });
    sessions.set(url, existing);
  }
  return existing;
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

function cropDataUrl(el: HTMLImageElement, box: TranslateBubble): string {
  const canvas = document.createElement('canvas');
  canvas.width = Math.max(16, Math.round(box.w * el.naturalWidth));
  canvas.height = Math.max(16, Math.round(box.h * el.naturalHeight));
  const ctx = canvas.getContext('2d');
  if (ctx) {
    ctx.drawImage(
      el,
      box.x * el.naturalWidth,
      box.y * el.naturalHeight,
      canvas.width,
      canvas.height,
      0,
      0,
      canvas.width,
      canvas.height,
    );
  }
  return canvas.toDataURL('image/jpeg', 0.9);
}

function apiUrlFor(raw: string): string {
  const base = raw.trim().replace(/\/+$/, '');
  if (/\/chat\/completions$/.test(base)) return base;
  return `${base}/chat/completions`;
}

async function chatCompletion(cfg: ComicDisplaySettings, content: unknown[]): Promise<string> {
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

function iou(a: TranslateBubble, b: TranslateBubble): number {
  const x1 = Math.max(a.x, b.x);
  const y1 = Math.max(a.y, b.y);
  const x2 = Math.min(a.x + a.w, b.x + b.w);
  const y2 = Math.min(a.y + a.h, b.y + b.h);
  const inter = Math.max(0, x2 - x1) * Math.max(0, y2 - y1);
  return inter / (a.w * a.h + b.w * b.h - inter);
}

function clampBubble(x: number, y: number, w: number, h: number): TranslateBubble {
  const cx = Math.max(0, Math.min(1, x));
  const cy = Math.max(0, Math.min(1, y));
  return {
    x: cx,
    y: cy,
    w: Math.max(0.004, Math.min(1 - cx, w)),
    h: Math.max(0.004, Math.min(1 - cy, h)),
    original: '',
    translated: '',
  };
}

async function detectOnnx(el: HTMLImageElement): Promise<TranslateBubble[]> {
  const lib = await ort();
  const session = await detectorSession(bundledDetectorUrl());
  const size = 640;
  const canvas = document.createElement('canvas');
  canvas.width = size;
  canvas.height = size;
  const ctx = canvas.getContext('2d', { willReadFrequently: true });
  if (!ctx) throw new Error('Canvas unavailable');
  ctx.drawImage(el, 0, 0, size, size);
  const rgba = ctx.getImageData(0, 0, size, size).data;
  const tensor = new Float32Array(3 * size * size);
  for (let i = 0; i < size * size; i += 1) {
    tensor[i] = rgba[i * 4] / 255;
    tensor[size * size + i] = rgba[i * 4 + 1] / 255;
    tensor[2 * size * size + i] = rgba[i * 4 + 2] / 255;
  }
  const imageInput = new lib.Tensor('float32', tensor, [1, 3, size, size]);
  const sizeInput = new lib.Tensor('int64', BigInt64Array.from([BigInt(el.naturalWidth), BigInt(el.naturalHeight)]), [1, 2]);
  const feeds: Record<string, unknown> = { images: imageInput, orig_target_sizes: sizeInput };
  if (session.inputNames && !session.inputNames.includes('images')) {
    feeds[session.inputNames[0]] = imageInput;
    delete feeds.images;
  }
  const output = await session.run(feeds);
  const first = Object.values(output)[0] as { dims: number[]; data: BigInt64Array } | undefined;
  const second = Object.values(output)[1] as { dims: number[]; data: Float32Array } | undefined;
  const third = Object.values(output)[2] as { dims: number[]; data: Float32Array } | undefined;
  if (!first || !second || !third) throw new Error('Detector returned no output');
  const labels = first.data;
  const rawBoxes = second.data;
  const scores = third.data;
  const count = second.dims[second.dims.length - 2];
  const candidates: Array<{ bubble: TranslateBubble; conf: number }> = [];
  for (let i = 0; i < count; i += 1) {
    if (Number(labels[i]) !== BUBBLE_CLASS) continue;
    const conf = scores[i];
    if (conf < BUBBLE_CONF) continue;
    const cx = rawBoxes[i * 4] / el.naturalWidth;
    const cy = rawBoxes[i * 4 + 1] / el.naturalHeight;
    const bw = rawBoxes[i * 4 + 2] / el.naturalWidth;
    const bh = rawBoxes[i * 4 + 3] / el.naturalHeight;
    candidates.push({ bubble: clampBubble(cx - bw / 2, cy - bh / 2, bw, bh), conf });
  }
  candidates.sort((a, b) => b.conf - a.conf);
  const bubbles: TranslateBubble[] = [];
  for (const { bubble } of candidates) {
    if (bubbles.some((kept) => iou(kept, bubble) > 0.55)) continue;
    bubbles.push(bubble);
    if (bubbles.length >= 30) break;
  }
  bubbles.sort((a, b) => a.y - b.y || a.x - b.x);
  const crops = bubbles.map((box) => cropDataUrl(el, box));
  const cfg = cfgOf();
  const text = await chatCompletion(cfg, [
    {
      type: 'text',
      text: `${sourceLanguagePhrase(cfg)} in each of the ${crops.length} comic speech bubble images. Reply ONLY with a minified JSON array of exactly ${crops.length} strings in the same order as the images. Use an empty string if a bubble has no text.`,
    },
    ...crops.map((crop) => ({ type: 'image_url', image_url: { url: crop } })),
  ]);
  const parsed = parseJsonPayload(text);
  const translations = Array.isArray(parsed) ? parsed.map((v: any) => String(v ?? '')) : null;
  if (!translations || translations.length < bubbles.length) throw new Error('Translation array mismatch');
  return bubbles.map((bubble, i) => ({ ...bubble, translated: translations[i].trim() }));
}

function cfgOf(): ComicDisplaySettings {
  return (
    settings ?? {
      brightness: 100,
      colorFilter: 'none',
      oneScreenScroll: false,
      autoScroll: false,
      autoScrollSpeed: 60,
      translateEnabled: false,
      translateApiUrl: '',
      translateApiKey: '',
      translateModel: '',
      translateFrom: '',
      translateDepth: 2,
    }
  );
}

function sourceLanguagePhrase(cfg: ComicDisplaySettings): string {
  const from = cfg.translateFrom?.trim();
  return from ? `Translate the text from ${from} to English` : 'Translate the text to English';
}

async function translatePage(index: number): Promise<void> {
  const entry = pages.get(index);
  const el = entry?.getEl();
  const cfg = cfgOf();
  if (!el || !el.complete || !el.naturalWidth) throw new Error('Image not ready');
  if (!cfg.translateApiUrl) throw new Error('No translation API configured');
  if (cfg.translateEnabled) {
    try {
      const bubbles = await detectOnnx(el);
      results.set(pageId(index), bubbles);
      return;
    } catch {}
  }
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
  if (!cfg?.translateEnabled || !cfg.translateApiUrl || anchor < 0) return;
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
    settings = next;
    if (!next?.translateEnabled) queue = [];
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
