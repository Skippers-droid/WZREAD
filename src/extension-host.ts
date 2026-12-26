import { listen, emit } from '@tauri-apps/api/event';
import { invoke } from '@tauri-apps/api/core';

interface ExtensionRequest {
  id: string;
  extension_id: string;
  script: string;
  method: string;
  params: any[];
}

interface WorkerEntry {
  worker: Worker;
  script: string;
}

class ExtensionHost {
  private workers = new Map<string, WorkerEntry>();
  private unlisten: (() => void) | null = null;
  private initializing = false;

  async initialize(): Promise<void> {
    if (this.unlisten || this.initializing) {
      return;
    }
    this.initializing = true;
    try {
      this.unlisten = await listen<ExtensionRequest>('extension:request', (event) => {
        void this.handleRequest(event.payload);
      });
      console.log('[ExtensionHost] Initialized');
    } catch (err) {
      console.error('[ExtensionHost] Failed to initialize:', err);
    } finally {
      this.initializing = false;
    }
  }

  shutdown(): void {
    if (this.unlisten) {
      this.unlisten();
      this.unlisten = null;
    }
    for (const [, entry] of this.workers) {
      entry.worker.terminate();
    }
    this.workers.clear();
  }

  private getWorker(extensionId: string, script: string): Worker {
    const existing = this.workers.get(extensionId);
    if (existing && existing.script === script) {
      return existing.worker;
    }
    if (existing) {
      existing.worker.terminate();
    }
    const worker = new Worker(new URL('./extension-worker.ts', import.meta.url), {
      type: 'module',
    });
    worker.onmessage = (event) => {
      void this.handleWorkerMessage(worker, event.data);
    };
    worker.onerror = (event) => {
      console.error(`[ExtensionHost] Worker error for ${extensionId}:`, event.message);
    };
    this.workers.set(extensionId, { worker, script });
    return worker;
  }

  private async handleRequest(request: ExtensionRequest): Promise<void> {
    try {
      const worker = this.getWorker(request.extension_id, request.script);
      worker.postMessage({
        id: request.id,
        extension_id: request.extension_id,
        script: request.script,
        method: request.method,
        params: request.params,
      });
    } catch (err: any) {
      await emit('extension:response', {
        id: request.id,
        error: err?.message || String(err),
      });
    }
  }

  private async handleWorkerMessage(worker: Worker, data: any): Promise<void> {
    if (!data) return;

    if (data.type === 'fetch-request') {
      await this.handleFetch(worker, data);
      return;
    }

    if (data.type === 'fetch-abort' || data.type === 'fetch-response') {
      return;
    }

    if (!data.id) return;

    if (data.error !== undefined) {
      await emit('extension:response', { id: data.id, error: String(data.error) });
      return;
    }

    await emit('extension:response', { id: data.id, result: data.result ?? null });
  }

  private async handleFetch(
    worker: Worker,
    data: { id: string; extension_id: string; url: string; opts?: any },
  ): Promise<void> {
    try {
      const result = await invoke<any>('extension_fetch', {
        id: data.id,
        extensionId: data.extension_id,
        url: data.url,
        opts: data.opts ?? null,
      });
      worker.postMessage({
        type: 'fetch-response',
        id: data.id,
        status: result?.status,
        statusText: result?.statusText,
        headers: result?.headers,
        body: result?.body,
        url: result?.url,
      });
    } catch (err: any) {
      const message =
        typeof err === 'string'
          ? err
          : err?.error_data?.message || err?.message || JSON.stringify(err);
      worker.postMessage({ type: 'fetch-response', id: data.id, error: message });
    }
  }
}

let instance: ExtensionHost | null = null;

export function getExtensionHost(): ExtensionHost {
  if (!instance) {
    instance = new ExtensionHost();
  }
  return instance;
}

export function initializeExtensionHost(): Promise<void> {
  return getExtensionHost().initialize();
}

export function shutdownExtensionHost(): void {
  if (instance) {
    instance.shutdown();
    instance = null;
  }
}
