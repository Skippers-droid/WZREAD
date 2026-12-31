import { useState, useRef, useCallback, useEffect } from 'react'
import { useQuery, useMutation, useQueryClient } from '@tanstack/react-query'
import { fetchChapterBundle, postReadingHistory } from '~/components'

interface UseReadingProgressProps {
  comicId: number
  chapterNumber: string
  extensionId: string
  id: string
  title?: string
  cover?: string
}

export function useReadingProgress({ comicId, chapterNumber, extensionId, id, title, cover }: UseReadingProgressProps) {
  const queryClient = useQueryClient()
  const [currentPage, setCurrentPage] = useState(() => {
    const storageKey = `reading_${extensionId}_${id}_chapter_${chapterNumber}`
    try {
      const data = localStorage.getItem(storageKey)
      if (data) {
        const parsed = JSON.parse(data)
        if (parsed.page !== undefined && parsed.page > 0) {
          return parsed.page
        }
      }
    } catch (error) {
      console.error('Failed to load initial page from localStorage:', error)
    }
    return 0
  })
  const [currentOffset, setCurrentOffset] = useState(() => {
    const storageKey = `reading_${extensionId}_${id}_chapter_${chapterNumber}`
    try {
      const data = localStorage.getItem(storageKey)
      if (data) {
        const parsed = JSON.parse(data)
        if (parsed.offset !== undefined) {
          return parsed.offset
        }
      }
    } catch (error) {
      console.error('Failed to load initial offset from localStorage:', error)
    }
    return 0
  })
  const [isLoading, setIsLoading] = useState(true)
  const saveTimeoutRef = useRef<number | null>(null)
  const lastSavedPageRef = useRef<number>(currentPage)
  const lastSavedOffsetRef = useRef<number>(currentOffset)
  const [isInitialized, setIsInitialized] = useState(false)
  const lastPageUpdateRef = useRef<number>(currentPage)
  const lastOffsetUpdateRef = useRef<number>(currentOffset)
  const pageStartedAtRef = useRef<number>(Date.now())
  const accumulatedSecondsRef = useRef<number>(0)

  const storageKey = `reading_${extensionId}_${id}_chapter_${chapterNumber}`

  useEffect(() => {
    const savedData = (() => {
      try {
        const data = localStorage.getItem(storageKey)
        if (data) {
          const parsed = JSON.parse(data)
          return parsed
        }
      } catch (error) {
        console.error('Failed to load data from localStorage on reset:', error)
      }
      return null
    })()

    if (savedData) {
      const page = savedData.page !== undefined && savedData.page > 0 ? savedData.page : 0
      const offset = savedData.offset !== undefined ? savedData.offset : 0
      setCurrentPage(page)
      setCurrentOffset(offset)
      lastSavedPageRef.current = page
      lastSavedOffsetRef.current = offset
      lastPageUpdateRef.current = page
      lastOffsetUpdateRef.current = offset
    } else {
      setCurrentPage(0)
      setCurrentOffset(0)
      lastSavedPageRef.current = 0
      lastSavedOffsetRef.current = 0
      lastPageUpdateRef.current = 0
      lastOffsetUpdateRef.current = 0
    }
    pageStartedAtRef.current = Date.now()
    accumulatedSecondsRef.current = 0
    setIsInitialized(true)
    setIsLoading(false)
  }, [storageKey])

  const loadPosition = useCallback((): { page: number; offset: number } | null => {
    try {
      const data = localStorage.getItem(storageKey)
      if (data) {
        const parsed = JSON.parse(data)
        return { page: parsed.page || 0, offset: parsed.offset || 0 }
      }
    } catch (error) {
      console.error('Failed to load position from localStorage:', error)
    }
    return null
  }, [storageKey])

  const savePosition = useCallback((page: number, offset: number) => {
    try {
      const position = { page, offset, ts: Date.now() }
      localStorage.setItem(storageKey, JSON.stringify(position))
      lastSavedPageRef.current = page
      lastSavedOffsetRef.current = offset
    } catch (error) {
      console.error('Failed to save position to localStorage:', error)
    }
  }, [storageKey])

  const { data: chapterBundle, refetch: refetchHistory } = useQuery({
    queryKey: ['chapterBundle', extensionId, id],
    queryFn: () => extensionId && id ? fetchChapterBundle(extensionId, id) : Promise.resolve(null),
    enabled: !!extensionId && !!id,
    staleTime: 5 * 60 * 1000,
  })

  const comicData = chapterBundle?.comic ?? null
  const readingHistory = chapterBundle?.history ?? null

  const effectiveComicId = comicData?.id || comicId || 0
  // Explicit cover prop wins, then the library comic's cover. When both
  // are absent (extension novel not in library) undefined is sent and
  // the backend preserves any cover stored by an earlier save.
  const bundleCover = comicData?.cover || undefined
  const effectiveCover = cover || bundleCover

  const saveHistoryMutation = useMutation({
    mutationFn: (data: {
      extension_id: string
      id: string
      chapter_number: number
      chapter_slug: string
      title?: string
      page_number: number
      cover?: string
      read_duration_seconds?: number
    }) => {
      return postReadingHistory(data)
    },
    onSuccess: () => {
      queryClient.invalidateQueries({ queryKey: ['history', effectiveComicId] })
      refetchHistory()
    },
    onError: (error) => {
      console.error('Failed to save history:', error)
    }
  })

  const getSavedPosition = useCallback((): { page: number; offset: number } => {
    const savedPosition = loadPosition()
    if (savedPosition) {
      return savedPosition
    }

    if (readingHistory?.last_read && readingHistory.last_read.page_number > 0) {
      const page = readingHistory.last_read.page_number
      if (page > 0) {
        const position = { page: page - 1, offset: 0 }
        savePosition(position.page, position.offset)
        return position
      }
    }

    return { page: 0, offset: 0 }
  }, [loadPosition, readingHistory, savePosition])

  useEffect(() => {
    if (isInitialized) {
      const savedPosition = getSavedPosition()
      if (savedPosition.page !== currentPage || savedPosition.offset !== currentOffset) {
        setCurrentPage(savedPosition.page)
        setCurrentOffset(savedPosition.offset)
        lastSavedPageRef.current = savedPosition.page
        lastSavedOffsetRef.current = savedPosition.offset
        lastPageUpdateRef.current = savedPosition.page
        lastOffsetUpdateRef.current = savedPosition.offset
      }
    }
  }, [isInitialized, getSavedPosition, currentPage, currentOffset])

  const updateCurrentPage = useCallback((page: number, offset: number = 0) => {
    if (lastPageUpdateRef.current === page && Math.abs(lastOffsetUpdateRef.current - offset) < 10) {
      return
    }
    
    const now = Date.now()
    if (pageStartedAtRef.current > 0) {
      accumulatedSecondsRef.current += Math.max(0, (now - pageStartedAtRef.current) / 1000)
    }
    pageStartedAtRef.current = now

    lastPageUpdateRef.current = page
    lastOffsetUpdateRef.current = offset
    setCurrentPage(page)
    setCurrentOffset(offset)
    
    if (saveTimeoutRef.current) {
      clearTimeout(saveTimeoutRef.current)
    }

    savePosition(page, offset)

    if (effectiveComicId > 0) {
      saveTimeoutRef.current = window.setTimeout(() => {
        if (effectiveComicId && chapterNumber) {
          const readDuration = Math.round(accumulatedSecondsRef.current)
          accumulatedSecondsRef.current = 0
          const pageNumber = page + 1
          const chapterNum = parseInt(chapterNumber)
          const chapterSlug = `${chapterNumber}`
          const chapterTitle = title || `Chapter ${chapterNumber}`
          
          saveHistoryMutation.mutate({
            extension_id: extensionId,
            id: id,
            chapter_number: chapterNum,
            chapter_slug: chapterSlug,
            title: chapterTitle,
            page_number: pageNumber,
            cover: effectiveCover,
            read_duration_seconds: readDuration > 0 ? readDuration : undefined,
          })
        }
      }, 300)
    }
  }, [savePosition, effectiveComicId, chapterNumber, title, saveHistoryMutation, effectiveCover])

  useEffect(() => {
    return () => {
      if (saveTimeoutRef.current) {
        clearTimeout(saveTimeoutRef.current)
      }
    }
  }, [])

  return {
    currentPage,
    currentOffset,
    comicId: effectiveComicId,
    comicData,
    updateCurrentPage,
    isLoading,
    isInitialized,
    refetchHistory,
  }
}