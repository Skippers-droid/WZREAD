import { getDeviceToken, isTauriRuntime, pairDevice, rawTauriInvoke } from './runtime';
import { getStoredAccount } from './account';

export interface ServerFrame {
  id?: string | null;
  type: string;
  payload?: any;
}

export type PushHandler = (frame: ServerFrame) => void;

interface PendingRequest {
  resolve: (value: any) => void;
  reject: (error: Error) => void;
  timer: ReturnType<typeof setTimeout>;
}

const RECONNECT_DELAY = 3000;

class WsClient {
  private ws: WebSocket | null = null;
  private connecting: Promise<WebSocket | null> | null = null;
  private pending = new Map<string, PendingRequest>();
  private pushHandlers = new Set<PushHandler>();
  private authWaiters: Array<(ok: boolean) => void> = [];
  private seq = 0;
  private retryTimer: ReturnType<typeof setTimeout> | null = null;
  private serverInfo: { url: string; token: string } | null = null;
    private nextAttemptAt = 0;
    private authBlocked = false;

    private scheduleReconnect(): void {
      if (this.retryTimer || this.ws || this.connecting || this.authBlocked) return;
      this.retryTimer = setTimeout(() => {
        this.retryTimer = null;
        void this.connect();
      }, RECONNECT_DELAY);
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
    this.nextAttemptAt = Date.now() + RECONNECT_DELAY;
    this.connecting = (async () => {
      try {
        const info = await this.fetchServerInfo();
        if (!info) {
          this.scheduleReconnect();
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
          if (this.ws === ws) {
            this.ws = null;
          }
          this.failAll(new Error('WebSocket closed'));
          this.scheduleReconnect();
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
                const ok = await authed;
                if (!ok) {
                                  ws.close();
                                  this.scheduleReconnect();
                                  return null;
                                }
        this.ws = ws;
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
                return ws;
      } catch {
        this.scheduleReconnect();
        return null;
      } finally {
        this.connecting = null;
      }
    })();
    return this.connecting;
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

  private async tauriFallback(type: string, payload: any): Promise<any | undefined> {
      if (!isTauriRuntime()) return undefined;
      try {
        const session = getStoredAccount()?.session;
        const withSession = (args: any) => (session && !args?.session ? { ...args, session } : args);
        if (type === 'events') return await rawTauriInvoke('events', withSession(payload ?? {}));
        if (type === 'settings.get') return await rawTauriInvoke('get_setting', withSession(payload ?? {}));
        if (type === 'settings.set') return await rawTauriInvoke('set_setting', withSession(payload ?? {}));
        if (
          type === 'chapter.download' ||
          type === 'chapter.downloads' ||
          type === 'updates.latest' ||
          type === 'reading_history' ||
          type === 'tracked.comics'
        ) {
          return await rawTauriInvoke('events', withSession({ operation: type, payload: payload ?? {} }));
        }
      } catch {}
      return undefined;
    }

  async request<T = any>(
    type: string,
    payload: any = {},
    timeoutMs = 30000,
  ): Promise<T | null> {
    const ws = await this.connect();
    if (!ws) {
      const fallback = await this.tauriFallback(type, payload);
      if (fallback !== undefined) return fallback as T | null;
      throw new Error('WebSocket unavailable');
    }
    const id = `ws-${Date.now()}-${this.seq++}`;
    return new Promise<T | null>((resolve, reject) => {
      const timer = setTimeout(() => {
        this.pending.delete(id);
        reject(new Error(`WebSocket request timed out: ${type}`));
      }, timeoutMs);
      this.pending.set(id, {
        resolve: (value) => resolve(value as T | null),
        reject,
        timer,
      });
      ws.send(JSON.stringify({ id, type, payload }));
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