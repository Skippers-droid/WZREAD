import { useState, useCallback, useEffect, useMemo, useRef } from 'react'
import { useNavigate } from 'react-router-dom'
import {
  Dialog,
  DialogTitle,
  DialogContent,
  TextField,
  Button,
  CircularProgress,
  Paper,
  Typography,
  Divider,
  Card,
  CardContent,
  CardMedia,
  CardActionArea,
  InputAdornment,
  IconButton,
  Box,
  Chip,
  ToggleButton,
  ToggleButtonGroup,
  useTheme,
} from '@mui/material'
import SearchIcon from '@mui/icons-material/Search'
import CloseIcon from '@mui/icons-material/Close'
import FilterListIcon from '@mui/icons-material/FilterList'
import AllInclusiveIcon from '@mui/icons-material/AllInclusive'
import HistoryIcon from '@mui/icons-material/History'
import { invoke } from '@tauri-apps/api/core'
import { onExtensionSearchProgress, startExtensionSearch, fetchSourceExtensions } from '~/components'

interface SearchModalProps {
  open: boolean
  onClose: () => void
  initialQuery?: string
  initialKind?: ExtensionKind
}

type FilterType = 'all' | 'name'
type ExtensionKind = 'comic' | 'novel' | 'anime'

interface SearchResult {
  data: any[]
  success: boolean
  total?: number
  name?: string
  error?: string
  duration_ms?: number
  extensionId?: string
}

