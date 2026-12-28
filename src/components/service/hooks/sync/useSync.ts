import { invoke } from '@tauri-apps/api/core';
import { socket } from '~/api/socket';

export interface SyncStatus {
  device_id: string;
  device_name: string;
  is_host: boolean;
  host_port: number | null;
  connected_peers: number;
  last_sync: string | null;
}

export async function fetchSyncStatus(): Promise<SyncStatus> {
  const result = await socket.request<SyncStatus>('sync.status').catch(() => null);
  return result ?? (await invoke<SyncStatus>('sync_status'));
}

export async function startSyncHost(port?: number): Promise<{ port: number; device_id: string }> {
  return await invoke('sync_start_host', { port });
}

export async function stopSyncHost(): Promise<void> {
  await invoke('sync_stop_host');
}

export async function discoverSyncPeers(timeoutSecs?: number): Promise<{ services: Array<{ host: string; port: number }> }> {
  return await invoke('sync_discover', { timeout_secs: timeoutSecs });
}

export interface SyncPairResult {
  success: boolean;
  session_id: number;
  device_id: string;
  pairing_code?: string;
}

export async function pairSyncDevice(peerAddress: string, code?: string): Promise<SyncPairResult> {
  return await invoke<SyncPairResult>('sync_pair', { peer_address: peerAddress, code });
}

export interface SyncPreviewResult {
  success: boolean;
  change_count: number;
  deletion_count: number;
  encrypted_preview: string;
}

export async function previewSyncChanges(sessionId: number): Promise<SyncPreviewResult> {
  return await invoke<SyncPreviewResult>('sync_preview', { session_id: sessionId });
}

export interface SyncApplyResult {
  success: boolean;
  applied: number;
  skipped: number;
}

export async function applySyncChanges(sessionId: number, encryptedPreview: string): Promise<SyncApplyResult> {
  return await invoke<SyncApplyResult>('sync_apply', {
    session_id: sessionId,
    encrypted_preview: encryptedPreview,
  });
}

export async function closeSyncSession(sessionId: number): Promise<void> {
  await invoke('sync_close_session', { session_id: sessionId });
}
