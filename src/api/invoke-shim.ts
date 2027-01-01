import { isSocketTransportError, socket } from './socket';
import { isAndroidPlatform, isTauriRuntime, rawTauriInvoke } from './runtime';
import { getStoredAccount } from './account';

const NATIVE_COMMANDS = new Set([
  'pick_storage_folder',
  'pick_theme_folder',
  'read_text_file',
  'read_file_base64',
  'save_text_to_downloads',
  'export_logs_to_downloads',
  'speech',
  'server_info',
  'extension_fetch',
  'accounts_set_avatar',
  'cloudflare_open_challenge',
  'cloudflare_close_challenge',
]);

export async function invoke<T = any>(command: string, args?: Record<string, any>): Promise<T> {
  const payload = args ?? {};
  const session = getStoredAccount()?.session;
  const withSession = (value: Record<string, any>) =>
    session && !value.session ? { ...value, session } : value;

  if (NATIVE_COMMANDS.has(command)) {
    if (!isTauriRuntime()) {
      throw new Error(`Command '${command}' requires the native Tauri runtime`);
    }
    return rawTauriInvoke<T>(command, withSession(payload));
  }

  if (command === 'events') {
    if (isAndroidPlatform()) {
      return rawTauriInvoke<T>('events', withSession(payload));
    }
    try {
      const result = await socket.request<T>('events', payload, 120000);
      return (result ?? null) as T;
    } catch (error) {
      if (isTauriRuntime() && isSocketTransportError(error)) {
        return rawTauriInvoke<T>('events', withSession(payload));
      }
      throw error;
    }
  }

  if (isAndroidPlatform()) {
    return rawTauriInvoke<T>('events', {
      operation: command,
      payload: withSession(payload),
      session: session ?? null,
    });
  }

  const result = await socket.request<T>('invoke', { command, args: payload }, 120000);
  return (result ?? null) as T;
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
