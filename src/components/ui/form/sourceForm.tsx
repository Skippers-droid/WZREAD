import { useState, useCallback, useEffect } from 'react'
import { useQuery, useQueryClient } from '@tanstack/react-query'
import {
  fetchTrackerStatus,
  saveTracker,
  saveSource,
  setActiveSource,
  deleteSource,
  fetchSources,
  fetchAllSettings,
  invalidateAllSettingsCache,
  invokeEvent,
  setSetting,
  TrackerInfo,
} from '~/components'
import { invoke } from '@tauri-apps/api/core'
import { socket } from '~/api/socket'
import {
  Box,
  Paper,
  Typography,
  TextField,
  Button,
  Alert,
  CircularProgress,
  IconButton,
  Chip,
  List,
  ListItem,
  ListItemText,
  ListItemSecondaryAction,
  Snackbar,
  Switch,
  Dialog,
  DialogTitle,
  DialogContent,
  DialogActions,
  FormControl,
  InputLabel,
  Select,
  MenuItem,
  ListItemButton,
  useTheme,
} from '@mui/material'

import AddIcon from '@mui/icons-material/Add'
import DeleteIcon from '@mui/icons-material/Delete'
import SourceIcon from '@mui/icons-material/Source'

export function SourceForm() {
  const theme = useTheme()
  const queryClient = useQueryClient()


  const [settingActive, setSettingActive] = useState<string | null>(null)
  const [deleting, setDeleting] = useState<string | null>(null)
  const [openAddDialog, setOpenAddDialog] = useState(false)
  const [newSourceName, setNewSourceName] = useState('')
  const [newSourceLink, setNewSourceLink] = useState('')
  const [saving, setSaving] = useState(false)
  const [snackbar, setSnackbar] = useState<{ open: boolean; message: string; severity: 'success' | 'error' }>({
    open: false,
    message: '',
    severity: 'success',
  })
  const [trackerDialogOpen, setTrackerDialogOpen] = useState(false)
  const [editingTracker, setEditingTracker] = useState<TrackerInfo | null>(null)
  const [trackerApiKey, setTrackerApiKey] = useState('')
  const [trackerApiKey2, setTrackerApiKey2] = useState('')
  const [trackerSaving, setTrackerSaving] = useState(false)

  const { data: trackerStatus } = useQuery({
    queryKey: ['tracker'],
    queryFn: () => fetchTrackerStatus(),
    staleTime: 60 * 1000,
  })

  const [ttsProvider, setTtsProvider] = useState<'browser' | 'api'>('browser')
  const [ttsMode, setTtsMode] = useState<'whole' | 'one-by-one'>('one-by-one')
  const [ttsApiUrl, setTtsApiUrl] = useState('')
  const [ttsModel, setTtsModel] = useState('')
  const [ttsApiKey, setTtsApiKey] = useState('')
  const [ttsCustomFields, setTtsCustomFields] = useState('')
  const [ttsSaving, setTtsSaving] = useState(false)

  const [syncEnabled, setSyncEnabled] = useState(false)
  const [syncPort, setSyncPort] = useState('0')
  const [syncStatus, setSyncStatus] = useState<any>(null)
  const [syncBusy, setSyncBusy] = useState(false)

  const refreshSyncStatus = useCallback(async () => {
    try {
      const status =
        (await socket.request<any>('sync.status').catch(() => null)) ??
        (await invoke<any>('sync_status'))
      setSyncStatus(status)
      setSyncEnabled(Boolean(status?.is_host))
      if (status?.host_port) setSyncPort(String(status.host_port))
    } catch {
      setSyncStatus(null)
    }
  }, [])

  useEffect(() => {
    let cancelled = false
    ;(async () => {
      try {
        const all = await fetchAllSettings()
        if (cancelled) return
        if (all?.sync_port != null) setSyncPort(String(all.sync_port))
        if (all?.sync_enabled === true || all?.sync_enabled === 'true') setSyncEnabled(true)
      } catch {}
      await refreshSyncStatus()
    })()
    return () => { cancelled = true }
  }, [refreshSyncStatus])

  const startSyncHost = async (portValue: string) => {
    setSyncBusy(true)
    try {
      const parsed = Number(portValue)
      const port = Number.isFinite(parsed) && parsed > 0 ? Math.floor(parsed) : 0
      const result = await invoke<any>('sync_start_host', { port })
      await setSetting('sync_port', result?.port ?? port)
      await setSetting('sync_enabled', true)
      setSyncPort(String(result?.port ?? port))
      setSyncEnabled(true)
      await refreshSyncStatus()
      setSnackbar({ open: true, message: `Sync host started on port ${result?.port}`, severity: 'success' })
    } catch (error) {
      setSnackbar({
        open: true,
        message: (error as Error).message || 'Failed to start sync host',
        severity: 'error',
      })
    } finally {
      setSyncBusy(false)
    }
  }

  const stopSyncHost = async () => {
    setSyncBusy(true)
    try {
      await invoke('sync_stop_host')
      await setSetting('sync_enabled', false)
      setSyncEnabled(false)
      await refreshSyncStatus()
      setSnackbar({ open: true, message: 'Sync host stopped', severity: 'success' })
    } catch (error) {
      setSnackbar({
        open: true,
        message: (error as Error).message || 'Failed to stop sync host',
        severity: 'error',
      })
    } finally {
      setSyncBusy(false)
    }
  }

  useEffect(() => {
    let cancelled = false
    ;(async () => {
      try {
        const all = await fetchAllSettings()
        if (cancelled) return
        if (all?.tts_provider === 'api' || all?.tts_provider === 'browser') setTtsProvider(all.tts_provider)
        if (all?.tts_mode === 'whole' || all?.tts_mode === 'one-by-one') setTtsMode(all.tts_mode)
        if (all?.tts_api_url) setTtsApiUrl(String(all.tts_api_url))
        if (all?.tts_model) setTtsModel(String(all.tts_model))
        if (all?.tts_api_key) setTtsApiKey(String(all.tts_api_key))
        if (all?.tts_custom_fields) {
          // Custom fields are extra speech-API request fields only.
          // Drop frontend reading-setting keys if a legacy row stored a
          // novel-settings blob here (backend also strips them on save
          // and when calling the speech API). Keep in sync with
          // FRONTEND_READING_SETTING_KEYS in src-tauri/src/commands/tts.rs.
          const raw = all.tts_custom_fields
          const text = typeof raw === 'string' ? raw : JSON.stringify(raw)
          try {
            const parsed = JSON.parse(text)
            if (parsed && typeof parsed === 'object' && !Array.isArray(parsed)) {
              const frontendKeys = ['fontSize', 'lineHeight', 'paragraphSpacing', 'preset', 'readingRuler', 'spacing', 'input', 'model']
              const cleaned = Object.fromEntries(Object.entries(parsed).filter(([k]) => !frontendKeys.includes(k)))
              setTtsCustomFields(Object.keys(cleaned).length > 0 ? JSON.stringify(cleaned) : '')
            } else {
              setTtsCustomFields(text)
            }
          } catch {
            setTtsCustomFields(text)
          }
        }
      } catch {}
    })()
    return () => { cancelled = true }
  }, [])

  const handleSaveTts = async () => {
    if (ttsProvider === 'api' && (!ttsApiUrl.trim() || !ttsModel.trim())) {
      setSnackbar({ open: true, message: 'API URL and Model are required for the API service', severity: 'error' })
      return
    }
    const custom = ttsCustomFields.trim()
    if (custom) {
      try {
        const parsed = JSON.parse(custom)
        if (!parsed || typeof parsed !== 'object' || Array.isArray(parsed)) throw new Error('not an object')
      } catch {
        setSnackbar({ open: true, message: 'Custom fields must be a valid JSON object', severity: 'error' })
        return
      }
    }
    try {
      setTtsSaving(true)
      await invokeEvent('set_tts_settings', {
        provider: ttsProvider,
        mode: ttsMode,
        api_url: ttsApiUrl.trim(),
        model: ttsModel.trim(),
        api_key: ttsApiKey.trim(),
        custom_fields: custom,
      })
      invalidateAllSettingsCache()
      setSnackbar({ open: true, message: 'Text-to-Speech settings saved', severity: 'success' })
    } catch (error) {
      setSnackbar({
        open: true,
        message: (error as Error).message || 'Failed to save Text-to-Speech settings',
        severity: 'error',
      })
    } finally {
      setTtsSaving(false)
    }
  }

  const { data: sources = [], isLoading: sourcesLoading } = useQuery({
    queryKey: ['sources'],
    queryFn: fetchSources,
    staleTime: 5 * 60 * 1000,
  })


  const handleSourceClick = useCallback(async (source: any) => {
    if (settingActive) return

    const activating = !source.is_active
    setSettingActive(String(source.id))
    try {
      await setActiveSource(source.id, activating)
      setSnackbar({
        open: true,
        message: activating
          ? `"${source.source_name}" is now the active source`
          : `"${source.source_name}" has been deactivated`,
        severity: 'success',
      })
      queryClient.setQueryData(['sources'], (prev: any[] | undefined) =>
        (prev || []).map((item: any) =>
          item.id === source.id ? { ...item, is_active: activating } : item
        )
      )
      queryClient.invalidateQueries({ queryKey: ['extensions'] })
    } catch (error) {
      setSnackbar({
        open: true,
        message: (error as Error).message || (activating ? 'Failed to activate source' : 'Failed to deactivate source'),
        severity: 'error',
      })
    } finally {
      setSettingActive(null)
    }
  }, [queryClient, settingActive])

  const handleDeleteSource = useCallback(async (id: number, name: string) => {
    if (!confirm(`Are you sure you want to delete "${name}"?`)) return

    setDeleting(String(id))
    try {
      await deleteSource(id)
      setSnackbar({
        open: true,
        message: `Source "${name}" deleted successfully`,
        severity: 'success',
      })
      queryClient.setQueryData(['sources'], (prev: any[] | undefined) =>
        (prev || []).filter((item: any) => item.id !== id)
      )
      queryClient.invalidateQueries({ queryKey: ['extensions'] })
    } catch (error) {
      setSnackbar({
        open: true,
        message: (error as Error).message || 'Failed to delete source',
        severity: 'error',
      })
    } finally {
      setDeleting(null)
    }
  }, [queryClient])

  const handleAddSource = async () => {
    if (!newSourceName.trim() || !newSourceLink.trim()) {
      setSnackbar({
        open: true,
        message: 'Please fill in all fields',
        severity: 'error',
      })
      return
    }

    try {
      setSaving(true)
      const created = await saveSource({
        source_name: newSourceName,
        source_link: newSourceLink,
        is_active: sources.length === 0,
      })
      setSnackbar({
        open: true,
        message: `Source "${newSourceName}" added successfully`,
        severity: 'success',
      })
      setOpenAddDialog(false)
      setNewSourceName('')
      setNewSourceLink('')
      queryClient.setQueryData(['sources'], (prev: any[] | undefined) => [
        ...(prev || []),
        created,
      ])
      queryClient.invalidateQueries({ queryKey: ['extensions'] })
      invalidateAllSettingsCache()
    } catch (error) {
      setSnackbar({
        open: true,
        message: (error as Error).message || 'Failed to add source',
        severity: 'error',
      })
    } finally {
      setSaving(false)
    }
  }

  const closeSnackbar = () => {
    setSnackbar({ ...snackbar, open: false })
  }

  const openTrackerDialog = (info: TrackerInfo) => {
    setEditingTracker(info)
    setTrackerApiKey(info.tracker?.api_key || '')
    setTrackerApiKey2(info.tracker?.api_key_2 || '')
    setTrackerDialogOpen(true)
  }

  const handleSaveTracker = async () => {
    if (!editingTracker) return
    try {
      setTrackerSaving(true)
      await saveTracker({
        name: editingTracker.name,
        api_key: trackerApiKey.trim() ? trackerApiKey.trim() : null,
        api_key_2: trackerApiKey2.trim() ? trackerApiKey2.trim() : null,
        enabled: true,
      })
      setSnackbar({
        open: true,
        message: 'Tracker saved successfully',
        severity: 'success',
      })
      setTrackerDialogOpen(false)
      setEditingTracker(null)
      queryClient.invalidateQueries({ queryKey: ['tracker'] })
    } catch (error) {
      setSnackbar({
        open: true,
        message: (error as Error).message || 'Failed to save tracker',
        severity: 'error',
      })
    } finally {
      setTrackerSaving(false)
    }
  }

  if (sourcesLoading) {
    return (
      <Box sx={{ display: 'flex', justifyContent: 'center', alignItems: 'center', height: 200 }}>
        <CircularProgress sx={{ color: theme.palette.primary.main }} />
      </Box>
    )
  }

  return (
    <>
      <Paper 
        elevation={0}
        sx={{ 
          p: 3, 
          mb: 3,
          bgcolor: theme.palette.glass.main, backdropFilter: 'blur(18px) saturate(140%)',
          borderRadius: 2,
          border: `1px solid ${theme.palette.divider}`,
        }}
      >
        <Box sx={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', mb: 2 }}>
          <Typography variant="h5" sx={{ color: theme.palette.text.primary, fontWeight: 'bold' }}>
            Sources
          </Typography>
          <Button
            variant="outlined"
            startIcon={<AddIcon />}
            onClick={() => setOpenAddDialog(true)}
          >
            Add
          </Button>
        </Box>

        <Typography variant="body2" sx={{ color: theme.palette.text.secondary, mb: 2 }}>
          Click on a source to activate it, or click the active source again to deactivate it
        </Typography>

        {sources && sources.length > 0 ? (
          <List disablePadding>
            {sources.map((source: any) => {
              const isActive = source.is_active
              const isSettingActive = settingActive === String(source.id)
              const isDeleting = deleting === String(source.id)
              
              return (
                <ListItem
                  key={source.id}
                  sx={{
                    borderBottom: `1px solid ${theme.palette.divider}`,
                    bgcolor: isActive ? `${theme.palette.primary.main}0a` : 'transparent',
                    borderRadius: 1,
                    mb: 1,
                    flexDirection: 'column',
                    alignItems: 'stretch',
                    cursor: 'pointer',
                    transition: 'all 0.2s ease',
                    '&:last-child': { borderBottom: 'none' },
                    '&:hover': {
                      bgcolor: isActive ? `${theme.palette.primary.main}0a` : `${theme.palette.primary.main}05`,
                      transform: 'translateX(4px)',
                    },
                  }}
                  onClick={() => handleSourceClick(source)}
                >
                  <Box sx={{ display: 'flex', alignItems: 'center', width: '100%' }}>
                    <SourceIcon sx={{ 
                      mr: 2, 
                      color: isActive ? theme.palette.primary.main : theme.palette.text.disabled 
                    }} />
                    <ListItemText
                      primary={
                        <Box sx={{ display: 'flex', alignItems: 'center', gap: 1, flexWrap: 'wrap' }}>
                          <Typography variant="body1" component="span" sx={{ color: theme.palette.text.primary }}>
                            {source.source_name}
                          </Typography>
                          {isActive && (
                            <Chip
                              label="Active"
                              size="small"
                              sx={{
                                bgcolor: `${theme.palette.primary.main}33`,
                                color: theme.palette.primary.main,
                                fontSize: '0.7rem',
                                height: 20,
                              }}
                            />
                          )}
                        </Box>
                      }
                      secondary={
                        <Typography variant="body2" component="span" sx={{ color: theme.palette.text.secondary }}>
                          {source.source_link}
                        </Typography>
                      }
                    />
                    <ListItemSecondaryAction>
                      {isSettingActive ? (
                        <CircularProgress size={20} sx={{ color: theme.palette.primary.main, mr: 1 }} />
                      ) : (
                        <IconButton
                          edge="end"
                          onClick={(e) => {
                            e.stopPropagation()
                            handleDeleteSource(source.id, source.source_name)
                          }}
                          disabled={isDeleting || isActive}
                          sx={{ 
                            color: theme.palette.text.secondary, 
                            '&:hover': { color: theme.palette.error.main },
                            opacity: isActive ? 0.3 : 1,
                          }}
                        >
                          {isDeleting ? <CircularProgress size={20} /> : <DeleteIcon />}
                        </IconButton>
                      )}
                    </ListItemSecondaryAction>
                  </Box>
                </ListItem>
              )
            })}
          </List>
        ) : (
          <Box sx={{ p: 4, textAlign: 'center' }}>
            <Typography variant="body2" sx={{ color: theme.palette.text.secondary }}>
              No sources configured
            </Typography>
            <Typography variant="caption" sx={{ color: theme.palette.text.disabled }}>
              Click "Add" to configure one
            </Typography>
          </Box>
        )}

      </Paper>

      <Paper
        elevation={0}
        sx={{
          p: 3,
          mb: 3,
          bgcolor: theme.palette.glass.main, backdropFilter: 'blur(18px) saturate(140%)',
          borderRadius: 2,
          border: `1px solid ${theme.palette.divider}`,
        }}
      >
        {(() => {
          const trackers = trackerStatus?.trackers ?? []
          return (
            <>
              <Box sx={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', mb: 2 }}>
                <Typography variant="h5" sx={{ color: theme.palette.text.primary, fontWeight: 'bold' }}>
                  Tracker
                </Typography>
              </Box>
              <List disablePadding>
                {trackers.length > 0 ? (
                  trackers.map((info) => (
                    <ListItemButton
                      key={info.name}
                      onClick={() => openTrackerDialog(info)}
                      sx={{
                        border: `1px solid ${theme.palette.divider}`,
                        borderRadius: 1,
                        bgcolor: `${theme.palette.primary.main}0a`,
                        '&:hover': { bgcolor: `${theme.palette.primary.main}14` },
                        mb: 1,
                      }}
                    >
                      <ListItemText
                        primary={
                          <Typography variant="body1" sx={{ color: theme.palette.text.primary }}>
                            {info.name}
                          </Typography>
                        }
                        secondary={
                          <Typography variant="body2" sx={{ color: theme.palette.text.secondary }}>
                            {info.base_url}
                          </Typography>
                        }
                      />
                      <ListItemSecondaryAction>
                        <Chip
                          label={info.configured ? 'Configured' : 'Not configured'}
                          size="small"
                          sx={{
                            bgcolor: info.configured
                              ? `${theme.palette.success.main}33`
                              : `${theme.palette.warning.main}33`,
                            color: info.configured
                              ? theme.palette.success.main
                              : theme.palette.warning.main,
                            fontSize: '0.7rem',
                            height: 20,
                          }}
                        />
                      </ListItemSecondaryAction>
                    </ListItemButton>
                  ))
                ) : (
                  <Box sx={{ p: 2, textAlign: 'center' }}>
                    <Typography variant="body2" sx={{ color: theme.palette.text.secondary }}>
                      No trackers available
                    </Typography>
                  </Box>
                )}
              </List>
              <Typography variant="caption" sx={{ color: theme.palette.text.disabled, display: 'block', mt: 1 }}>
                Click a tracker row to add or change its credentials
              </Typography>
            </>
          )
        })()}
      </Paper>

      <Paper
        elevation={0}
        sx={{
          p: 3,
          mb: 3,
          bgcolor: theme.palette.glass.main, backdropFilter: 'blur(18px) saturate(140%)',
          borderRadius: 2,
          border: `1px solid ${theme.palette.divider}`,
        }}
      >
        <Typography variant="h5" sx={{ color: theme.palette.text.primary, fontWeight: 'bold', mb: 1 }}>
          Sync
        </Typography>
        <Typography variant="body2" sx={{ color: theme.palette.text.secondary, mb: 2 }}>
          Sync reading history and library changes with your other devices over the local network.
        </Typography>

        <Box sx={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', mb: 2 }}>
          <Box>
            <Typography variant="body1" sx={{ color: theme.palette.text.primary, fontWeight: 600 }}>
              Enable sync
            </Typography>
            <Typography variant="caption" sx={{ color: theme.palette.text.secondary }}>
              {syncEnabled
                ? `Hosting on port ${syncStatus?.host_port ?? syncPort}`
                : 'Start hosting to let paired devices sync with this device'}
            </Typography>
          </Box>
          <Switch
            checked={syncEnabled}
            disabled={syncBusy}
            onChange={(_, checked) => {
              if (checked) void startSyncHost(syncPort)
              else void stopSyncHost()
            }}
            sx={{ color: syncEnabled ? theme.palette.primary.main : theme.palette.text.secondary }}
          />
        </Box>

        <Box sx={{ display: 'flex', gap: 1, alignItems: 'center', flexWrap: 'wrap', mb: 2 }}>
          <TextField
            label="Port (0 = automatic)"
            type="number"
            size="small"
            value={syncPort}
            onChange={(e) => setSyncPort(e.target.value)}
            inputProps={{ min: 0, max: 65535 }}
            sx={{ width: 180 }}
          />
          <Button
            variant="outlined"
            disabled={syncBusy}
            onClick={() => {
              if (syncEnabled) {
                void stopSyncHost().then(() => startSyncHost(syncPort))
              } else {
                void startSyncHost(syncPort)
              }
            }}
          >
            {syncBusy ? <CircularProgress size={20} /> : syncEnabled ? 'Restart' : 'Start'}
          </Button>
          <Button variant="outlined" disabled={syncBusy} onClick={() => void refreshSyncStatus()}>
            Refresh
          </Button>
        </Box>

        {syncStatus && (
          <Box sx={{ display: 'flex', flexDirection: 'column', gap: 0.5 }}>
            <Typography variant="body2" sx={{ color: theme.palette.text.secondary }}>
              Device ID: {syncStatus.device_id}
            </Typography>
            <Typography variant="body2" sx={{ color: theme.palette.text.secondary }}>
              Connected peers: {syncStatus.connected_peers ?? 0}
            </Typography>
            <Typography variant="body2" sx={{ color: theme.palette.text.secondary }}>
              Last sync: {syncStatus.last_sync || 'Never'}
            </Typography>
          </Box>
        )}
      </Paper>

      <Paper
        elevation={0}
        sx={{
          p: 3,
          mb: 3,
          bgcolor: theme.palette.glass.main, backdropFilter: 'blur(18px) saturate(140%)',
          borderRadius: 2,
          border: `1px solid ${theme.palette.divider}`,
        }}
      >
        <Typography variant="h5" sx={{ color: theme.palette.text.primary, fontWeight: 'bold', mb: 1 }}>
          Text-to-Speech
        </Typography>
        <Typography variant="body2" sx={{ color: theme.palette.text.secondary, mb: 3 }}>
          Default uses your browser's built-in voices. Choose API to read novels aloud through a custom TTS endpoint.
        </Typography>

        <FormControl fullWidth sx={{ mb: 2 }}>
          <InputLabel>Service</InputLabel>
          <Select
            value={ttsProvider}
            label="Service"
            onChange={(e) => setTtsProvider(e.target.value as 'browser' | 'api')}
          >
            <MenuItem value="browser">Browser (built-in)</MenuItem>
            <MenuItem value="api">API</MenuItem>
          </Select>
        </FormControl>

        {ttsProvider === 'api' && (
          <>
            <FormControl fullWidth sx={{ mb: 2 }}>
              <InputLabel>Send Mode</InputLabel>
              <Select
                value={ttsMode}
                label="Send Mode"
                onChange={(e) => setTtsMode(e.target.value as 'whole' | 'one-by-one')}
              >
                <MenuItem value="one-by-one">One by one</MenuItem>
                <MenuItem value="whole">Whole chapter</MenuItem>
              </Select>
            </FormControl>
            <TextField
              fullWidth
              label="API URL"
              placeholder="https://api.example.com/v1/audio/speech"
              value={ttsApiUrl}
              onChange={(e) => setTtsApiUrl(e.target.value)}
              sx={{ mb: 2 }}
            />
            <TextField
              fullWidth
              label="Model"
              placeholder="tts-1"
              value={ttsModel}
              onChange={(e) => setTtsModel(e.target.value)}
              sx={{ mb: 2 }}
            />
            <TextField
              fullWidth
              label="API Key"
              type="password"
              helperText="Leave blank to keep the saved key"
              value={ttsApiKey}
              onChange={(e) => setTtsApiKey(e.target.value)}
              sx={{ mb: 2 }}
            />
            <TextField
              fullWidth
              label="Custom fields (JSON)"
              placeholder='{"voice": "alloy"}'
              helperText="Extra JSON fields merged into every TTS request"
              multiline
              minRows={3}
              value={ttsCustomFields}
              onChange={(e) => setTtsCustomFields(e.target.value)}
            />
          </>
        )}

        <Box sx={{ display: 'flex', justifyContent: 'flex-end', mt: 2 }}>
          <Button variant="contained" onClick={handleSaveTts} disabled={ttsSaving}>
            {ttsSaving ? <CircularProgress size={20} /> : 'Save'}
          </Button>
        </Box>
      </Paper>

      <Dialog
        open={trackerDialogOpen}
        onClose={() => setTrackerDialogOpen(false)}
        maxWidth="sm"
        fullWidth
        PaperProps={{
          sx: {
            bgcolor: theme.palette.glass.main,
            backdropFilter: 'blur(20px)',
            borderRadius: 2,
            border: `1px solid ${theme.palette.divider}`,
          }
        }}
      >
        <DialogTitle sx={{ color: theme.palette.text.primary, fontWeight: 'bold' }}>
          Tracker API — {editingTracker?.name}
        </DialogTitle>
        <DialogContent>
          {editingTracker ? (
            <>
              <TextField
                margin="dense"
                label="Tracker"
                type="text"
                fullWidth
                value={editingTracker.name}
                disabled
                sx={{ mb: 2 }}
              />
              {editingTracker.name === 'MangaUpdates' || editingTracker.name === 'Kitsu' ? (
                <>
                  <TextField
                    margin="dense"
                    label="Username"
                    type="text"
                    fullWidth
                    value={trackerApiKey}
                    onChange={(e) => setTrackerApiKey(e.target.value)}
                    placeholder={
                      editingTracker.name === 'Kitsu'
                        ? 'Kitsu username'
                        : 'MangaUpdates username'
                    }
                    sx={{ mb: 1 }}
                  />
                  <TextField
                    margin="dense"
                    label="Password"
                    type="password"
                    fullWidth
                    value={trackerApiKey2}
                    onChange={(e) => setTrackerApiKey2(e.target.value)}
                    placeholder={
                      editingTracker.name === 'Kitsu'
                        ? 'Kitsu password'
                        : 'MangaUpdates password or session token'
                    }
                    sx={{ mb: 1 }}
                  />
                </>
              ) : (
                <TextField
                  margin="dense"
                  label="API Key"
                  type="password"
                  fullWidth
                  value={trackerApiKey}
                  onChange={(e) => setTrackerApiKey(e.target.value)}
                  placeholder="mb-..."
                  sx={{ mb: 2 }}
                />
              )}
              <TextField
                margin="dense"
                label="Base URL"
                type="text"
                fullWidth
                disabled
                value={editingTracker.base_url}
                sx={{ mb: 1 }}
              />
            </>
          ) : null}
        </DialogContent>
        <DialogActions sx={{ p: 2, gap: 1 }}>
          <Button
            onClick={() => setTrackerDialogOpen(false)}
            sx={{
              color: theme.palette.text.secondary,
              '&:hover': { color: theme.palette.text.primary },
            }}
          >
            Cancel
          </Button>
          <Button
            onClick={handleSaveTracker}
            variant="outlined"
            disabled={trackerSaving}
          >
            {trackerSaving ? <CircularProgress size={24} sx={{ color: 'white' }} /> : 'Save'}
          </Button>
        </DialogActions>
      </Dialog>

      <Dialog
        open={openAddDialog}
        onClose={() => setOpenAddDialog(false)}
        maxWidth="sm"
        fullWidth
        PaperProps={{
          sx: {
            bgcolor: theme.palette.glass.main,
            backdropFilter: 'blur(20px)',
            borderRadius: 2,
            border: `1px solid ${theme.palette.divider}`,
          }
        }}
      >
        <DialogTitle sx={{ color: theme.palette.text.primary, fontWeight: 'bold' }}>
          Add Source
        </DialogTitle>
        <DialogContent>
          <TextField
            autoFocus
            margin="dense"
            label="Source Name"
            type="text"
            fullWidth
            value={newSourceName}
            onChange={(e) => setNewSourceName(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter' && newSourceName.trim() && newSourceLink.trim()) {
                handleAddSource()
              }
            }}
            sx={{ mb: 2 }}
          />
          <TextField
            margin="dense"
            label="Source Link (URL to manifest.json)"
            type="url"
            fullWidth
            value={newSourceLink}
            onChange={(e) => setNewSourceLink(e.target.value)}
            placeholder="https://example.com/extensions/manifest.json"
            sx={{ mb: 2 }}
          />
        </DialogContent>
        <DialogActions sx={{ p: 2, gap: 1 }}>
          <Button
            onClick={() => setOpenAddDialog(false)}
            sx={{
              color: theme.palette.text.secondary,
              '&:hover': { color: theme.palette.text.primary },
            }}
          >
            Cancel
          </Button>
          <Button
            onClick={handleAddSource}
            variant="outlined"
            disabled={saving || !newSourceName.trim() || !newSourceLink.trim()}
          >
            {saving ? <CircularProgress size={24} sx={{ color: 'white' }} /> : 'Add'}
          </Button>
        </DialogActions>
      </Dialog>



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
            bgcolor: theme.palette.glass.main, backdropFilter: 'blur(18px) saturate(140%)', 
            color: theme.palette.text.primary,
            borderRadius: 2,
            '& .MuiAlert-icon': { color: snackbar.severity === 'success' ? theme.palette.success.main : theme.palette.error.main },
          }}
        >
          {snackbar.message}
        </Alert>
      </Snackbar>
    </>
  )
}