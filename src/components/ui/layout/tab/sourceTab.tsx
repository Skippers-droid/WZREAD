import { useState, useEffect } from 'react'
import { useNavigate, useLocation } from 'react-router-dom'
import { fetchSourceExtensions, fetchSources } from '~/components'
import {
  Box,
  Paper,
  Typography,
  CircularProgress,
  Alert,
  Card,
  CardActionArea,
  Grid,
  Button,
  useTheme,
} from '@mui/material'
import ExtensionIcon from '@mui/icons-material/Extension'

export function SourcesTab() {
  const theme = useTheme()
  const navigate = useNavigate()
  const location = useLocation()
  const [sources, setSources] = useState<any[]>([])
  const [catalog, setCatalog] = useState<any[]>([])
  const [isLoading, setIsLoading] = useState(true)
  const [catalogLoading, setCatalogLoading] = useState(true)
  const [error, setError] = useState<string | null>(null)

  useEffect(() => {
    let active = true
    const load = async () => {
      try {
        setIsLoading(true)
        const data = await fetchSources()
        if (!active) return
        setSources(data)
        setError(null)
      } catch (err) {
        if (active) setError((err as Error).message)
      } finally {
        if (active) setIsLoading(false)
      }
      try {
        setCatalogLoading(true)
        const external = sources.filter((source: any) => {
          const link = String(source.source_link ?? '')
          return link.startsWith('lnreader:') || link.startsWith('aidoku:')
        })
        const lists = await Promise.all(
          external.map((source: any) =>
            fetchSourceExtensions(1, 500, undefined, undefined, undefined, source.id)
              .then((result: any) => result?.extensions ?? [])
              .catch(() => []),
          ),
        )
        if (!active) return
        setCatalog(lists.flat())
      } catch {
        if (active) setCatalog([])
      } finally {
        if (active) setCatalogLoading(false)
      }
    }
    load()
    return () => {
      active = false
    }
  }, [location.pathname])

  const mergedSources = sources.map((source) => {
    const link = String(source.source_link ?? '')
    if (link.startsWith('lnreader:') || link.startsWith('aidoku:')) {
      const entries = catalog
        .filter((ext: any) => ext.source_id === source.id)
        .map((ext: any) => ({
          id: ext.id,
          name: ext.name,
          kind: ext.kind,
          cover: ext.cover,
          is_active: Boolean(ext.is_loaded || ext.is_active || ext.download_status === 'completed'),
        }))
      return { ...source, extensions: entries }
    }
    return source
  })

  const getActiveExtensions = (source: any) => {
    if (Array.isArray(source.extensions)) {
      return source.extensions
        .filter((e: any) => e.is_active || e.is_loaded || e.download_status === 'completed')
        .map((e: any) => e.id)
    }
    if (!source.loaded_extension_ids || !source.loaded_extensions_active) {
      return []
    }
    const ids = source.loaded_extension_ids.split(',')
    const activeStatus = source.loaded_extensions_active.split(',').map((s: string) => parseInt(s))
    const activeById = new Map<string, boolean>()
    ids.forEach((id: string, index: number) => {
      if (!id) return
      activeById.set(id, (activeById.get(id) ?? false) || activeStatus[index] === 1)
    })
    return [...activeById.entries()].filter(([, isActive]) => isActive).map(([id]) => id)
  }

  const getExtensionName = (source: any, extensionId: string) => {
    if (Array.isArray(source.extensions)) {
      const found = source.extensions.find((e: any) => e.id === extensionId)
      if (found) return found.name
    }
    if (!source.loaded_extensions) return extensionId
    const names = source.loaded_extensions.split(',')
    const ids = source.loaded_extension_ids?.split(',') || []
    const index = ids.indexOf(extensionId)
    return index !== -1 ? names[index] : extensionId
  }

  const getExtensionKind = (source: any, extensionId: string) => {
    if (Array.isArray(source.extensions)) {
      const found = source.extensions.find((e: any) => e.id === extensionId)
      if (found?.kind) return String(found.kind)
    }
    return ''
  }

  const handleExtensionClick = (extensionId: string) => {
    navigate(`/extension/${encodeURIComponent(extensionId)}`)
  }

  if (isLoading) {
    return (
      <Box sx={{ display: 'flex', justifyContent: 'center', alignItems: 'center', height: 400 }}>
        <CircularProgress sx={{ color: theme.palette.primary.main }} />
      </Box>
    )
  }

  if (error) {
    return (
      <Alert severity="error" sx={{ mt: 2, bgcolor: theme.palette.background.paper }}>
        Failed to load sources: {error}
      </Alert>
    )
  }

  if (!mergedSources || mergedSources.length === 0) {
    return (
      <Box sx={{ display: 'flex', flexDirection: 'column', alignItems: 'center', justifyContent: 'center', height: 400 }}>
        <Typography variant="body1" sx={{ color: theme.palette.text.secondary, mb: 1 }}>
          No sources configured
        </Typography>
        <Typography variant="body2" sx={{ color: theme.palette.text.secondary, mb: 2 }}>
          Add a source in Settings to get started
        </Typography>
        <Button
          variant="contained"
          color="primary"
          onClick={() => navigate('/settings')}
          sx={{ textTransform: 'none' }}
        >
          Go to Settings
        </Button>
      </Box>
    )
  }

  const waitingForExternal = mergedSources.some(
    (source: any) =>
      source.is_active &&
      String(source.source_link ?? '').match(/^(lnreader:|aidoku:)/) &&
      catalogLoading,
  )
  if (waitingForExternal) {
    return (
      <Box sx={{ display: 'flex', justifyContent: 'center', alignItems: 'center', height: 400 }}>
        <CircularProgress sx={{ color: theme.palette.primary.main }} />
      </Box>
    )
  }

  const hasAnyActiveExtensions = mergedSources.some(
    (source: any) => source.is_active === true && getActiveExtensions(source).length > 0,
  )
  const hasActiveSource = mergedSources.some((source: any) => source.is_active === true)

  if (!hasAnyActiveExtensions) {
    return (
      <Box sx={{ display: 'flex', flexDirection: 'column', alignItems: 'center', justifyContent: 'center', height: 400 }}>
        <Typography variant="body1" sx={{ color: theme.palette.text.secondary, mb: 1 }}>
          {hasActiveSource ? 'No active extensions found' : 'No active source'}
        </Typography>
        <Typography variant="body2" sx={{ color: theme.palette.text.secondary }}>
          {hasActiveSource ? 'Activate extensions in the Extensions tab' : 'Activate a source in Settings'}
        </Typography>
      </Box>
    )
  }

  return (
    <Box>
      {mergedSources.map((source: any) => {
        const activeExtensionIds = getActiveExtensions(source)
        const isActive = source.is_active === true
        if (!isActive || activeExtensionIds.length === 0) {
          return null
        }
        return (
          <Paper
            key={source.id}
            elevation={0}
            sx={{
              mb: 3,
              borderRadius: 2,
              border: `1px solid ${theme.palette.divider}`,
              overflow: 'hidden',
            }}
          >
            <Box
              sx={{
                p: 2,
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'space-between',
                borderBottom: `1px solid ${theme.palette.divider}`,
              }}
            >
              <Typography variant="h6" sx={{ color: theme.palette.text.primary, fontWeight: 'bold' }}>
                {source.source_name}
              </Typography>
            </Box>
            <Box sx={{ p: 2 }}>
              <Grid container spacing={2}>
                {activeExtensionIds.map((extensionId: string) => {
                  const extensionName = getExtensionName(source, extensionId)
                  const kind = getExtensionKind(source, extensionId)
                  return (
                    <Grid item xs={12} sm={6} md={4} lg={3} key={extensionId}>
                      <Card
                        sx={{
                          borderRadius: 2,
                          border: `1px solid ${theme.palette.divider}`,
                          transition: 'transform 180ms ease, box-shadow 180ms ease',
                          cursor: 'pointer',
                          '&:hover': {
                            transform: 'translateY(-3px)',
                            boxShadow: theme.customShadows?.lg || '0 8px 24px rgba(0,0,0,0.25)',
                          },
                        }}
                        onClick={() => handleExtensionClick(extensionId)}
                      >
                        <CardActionArea sx={{ p: 2 }}>
                          <Box sx={{ display: 'flex', alignItems: 'center', gap: 2, minWidth: 0 }}>
                            <ExtensionIcon sx={{ color: theme.palette.text.secondary, fontSize: 28 }} />
                            <Box sx={{ minWidth: 0 }}>
                              <Box sx={{ display: 'flex', alignItems: 'baseline', gap: 1, minWidth: 0 }}>
                                <Typography
                                  variant="body1"
                                  noWrap
                                  sx={{ color: theme.palette.text.primary, fontWeight: 500 }}
                                >
                                  {extensionName}
                                </Typography>
                                {kind && (
                                  <Typography
                                    variant="caption"
                                    sx={{
                                      color: theme.palette.text.secondary,
                                      textTransform: 'lowercase',
                                      flexShrink: 0,
                                    }}
                                  >
                                    {kind}
                                  </Typography>
                                )}
                              </Box>
                            </Box>
                          </Box>
                        </CardActionArea>
                      </Card>
                    </Grid>
                  )
                })}
              </Grid>
            </Box>
          </Paper>
        )
      })}
    </Box>
  )
}
