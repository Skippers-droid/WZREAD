import { fetchSettings } from '../settings/useSettings';
import { invokeEvent } from '../events/useAppEvents';
import type { Tag } from '~/components/types/api';

export function fetchTags(): Promise<Tag[]> {
  return fetchSettings().then((settings) => (settings as any)?.tags ?? []);
}

export function saveTag(data: {
  id?: number;
  name: string;
  color?: string;
  sort_order?: number;
}): Promise<Tag> {
  return invokeEvent<Tag>('save_tag', { input: data });
}

export function deleteTag(tag_id: number): Promise<void> {
  return invokeEvent<void>('delete_tag', { input: { tag_id } });
}

export function reorderTags(data: { tag_ids: number[] }): Promise<void> {
  return invokeEvent<void>('reorder_tags', { input: data });
}
