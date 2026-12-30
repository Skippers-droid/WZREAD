import { getStoredAccount } from '~/api/account';
import { getDeviceToken, isTauriRuntime, rawTauriInvoke } from '~/api/runtime';

const MAX_WINDOW_BYTES = 4 * 1024 * 1024;

export interface MediaResourceHandle {
  requestId: number;
  cancel: () => void;
  done: Promise<{ bytes: Uint8Array; contentType: string }>;
}

interface PendingOpen {
  reqId: number;
  chunks: Uint8Array[];
  received: number;
  contentType: string;
  resolve: (value: { bytes: Uint8Array; contentType: string }) => void;
  reject: (reason: Error) => void;
  onChunk?: (offset: number, chunk: Uint8Array) => void;
  acked: number;
}

export class MediaSocket {
  private ws: WebSocket | null = null;
  private connecting: Promise<WebSocket | null> | null = null;
  private seq = 1;
  private pending = new Map<number, PendingOpen>();
  private closed = false;

  async connect(): Promise<WebSocket | null> {
    if (this.ws && this.ws.readyState === WebSocket.OPEN) return this.ws;
    if (this.connecting) return this.connecting;
    this.connecting = (async () => {
      try {
        const info = await this.serverInfo();
        if (!info) return null;
        const ws = new WebSocket(info.url);
        ws.binaryType = 'arraybuffer';
        const opened = new Promise<void>((resolve, reject) => {
          ws.onopen = () => resolve();
          ws.onerror = () => reject(new Error('Media socket connection failed'));
        });
        ws.onmessage = (event) => this.handleMessage(event);
        ws.onclose = () => {
          if (this.ws === ws) this.ws = null;
          this.failAll(new Error('Media socket closed'));
        };
        await opened;
        const authed = new Promise<boolean>((resolve) => {
          const timer = setTimeout(() => resolve(false), 5000);
          this.authWaiters.push((ok) => {
            clearTimeout(timer);
            resolve(ok);
          });
        });
        ws.send(
          JSON.stringify({
            id: 'auth',
            type: 'auth',
            payload: { token: info.token, client: isTauriRuntime() ? 'host' : 'browser' },
          }),
        );
        const ok = await authed;
        if (!ok) {
          ws.close();
          return null;
        }
        const account = getStoredAccount();
        if (account?.session) {
          ws.send(
            JSON.stringify({
              id: `account-auth-${this.seq++}`,
              type: 'account.auth',
              payload: { token: account.session },
            }),
          );
        }
        this.ws = ws;
        return ws;
      } catch {
        return null;
      } finally {
        this.connecting = null;
      }
    })();
    return this.connecting;
  }

  private authWaiters: Array<(ok: boolean) => void> = [];

  private async serverInfo(): Promise<{ url: string; token: string } | null> {
    if (isTauriRuntime()) {
      const info = await rawTauriInvoke<{ url: string; token: string } | null>('server_info');
      if (info?.url) {
        const mediaUrl = info.url.replace(/\/ws$/, '/media');
        return { url: mediaUrl, token: info.token };
      }
      return null;
    }
    const scheme = window.location.protocol === 'https:' ? 'wss' : 'ws';
    return { url: `${scheme}://${window.location.host}/media`, token: getDeviceToken() ?? '' };
  }

  private handleMessage(event: MessageEvent): void {
    if (event.data instanceof ArrayBuffer) {
      this.handleBinary(event.data);
      return;
    }
    if (typeof event.data !== 'string') return;
    let frame: any;
    try {
      frame = JSON.parse(event.data);
    } catch {
      return;
    }
    if (frame.type === 'ready' && frame.id === 'auth') {
      for (const waiter of this.authWaiters.splice(0)) waiter(true);
      return;
    }
    if (frame.type === 'error' && frame.id === 'auth') {
      for (const waiter of this.authWaiters.splice(0)) waiter(false);
      return;
    }
    const reqId = Number(frame.id);
    if (!Number.isFinite(reqId)) return;
    const pending = this.pending.get(reqId);
    if (!pending) return;
    if (frame.type === 'meta') {
      pending.contentType = frame.payload?.contentType ?? '';
      return;
    }
    if (frame.type === 'error') {
      pending.reject(new Error(frame.payload?.message || 'Media stream error'));
      this.pending.delete(reqId);
      return;
    }
    if (frame.type === 'end') {
      const total = pending.received;
      const bytes = new Uint8Array(total);
      let offset = 0;
      for (const chunk of pending.chunks) {
        bytes.set(chunk, offset);
        offset += chunk.length;
      }
      pending.resolve({ bytes, contentType: pending.contentType });
      this.pending.delete(reqId);
    }
  }

  private handleBinary(buffer: ArrayBuffer): void {
    if (buffer.byteLength < 12) return;
    const view = new DataView(buffer);
    const reqId = view.getUint32(0, false);
    const offset = Number(view.getBigUint64(4, false));
    const chunk = new Uint8Array(buffer, 12);
    const pending = this.pending.get(reqId);
    if (!pending) return;
    if (chunk.length > 0) {
      pending.chunks.push(chunk.slice());
      pending.received += chunk.length;
      pending.onChunk?.(offset, chunk);
      const unacked = pending.received - pending.acked;
      if (unacked >= 256 * 1024 || pending.acked === 0) {
        pending.acked = pending.received;
        this.send({ type: 'ack', payload: { reqId, bytes: unacked } });
      }
    }
  }

  private send(frame: unknown): void {
    if (this.ws && this.ws.readyState === WebSocket.OPEN) {
      this.ws.send(JSON.stringify(frame));
    }
  }

  private failAll(error: Error): void {
    for (const pending of this.pending.values()) pending.reject(error);
    this.pending.clear();
  }

  async open(
    sessionId: string,
    resourceId: string,
    options?: {
      start?: number;
      end?: number;
      onChunk?: (offset: number, chunk: Uint8Array) => void;
    },
  ): Promise<MediaResourceHandle> {
    const ws = await this.connect();
    const reqId = this.seq++;
    let resolveFn!: (value: { bytes: Uint8Array; contentType: string }) => void;
    let rejectFn!: (reason: Error) => void;
    const done = new Promise<{ bytes: Uint8Array; contentType: string }>((resolve, reject) => {
      resolveFn = resolve;
      rejectFn = reject;
    });
    if (!ws) {
      rejectFn(new Error('Media socket unavailable'));
      return { requestId: reqId, cancel: () => {}, done };
    }
    this.pending.set(reqId, {
      reqId,
      chunks: [],
      received: 0,
      contentType: '',
      resolve: resolveFn,
      reject: rejectFn,
      onChunk: options?.onChunk,
      acked: 0,
    });
    this.send({
      type: 'open',
      id: String(reqId),
      payload: {
        reqId,
        sessionId,
        resourceId,
        start: options?.start,
        end: options?.end,
      },
    });
    return {
      requestId: reqId,
      cancel: () => {
        this.send({ type: 'cancel', payload: { reqId } });
        const pending = this.pending.get(reqId);
        if (pending) pending.reject(new Error('Cancelled'));
        this.pending.delete(reqId);
      },
      done,
    };
  }

  close(): void {
    this.closed = true;
    if (this.ws) {
      this.ws.close();
      this.ws = null;
    }
    this.failAll(new Error('Media socket closed'));
  }

  isClosed(): boolean {
    return this.closed;
  }
}

export const mediaWindowBytes = MAX_WINDOW_BYTES;