import { getStoredAccount } from './account';

export function isTauriRuntime(): boolean {
  return typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
}

export function isAndroidPlatform(): boolean {
  return (
    isTauriRuntime() &&
    typeof navigator !== 'undefined' &&
    /android/i.test(navigator.userAgent)
  );
}

export function rawTauriInvoke<T = any>(command: string, args?: any): Promise<T> {
  const internals = (window as any).__TAURI_INTERNALS__;
  if (!internals?.invoke) {
    return Promise.reject(new Error('Tauri IPC unavailable'));
  }
  return internals.invoke(command, args) as Promise<T>;
}

const DEVICE_TOKEN_KEY = 'wzreadDeviceToken';

export function getDeviceToken(): string | null {
  try {
    const token = localStorage.getItem(DEVICE_TOKEN_KEY);
    return token && token.trim() ? token : null;
  } catch {
    return null;
  }
}

export function setDeviceToken(token: string): void {
  try {
    localStorage.setItem(DEVICE_TOKEN_KEY, token);
  } catch {
    // ignore storage failures
  }
  try {
    document.cookie = `wzread_token=${encodeURIComponent(token)}; Path=/; SameSite=Strict`;
  } catch {
    // ignore cookie failures
  }
}

export function clearDeviceToken(): void {
  try {
    localStorage.removeItem(DEVICE_TOKEN_KEY);
  } catch {
    // ignore
  }
  try {
    document.cookie = 'wzread_token=; Path=/; Max-Age=0; SameSite=Strict';
  } catch {
    // ignore
  }
}

export interface PairResult {
  ok: boolean;
  token?: string;
  device_id?: number;
  error?: string;
}

export async function pairDevice(code: string, deviceName: string): Promise<PairResult> {
  try {
    const response = await fetch('/api/pair', {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify({ code: code.trim(), device_name: deviceName || 'Device' }),
    });
    const data = await response.json().catch(() => ({}));
    if (!response.ok) {
      return { ok: false, error: data?.error || 'Pairing failed' };
    }
    if (data?.token) {
      setDeviceToken(data.token);
      return { ok: true, token: data.token, device_id: data.device_id };
    }
    return { ok: false, error: 'Pairing returned no token' };
  } catch (err) {
    return { ok: false, error: (err as Error)?.message || 'Pairing request failed' };
  }
}

export function mediaUrl(src?: string | null): string {
  if (!src) return '';
  if (/^(https?:|data:|blob:)/i.test(src) || src.startsWith('theme:')) return src;
  const token = getDeviceToken();
  const session = getStoredAccount()?.session ?? null;
  const query = `path=${encodeURIComponent(src)}${token ? `&token=${encodeURIComponent(token)}` : ''}${session ? `&session=${encodeURIComponent(session)}` : ''}`;
  return `/api/media?${query}`;
}

export function isBrowserRuntime(): boolean {
  return !isTauriRuntime();
}

export interface ApiEndpoint {
  base: string;
  token: string | null;
}

let apiEndpointPromise: Promise<ApiEndpoint> | null = null;

function wsUrlToHttpBase(url: string): string {
  const httpUrl = url.replace(/^ws:/i, 'http:').replace(/^wss:/i, 'https:');
  const match = httpUrl.match(/^https?:\/\/[^/]+/i);
  return match ? match[0] : httpUrl.replace(/\/+$/, '');
}

async function resolveApiEndpoint(): Promise<ApiEndpoint> {
  if (!isTauriRuntime()) {
    return { base: window.location.origin, token: getDeviceToken() };
  }
  if (!apiEndpointPromise) {
    apiEndpointPromise = rawTauriInvoke<{ url: string; token: string } | null>('server_info')
      .then((info) => {
        if (info?.url) {
          return { base: wsUrlToHttpBase(info.url), token: info.token ?? null };
        }
        apiEndpointPromise = null;
        return { base: '', token: null };
      })
      .catch(() => {
        apiEndpointPromise = null;
        return { base: '', token: null };
      });
  }
  return apiEndpointPromise;
}

export async function apiFetch(
  path: string,
  init: RequestInit = {},
  options?: { session?: string },
): Promise<Response> {
  const endpoint = await resolveApiEndpoint();
  const headers = new Headers(init.headers ?? {});
  if (endpoint.token && !headers.has('x-wzread-token')) {
    headers.set('x-wzread-token', endpoint.token);
  }
  const session = options?.session ?? getStoredAccount()?.session ?? null;
  if (session && !headers.has('x-wzread-session')) {
    headers.set('x-wzread-session', session);
  }
  const url = endpoint.base ? `${endpoint.base.replace(/\/+$/, '')}${path}` : path;
  return fetch(url, { ...init, headers });
}