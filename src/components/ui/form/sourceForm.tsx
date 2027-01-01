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
    setSetting,
  TrackerInfo,
} from '~/components'
import { socket } from '~/api/socket'
import {
  Box,
  Paper,
  Typography,
  TextField,
  MenuItem,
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
  Dialog,
  DialogTitle,
  DialogContent,
  DialogActions,
    ListItemButton,
  useTheme,
} from '@mui/material'

import AddIcon from '@mui/icons-material/Add'
import { MediaServerForm } from './mediaServerForm'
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
  const [sourceType, setSourceType] = useState<'manifest' | 'aidoku' | 'lnreader'>('manifest')
  const [aidokuUrl, setAidokuUrl] = useState('')
  const [lnUrl, setLnUrl] = useState('')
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



  const [syncEnabled, setSyncEnabled] = useState(false)
  const [syncPort, setSyncPort] = useState('0')
  const [syncStatus, setSyncStatus] = useState<any>(null)
  const [syncBusy, setSyncBusy] = useState(false)
  const [syncHostUrl, setSyncHostUrl] = useState('')
  const [syncPairingCode, setSyncPairingCode] = useState('')
  const [connectAddress, setConnectAddress] = useState('')
  const [connectCode, setConnectCode] = useState('')
  const [connectBusy, setConnectBusy] = useState(false)

  const refreshSyncStatus = useCallback(async () => {
    try {
      const status = await socket.request<any>('sync.status')
      setSyncStatus(status)
      setSyncEnabled(Boolean(status?.is_host))
      if (status?.host_port) setSyncPort(String(status.host_port))
      setSyncHostUrl(typeof status?.host_url === 'string' ? status.host_url : '')
      setSyncPairingCode(typeof status?.pairing_code === 'string' ? status.pairing_code : '')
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
      const result = await socket.request<any>('sync.start_host', { port })
      await setSetting('sync_port', result?.port ?? port)
      await setSetting('sync_enabled', true)
      setSyncPort(String(result?.port ?? port))
      setSyncEnabled(true)
      setSyncHostUrl(typeof result?.host_url === 'string' ? result.host_url : '')
      setSyncPairingCode(typeof result?.pairing_code === 'string' ? result.pairing_code : '')
      await refreshSyncStatus()
      setSnackbar({ open: true, message: `Sync host started at ${result?.host_url ?? result?.port}`, severity: 'success' })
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

  const connectToHost = async () => {
    if (!connectAddress.trim() || connectCode.trim().length !== 6) return
    setConnectBusy(true)
    try {
      const result = await socket.request<any>('sync.connect', {
        peer_address: connectAddress.trim(),
        code: connectCode.trim(),
      })
      await refreshSyncStatus()
      setSnackbar({
        open: true,
        message: `Synced with host: ${result?.applied ?? 0} applied, ${result?.skipped ?? 0} skipped`,
        severity: 'success',
      })
    } catch (error) {
      setSnackbar({
        open: true,
        message: (error as Error).message || 'Failed to connect to sync host',
        severity: 'error',
      })
    } finally {
      setConnectBusy(false)
    }
  }

  const stopSyncHost = async () => {
    setSyncBusy(true)
    try {
      await socket.request('sync.stop_host', {})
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
      queryClient.invalidateQueries({ queryKey: ['sources'] })
      queryClient.refetchQueries({ queryKey: ['sources'] })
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

  const resetExternalForm = () => {
    setAidokuUrl('')
    setLnUrl('')
  }

  const handleAddExternalSource = async () => {
    const url = sourceType === 'aidoku' ? aidokuUrl.trim() : lnUrl.trim()
    if (!url) {
      setSnackbar({
        open: true,
        message: sourceType === 'aidoku' ? 'Enter an Aidoku source list URL' : 'Enter an LNReader plugin list URL',
        severity: 'error',
      })
      return
    }
    let host = ''
    try {
      host = new URL(url).hostname
    } catch {
      host = ''
    }
    const link =
      sourceType === 'aidoku'
        ? `aidoku:${url}`
        : `lnreader:${url.toLowerCase().includes('github.com/lnreader/lnreader-plugins') && !url.toLowerCase().endsWith('.json') ? 'https://raw.githubusercontent.com/LNReader/lnreader-plugins/plugins/v3.0.0/.dist/plugins.min.json' : url}`
    const sourceName =
      sourceType === 'aidoku'
        ? `Aidoku${host ? ` - ${host}` : ''}`
        : `LNReader${host ? ` - ${host}` : ''}`
    try {
      setSaving(true)
      const created = await saveSource({
        source_name: sourceName,
        source_link: link,
        is_active: true,
      })
      setSnackbar({ open: true, message: `Source "${created?.source_name || sourceName}" added`, severity: 'success' })
      setOpenAddDialog(false)
      resetExternalForm()
      queryClient.setQueryData(['sources'], (prev: any[] | undefined) => [...(prev || []), created])
      queryClient.invalidateQueries({ queryKey: ['extensions'] })
      queryClient.invalidateQueries({ queryKey: ['sourceExtensions'] })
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
                      sx={{ minWidth: 0, mr: 5 }}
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
                                display: { xs: 'none', sm: 'inline-flex' },
                              }}
                            />
                          )}
                        </Box>
                      }
                      secondary={
                        <Typography
                          variant="body2"
                          component="span"
                          noWrap
                          title={source.source_link}
                          sx={{ color: theme.palette.text.secondary, display: 'block', maxWidth: '100%', overflow: 'hidden', textOverflow: 'ellipsis', whiteSpace: 'nowrap' }}
                        >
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
                          info.configured ? undefined : (
                            <Typography variant="body2" sx={{ color: theme.palette.warning.main }}>
                              Not configured
                            </Typography>
                          )
                        }
                      />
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
          Share reading history and library changes with your other devices over the local network.
        </Typography>

        <Box sx={{ border: `1px solid ${theme.palette.divider}`, borderRadius: 1, p: 2, mb: 2 }}>
          <Box sx={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 1 }}>
            <Box sx={{ minWidth: 0 }}>
              <Typography variant="body1" sx={{ color: theme.palette.text.primary, fontWeight: 600 }}>
                Start sync
              </Typography>
              <Typography variant="caption" sx={{ color: theme.palette.text.secondary, display: 'block' }}>
                {syncEnabled
                  ? 'Hosting on your local network'
                  : 'Host this library so your other devices can connect and sync'}
              </Typography>
            </Box>
            <Box sx={{ display: 'flex', gap: 1, alignItems: 'center', flexWrap: 'wrap' }}>
              {!syncEnabled && (
                <TextField
                  label="Port (0 = automatic)"
                  type="number"
                  size="small"
                  value={syncPort}
                  onChange={(e) => setSyncPort(e.target.value)}
                  inputProps={{ min: 0, max: 65535 }}
                  sx={{ width: 150 }}
                />
              )}
              <Button
                variant="outlined"
                disabled={syncBusy}
                onClick={() => {
                  if (syncEnabled) void stopSyncHost()
                  else void startSyncHost(syncPort)
                }}
              >
                {syncBusy ? <CircularProgress size={20} /> : syncEnabled ? 'Stop' : 'Start sync'}
              </Button>
            </Box>
          </Box>

          {syncEnabled && (
            <Box sx={{ mt: 2, display: 'flex', flexDirection: 'column', gap: 0.5 }}>
              <Typography variant="body2" sx={{ color: theme.palette.text.secondary, wordBreak: 'break-all' }}>
                Host link: {syncHostUrl || syncStatus?.host_url || `${syncStatus?.host_port ?? syncPort}`}
              </Typography>
              <Typography variant="body2" sx={{ color: theme.palette.text.secondary }}>
                Pairing code: <Box component="span" sx={{ color: theme.palette.primary.main, fontWeight: 700, letterSpacing: 2 }}>{syncPairingCode || syncStatus?.pairing_code || '------'}</Box>
              </Typography>
              <Typography variant="caption" sx={{ color: theme.palette.text.disabled }}>
                On your other device, open Settings &gt; Sources &gt; Connect and enter this link and code. Only devices on the same network can reach it.
              </Typography>
            </Box>
          )}
        </Box>

        <Box sx={{ border: `1px solid ${theme.palette.divider}`, borderRadius: 1, p: 2, mb: 2 }}>
          <Typography variant="body1" sx={{ color: theme.palette.text.primary, fontWeight: 600 }}>
            Connect
          </Typography>
          <Typography variant="caption" sx={{ color: theme.palette.text.secondary, display: 'block', mb: 1.5 }}>
            Connect to a device that is hosting sync and exchange data now.
          </Typography>
          <Box sx={{ display: 'flex', gap: 1, alignItems: 'center', flexWrap: 'wrap' }}>
            <TextField
              label="Host address"
              size="small"
              placeholder="192.168.1.10:8443"
              value={connectAddress}
              onChange={(e) => setConnectAddress(e.target.value)}
              sx={{ flex: 1, minWidth: 180 }}
            />
            <TextField
              label="Pairing code"
              size="small"
              placeholder="123456"
              type="number"
              value={connectCode}
              onChange={(e) => setConnectCode(e.target.value.replace(/\D/g, '').slice(0, 6))}
              sx={{ width: 130 }}
            />
            <Button
              variant="outlined"
              disabled={connectBusy || !connectAddress.trim() || connectCode.trim().length !== 6}
              onClick={() => void connectToHost()}
            >
              {connectBusy ? <CircularProgress size={20} /> : 'Connect'}
            </Button>
          </Box>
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

      <MediaServerForm />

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
            select
            margin="dense"
            label="Source Type"
            fullWidth
            value={sourceType}
            onChange={(e) => setSourceType(e.target.value as 'manifest' | 'aidoku' | 'lnreader')}
            sx={{ mb: 2 }}
          >
            <MenuItem value="manifest">Manifest / Compatibility</MenuItem>
            <MenuItem value="aidoku">Aidoku</MenuItem>
            <MenuItem value="lnreader">LNReader</MenuItem>
          </TextField>
          {sourceType === 'manifest' ? (
            <>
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
            </>
          ) : sourceType === 'aidoku' ? (
            <TextField
              autoFocus
              margin="dense"
              label="Aidoku source list URL"
              type="url"
              fullWidth
              value={aidokuUrl}
              onChange={(e) => setAidokuUrl(e.target.value)}
              placeholder="https://example.com/index.json"
              sx={{ mb: 2 }}
            />
          ) : (
            <TextField
              autoFocus
              margin="dense"
              label="LNReader plugin list URL or GitHub repo"
              type="url"
              fullWidth
              value={lnUrl}
              onChange={(e) => setLnUrl(e.target.value)}
              placeholder="https://raw.githubusercontent.com/LNReader/lnreader-plugins/plugins/v3.0.0/.dist/plugins.min.json"
              sx={{ mb: 2 }}
            />
          )}
        </DialogContent>
        <DialogActions sx={{ p: 2, gap: 1 }}>
          <Button
            onClick={() => {
              setOpenAddDialog(false)
              resetExternalForm()
            }}
            sx={{
              color: theme.palette.text.secondary,
              '&:hover': { color: theme.palette.text.primary },
            }}
          >
            Cancel
          </Button>
          {sourceType === 'manifest' ? (
            <Button
              onClick={handleAddSource}
              variant="outlined"
              disabled={saving || !newSourceName.trim() || !newSourceLink.trim()}
            >
              {saving ? <CircularProgress size={24} sx={{ color: 'white' }} /> : 'Add'}
            </Button>
          ) : (
            <Button
              onClick={handleAddExternalSource}
              variant="outlined"
              disabled={saving || (sourceType === 'aidoku' ? !aidokuUrl.trim() : !lnUrl.trim())}
            >
              {saving ? <CircularProgress size={24} sx={{ color: 'white' }} /> : 'Add'}
            </Button>
          )}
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