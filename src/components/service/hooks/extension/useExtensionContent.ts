import { useState, useEffect, useCallback, useMemo, useRef } from 'react'
import { useQuery } from '@tanstack/react-query'
import { fetchExtensionById, fetchExtensionPagination, browseExtensions } from '~/components'

interface FilterParams {
  status: string
  type: string
  order: string
  search: string
}

interface UseExtensionContentProps {
  extensionId: string | undefined
}

function decodeHtmlEntities(text: string): string {
  if (!text) return text
  
  const entities: { [key: string]: string } = {
    '&quot;': '"',
    '&#34;': '"',
    '&#39;': "'",
    '&apos;': "'",
    '&amp;': '&',
    '&#38;': '&',
    '&lt;': '<',
    '&#60;': '<',
    '&gt;': '>',
    '&#62;': '>',
    '&nbsp;': ' ',
    '&#160;': ' ',
    '&#8220;': '"',
    '&#8221;': '"',
    '&#8216;': "'",
    '&#8217;': "'",
    '&#8230;': '...',
  }
  
  let decoded = text
  for (const [entity, char] of Object.entries(entities)) {
    decoded = decoded.replace(new RegExp(entity, 'g'), char)
  }
  
  return decoded
}

function sanitizeText(text: string): string {
  if (!text) return text
  return decodeHtmlEntities(text)
}

function sanitizeItem(item: any): any {
  if (!item) return item
  
  const sanitized = { ...item }
  
  const stringFields = ['title', 'author', 'description', 'status', 'type', 'altTitle', 'name']
  for (const field of stringFields) {
    if (sanitized[field] && typeof sanitized[field] === 'string') {
      sanitized[field] = sanitizeText(sanitized[field])
    }
  }
  
  if (sanitized.chapters && Array.isArray(sanitized.chapters)) {
    sanitized.chapters = sanitized.chapters.map((chapter: any) => {
      const sanitizedChapter = { ...chapter }
      if (sanitizedChapter.title) {
        sanitizedChapter.title = sanitizeText(sanitizedChapter.title)
      }
      return sanitizedChapter
    })
  }
  
  return sanitized
}