export function SearchModal({ open, onClose, initialQuery, initialKind }: SearchModalProps) {
  const theme = useTheme()
  const navigate = useNavigate()
  const [query, setQuery] = useState('')
  const [isLoading, setIsLoading] = useState(false)
  const [results, setResults] = useState<Record<string, SearchResult>>({})
  const [mbResults, setMbResults] = useState<any[]>([])
  const [mbLoading, setMbLoading] = useState(false)
  const [mbError, setMbError] = useState<string | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [hasSearched, setHasSearched] = useState(false)
  const [filterType, setFilterType] = useState<FilterType>('all')
  const [kindFilter, setKindFilter] = useState<ExtensionKind>('comic')
  const [extensionKinds, setExtensionKinds] = useState<Map<string, ExtensionKind> | null>(null)
  const activeUnlistenRef = useRef<(() => void) | null>(null)
  const activeSearchIdRef = useRef<string | null>(null)
  const [searchHistory, setSearchHistory] = useState<string[]>(() => {
    try {
      const saved = localStorage.getItem('searchHistory')
      return saved ? JSON.parse(saved) : []
    } catch {
      return []
    }
  })

  const runExtensionSearch = useCallback(async (searchText: string, searchKind: ExtensionKind) => {
    activeUnlistenRef.current?.()
    activeUnlistenRef.current = null
    activeSearchIdRef.current = null

    setIsLoading(true)
    setError(null)
    setResults({})

    try {
      const unlisten = await onExtensionSearchProgress((progress) => {
        if (activeSearchIdRef.current && progress.search_id !== activeSearchIdRef.current) return
        if (extensionKinds && extensionKinds.get(String(progress.extension_id).toLowerCase()) !== searchKind) return
        let data = Array.isArray(progress.data) ? progress.data : []
        if (filterType === 'name') {
          const searchLower = searchText.toLowerCase()
          data = data.filter((item: any) => (item.title || '').toLowerCase().includes(searchLower))
        }
        setResults(prev => ({
          ...prev,
          [progress.extension_id]: {
            success: progress.success,
            data,
            total: progress.total ?? data.length,
            error: progress.error ?? undefined,
            duration_ms: progress.duration_ms,
            extensionId: progress.extension_id,
            name: progress.extension_id,
          },
        }))
      }, (doneId) => {
        if (activeSearchIdRef.current && doneId !== activeSearchIdRef.current) return
        setIsLoading(false)
        activeUnlistenRef.current?.()
        activeUnlistenRef.current = null
        activeSearchIdRef.current = null
      })
      activeUnlistenRef.current = unlisten
      activeSearchIdRef.current = await startExtensionSearch('all', 'search', searchText, undefined, searchKind)
    } catch (err) {
      setError((err as Error).message || String(err))
      setIsLoading(false)
    }
  }, [filterType, extensionKinds])

  const handleSearch = useCallback(async (kindOverride?: ExtensionKind, queryOverride?: string) => {
    const searchText = (queryOverride ?? query).trim()
    if (!searchText) return
    const searchKind = kindOverride ?? kindFilter

    setHasSearched(true)
    const newHistory = [searchText, ...searchHistory.filter(h => h !== searchText)].slice(0, 10)
    setSearchHistory(newHistory)
    localStorage.setItem('searchHistory', JSON.stringify(newHistory))

    setMbResults([])
    setMbError(null)
    setMbLoading(true)

    void runExtensionSearch(searchText, searchKind)

    try {
      const response = await invoke<any>('mangabaka_search', {
        query: searchText,
        kind: searchKind,
        limit: 20,
      })
      const items = Array.isArray(response?.items) ? response.items : []
      setMbResults(items)
    } catch (err) {
      setMbError((err as Error).message || String(err))
    } finally {
      setMbLoading(false)
    }
  }, [query, kindFilter, searchHistory, runExtensionSearch])

  const handleKeyPress = useCallback((e: React.KeyboardEvent) => {
    if (e.key === 'Enter') {
      handleSearch()
    }
  }, [handleSearch])

  useEffect(() => {
    return () => {
      activeUnlistenRef.current?.()
      activeUnlistenRef.current = null
      activeSearchIdRef.current = null
    }
  }, [])

  const handleClose = useCallback(() => {
    activeUnlistenRef.current?.()
    activeUnlistenRef.current = null
    activeSearchIdRef.current = null
    setQuery('')
    setResults({})
    setMbResults([])
    setMbLoading(false)
    setMbError(null)
    setIsLoading(false)
    setError(null)
    setHasSearched(false)
    setFilterType('all')
    setKindFilter('comic')
    onClose()
  }, [onClose])

  const handleCardClick = useCallback((extensionId: string, item: any) => {
    if (extensionId === 'mangabaka') {
      const title = String(item.title || '').trim()
      if (title) {
        setQuery(title)
        void runExtensionSearch(title, kindFilter)
      }
      return
    }
    const identifier = item.slug || item.id
    if (identifier) {
      navigate(`/details/${encodeURIComponent(extensionId)}/${encodeURIComponent(identifier)}`)
      handleClose()
    }
  }, [navigate, handleClose, runExtensionSearch, kindFilter])

  const handleHistoryClick = useCallback((historyQuery: string) => {
    setQuery(historyQuery)
    setTimeout(() => handleSearch(), 100)
  }, [handleSearch])

  const handleClearHistory = useCallback(() => {
    setSearchHistory([])
    localStorage.removeItem('searchHistory')
  }, [])

  const getResultsCount = useCallback(() => {
    let count = mbResults.length
    for (const [_, result] of Object.entries(results)) {
      if (result.success && Array.isArray(result.data)) {
        count += result.data.length
      }
    }
    return count
  }, [results, mbResults])

  const resultItems = useMemo(() => {
    const entries = Object.entries(results)
    if (hasSearched && (mbResults.length > 0 || mbError)) {
      const mbResult: SearchResult = {
        success: !mbError,
        data: mbResults,
        total: mbResults.length,
        error: mbError ?? undefined,
        extensionId: 'mangabaka',
        name: 'MangaBaka',
      }
      return [['MangaBaka', mbResult] as [string, SearchResult], ...entries]
    }
    return entries
  }, [results, mbResults, mbError, hasSearched])

  const showNoResults = hasSearched && !isLoading && !mbLoading && Object.keys(results).length === 0 && mbResults.length === 0 && !mbError && query && !error

  const handleFilterChange = useCallback((_event: React.MouseEvent<HTMLElement>, newFilter: FilterType | null) => {
    if (newFilter !== null) {
      setFilterType(newFilter)
    }
  }, [])

  useEffect(() => {
    if (!open) return
    let cancelled = false
    fetchSourceExtensions()
      .then((res: any) => {
        if (cancelled) return
        const exts = Array.isArray(res?.extensions) ? res.extensions : []
        const kinds = new Map<string, ExtensionKind>()
        for (const e of exts) {
          const k = String((e as any).kind || 'comic').toLowerCase()
          kinds.set(String(e.id).toLowerCase(), (k === 'novel' || k === 'anime' ? k : 'comic') as ExtensionKind)
        }
        setExtensionKinds(kinds)
      })
      .catch(() => {})
    return () => { cancelled = true }
  }, [open])

  const seedKeyRef = useRef('')
  useEffect(() => {
    if (!open) {
      seedKeyRef.current = ''
      return
    }
    const seedQuery = (initialQuery ?? '').trim()
    if (!seedQuery) return
    const seedKind = (initialKind ?? 'comic') as ExtensionKind
    const key = `${seedKind}:${seedQuery}`
    if (seedKeyRef.current === key) return
    seedKeyRef.current = key
    setQuery(seedQuery)
    setKindFilter(seedKind)
    setResults({})
    setHasSearched(false)
    const timer = window.setTimeout(() => {
      void handleSearch(seedKind, seedQuery)
    }, 50)
    return () => window.clearTimeout(timer)
  }, [open, initialQuery, initialKind, handleSearch])

  const handleKindChange = useCallback((_event: React.MouseEvent<HTMLElement>, next: string | null) => {
    if (next === null) return
    const nextKind = next as ExtensionKind
    setKindFilter(nextKind)
    if (hasSearched && query.trim()) {
      void handleSearch(nextKind)
    }
  }, [hasSearched, query, handleSearch])

  return (
    <Dialog
      open={open}
      onClose={handleClose}
      maxWidth="lg"
      fullWidth
      PaperProps={{
        sx: { 
          height: '90vh', 
          maxHeight: '90vh', 
          bgcolor: theme.palette.background.paper,
        },
      }}
    >
      <DialogTitle sx={{ p: 2 }}>
        <Box sx={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between' }}>
          <Box sx={{ display: 'flex', alignItems: 'center', gap: 2 }}>
            <SearchIcon sx={{ color: theme.palette.text.primary }} />
            <Typography variant="h6" sx={{ color: theme.palette.text.primary }}>
              Search
            </Typography>
            {isLoading && (
              <Chip
                label="Searching..."
                size="small"
                sx={{
                  bgcolor: `${theme.palette.primary.main}33`,
                  color: theme.palette.primary.main,
                  fontSize: '0.7rem',
                }}
              />
            )}
          </Box>
          <IconButton onClick={handleClose} size="small" sx={{ color: theme.palette.text.secondary }}>
            <CloseIcon />
          </IconButton>
        </Box>
      </DialogTitle>
      <DialogContent dividers sx={{ p: 2, overflow: 'auto' }}>
        <Box sx={{ mb: 2 }}>
          <Box sx={{ display: 'flex', gap: 1, flexWrap: 'wrap' }}>
            <TextField
              fullWidth
              variant="outlined"
              placeholder="Search for books, authors, or topics..."
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              onKeyPress={handleKeyPress}
              size="small"
              autoFocus
              sx={{
                flex: 1,
                minWidth: 200,
                '& .MuiOutlinedInput-root': {
                  color: theme.palette.text.primary,
                  '& fieldset': { borderColor: theme.palette.divider },
                  '&:hover fieldset': { borderColor: theme.palette.text.secondary },
                  '&.Mui-focused fieldset': { borderColor: theme.palette.primary.main },
                },
                '& .MuiInputLabel-root': { color: theme.palette.text.secondary },
              }}
              InputProps={{
                startAdornment: (
                  <InputAdornment position="start">
                    <SearchIcon sx={{ color: theme.palette.text.secondary }} />
                  </InputAdornment>
                ),
              }}
            />
            <Button
              variant="contained"
              onClick={() => void handleSearch()}
              disabled={!query.trim() || isLoading}
            >
              {isLoading ? <CircularProgress size={24} sx={{ color: 'white' }} /> : 'Search'}
            </Button>
          </Box>
          
          <Box sx={{ mt: 2, display: 'flex', alignItems: 'center', gap: 2, flexWrap: 'wrap' }}>
            <Box sx={{ display: 'flex', alignItems: 'center', gap: 1 }}>
              <FilterListIcon sx={{ color: theme.palette.text.secondary, fontSize: '0.9rem' }} />
              <Typography variant="caption" sx={{ color: theme.palette.text.secondary }}>
                Filter:
              </Typography>
            </Box>
            <ToggleButtonGroup
              value={filterType}
              exclusive
              onChange={handleFilterChange}
              size="small"
              aria-label="search filter"
              sx={{
                '& .MuiToggleButton-root': {
                  color: theme.palette.text.secondary,
                  bgcolor: 'transparent',
                  border: 'none',
                  textTransform: 'none',
                  fontSize: '0.75rem',
                  px: 1.5,
                  py: 0.5,
                  '&:hover': {
                    bgcolor: 'transparent',
                  },
                  '&.Mui-selected': {
                    color: theme.palette.text.primary,
                    bgcolor: 'transparent',
                    border: 'none',
                  },
                },
              }}
            >
              <ToggleButton value="all" aria-label="all results">
                <AllInclusiveIcon sx={{ mr: 0.5, fontSize: '0.9rem' }} />
                All
              </ToggleButton>
              <ToggleButton value="name" aria-label="search by name only">
                <SearchIcon sx={{ mr: 0.5, fontSize: '0.9rem' }} />
                By Name
              </ToggleButton>
            </ToggleButtonGroup>
            <ToggleButtonGroup
              value={kindFilter}
              exclusive
              onChange={handleKindChange}
              size="small"
              aria-label="catalogue type"
              sx={{
                '& .MuiToggleButton-root': {
                  color: theme.palette.text.secondary,
                  bgcolor: 'transparent',
                  border: 'none',
                  textTransform: 'none',
                  fontSize: '0.75rem',
                  px: 1.5,
                  py: 0.5,
                  '&:hover': {
                    bgcolor: 'transparent',
                  },
                  '&.Mui-selected': {
                    color: theme.palette.text.primary,
                    bgcolor: 'transparent',
                    border: 'none',
                  },
                },
              }}
            >
              <ToggleButton value="comic" aria-label="comic">
                Comic
              </ToggleButton>
              <ToggleButton value="novel" aria-label="novel">
                Novel
              </ToggleButton>
              <ToggleButton value="anime" aria-label="anime">
                Anime
              </ToggleButton>
            </ToggleButtonGroup>
            {filterType === 'name' && hasSearched && (
              <Chip
                label="Filtering by name only"
                size="small"
                sx={{
                  bgcolor: `${theme.palette.primary.main}33`,
                  color: theme.palette.primary.main,
                  fontSize: '0.6rem',
                  height: 20,
                }}
              />
            )}
          </Box>
        </Box>

        {error && (
          <Paper
            elevation={0}
            sx={{
              p: 2,
              bgcolor: `${theme.palette.error.main}0a`,
              mb: 2,
              borderRadius: 1,
            }}
          >
            <Typography color="error" variant="body2">
              Error: {error}
            </Typography>
          </Paper>
        )}

        {!hasSearched && !isLoading && !query && !error && searchHistory.length > 0 && (
          <Box sx={{ mb: 2 }}>
            <Box sx={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', mb: 1 }}>
              <Typography variant="subtitle2" sx={{ color: theme.palette.text.secondary, display: 'flex', alignItems: 'center', gap: 0.5 }}>
                <HistoryIcon sx={{ fontSize: '1rem' }} />
                Recent Searches
              </Typography>
              <Button size="small" onClick={handleClearHistory} sx={{ color: theme.palette.text.disabled, fontSize: '0.7rem' }}>
                Clear
              </Button>
            </Box>
            <Box sx={{ display: 'flex', flexWrap: 'wrap', gap: 1 }}>
              {searchHistory.map((item, index) => (
                <Chip
                  key={index}
                  label={item}
                  onClick={() => handleHistoryClick(item)}
                  sx={{
                    color: theme.palette.text.primary,
                    bgcolor: theme.palette.action.hover,
                    '&:hover': {
                      bgcolor: theme.palette.action.selected,
                    },
                  }}
                  size="small"
                />
              ))}
            </Box>
          </Box>
        )}

        {!hasSearched && !isLoading && !query && !error && searchHistory.length === 0 && (
          <Box sx={{ display: 'flex', justifyContent: 'center', alignItems: 'center', height: 200 }}>
            <Typography variant="body1" sx={{ color: theme.palette.text.secondary }}>
              Enter a search term to begin
            </Typography>
          </Box>
        )}

        {resultItems.length > 0 && (
          <Box sx={{ height: 'calc(100% - 140px)', overflow: 'hidden' }}>
            <Box sx={{ mb: 1 }}>
              <Typography variant="subtitle2" gutterBottom sx={{ color: theme.palette.text.primary }}>
                Results for "{query}"
                {kindFilter !== 'comic' && (
                  <Chip
                    label={kindFilter.charAt(0).toUpperCase() + kindFilter.slice(1)}
                    size="small"
                    sx={{
                      ml: 1,
                      bgcolor: `${theme.palette.secondary.main}33`,
                      color: theme.palette.secondary.main,
                      fontSize: '0.6rem',
                      height: 18,
                    }}
                  />
                )}
                {filterType === 'name' && (
                  <Chip
                    label="Filtered by name"
                    size="small"
                    sx={{
                      ml: 1,
                      bgcolor: `${theme.palette.primary.main}33`,
                      color: theme.palette.primary.main,
                      fontSize: '0.6rem',
                      height: 18,
                    }}
                  />
                )}
              </Typography>
              <Typography variant="caption" sx={{ color: theme.palette.text.secondary }}>
                Found {getResultsCount()} result(s)
              </Typography>
              <Divider sx={{ my: 1, borderColor: theme.palette.divider }} />
            </Box>

            <Box
              sx={{
                height: 'calc(100% - 50px)',
                overflowY: 'auto',
                overflowX: 'hidden',
                pr: 0.5,
              }}
            >
              {resultItems.map(([extensionName, result]: [string, SearchResult]) => {
                const extensionId = result.extensionId || extensionName
                const hasError = !result.success
                
                return (
                  <Box key={extensionName} sx={{ mb: 2 }}>
                    <Box sx={{ display: 'flex', alignItems: 'center', gap: 1, mb: 0.5 }}>
                      <Typography variant="caption" fontWeight="bold" sx={{ color: theme.palette.text.primary }}>
                        {result.name || extensionName}
                      </Typography>
                      {hasError && (
                        <Chip
                          label="Error"
                          size="small"
                          sx={{
                            bgcolor: `${theme.palette.error.main}33`,
                            color: theme.palette.error.main,
                            fontSize: '0.6rem',
                            height: 18,
                          }}
                        />
                      )}
                    </Box>

                    {result.success ? (
                      <>
                        {Array.isArray(result.data) && result.data.length > 0 ? (
                          <Box sx={{ display: 'flex', gap: 1.5, overflowX: 'auto', pb: 1 }}>
                            {result.data.map((item: any, index: number) => (
                              <Card
                                key={index}
                                sx={{
                                  minWidth: 130,
                                  maxWidth: 130,
                                  flexShrink: 0,
                                  cursor: 'pointer',
                                  bgcolor: theme.palette.background.paper,
                                  '&:hover': {
                                    transform: 'scale(1.03)',
                                    transition: 'transform 0.15s ease',
                                    boxShadow: 4,
                                  },
                                }}
                                onClick={() => handleCardClick(extensionId, item)}
                              >
                                <CardActionArea>
                                  {item.cover ? (
                                    <CardMedia
                                      component="img"
                                      height="180"
                                      image={item.cover}
                                      referrerPolicy="no-referrer"
                                      alt={item.title || 'Untitled'}
                                      sx={{ objectFit: 'cover' }}
                                      loading="lazy"
                                    />
                                  ) : (
                                    <Box
                                      sx={{
                                        height: 180,
                                        display: 'flex',
                                        alignItems: 'center',
                                        justifyContent: 'center',
                                        bgcolor: theme.palette.action.hover,
                                      }}
                                    >
                                      <Typography variant="caption" color={theme.palette.text.disabled}>
                                        No Cover
                                      </Typography>
                                    </Box>
                                  )}
                                  <CardContent sx={{ p: 1 }}>
                                    <Typography variant="caption" noWrap fontWeight="medium" display="block" sx={{ color: theme.palette.text.primary }}>
                                      {item.title || 'Untitled'}
                                    </Typography>
                                    {item.author && (
                                      <Typography variant="caption" noWrap display="block" sx={{ color: theme.palette.text.secondary }}>
                                        {item.author}
                                      </Typography>
                                    )}
                                  </CardContent>
                                </CardActionArea>
                              </Card>
                            ))}
                          </Box>
                        ) : (
                          <Typography variant="body2" sx={{ color: theme.palette.text.secondary, py: 1 }}>
                            No results found
                          </Typography>
                        )}
                      </>
                    ) : (
                      <Typography variant="caption" color="error">
                        Error: {result.error || 'Unknown error'}
                      </Typography>
                    )}
                    <Divider sx={{ mt: 1.5, borderColor: theme.palette.divider }} />
                  </Box>
                )
              })}
            </Box>
          </Box>
        )}

        {showNoResults && (
          <Box sx={{ display: 'flex', justifyContent: 'center', alignItems: 'center', height: 200 }}>
            <Typography variant="body1" sx={{ color: theme.palette.text.secondary }}>
              No results found for "{query}"
            </Typography>
          </Box>
        )}
      </DialogContent>
    </Dialog>
  )
}