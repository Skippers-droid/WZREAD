/// <reference lib="webworker" />

interface ExecuteRequest {
  id: string;
  extension_id: string;
  script?: string;
  method: string;
  params: any[];
}

interface ExecuteResponse {
  id: string;
  result?: any;
  error?: string;
}

const workerScope = self as unknown as WorkerGlobalScope & typeof globalThis;

const moduleCache = new Map<string, any>();

let currentExtensionId: string | null = null;


function requireStub(name: string): any {
  throw new Error(`require('${name}') is not available in the extension worker`);
}

function loadExtension(extensionId: string, script: string): any {
  currentExtensionId = extensionId;
  const cached = moduleCache.get(extensionId);
  if (cached) return cached;

  const module = { exports: {} as any };
  const exports = module.exports;

  try {
    const wrapper = new Function('module', 'exports', 'require', script);
    wrapper.call(undefined, module, exports, requireStub);
  } catch (err: any) {
    throw new Error(
      `Failed to load extension '${extensionId}': ${err?.message || String(err)}`
    );
  }

  const client = module.exports.default || module.exports;
  if (!client || typeof client.call !== 'function') {
    throw new Error(`Extension '${extensionId}' does not export a callable client`);
  }

  moduleCache.set(extensionId, client);
  return client;
}

async function dispatch(
  extensionId: string,
  method: string,
  params: any[]
): Promise<any> {
  const client = moduleCache.get(extensionId);
  if (!client) {
    throw new Error(`Extension '${extensionId}' is not loaded`);
  }
  return await client.call(method, Array.isArray(params) ? params : []);
}


interface FetchOpts {
  method?: string;
  headers?: Record<string, string>;
  body?: string;
  timeoutMs?: number;
}

interface FetchResponseMessage {
  type: 'fetch-response';
  id: string;
  status?: number;
  statusText?: string;
  headers?: Record<string, string>;
  body?: string;
  url?: string;
  error?: string;
}

const pendingFetches = new Map<
  string,
  { resolve: (response: Response) => void; reject: (error: Error) => void }
>();

let fetchSeq = 0;

function newFetchId(): string {
  fetchSeq += 1;
  return `fetch_${fetchSeq}_${Math.random().toString(36).slice(2, 8)}`;
}

function normalizeHeaders(init: any): Record<string, string> {
  const out: Record<string, string> = {};
  const headers = init && init.headers;
  if (!headers) return out;

  if (typeof Headers !== 'undefined' && headers instanceof Headers) {
    headers.forEach((value, key) => {
      out[key] = value;
    });
  } else if (Array.isArray(headers)) {
    for (const pair of headers) {
      if (Array.isArray(pair) && pair.length >= 2) {
        out[String(pair[0])] = String(pair[1]);
      }
    }
  } else if (typeof headers === 'object') {
    for (const key of Object.keys(headers)) out[key] = String(headers[key]);
  }
  return out;
}

function base64ToBytes(b64: string): Uint8Array {
  const binary = atob(b64);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
  return bytes;
}

async function proxiedFetch(input: any, init: any = {}): Promise<Response> {
  const url = typeof input === 'string' ? input : input && input.url;
  if (!url) throw new TypeError('Failed to fetch: invalid URL');

  const id = newFetchId();
  const opts: FetchOpts = {
    method: String(init.method || (input && input.method) || 'GET').toUpperCase(),
    headers: normalizeHeaders(
      init.headers !== undefined ? init.headers : input && input.headers
    ),
  };
  if (init.body !== undefined && init.body !== null) opts.body = String(init.body);
  if (typeof init.timeoutMs === 'number') opts.timeoutMs = init.timeoutMs;

  const signal: AbortSignal | undefined = init.signal || (input && input.signal);

  return new Promise<Response>((resolve, reject) => {
    pendingFetches.set(id, { resolve, reject });

    if (signal) {
      if (signal.aborted) {
        pendingFetches.delete(id);
        reject(new DOMException('The operation was aborted.', 'AbortError'));
        return;
      }
      signal.addEventListener(
        'abort',
        () => {
          if (!pendingFetches.has(id)) return;
          pendingFetches.delete(id);
          workerScope.postMessage({ type: 'fetch-abort', id });
          reject(new DOMException('The operation was aborted.', 'AbortError'));
        },
        { once: true }
      );
    }

    workerScope.postMessage({ type: 'fetch-request', id, extension_id: currentExtensionId, url, opts });
  });
}


workerScope.fetch = proxiedFetch as any;

workerScope.addEventListener('message', (event: MessageEvent) => {
  const data = event.data as FetchResponseMessage;
  if (!data || data.type !== 'fetch-response') return;

  const pending = pendingFetches.get(data.id);
  if (!pending) return;
  pendingFetches.delete(data.id);

  if (data.error) {
    pending.reject(new TypeError(data.error));
    return;
  }

  try {
    const status = typeof data.status === 'number' ? data.status : 200;
    const bodyless = status === 204 || status === 205 || status === 304;
    const bytes = !bodyless && data.body ? base64ToBytes(data.body) : null;
    pending.resolve(
      new Response(bytes, {
        status,
        statusText: data.statusText || '',
        headers: data.headers || {},
      })
    );
  } catch (err: any) {
    pending.reject(
      new TypeError(err?.message || 'Failed to build fetch response')
    );
  }
});

workerScope.onmessage = async (event: MessageEvent<ExecuteRequest>) => {
  const data = event.data;

  if (data && (data as any).type) return;

  try {
    if (data.script) {

      loadExtension(data.extension_id, data.script);
      workerScope.postMessage({ ready: true });
    }

    const result = await dispatch(data.extension_id, data.method, data.params);
    workerScope.postMessage({
      id: data.id,
      result: result === undefined ? null : result,
    });
  } catch (err: any) {
    workerScope.postMessage({
      id: data.id,
      error: err?.message || String(err),
    });
  }
};