export function useExtensionContent({ extensionId }: UseExtensionContentProps) {
  const [viewMode, setViewMode] = useState<'popular' | 'latest' | 'filtered' | 'pagination'>('popular')
  const [items, setItems] = useState<any[]>([])
  const [filterDialogOpen, setFilterDialogOpen] = useState(false)
  const [sourceExtensions, setSourceExtensions] = useState<any>(null)
  const [sourceLoading, setSourceLoading] = useState(true)
  const [filterParams, setFilterParams] = useState<FilterParams>({
    status: '',
    type: '',
    order: '',
    search: '',
  })
  const [appliedFilters, setAppliedFilters] = useState<FilterParams>({
    status: '',
    type: '',
    order: '',
    search: '',
  })
  const [isApplying, setIsApplying] = useState(false)
  const [page, setPage] = useState(1)
  const [totalItems, setTotalItems] = useState(0)
  // Signature of the last searchData result already applied to `items`;
  // prevents placeholderData/previous-result duplication on re-renders.
  const lastAppliedRef = useRef<string>('')

  useEffect(() => {
    const loadExtension = async () => {
      if (!extensionId) {
        setSourceLoading(false)
        return
      }
      try {
        const result = await fetchExtensionById(extensionId)
        setSourceExtensions(result)
      } catch (error) {
        console.error('Failed to load extension:', error)
      } finally {
        setSourceLoading(false)
      }
    }
    loadExtension()
  }, [extensionId])

  const extensionInfo = useMemo(() => sourceExtensions ?? null, [sourceExtensions])

  const buildFilterQuery = (params: FilterParams): string => {
    const parts: string[] = []
    if (params.search) parts.push(`search=${encodeURIComponent(params.search)}`)
    if (params.status) parts.push(`status=${encodeURIComponent(params.status)}`)
    if (params.type) parts.push(`type=${encodeURIComponent(params.type)}`)
    if (params.order) parts.push(`order=${encodeURIComponent(params.order)}`)
    return parts.join('&')
  }

  const fetchExtensionData = useCallback(async (mode: string, filters: FilterParams, pageNum?: number) => {
    if (!extensionId) return null

    let queryType = 'search'
    let queryParam = ''
    const currentPage = pageNum || 1
    
    if (mode === 'popular') {
      queryType = 'popular'
      queryParam = 'day'
    } else if (mode === 'latest') {
      queryType = 'latest'
    } else if (mode === 'pagination') {
      queryType = 'pagination'
    } else {
      queryType = 'filtered'
      queryParam = buildFilterQuery(filters)
    }
    
    let result
    if (queryType === 'pagination') {
      result = await fetchExtensionPagination(extensionId, currentPage)
    } else {
      result = await browseExtensions(extensionId, queryType, queryParam || undefined, currentPage)
    }

    if (result && result.data && Array.isArray(result.data)) {
      const sanitizedData = result.data.map(sanitizeItem)
      const total = result.total || sanitizedData.length
      const perPage = result.per_page || sanitizedData.length
      // hasMore fallback: only when the extension omits has_more (null/undefined).
      // An explicit has_more:false is respected (some lib defaults hardcode it,
      // which extension-side code must fix), so pagination stops there.
      let hasMore: boolean
      if (result.has_more !== undefined && result.has_more !== null) {
        hasMore = result.has_more
      } else if (total > 0 && perPage > 0) {
        hasMore = currentPage * perPage < total
      } else {
        hasMore = perPage > 0 && sanitizedData.length >= perPage
      }
      return {
        data: sanitizedData,
        total,
        page: result.page || currentPage,
        per_page: perPage,
        has_more: hasMore,
        error: result.error || null,
        success: result.success ?? true,
      }
    }

    return { data: [], total: 0, page: currentPage, per_page: 0, has_more: false }
  }, [extensionId])

  const { data: searchData, isLoading, isFetching, isPlaceholderData } = useQuery({
    queryKey: ['extensionSearch', extensionId, viewMode, appliedFilters, page],
    queryFn: async () => {
      return fetchExtensionData(viewMode, appliedFilters, page)
    },
    enabled: !!extensionInfo && !!extensionId,
    staleTime: 30 * 1000,
    placeholderData: (prev) => prev,
  })

  // Pagination accumulation: page 1 replaces the list, later pages append
  // (deduped by id/slug/title). The signature ref guards against applying the
  // same result twice (placeholderData keeps the previous page's data visible
  // under a new key while fetching; isPlaceholderData skips those stale hits).
  useEffect(() => {
    if (!searchData || isPlaceholderData) return
    const appliedPage = searchData.page || page || 1
    const signature = `${extensionId}|${viewMode}|${JSON.stringify(appliedFilters)}|${appliedPage}`
    if (lastAppliedRef.current === signature) return
    lastAppliedRef.current = signature
    const data = searchData.data || []
    if (appliedPage === 1) {
      setItems(data)
    } else {
      setItems(prev => {
        const seen = new Set(prev.map((it: any) => it?.id ?? it?.slug ?? it?.title))
        const fresh = data.filter((it: any) => {
          const key = it?.id ?? it?.slug ?? it?.title
          if (key === undefined || key === null) return true
          if (seen.has(key)) return false
          seen.add(key)
          return true
        })
        return [...prev, ...fresh]
      })
    }
    setTotalItems(searchData.total || 0)
  }, [searchData, isPlaceholderData, extensionId, viewMode, appliedFilters, page])

  const handleViewChange = useCallback((newMode: 'popular' | 'latest' | 'filtered' | 'pagination') => {
    if (newMode === viewMode) return
    setViewMode(newMode)
    setPage(1)
    setItems([])
    lastAppliedRef.current = ''
    if (newMode === 'filtered') {
      setFilterDialogOpen(true)
    } else {
      setAppliedFilters({ status: '', type: '', order: '', search: '' })
      setFilterParams({ status: '', type: '', order: '', search: '' })
    }
  }, [viewMode])

  const handleFilterApply = useCallback(() => {
    setIsApplying(true)
    setAppliedFilters({ ...filterParams })
    setViewMode('filtered')
    setFilterDialogOpen(false)
    setPage(1)
    setItems([])
    lastAppliedRef.current = ''
    setTimeout(() => {
      setIsApplying(false)
    }, 200)
  }, [filterParams])

  const handleFilterReset = useCallback(() => {
    setIsApplying(true)
    const resetParams = {
      status: '',
      type: '',
      order: '',
      search: '',
    }
    setFilterParams(resetParams)
    setAppliedFilters(resetParams)
    setViewMode('popular')
    setFilterDialogOpen(false)
    setPage(1)
    setItems([])
    lastAppliedRef.current = ''
    setTimeout(() => {
      setIsApplying(false)
    }, 200)
  }, [])

  const updateFilterParams = useCallback((key: keyof FilterParams, value: string) => {
    setFilterParams(prev => ({ ...prev, [key]: value }))
  }, [])

  const loadMore = useCallback(async () => {
    if (searchData?.has_more && !isLoading && !isFetching) {
      const nextPage = page + 1
      setPage(nextPage)
    }
  }, [searchData, isLoading, isFetching, page])

  return {
    items,
    isLoading: isLoading || isFetching || isApplying,
    sourceLoading,
    extensionInfo,
    extensionId,
    viewMode,
    filterDialogOpen,
    filterParams,
    handleViewChange,
    handleFilterApply,
    handleFilterReset,
    updateFilterParams,
    setFilterDialogOpen,
    loadMore,
    setPage,
    hasMore: searchData?.has_more || false,
    total: totalItems,
    page,
    error: searchData?.error || null,
    success: searchData?.success ?? true,
  }
}