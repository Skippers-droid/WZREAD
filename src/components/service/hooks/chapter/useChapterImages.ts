import { useState, useEffect, useCallback } from 'react'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import { fetchDownloadedChapters, fetchChapterData, downloadChapter as downloadChapterRemote } from '~/components'
import type { DownloadChapterInput, DownloadChapterResponse } from '~/components'
import { convertFileSrc } from '~/api/invoke-shim'

interface UseChapterImagesProps {
  extensionId: string
  id: string
  chapterNumber: string
  chapterSlug: string
  chapterTitle?: string
  comicTitle: string
  comicId: number
  sourceLink: string
  perPage?: number
  enabled?: boolean
}

export function useChapterData({ 
  extensionId, 
  id, 
  chapterNumber, 
  chapterSlug, 
  chapterTitle,
  comicTitle,
  comicId,
  sourceLink,
  perPage = 50,
  enabled = true
}: UseChapterImagesProps) {
  const [allImages, setAllImages] = useState<string[]>([])
  const [page, setPage] = useState(1)
  const [totalImages, setTotalImages] = useState(0)
  const [hasMore, setHasMore] = useState(true)
  const [mediaType, setMediaType] = useState<'image' | 'video'>('image')
  const [videoSource, setVideoSource] = useState<string | null>(null)
  const [streams, setStreams] = useState<Array<{ url: string; label: string; type: string }>>([])
  const [isDownloaded, setIsDownloaded] = useState(false)
  const [isCached, setIsCached] = useState(false)
  const [cachePath, setCachePath] = useState<string | null>(null)
  const [errorReason, setErrorReason] = useState<string | null>(null)
  const [cloudflareChallengeUrl, setCloudflareChallengeUrl] = useState<string | null>(null)

  const downloadInput: DownloadChapterInput = {
    extension_id: extensionId,
    source_link: sourceLink,
    id: id,
    chapter_number: parseInt(chapterNumber),
    chapter_slug: chapterSlug,
    chapter_title: chapterTitle,
    comic_title: comicTitle,
    comic_id: comicId,
    per_page: perPage,
  }

  const { data: downloadedData } = useQuery({
    queryKey: ['downloadedChapters', comicTitle],
    queryFn: () => fetchDownloadedChapters(comicTitle),
    enabled: enabled && !!comicTitle,
  })

  useEffect(() => {
    const chapters = (downloadedData as any)?.chapters as any[] | undefined
    if (!chapters) return
    const n = parseInt(chapterNumber, 10)
    const slug = String(chapterSlug || '').toLowerCase()
    setIsDownloaded(
      chapters.some((c) => {
        if (c.chapter_number !== null && c.chapter_number !== undefined && c.chapter_number === n) return true
        if (chapterSlug && c.title && c.title.toLowerCase() === slug) return true
        if (chapterTitle && c.title && c.title.toLowerCase() === chapterTitle.toLowerCase()) return true
        if (id && c.title && c.title.toLowerCase() === String(id).toLowerCase()) return true
        if (chapterNumber && c.title && String(c.title).toLowerCase() === String(chapterNumber).toLowerCase()) return true
        return false
      }),
    )
  }, [downloadedData, chapterNumber, chapterSlug, chapterTitle, id])

  const { data, isLoading, error, refetch } = useQuery({
    queryKey: ['chapterData', extensionId, id, chapterNumber, page],
    queryFn: () => fetchChapterData(
      extensionId,
      id,
      chapterSlug,
      page,
    ),
    enabled: enabled && !!extensionId && !!id && !!chapterNumber && !!chapterSlug,
    staleTime: 5 * 60 * 1000,
  })

  const [appliedDataKey, setAppliedDataKey] = useState('')
  const dataKey = `${extensionId}|${id}|${chapterNumber}|${chapterSlug}|${page}`

  const isLocalLibrary = extensionId === 'local-library' || id.startsWith('lib://')
  const toMediaUrl = (value: string | null | undefined): string | null => {
    if (!value) return null
    if (!isLocalLibrary) return value
    if (/^(https?:|data:|blob:|asset:|theme:)/i.test(value)) return value
    return convertFileSrc(value)
  }

  if (data && dataKey !== appliedDataKey) {
    setAppliedDataKey(dataKey)
    const result = data as any
    if (!result.success) {
      setErrorReason(
        result.message || result.error || 'The extension returned no chapter data. It may be inactive, or the chapter may not exist on the source.',
      )
      if (result.error_type === 'cloudflare' && result.challenge_url) {
        setCloudflareChallengeUrl(result.challenge_url)
      } else {
        setCloudflareChallengeUrl(null)
      }
    } else {
      setErrorReason(null)
      setIsCached(result.cached || false)
      setMediaType(result.media_type || 'image')
      setCachePath(toMediaUrl(result.path) || null)

      if (result.media_type === 'video') {
        const streamList: Array<{ url: string; label: string; type: string }> = Array.isArray(result.streams) ? result.streams : []
        setStreams(streamList.map((stream) => ({ ...stream, url: toMediaUrl(stream.url) || stream.url })))
        setVideoSource(
          toMediaUrl(result.stream_url) ||
            toMediaUrl(streamList[0]?.url) ||
            toMediaUrl(result.path) ||
            toMediaUrl(Array.isArray(result.images) ? result.images[0] : null),
        )
        if (result.images && Array.isArray(result.images) && result.images.length > 0) {
          setAllImages((result.images as string[]).map(toMediaUrl).filter(Boolean) as string[])
          setTotalImages(result.total || result.images.length)
          setHasMore(result.has_more || false)
        } else {
          setAllImages([])
          setTotalImages(0)
          setHasMore(false)
        }
      } else {
        if (result.images && Array.isArray(result.images) && result.images.length > 0) {
          const converted = (result.images as string[]).map(toMediaUrl).filter(Boolean) as string[]
          if (page === 1) {
            setAllImages(converted)
          } else {
            setAllImages(prev => [...prev, ...converted])
          }
          setTotalImages(result.total || result.images.length)
          setHasMore(result.has_more || false)
        } else if (result.cached) {
          setAllImages([])
          setTotalImages(0)
          setHasMore(false)
        }
      }
    }
  }

  const queryClient = useQueryClient()

  const downloadChapter = useCallback(async (): Promise<DownloadChapterResponse> => {
    const result = await downloadChapterRemote(downloadInput)
    void queryClient.invalidateQueries({ queryKey: ['downloadedChapters'] })
    return result
  }, [downloadInput, queryClient])

  useEffect(() => {
    setPage(1)
  }, [extensionId, id, chapterNumber, chapterSlug])

  const loadMoreImages = useCallback(() => {
    if (!hasMore || isLoading) return
    const nextPage = page + 1
    setPage(nextPage)
  }, [hasMore, isLoading, page])

  return {
    images: allImages,
    totalImages,
    hasMore,
    mediaType,
    videoSource,
    streams,
    setVideoSource,
    isLoading,
    isLoadingMore: false,
    error: error as Error | null,
    loadMoreImages,
    refetch,
    isDownloaded,
    downloadChapter,
    isCached,
    cachePath,
    errorReason,
    cloudflareChallengeUrl,
  }
}