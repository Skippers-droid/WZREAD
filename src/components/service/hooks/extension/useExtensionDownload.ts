import { useState, useCallback, useEffect, useRef } from 'react'
import { downloadExtension as requestExtensionDownload } from '~/components'

export interface DownloadState {
  isDownloading: boolean
  status: string
  message: string
  error: string | null
  warning: string | null
  completed: boolean
  workerId: string | null
}

export function useExtensionDownload() {
  const [state, setState] = useState<DownloadState>({
    isDownloading: false,
    status: 'idle',
    message: '',
    error: null,
    warning: null,
    completed: false,
    workerId: null,
  })

  const pollingRef = useRef<number | null>(null)
  const isPollingRef = useRef(false)

  const stopPolling = useCallback(() => {
    if (pollingRef.current !== null) {
      window.clearInterval(pollingRef.current)
      pollingRef.current = null
    }
    isPollingRef.current = false
  }, [])

  useEffect(() => {
    return () => {
      stopPolling()
    }
  }, [stopPolling])

  const downloadExtension = useCallback(async (extensionId: string, sourceId?: string | number, sourceName?: string) => {
    try {
      setState((prev) => ({
        ...prev,
        error: null,
        warning: null,
        completed: false,
        status: 'starting',
        message: 'Starting download...',
        isDownloading: true,
        workerId: null,
      }))

      const result = await requestExtensionDownload(extensionId, sourceId, sourceName)

      if (!result || !result.success) {
        setState((prev) => ({
          ...prev,
          error: result?.message || 'Failed to download extension',
          isDownloading: false,
          status: 'failed',
          message: result?.message || 'Failed to download extension',
        }))
        stopPolling()
        return result
      }

      // The backend now awaits the download completion before returning,
      // so the result is already the final state.
      setState((prev) => ({
        ...prev,
        status: 'completed',
        message: 'Download completed',
        completed: true,
        isDownloading: false,
        error: null,
        warning: null,
        workerId: result.worker_id || null,
      }))

      return result
    } catch (err) {
      console.error('Download error:', err)
      const errorMessage = (err as Error).message || 'Failed to download extension'
      setState((prev) => ({
        ...prev,
        error: errorMessage,
        isDownloading: false,
        status: 'failed',
        message: errorMessage,
      }))
      stopPolling()
      return { success: false, message: errorMessage }
    }
  }, [stopPolling])

  const reset = useCallback(() => {
    stopPolling()
    setState({
      isDownloading: false,
      status: 'idle',
      message: '',
      error: null,
      warning: null,
      completed: false,
      workerId: null,
    })
  }, [stopPolling])

  return {
    downloadExtension,
    isDownloading: state.isDownloading,
    status: state.status,
    message: state.message,
    error: state.error,
    warning: state.warning,
    completed: state.completed,
    workerId: state.workerId,
    reset,
    state,
  }
}
