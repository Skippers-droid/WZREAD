import { socket } from './socket';
import { isTauriRuntime, rawTauriInvoke } from './runtime';
import { getStoredAccount } from './account';

function isTransportMiss(err: unknown): boolean {
  const message = err instanceof Error ? err.message : String(err);
  return (
    message.includes('not available over the web socket') ||
    message.includes('WebSocket unavailable') ||
    message.includes('WebSocket request timed out') ||
    message.includes('WebSocket closed') ||
    message.includes('WebSocket connection failed')
  );
}

export async function invoke<T = any>(command: string, args?: Record<string, any>): Promise<T> {
  const payload = args ?? {};
  const session = getStoredAccount()?.session;
  const withSession = (value: Record<string, any>) =>
    session && !value.session ? { ...value, session } : value;

  if (command === 'events') {
    try {
      const result = await socket.request<T>('events', payload, 120000);
      return (result ?? null) as T;
    } catch (err) {
      if (isTauriRuntime() && isTransportMiss(err)) {
        return rawTauriInvoke<T>('events', withSession(payload));
      }
      throw err;
    }
  }

  try {
    const result = await socket.request<T>('invoke', { command, args: payload }, 120000);
    return (result ?? null) as T;
  } catch (err) {
    if (isTauriRuntime() && isTransportMiss(err)) {
      return rawTauriInvoke<T>(command, withSession(payload));
    }
    throw err;
  }
}

export class Channel<T = unknown> {
  id: number;
  onmessage: (message: T) => void = () => {};

  constructor() {
    this.id = Math.floor(Math.random() * 1_000_000_000);
  }

  toJSON(): string {
    return `__CHANNEL__:${this.id}`;
  }
}

export class Resource {
  rid: number;

  constructor(rid: number) {
    this.rid = rid;
  }

  async close(): Promise<void> {
    if (isTauriRuntime()) {
      await rawTauriInvoke('plugin:resources|close', { rid: this.rid });
    }
  }
}

export function convertFileSrc(filePath: string): string {
  if (!isTauriRuntime()) {
    const token = typeof localStorage !== 'undefined' ? localStorage.getItem('wzreadDeviceToken') : null;
    const session = getStoredAccount()?.session;
    const query = `path=${encodeURIComponent(filePath)}${token ? `&token=${encodeURIComponent(token)}` : ''}${session ? `&session=${encodeURIComponent(session)}` : ''}`;
    return `/api/media?${query}`;
  }
  const internals = (window as any).__TAURI_INTERNALS__;
  if (internals?.convertFileSrc) {
    return internals.convertFileSrc(filePath);
  }
  return filePath;
}