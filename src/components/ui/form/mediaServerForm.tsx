import { useCallback, useEffect, useState } from 'react'
import { invoke } from '@tauri-apps/api/core'
import {
  Box,
  Paper,
  Typography,
  List,
  ListItemButton,
  ListItemText,
  TextField,
  Button,
  Snackbar,
  Alert,
  CircularProgress,
  useTheme,
} from '@mui/material'
import TvIcon from '@mui/icons-material/Tv'
import MovieIcon from '@mui/icons-material/Movie'
import BlockIcon from '@mui/icons-material/Block'
import CheckCircleIcon from '@mui/icons-material/CheckCircle'
import RadioButtonUncheckedIcon from '@mui/icons-material/RadioButtonUnchecked'

type MediaProvider = 'none' | 'jellyfin' | 'anikoto' | 'animeheaven' | 'allanime'
type BuiltinExtension = 'anikoto' | 'animeheaven' | 'allanime'

interface MediaServerStatus {
  provider: MediaProvider
  jellyfin_url: string
  has_jellyfin_key: boolean
  builtin_sources: Record<BuiltinExtension, boolean>
}

interface JellyfinTestResult {
  success: boolean
  server_name?: string
  version?: string
  error?: string
}

const PROVIDER_OPTIONS: { id: MediaProvider; label: string; description: string }[] = [
  { id: 'none', label: 'None', description: 'Disable media server integration' },
  { id: 'jellyfin', label: 'Jellyfin', description: 'Stream from your own Jellyfin server' },
  { id: 'anikoto', label: 'Anikoto', description: 'Built-in anime source extension' },
  { id: 'animeheaven', label: 'AnimeHeaven', description: 'Built-in anime source extension' },
  { id: 'allanime', label: 'AllAnime', description: 'Built-in anime source extension' },
]

const BUILTIN_DESCRIPTIONS: Record<BuiltinExtension, string> = {
  anikoto: 'Anikoto provides anime search and streaming through the built-in extension runtime.',
  animeheaven: 'AnimeHeaven provides anime search and streaming through the built-in extension runtime.',
  allanime: 'AllAnime provides anime search and streaming through the built-in extension runtime.',
}

const BUILTIN_LABELS: Record<BuiltinExtension, string> = {
  anikoto: 'Anikoto',
  animeheaven: 'AnimeHeaven',
  allanime: 'AllAnime',
}

function isBuiltinExtension(value: MediaProvider): value is BuiltinExtension {
  return value === 'anikoto' || value === 'animeheaven' || value === 'allanime'
}

