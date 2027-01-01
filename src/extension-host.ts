import { listen } from '@tauri-apps/api/event';
import { socket } from '~/api/socket';
import { apiFetch, isAndroidPlatform, isTauriRuntime, rawTauriInvoke } from '~/api/runtime';

function extractFetchError(payload: any): string {
  const error = payload?.error;
  if (typeof error === 'string') {
    try {
      const parsed = JSON.parse(error);
      const message = parsed?.errorData?.message ?? parsed?.error_data?.message;
      if (typeof message === 'string' && message) return message;
    } catch {
    }
    return error || 'Extension fetch failed';
  }
  if (error && typeof error === 'object') {
    const message =
      error?.errorData?.message ?? error?.error_data?.message ?? error?.message;
    if (typeof message === 'string' && message) return message;
  }
  return 'Extension fetch failed';
}

interface ExtensionRequest {
  id: string;
  extension_id: string;
  script: string;
  method: string;
  params: any[];
}

interface FrameEntry {
  frame: HTMLIFrameElement;
  ready: boolean;
  queue: any[];
  script: string;
  extensionId: string;
  lastUsed: number;
}

const FRAME_IDLE_MS = 10 * 60 * 1000;

const FRAME_URL = '/extension-worker-frame.html';

class ExtensionHost {
  private frames = new Map<string, FrameEntry>();
  private unlisten: (() => void) | null = null;
  private unpush: (() => void) | null = null;
  private initializing = false;
  private messageListener: ((event: MessageEvent) => void) | null = null;
  private idleTimer: ReturnType<typeof setInterval> | null = null;

  async initialize(): Promise<void> {
    if (this.unlisten || this.unpush || this.messageListener || this.initializing) {
      return;
    }
    this.initializing = true;
    try {
      if (isTauriRuntime()) {
        this.unlisten = await listen<ExtensionRequest>('extension:request', (event) => {
          void this.handleRequest(event.payload);
        });
      }
      this.unpush = socket.onPush((frame) => {
        if (frame.type === 'extension.request') {
          void this.handleRequest(frame.payload as ExtensionRequest);
        }
      });
      this.messageListener = (event: MessageEvent) => {
        void this.handleFrameMessage(event);
      };
      window.addEventListener('message', this.messageListener);
      this.idleTimer = setInterval(() => this.unloadIdleFrames(), 60_000);
      void socket.available();
    } catch (err) {
      void err;
    } finally {
      this.initializing = false;
    }
  }

  shutdown(): void {
    if (this.unlisten) {
      this.unlisten();
      this.unlisten = null;
    }
    if (this.unpush) {
      this.unpush();
      this.unpush = null;
    }
    if (this.messageListener) {
      window.removeEventListener('message', this.messageListener);
      this.messageListener = null;
    }
    if (this.idleTimer) {
      clearInterval(this.idleTimer);
      this.idleTimer = null;
    }
    for (const [, entry] of this.frames) {
      entry.frame.remove();
    }
    this.frames.clear();
  }

  private unloadIdleFrames(): void {
    const now = Date.now();
    for (const [extensionId, entry] of this.frames) {
      if (now - entry.lastUsed > FRAME_IDLE_MS) {
        entry.frame.remove();
        this.frames.delete(extensionId);
      }
    }
  }

  private getFrame(extensionId: string, script: string): FrameEntry {
    const existing = this.frames.get(extensionId);
    if (existing && existing.script === script) {
      existing.lastUsed = Date.now();
      return existing;
    }
    if (existing) {
      existing.frame.remove();
    }
    const frame = document.createElement('iframe');
    frame.setAttribute('sandbox', 'allow-scripts');
    frame.setAttribute('aria-hidden', 'true');
    frame.dataset.extensionFrame = extensionId;
    frame.style.display = 'none';
    frame.src = FRAME_URL;
    const entry: FrameEntry = {
      frame,
      ready: false,
      queue: [],
      script,
      extensionId,
      lastUsed: Date.now(),
    };
    frame.addEventListener('load', () => {
      entry.ready = true;
      const queued = entry.queue.splice(0);
      for (const message of queued) {
        frame.contentWindow?.postMessage(message, '*');
      }
    });
    document.body.appendChild(frame);
    this.frames.set(extensionId, entry);
    return entry;
  }

