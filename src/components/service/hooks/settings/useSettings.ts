import { useQuery } from '@tanstack/react-query';
import { invokeEvent, invokeEventBatch } from '../events/useAppEvents';
import type { SectionSettingsResponse, UserSettings } from '~/components/types/api';

export function fetchSettings(): Promise<UserSettings> {
  return invokeEvent<UserSettings>('get_settings', { section: 'all' });
}

export function fetchAllSettings(): Promise<UserSettings> {
  return fetchSettings();
}

export function invalidateAllSettingsCache(): void {}

export function useAllSettings() {
  return useQuery({
    queryKey: ['allSettings'],
    queryFn: () => fetchAllSettings(),
    staleTime: 5 * 60 * 1000,
  });
}

export function fetchSettingsSection(section: string): Promise<SectionSettingsResponse> {
  return invokeEvent<SectionSettingsResponse>('get_settings', { section });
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
  return invokeEvent<any>('get_setting', { key });
}

export function fetchSettingsBatch(keys: string[]): Promise<any[]> {
  return invokeEventBatch<any[]>(
    keys.map((key) => ({ operation: 'get_setting', payload: { key } }))
  );
}

export function setSetting(key: string, value: any): Promise<void> {
  return invokeEvent<void>('set_setting', { key, value }).then(() => invalidateAllSettingsCache());
}
