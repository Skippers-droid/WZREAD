import { useQuery } from '@tanstack/react-query'
import { fetchEpisodeStreams } from '../extension/useExtension'
import type { EpisodeStreamsResult } from '../extension/useExtension'

interface UseEpisodeStreamsProps {
  extensionId: string
  id: string
  chapterSlug: string
  enabled?: boolean
}

export function useEpisodeStreams({
  extensionId,
  id,
  chapterSlug,
  enabled = true,
}: UseEpisodeStreamsProps) {
  const { data, isLoading, error, refetch } = useQuery({
    queryKey: ['episodeStreams', extensionId, id, chapterSlug],
    queryFn: () => fetchEpisodeStreams(extensionId, id, chapterSlug),
    enabled: enabled && !!extensionId && !!id && !!chapterSlug,
    staleTime: 5 * 60 * 1000,
  })

  const streams = (data as EpisodeStreamsResult | undefined)?.streams ?? []

  return {
    streams,
    total: streams.length,
    isLoading,
    error: error as Error | null,
    refetch,
  }
}