  private async handleRequest(request: ExtensionRequest): Promise<void> {
    try {
      const entry = this.getFrame(request.extension_id, request.script);
      entry.lastUsed = Date.now();
      const message = {
        __wzreadFrame: true,
        type: 'execute',
        id: request.id,
        extension_id: request.extension_id,
        script: request.script,
        method: request.method,
        params: request.params,
      };
      if (entry.ready) {
        entry.frame.contentWindow?.postMessage(message, '*');
      } else {
        entry.queue.push(message);
      }
    } catch (err: any) {
      await this.respond(request.id, { error: err?.message || String(err) });
    }
  }

  private frameEntryForSource(source: MessageEventSource | null): FrameEntry | null {
    for (const [, entry] of this.frames) {
      if (entry.frame.contentWindow === source) {
        return entry;
      }
    }
    return null;
  }

  private async handleFrameMessage(event: MessageEvent): Promise<void> {
    const data = event.data;
    if (!data || data.__wzreadFrame !== true) return;
    const entry = this.frameEntryForSource(event.source);
    if (!entry) return;

    if (data.type === 'ready') {
      entry.ready = true;
      return;
    }

    if (data.type === 'fetch-request') {
      await this.handleFetch(entry, data);
      return;
    }

    if (data.type === 'result') {
      if (!data.id) return;
      if (data.error !== undefined) {
        await this.respond(data.id, { error: String(data.error) });
        return;
      }
      await this.respond(data.id, { result: data.result ?? null });
    }
  }

  private async respond(id: string, body: Record<string, unknown>): Promise<void> {
    if (isTauriRuntime()) {
      // Native requests can be routed over IPC while the extension host uses
      // a separate socket connection. Emit natively first so socket availability
      // cannot delay the response; duplicate responses are ignored.
      try {
        await rawTauriInvoke('plugin:event|emit', {
          event: 'extension:response',
          payload: { id, ...body },
        });
      } catch {
        // Fall back to the socket response below.
      }
    }
    await socket.send({
      id,
      type: 'extension.response',
      payload: body,
    });
  }

  private async performFetch(
    data: { id: string; url: string; opts?: any },
    extensionId: string,
  ): Promise<any> {
    const ipcArgs = {
      id: data.id,
      extensionId,
      url: data.url,
      opts: data.opts ?? null,
    };
    if (isTauriRuntime() && isAndroidPlatform()) {
      return rawTauriInvoke<any>('extension_fetch', ipcArgs);
    }
    let response: Response;
    try {
      response = await apiFetch('/api/extension-fetch', {
        method: 'POST',
        headers: { 'Content-Type': 'application/json' },
        body: JSON.stringify({
          id: data.id,
          extension_id: extensionId,
          url: data.url,
          opts: data.opts ?? null,
        }),
      });
    } catch (err) {
      if (isTauriRuntime()) {
        return rawTauriInvoke<any>('extension_fetch', ipcArgs);
      }
      throw err;
    }
    const payload = await response.json().catch(() => null);
    if (!response.ok) {
      throw new Error(extractFetchError(payload));
    }
    if (!payload) {
      throw new Error('Extension fetch failed');
    }
    return payload;
  }

  private async handleFetch(
    entry: FrameEntry,
    data: { id: string; extension_id: string; url: string; opts?: any },
  ): Promise<void> {
    try {
      const extensionId = data.extension_id || entry.extensionId;
      const result = await this.performFetch(data, extensionId);
      if (!result) {
        throw new Error('Extension fetch failed');
      }
      entry.frame.contentWindow?.postMessage(
        {
          __wzreadFrame: true,
          type: 'fetch-response',
          id: data.id,
          status: result?.status,
          statusText: result?.statusText,
          headers: result?.headers,
          body: result?.body,
          url: result?.url,
        },
        '*',
      );
    } catch (err: any) {
      const message =
        typeof err === 'string'
          ? err
          : err?.error_data?.message || err?.message || JSON.stringify(err);
      entry.frame.contentWindow?.postMessage(
        { __wzreadFrame: true, type: 'fetch-response', id: data.id, error: message },
        '*',
      );
    }
  }
}

let instance: ExtensionHost | null = null;

export function getExtensionHost(): ExtensionHost {
  if (!instance) {
    instance = new ExtensionHost();
  }
  return instance;
}

export function initializeExtensionHost(): Promise<void> {
  return getExtensionHost().initialize();
}

export function shutdownExtensionHost(): void {
  if (instance) {
    instance.shutdown();
    instance = null;
  }
}