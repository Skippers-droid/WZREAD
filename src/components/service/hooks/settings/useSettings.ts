import { useQuery } from '@tanstack/react-query';
import { invokeEvent } from '../events/useAppEvents';
import { socket } from '~/api/socket';
import type { SectionSettingsResponse, UserSettings } from '~/components/types/api';

async function wsRequest<T>(type: string, payload: any): Promise<T | null> {
  try {
    return await socket.request<T>(type, payload);
  } catch {
    return null;
  }
}

export function fetchSettings(): Promise<UserSettings> {
  return wsRequest<any>('settings.get', { section: 'all' }).then((result) =>
    result
      ? (result as UserSettings)
      : invokeEvent<UserSettings>('get_settings', { section: 'all' }),
  );
}

let inflightAllSettings: Promise<UserSettings> | null = null;

export function fetchAllSettings(): Promise<UserSettings> {
  if (!inflightAllSettings) {
    inflightAllSettings = fetchSettings()
      .finally(() => {
        inflightAllSettings = null;
      });
  }
  return inflightAllSettings;
}

// React Query owns the settings cache. Keep this function for callers that
// invalidate settings after a mutation without maintaining a second cache.
export function invalidateAllSettingsCache(): void {}

export function useAllSettings() {
  return useQuery({
    queryKey: ['allSettings'],
    queryFn: () => fetchAllSettings(),
    staleTime: 5 * 60 * 1000,
  });
}

export function fetchSettingsSection(section: string): Promise<SectionSettingsResponse> {
  return wsRequest<SectionSettingsResponse>('settings.get', { section }).then((result) =>
    result
      ? result
      : invokeEvent<SectionSettingsResponse>('get_settings', { section }),
  );
}

export function saveSettings(settings: UserSettings): Promise<void> {
  return invokeEvent<void>('save_settings', { settings }).then(() => invalidateAllSettingsCache());
}

export function fetchUserAgent(): Promise<string> {
  return invokeEvent<string>('get_user_agent', null);
}

export function saveUserAgent(user_agent: string): Promise<void> {
  return invokeEvent<void>('save_user_agent', { user_agent }).then(() => invalidateAllSettingsCache());
}

export function fetchSetting(key: string): Promise<any> {
  return wsRequest<any>('settings.get', { key }).then((result) =>
    result !== null && result !== undefined
      ? result
      : invokeEvent<any>('get_setting', { key }),
  );
}

export function fetchSettingsBatch(keys: string[]): Promise<any[]> {
  return Promise.all(keys.map((key) => fetchSetting(key)));
}

export function setSetting(key: string, value: any): Promise<void> {
  return wsRequest<any>('settings.set', { key, value })
    .then((result) =>
      result?.success
        ? undefined
        : invokeEvent<void>('set_setting', { key, value }),
    )
    .then(() => invalidateAllSettingsCache());
}
