import type {
  HlsConfig,
  Loader,
  LoaderCallbacks,
  LoaderConfiguration,
  LoaderContext,
  LoaderResponse,
  LoaderStats,
} from 'hls.js';
import { MediaSocket } from './mediaSocket';

function resourceIdFromUrl(url: string): string {
  const marker = 'wzmedia://r/';
  if (url.startsWith(marker)) return url.slice(marker.length);
  const parts = url.split('/');
  return parts[parts.length - 1] || url;
}

function createStats(): LoaderStats {
  return {
    aborted: false,
    loaded: 0,
    retry: 0,
    total: 0,
    chunkCount: 0,
    bwEstimate: 0,
    loading: { start: 0, first: 0, end: 0 },
    parsing: { start: 0, end: 0 },
    buffering: { start: 0, first: 0, end: 0 },
  } as LoaderStats;
}

export function makeWsLoader(sessionId: string, socket: MediaSocket): new (config: HlsConfig) => Loader<LoaderContext> {
  return class WsLoader implements Loader<LoaderContext> {
    context: LoaderContext | null = null;
    stats: LoaderStats = createStats();
    private config: LoaderConfiguration | null = null;
    private handle: { cancel: () => void } | null = null;
    private headers: Record<string, string> = {};

    constructor(_config: HlsConfig) {}

    destroy(): void {
      this.abort();
      this.context = null;
    }

    abort(): void {
      this.stats.aborted = true;
      this.handle?.cancel();
    }

    getCacheAge(): number | null {
      return null;
    }

    getResponseHeader(name: string): string | null {
      return this.headers[name.toLowerCase()] ?? null;
    }

    load(
      context: LoaderContext,
      config: LoaderConfiguration,
      callbacks: LoaderCallbacks<LoaderContext>,
    ): void {
      this.context = context;
      this.config = config;
      this.stats = createStats();
      this.stats.loading.start = performance.now();
      const resourceId = resourceIdFromUrl(context.url);
      const started = this.stats.loading.start;

      void socket
        .open(sessionId, resourceId, {
          start: context.rangeStart,
          end: context.rangeEnd,
          onChunk: (offset, chunk) => {
            if (this.stats.loading.first === 0) {
              this.stats.loading.first = performance.now() - started;
            }
            this.stats.loaded = offset + chunk.length;
            this.stats.chunkCount += 1;
          },
        })
        .then((handle) => {
          this.handle = handle;
          if (this.stats.aborted) {
            handle.cancel();
            return;
          }
          handle.done
            .then(({ bytes, contentType }) => {
              if (this.stats.aborted) return;
              this.stats.loading.end = performance.now();
              this.stats.total = bytes.length;
              this.stats.loaded = bytes.length;
              const data = bytes.buffer.slice(
                bytes.byteOffset,
                bytes.byteOffset + bytes.byteLength,
              ) as ArrayBuffer;
              const response: LoaderResponse = {
                url: context.url,
                data,
              };
              this.headers['content-type'] = contentType;
              callbacks.onSuccess(response, this.stats, context, null);
            })
            .catch((error: Error) => {
              if (this.stats.aborted) return;
              callbacks.onError({ code: 0, text: error.message }, context, null, this.stats);
            });
        })
        .catch((error: Error) => {
          if (this.stats.aborted) return;
          callbacks.onError({ code: 0, text: error.message }, context, null, this.stats);
        });
    }

    getConfig(): LoaderConfiguration | null {
      return this.config;
    }
  } as unknown as new (config: HlsConfig) => Loader<LoaderContext>;
}