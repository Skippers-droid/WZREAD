import { getDeviceToken, isTauriRuntime, pairDevice, rawTauriInvoke } from './runtime';
import { getStoredAccount } from './account';

export interface ServerFrame {
  id?: string | null;
  type: string;
  payload?: any;
}

export type PushHandler = (frame: ServerFrame) => void;

export function isSocketTransportError(error: unknown): boolean {
  const message = error instanceof Error ? error.message : String(error ?? '');
  if (/request (timed out|failed)/i.test(message)) return false;
  return /websocket|web socket|socket .*closed|connection failed|unavailable|Tauri IPC unavailable/i.test(message);
}

interface PendingRequest {
  resolve: (value: any) => void;
  reject: (error: Error) => void;
  timer: ReturnType<typeof setTimeout>;
}

interface QueuedRequest {
  type: string;
  payload: any;
  resolve: (value: any) => void;
  reject: (error: Error) => void;
  deadline: number;
  timer: ReturnType<typeof setTimeout>;
}

const MAX_QUEUE = 64;
const MAX_RECONNECT_DELAY = 15000;

class WsClient {
  private ws: WebSocket | null = null;
  private connecting: Promise<WebSocket | null> | null = null;
  private pending = new Map<string, PendingRequest>();
  private queue: QueuedRequest[] = [];
  private pushHandlers = new Set<PushHandler>();
  private authWaiters: Array<(ok: boolean) => void> = [];
  private seq = 0;
  private retryTimer: ReturnType<typeof setTimeout> | null = null;
  private serverInfo: { url: string; token: string } | null = null;
  private nextAttemptAt = 0;
  private authBlocked = false;
  private reconnectAttempt = 0;
  private hadConnected = false;

  private nextReconnectDelay(): number {
    const delay = Math.min(1000 * 2 ** Math.min(this.reconnectAttempt, 4), MAX_RECONNECT_DELAY);
    this.reconnectAttempt = Math.min(this.reconnectAttempt + 1, 4);
    return delay;
  }

  private scheduleReconnect(): void {
    if (this.retryTimer || this.ws || this.connecting || this.authBlocked) return;
    const delay = this.nextReconnectDelay();
    this.nextAttemptAt = Date.now() + delay;
    this.retryTimer = setTimeout(() => {
      this.retryTimer = null;
      this.nextAttemptAt = 0;
      void this.connect();
    }, delay);
  }

  private async fetchServerInfo(): Promise<{ url: string; token: string } | null> {
    if (this.serverInfo) {
      return this.serverInfo;
    }
    if (isTauriRuntime()) {
      const info = await rawTauriInvoke<{ url: string; token: string } | null>('server_info');
      if (info?.url && info?.token) {
        this.serverInfo = info;
      }
      return this.serverInfo;
    }
    const scheme = window.location.protocol === 'https:' ? 'wss' : 'ws';
    let token = getDeviceToken();
    if (!token) {
      try {
        const params = new URLSearchParams(window.location.search);
        const code = params.get('pair');
        if (code) {
          const paired = await pairDevice(code, 'Browser');
          if (paired.ok && paired.token) {
            token = paired.token;
            params.delete('pair');
            const query = params.toString();
            window.history.replaceState(
              {},
              '',
              `${window.location.pathname}${query ? `?${query}` : ''}${window.location.hash}`,
            );
          }
        }
      } catch {
        token = null;
      }
    }
    this.serverInfo = {
      url: `${scheme}://${window.location.host}/ws`,
      token: token ?? '',
    };
    return this.serverInfo;
  }

  private async openConnection(): Promise<WebSocket | null> {
    try {
      const info = await this.fetchServerInfo();
      if (!info) {
        return null;
      }
      const ws = new WebSocket(info.url);
      const opened = new Promise<void>((resolve, reject) => {
        ws.onopen = () => resolve();
        ws.onerror = () => reject(new Error('WebSocket connection failed'));
      });
      ws.onmessage = (event) => {
        try {
          this.dispatch(JSON.parse(event.data as string));
        } catch {
          return;
        }
      };
      ws.onclose = () => {
        for (const waiter of this.authWaiters.splice(0)) waiter(false);
        if (this.ws === ws) {
          this.ws = null;
          this.failAll(new Error('WebSocket closed'));
          this.scheduleReconnect();
        }
      };
      await opened;
      const authed = new Promise<boolean>((resolve) => {
        this.authWaiters.push(resolve);
      });
      ws.send(
        JSON.stringify({
          id: 'auth',
          type: 'auth',
          payload: {
            token: info.token,
            client: isTauriRuntime() ? 'host' : 'browser',
          },
        }),
      );
      let authTimeout: ReturnType<typeof setTimeout> | undefined;
      const timeout = new Promise<boolean>((resolve) => {
        authTimeout = setTimeout(() => resolve(false), 5000);
      });
      const ok = await Promise.race([authed, timeout]);
      if (authTimeout) clearTimeout(authTimeout);
      if (!ok) {
        ws.close();
        return null;
      }
      this.ws = ws;
      this.reconnectAttempt = 0;
      this.nextAttemptAt = 0;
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
      this.flushQueue();
      if (this.hadConnected) {
        this.dispatch({ id: null, type: 'socket.reconnected', payload: {} });
      }
      this.hadConnected = true;
      return ws;
    } catch {
      for (const waiter of this.authWaiters.splice(0)) waiter(false);
      return null;
    }
  }

