import { invokeEvent } from '../events/useAppEvents';
import { socketRequest } from '~/api/socket';
import { fetchAllSettings } from '../settings/useSettings';
import { useQuery } from '@tanstack/react-query';
import type { TrackerConfig, TrackerStatus } from '~/components/types/api';

export async function fetchTrackerStatus(): Promise<TrackerStatus> {
  const settings = await fetchAllSettings();
  const raw: any = (settings as any)?.trackers;
  const list = Array.isArray(raw)
    ? raw
    : Array.isArray(raw?.trackers)
      ? raw.trackers
      : [];
  return { trackers: list };
}

export function anyTrackerConfigured(
  status: TrackerStatus | null | undefined,
): boolean {
  return status?.trackers?.some((t) => t.configured) === true;
}

export function saveTracker(tracker: TrackerConfig): Promise<TrackerStatus> {
  return invokeEvent<TrackerStatus>('set_tracker', { tracker });
}

export function verifyTracker(): Promise<any> {
  return invokeEvent('verify_tracker', null);
}

export interface SyncTrackedComicInput {
  extension_id: string;
  id: string;
  title: string;
  progress_chapter?: number | null;
}

export interface SyncedTrackedComic {
  extension_id: string;
  id: string;
  title: string;
  mangabaka_series_id?: number | null;
  latest_chapter?: number | null;
  total_chapters?: number | null;
  status?: string | null;
  year?: string | null;
  last_updated_at?: string | null;
  days_since_update?: number | null;
  last_synced_at?: string;
  [key: string]: any;
}

export function syncTrackedComic(input: SyncTrackedComicInput): Promise<SyncedTrackedComic> {
  return invokeEvent<SyncedTrackedComic>('sync_tracked_comic', input);
}

export function mangaUpdatesSearch(query: string): Promise<any> {
  return invokeEvent<any>('mangaupdates_search', { query });
}

export function mangaUpdatesLogin(username: string, password: string): Promise<any> {
  return invokeEvent<any>('mangaupdates_login', { username, password });
}

export function fetchTrackedComics(): Promise<any[]> {
  return socketRequest<any[]>('tracked.comics').then((result) => result ?? []);
}

export function useTrackerStatus() {
  return useQuery({
    queryKey: ['tracker'],
    queryFn: fetchTrackerStatus,
    staleTime: 60 * 1000,
  });
}