export function MediaServerForm() {
  const theme = useTheme()
  const [status, setStatus] = useState<MediaServerStatus | null>(null)
  const [loading, setLoading] = useState(true)
  const [jellyfinUrl, setJellyfinUrl] = useState('')
  const [jellyfinKey, setJellyfinKey] = useState('')
  const [selectingProvider, setSelectingProvider] = useState<MediaProvider | null>(null)
  const [savingJellyfin, setSavingJellyfin] = useState(false)
  const [testingJellyfin, setTestingJellyfin] = useState(false)
  const [installingExtension, setInstallingExtension] = useState<BuiltinExtension | null>(null)
  const [snackbar, setSnackbar] = useState<{ open: boolean; message: string; severity: 'success' | 'error' }>({
    open: false,
    message: '',
    severity: 'success',
  })

  const notify = useCallback((message: string, severity: 'success' | 'error' = 'success') => {
    setSnackbar({ open: true, message, severity })
  }, [])

  const closeSnackbar = useCallback(() => {
    setSnackbar((prev) => ({ ...prev, open: false }))
  }, [])

  const loadStatus = useCallback(async () => {
    try {
      const result = await invoke<MediaServerStatus>('media_server_status')
      setStatus(result)
      setJellyfinUrl(result?.jellyfin_url ?? '')
      return result
    } catch (error) {
      notify((error as Error)?.message || 'Failed to load media server status', 'error')
      return null
    } finally {
      setLoading(false)
    }
  }, [notify])

  useEffect(() => {
    void loadStatus()
  }, [loadStatus])

  const handleSelectProvider = useCallback(
    async (provider: MediaProvider) => {
      if (selectingProvider) return
      setSelectingProvider(provider)
      try {
        await invoke('media_server_save', {
          provider,
          jellyfin_url: jellyfinUrl.trim(),
          jellyfin_api_key: jellyfinKey.trim(),
        })
        setJellyfinKey('')
        await loadStatus()
        const label = PROVIDER_OPTIONS.find((option) => option.id === provider)?.label ?? provider
        notify(provider === 'none' ? 'Media server disabled' : `${label} selected`, 'success')
      } catch (error) {
        notify((error as Error)?.message || 'Failed to update media server', 'error')
      } finally {
        setSelectingProvider(null)
      }
    },
    [jellyfinKey, jellyfinUrl, loadStatus, notify, selectingProvider]
  )

  const handleSaveJellyfin = useCallback(async () => {
    if (savingJellyfin) return
    if (!jellyfinUrl.trim()) {
      notify('Enter your Jellyfin server URL', 'error')
      return
    }
    setSavingJellyfin(true)
    try {
      await invoke('media_server_save', {
        provider: 'jellyfin',
        jellyfin_url: jellyfinUrl.trim(),
        jellyfin_api_key: jellyfinKey.trim(),
      })
      setJellyfinKey('')
      await loadStatus()
      notify('Jellyfin settings saved', 'success')
    } catch (error) {
      notify((error as Error)?.message || 'Failed to save Jellyfin settings', 'error')
    } finally {
      setSavingJellyfin(false)
    }
  }, [jellyfinKey, jellyfinUrl, loadStatus, notify, savingJellyfin])

  const handleTestJellyfin = useCallback(async () => {
    if (testingJellyfin) return
    if (!jellyfinUrl.trim()) {
      notify('Enter your Jellyfin server URL', 'error')
      return
    }
    setTestingJellyfin(true)
    try {
      const result = await invoke<JellyfinTestResult>('jellyfin_test', {
        url: jellyfinUrl.trim(),
        api_key: jellyfinKey.trim(),
      })
      if (result?.success) {
        const name = result.server_name ? result.server_name : 'Jellyfin'
        const version = result.version ? ` (${result.version})` : ''
        notify(`Connected to ${name}${version}`, 'success')
      } else {
        notify(result?.error || 'Could not connect to Jellyfin', 'error')
      }
    } catch (error) {
      notify((error as Error)?.message || 'Could not connect to Jellyfin', 'error')
    } finally {
      setTestingJellyfin(false)
    }
  }, [jellyfinKey, jellyfinUrl, notify, testingJellyfin])

  const handleInstallExtension = useCallback(
    async (extensionId: BuiltinExtension) => {
      if (installingExtension) return
      setInstallingExtension(extensionId)
      try {
        await invoke('media_server_install', { extension_id: extensionId })
        await loadStatus()
        notify(`${BUILTIN_LABELS[extensionId]} extension installed`, 'success')
      } catch (error) {
        notify((error as Error)?.message || `Failed to install ${BUILTIN_LABELS[extensionId]}`, 'error')
      } finally {
        setInstallingExtension(null)
      }
    },
    [installingExtension, loadStatus, notify]
  )

  const activeProvider: MediaProvider = status?.provider ?? 'none'

  const ProviderIcon = ({ provider, active }: { provider: MediaProvider; active: boolean }) => {
    const color = active ? theme.palette.primary.main : theme.palette.text.disabled
    if (provider === 'jellyfin') return <TvIcon sx={{ mr: 2, color }} />
    if (provider === 'none') return <BlockIcon sx={{ mr: 2, color }} />
    return <MovieIcon sx={{ mr: 2, color }} />
  }

  return (
    <>
      <Paper
        elevation={0}
        sx={{
          p: 3,
          mb: 3,
          bgcolor: theme.palette.glass.main,
          backdropFilter: 'blur(18px) saturate(140%)',
          borderRadius: 2,
          border: `1px solid ${theme.palette.divider}`,
        }}
      >
        <Typography variant="h5" sx={{ color: theme.palette.text.primary, fontWeight: 'bold', mb: 1 }}>
          Media Server
        </Typography>
        <Typography variant="body2" sx={{ color: theme.palette.text.secondary, mb: 2 }}>
          Choose where anime streams come from: your own Jellyfin server or a built-in anime source.
        </Typography>

        {loading && !status ? (
          <Box sx={{ display: 'flex', justifyContent: 'center', alignItems: 'center', py: 3 }}>
            <CircularProgress size={24} sx={{ color: theme.palette.primary.main }} />
          </Box>
        ) : (
          <>
            <List disablePadding>
              {PROVIDER_OPTIONS.map((option) => {
                const isActive = activeProvider === option.id
                const isSelecting = selectingProvider === option.id
                return (
                  <ListItemButton
                    key={option.id}
                    onClick={() => void handleSelectProvider(option.id)}
                    disabled={selectingProvider !== null}
                    sx={{
                      border: `1px solid ${theme.palette.divider}`,
                      borderRadius: 1,
                      bgcolor: isActive ? `${theme.palette.primary.main}14` : 'transparent',
                      '&:hover': { bgcolor: `${theme.palette.primary.main}0a` },
                      mb: 1,
                      transition: 'all 0.2s ease',
                    }}
                  >
                    <ProviderIcon provider={option.id} active={isActive} />
                    <ListItemText
                      sx={{ minWidth: 0 }}
                      primary={
                        <Typography variant="body1" sx={{ color: theme.palette.text.primary }}>
                          {option.label}
                        </Typography>
                      }
                      secondary={
                        <Typography
                          variant="caption"
                          component="span"
                          sx={{ color: theme.palette.text.secondary, display: 'block' }}
                        >
                          {option.description}
                        </Typography>
                      }
                    />
                    {isSelecting ? (
                      <CircularProgress size={18} sx={{ color: theme.palette.primary.main }} />
                    ) : isActive ? (
                      <CheckCircleIcon sx={{ color: theme.palette.primary.main }} />
                    ) : (
                      <RadioButtonUncheckedIcon sx={{ color: theme.palette.text.disabled }} />
                    )}
                  </ListItemButton>
                )
              })}
            </List>

            {activeProvider === 'jellyfin' && (
              <Box sx={{ border: `1px solid ${theme.palette.divider}`, borderRadius: 1, p: 2, mt: 2 }}>
                <Typography variant="body1" sx={{ color: theme.palette.text.primary, fontWeight: 600 }}>
                  Jellyfin connection
                </Typography>
                <Typography variant="caption" sx={{ color: theme.palette.text.secondary, display: 'block', mb: 1.5 }}>
                  Point the app at your Jellyfin server and provide an API key with library read access.
                </Typography>
                <Box sx={{ display: 'flex', flexDirection: 'column', gap: 1.5 }}>
                  <TextField
                    label="Server URL"
                    size="small"
                    type="url"
                    fullWidth
                    value={jellyfinUrl}
                    onChange={(e) => setJellyfinUrl(e.target.value)}
                    placeholder="http://192.168.1.10:8096"
                  />
                  <TextField
                    label="API Key"
                    size="small"
                    type="password"
                    fullWidth
                    value={jellyfinKey}
                    onChange={(e) => setJellyfinKey(e.target.value)}
                    placeholder="Leave blank to keep saved key"
                    helperText={
                      status?.has_jellyfin_key
                        ? 'API key saved. Leave blank to keep the existing key.'
                        : 'No API key saved yet'
                    }
                    FormHelperTextProps={{ sx: { color: theme.palette.text.secondary } }}
                  />
                  <Box sx={{ display: 'flex', gap: 1, flexWrap: 'wrap' }}>
                    <Button
                      variant="outlined"
                      disabled={savingJellyfin || testingJellyfin || !jellyfinUrl.trim()}
                      onClick={() => void handleSaveJellyfin()}
                    >
                      {savingJellyfin ? <CircularProgress size={20} /> : 'Save'}
                    </Button>
                    <Button
                      variant="outlined"
                      disabled={testingJellyfin || savingJellyfin || !jellyfinUrl.trim()}
                      onClick={() => void handleTestJellyfin()}
                    >
                      {testingJellyfin ? <CircularProgress size={20} /> : 'Test connection'}
                    </Button>
                  </Box>
                </Box>
              </Box>
            )}

            {isBuiltinExtension(activeProvider) && (
              <Box sx={{ border: `1px solid ${theme.palette.divider}`, borderRadius: 1, p: 2, mt: 2 }}>
                <Typography variant="body1" sx={{ color: theme.palette.text.primary, fontWeight: 600 }}>
                  {BUILTIN_LABELS[activeProvider]} extension
                </Typography>
                <Typography variant="caption" sx={{ color: theme.palette.text.secondary, display: 'block', mb: 1.5 }}>
                  {BUILTIN_DESCRIPTIONS[activeProvider]}
                </Typography>
                {status?.builtin_sources?.[activeProvider] ? (
                  <Typography variant="body2" sx={{ color: theme.palette.success.main, mb: 1.5 }}>
                    Pre-installed. Selecting this provider activates the source and extension.
                  </Typography>
                ) : null}
                <Button
                  variant="outlined"
                  disabled={installingExtension !== null}
                  onClick={() => void handleInstallExtension(activeProvider)}
                >
                  {installingExtension === activeProvider
                    ? <CircularProgress size={20} />
                    : 'Reinstall'}
                </Button>
              </Box>
            )}
          </>
        )}
      </Paper>

      <Snackbar
        open={snackbar.open}
        autoHideDuration={6000}
        onClose={closeSnackbar}
        anchorOrigin={{ vertical: 'bottom', horizontal: 'center' }}
      >
        <Alert
          onClose={closeSnackbar}
          severity={snackbar.severity}
          sx={{
            bgcolor: theme.palette.glass.main,
            backdropFilter: 'blur(18px) saturate(140%)',
            color: theme.palette.text.primary,
            borderRadius: 2,
            '& .MuiAlert-icon': {
              color: snackbar.severity === 'success' ? theme.palette.success.main : theme.palette.error.main,
            },
          }}
        >
          {snackbar.message}
        </Alert>
      </Snackbar>
    </>
  )
}