  private async connect(): Promise<WebSocket | null> {
    if (this.ws && this.ws.readyState === WebSocket.OPEN) {
      return this.ws;
    }
    if (this.connecting) {
      return this.connecting;
    }
    if (Date.now() < this.nextAttemptAt) {
      this.scheduleReconnect();
      return null;
    }
    const attempt = this.openConnection();
    this.connecting = attempt;
    let ws: WebSocket | null = null;
    try {
      ws = await attempt;
    } finally {
      if (this.connecting === attempt) {
        this.connecting = null;
      }
    }
    if (!ws) {
      this.scheduleReconnect();
    }
    return ws;
  }

  private dispatch(frame: ServerFrame): void {
    if (frame.id === 'auth') {
      const ok = frame.type === 'ready';
      for (const waiter of this.authWaiters.splice(0)) {
        waiter(ok);
      }
      return;
    }
    if (frame.type === 'error' && frame.id && this.pending.has(frame.id)) {
      const pending = this.pending.get(frame.id)!;
      clearTimeout(pending.timer);
      this.pending.delete(frame.id);
      pending.reject(new Error(frame.payload?.message || 'WebSocket request failed'));
      return;
    }
    if (frame.id && this.pending.has(frame.id)) {
      const pending = this.pending.get(frame.id)!;
      clearTimeout(pending.timer);
      this.pending.delete(frame.id);
      pending.resolve(frame.payload ?? null);
      return;
    }
    for (const handler of this.pushHandlers) {
      handler(frame);
    }
  }

  private failAll(error: Error): void {
    for (const [, pending] of this.pending) {
      clearTimeout(pending.timer);
      pending.reject(error);
    }
    this.pending.clear();
  }

  private sendRequest(
    ws: WebSocket,
    type: string,
    payload: any,
    timeoutMs: number,
    resolve: (value: any) => void,
    reject: (error: Error) => void,
  ): void {
    const id = `ws-${Date.now()}-${this.seq++}`;
    const timer = setTimeout(() => {
      if (this.pending.delete(id)) {
        reject(new Error(`WebSocket request timed out: ${type}`));
      }
    }, timeoutMs);
    this.pending.set(id, { resolve, reject, timer });
    try {
      ws.send(JSON.stringify({ id, type, payload }));
    } catch (err) {
      clearTimeout(timer);
      this.pending.delete(id);
      reject(err instanceof Error ? err : new Error('WebSocket send failed'));
    }
  }

  private enqueueRequest<T>(type: string, payload: any, timeoutMs: number): Promise<T | null> {
    if (this.queue.length >= MAX_QUEUE) {
      return Promise.reject(new Error('WebSocket unavailable'));
    }
    return new Promise<T | null>((resolve, reject) => {
      const entry: QueuedRequest = {
        type,
        payload,
        resolve: (value) => resolve(value as T | null),
        reject,
        deadline: Date.now() + timeoutMs,
        timer: setTimeout(() => {
          const index = this.queue.indexOf(entry);
          if (index >= 0) {
            this.queue.splice(index, 1);
          }
          reject(new Error(`WebSocket request timed out: ${type}`));
        }, timeoutMs),
      };
      this.queue.push(entry);
    });
  }

  private flushQueue(): void {
    while (this.queue.length > 0) {
      const ws = this.ws;
      if (!ws || ws.readyState !== WebSocket.OPEN) {
        return;
      }
      const entry = this.queue.shift()!;
      clearTimeout(entry.timer);
      const remaining = entry.deadline - Date.now();
      if (remaining <= 0) {
        entry.reject(new Error(`WebSocket request timed out: ${entry.type}`));
        continue;
      }
      this.sendRequest(ws, entry.type, entry.payload, remaining, entry.resolve, entry.reject);
    }
  }

  async available(): Promise<boolean> {
    const ws = await this.connect();
    return ws !== null;
  }

  async send(frame: ServerFrame): Promise<boolean> {
    const ws = await this.connect();
    if (!ws) {
      return false;
    }
    ws.send(JSON.stringify(frame));
    return true;
  }

  async request<T = any>(
    type: string,
    payload: any = {},
    timeoutMs = 30000,
  ): Promise<T | null> {
    const ws = await this.connect();
    if (!ws || ws.readyState !== WebSocket.OPEN) {
      return this.enqueueRequest<T>(type, payload, timeoutMs);
    }
    return new Promise<T | null>((resolve, reject) => {
      this.sendRequest(
        ws,
        type,
        payload,
        timeoutMs,
        (value) => resolve(value as T | null),
        reject,
      );
    });
  }

  onPush(handler: PushHandler): () => void {
    this.pushHandlers.add(handler);
    return () => {
      this.pushHandlers.delete(handler);
    };
  }
}

const globalScope = globalThis as typeof globalThis & { __wzreadSocket?: WsClient };

function instance(): WsClient {
  if (!globalScope.__wzreadSocket) {
    globalScope.__wzreadSocket = new WsClient();
  }
  return globalScope.__wzreadSocket;
}

export const socket = instance();

export async function socketRequest<T = any>(
  type: string,
  payload: any = null,
  timeoutMs?: number,
): Promise<T | null> {
  try {
    return await instance().request<T>(type, payload ?? {}, timeoutMs);
  } catch {
    return null;
  }
}

export function onSocketPush(handler: PushHandler): () => void {
  return instance().onPush(handler);
}
