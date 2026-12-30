import { useState, useEffect } from 'react';
import { useTranslation } from 'react-i18next';
import { fetchSettings, setSetting, saveUserAgent } from '~/components';
import { invokeEvent } from '~/components/service/hooks/events/useAppEvents';
import { invoke } from '@tauri-apps/api/core';
import { NetworkForm } from '~/components/ui/form/networkForm';
import {
  Box,
  Paper,
  Typography,
  TextField,
  Button,
  Chip,
  Switch,
  Snackbar,
  Alert,
  useTheme,
} from '@mui/material'
import DownloadIcon from '@mui/icons-material/Download'
import DeleteIcon from '@mui/icons-material/Delete'

export function AdvanceForm() {
  const { t } = useTranslation();
  const theme = useTheme();
  const [userAgent, setUserAgent] = useState('');
  const [newUserAgent, setNewUserAgent] = useState('');
  const [verboseLog, setVerboseLog] = useState(false);
  const [hideLatest, setHideLatest] = useState(false);
  const [hideTrendings, setHideTrendings] = useState(false);
  const [suwayomiEnabled, setSuwayomiEnabled] = useState(true);
  const [rawImageStreamSize, setRawImageStreamSize] = useState(10);
  const [newRawImageSize, setNewRawImageSize] = useState('');
  const [maxFrameMb, setMaxFrameMb] = useState(24);
  const [newMaxFrameMb, setNewMaxFrameMb] = useState('');
  const [allowUncheckedSites, setAllowUncheckedSites] = useState(false);
  const [devMode, setDevMode] = useState(false);
  const [isAndroid, setIsAndroid] = useState(false);
  const [cacheCleaning, setCacheCleaning] = useState(false);
  const [loading, setLoading] = useState(true);
  const [snackbar, setSnackbar] = useState<{ open: boolean; message: string; severity: 'success' | 'error' }>({
    open: false,
    message: '',
    severity: 'success',
  });

  const loadSettings = async () => {
    try {
      setLoading(true);
      const settings = await fetchSettings();

      if (settings?.user_agent) {
        setUserAgent(settings.user_agent);
      }

      const verboseVal = settings?.verbose_log;
      setVerboseLog(verboseVal === true || verboseVal === 'true' || verboseVal === 1);

      const hideLatestVal = settings?.hide_latest_comics;
      setHideLatest(hideLatestVal === true || hideLatestVal === 'true' || hideLatestVal === 1);

      const hideTrendingsVal = settings?.hide_trendings;
      setHideTrendings(hideTrendingsVal === true || hideTrendingsVal === 'true' || hideTrendingsVal === 1);

      const rawImageVal = settings?.raw_image_stream_size_mb;
      if (rawImageVal != null) {
        const parsed = Number(rawImageVal);
        if (!isNaN(parsed)) setRawImageStreamSize(parsed);
      }

      const maxFrameVal = settings?.max_frame_bytes_mb;
      if (maxFrameVal != null) {
        const parsedFrame = Number(maxFrameVal);
        if (!isNaN(parsedFrame) && parsedFrame > 0) setMaxFrameMb(parsedFrame);
      }

      const uncheckedVal = settings?.allow_unchecked_extension_sites;
      setAllowUncheckedSites(uncheckedVal === true || uncheckedVal === 'true' || uncheckedVal === 1);

      const devVal = settings?.developer_mode;
      setDevMode(devVal === true || devVal === 'true' || devVal === 1);

      const suwayomiVal = settings?.suwayomi_enabled;
      setSuwayomiEnabled(suwayomiVal == null ? true : suwayomiVal === true || suwayomiVal === 'true' || suwayomiVal === 1);

    } catch (error) {
      console.error('Failed to load settings:', error);
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => {
    let active = true;
    const check = async () => {
      try {
        const name = await invoke<string>('platform');
        if (active) setIsAndroid(name === 'android');
      } catch {
        if (active) setIsAndroid(false);
      }
    };
    void check();
    return () => {
      active = false;
    };
  }, []);

  const saveVerboseLog = async (checked: boolean) => {
    try {
      await setSetting('verbose_log', checked);
      setVerboseLog(checked);
      setSnackbar({
        open: true,
        message: t('settings.debug_logging_changed', { status: checked ? 'enabled' : 'disabled' }),
        severity: 'success',
      });
    } catch (error) {
      setSnackbar({
        open: true,
        message: t('settings.failed_to_save'),
        severity: 'error',
      });
    }
  };

  const saveHideLatest = async (checked: boolean) => {
    try {
      await setSetting('hide_latest_comics', checked);
      setHideLatest(checked);
    } catch (error) {
      console.error('Failed to save hide latest:', error);
    }
  };

  const saveHideTrendings = async (checked: boolean) => {
    try {
      await setSetting('hide_trendings', checked);
      setHideTrendings(checked);
    } catch (error) {
      console.error('Failed to save hide trendings:', error);
    }
  };

  const saveSuwayomiEnabled = async (checked: boolean) => {
    try {
      await setSetting('suwayomi_enabled', checked);
      setSuwayomiEnabled(checked);
      setSnackbar({
        open: true,
        message: checked
          ? t('settings.suwayomi_runtime_desc')
          : t('settings.suwayomi_runtime_disabled'),
        severity: 'success',
      });
    } catch (error) {
      console.error('Failed to save Suwayomi setting:', error);
      setSnackbar({
        open: true,
        message: t('settings.failed_to_save'),
        severity: 'error',
      });
    }
  };

  const saveRawImageStreamSize = async (size: number) => {
    try {
      await setSetting('raw_image_stream_size_mb', size);
      setRawImageStreamSize(size);
      setNewRawImageSize('');
    } catch (error) {
      setSnackbar({
        open: true,
        message: t('settings.failed_to_save'),
        severity: 'error',
      });
    }
  };

  const saveMaxFrameMb = async (size: number) => {
    try {
      await setSetting('max_frame_bytes_mb', size);
      setMaxFrameMb(size);
      setNewMaxFrameMb('');
    } catch (error) {
      setSnackbar({
        open: true,
        message: t('settings.failed_to_save'),
        severity: 'error',
      });
    }
  };

  const saveAllowUncheckedSites = async (checked: boolean) => {
    try {
      await setSetting('allow_unchecked_extension_sites', checked);
      setAllowUncheckedSites(checked);
    } catch (error) {
      setSnackbar({
        open: true,
        message: t('settings.failed_to_save'),
        severity: 'error',
      });
    }
  };

  const saveDevMode = async (checked: boolean) => {
    try {
      await setSetting('developer_mode', checked);
      setDevMode(checked);
      setSnackbar({
        open: true,
        message: checked ? 'Developer mode enabled' : 'Developer mode disabled',
        severity: 'success',
      });
    } catch (error) {
      setSnackbar({
        open: true,
        message: String(error),
        severity: 'error',
      });
    }
  };

  const cleanCachedExtensions = async () => {
    if (cacheCleaning) return;
    if (!window.confirm('Delete downloaded extensions that are not registered in the database?')) return;
    setCacheCleaning(true);
    try {
      const result = await invokeEvent<{ removed: string[] }>('delete_unregistered_extensions', {});
      const removed = result?.removed ?? [];
      setSnackbar({
        open: true,
        message: removed.length > 0
          ? `Removed ${removed.length} cached extension${removed.length === 1 ? '' : 's'}: ${removed.join(', ')}`
          : 'No unregistered cached extensions found',
        severity: 'success',
      });
    } catch (error) {
      setSnackbar({
        open: true,
        message: (error as Error).message || String(error),
        severity: 'error',
      });
    } finally {
      setCacheCleaning(false);
    }
  };

  const shareCrashLogs = async () => {
    try {
      const savedPath = await invoke<string>('export_logs_to_downloads', {});
      setSnackbar({
        open: true,
        message: `${t('settings.logs_exported')}: ${savedPath}`,
        severity: 'success',
      });
    } catch (error) {
      setSnackbar({
        open: true,
        message: (error as Error).message || t('settings.failed_to_export_logs'),
        severity: 'error',
      });
    }
  };


  useEffect(() => {
    loadSettings();
  }, []);

  const handleSaveUserAgent = async () => {
    if (!newUserAgent.trim()) return;

    setUserAgent(newUserAgent.trim());

    try {
      await saveUserAgent(newUserAgent.trim());
      setSnackbar({
        open: true,
        message: t('settings.user_agent_saved'),
        severity: 'success',
      });
      await loadSettings();
    } catch (error) {
      setSnackbar({
        open: true,
        message: t('settings.failed_to_save_user_agent'),
        severity: 'error',
      });
    }
  };

  const closeSnackbar = () => {
    setSnackbar({ ...snackbar, open: false });
  };

  return (
    <>
      <Paper
        elevation={0}
        sx={{
          p: { xs: 2, sm: 3 },
          mb: { xs: 2, sm: 3 },
          bgcolor: theme.palette.glass.main, backdropFilter: 'blur(18px) saturate(140%)',
          borderRadius: 2,
          border: `1px solid ${theme.palette.divider}`,
        }}
      >
        <Typography variant="h5" sx={{ color: theme.palette.text.primary, fontWeight: 'bold', mb: { xs: 1, sm: 2 } }}>
          {t('settings.networking')}
        </Typography>

        <Typography variant="h6" sx={{ color: theme.palette.text.primary, fontWeight: 'bold', mb: 1 }}>
          {t('settings.user_agents')}
        </Typography>
        <Typography variant="body2" sx={{ color: theme.palette.text.secondary, mb: 2 }}>
          {t('settings.user_agents_desc')}
        </Typography>

        <Box sx={{ display: 'flex', gap: { xs: 1, sm: 2 }, mb: { xs: 2, sm: 3 }, flexWrap: 'wrap', alignItems: 'flex-end' }}>
          <TextField
            fullWidth
            variant="outlined"
            placeholder={t('settings.placeholder_user_agent')}
            value={newUserAgent}
            onChange={(e) => setNewUserAgent(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') {
                e.preventDefault();
                handleSaveUserAgent();
              }
            }}
            size="medium"
            sx={{
              '& .MuioutlinedInput-root': {
                color: theme.palette.text.primary,
                '& fieldset': { borderColor: theme.palette.divider },
                '&:hover fieldset': { borderColor: theme.palette.text.secondary },
                '&.Mui-focused fieldset': { borderColor: theme.palette.primary.main },
              },
              '& .MuiInputLabel-root': { color: theme.palette.text.secondary },
            }}
          />
        </Box>

        {userAgent && userAgent.trim() !== '' && newUserAgent.trim() !== '' && (
          <Alert
            severity="warning"
            sx={{ mb: 2 }}
            onClose={() => setNewUserAgent('')}
          >
            {t('settings.user_agent_exists_warning', { existing: userAgent })}
          </Alert>
        )}

        <Box sx={{ mt: 2 }}>
          {(!userAgent || userAgent.trim() === '') ? (
            <Typography variant="body2" sx={{ color: theme.palette.text.disabled }}>
              {t('settings.no_user_agent')}
            </Typography>
          ) : (
            <Box sx={{ display: 'flex', alignItems: 'center', gap: 1 }}>
              <Chip
                label={userAgent}
                onDelete={() => {
                  setUserAgent('');
                  setNewUserAgent('');
                  saveUserAgent('');
                }}
                deleteIcon={<DeleteIcon />}
                sx={{
                  color: theme.palette.text.primary,
                  bgcolor: theme.palette.action.hover,
                  borderColor: theme.palette.divider,
                  '&:hover': { bgcolor: theme.palette.action.selected },
                  '& .MuiChip-deleteIcon': { color: theme.palette.text.secondary },
                }}
                variant="outlined"
              />
            </Box>
          )}
        </Box>

      </Paper>

      <Paper
        elevation={0}
        sx={{
          p: 0,
          bgcolor: theme.palette.glass.main, backdropFilter: 'blur(18px) saturate(140%)',
          borderRadius: 2,
          border: `1px solid ${theme.palette.divider}`,
        }}
      >
        {devMode && (
          <>
            <Box sx={{ p: { xs: 1, sm: 2 }, borderBottom: `1px solid ${theme.palette.divider}` }}>
              <Box sx={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 1, mb: 0.5 }}>
                <Box sx={{ minWidth: 0, flex: 1 }}>
                  <Typography variant="body1" sx={{ color: theme.palette.text.primary, fontWeight: 600 }}>
                    {t('settings.verbose_logging')}
                  </Typography>
                </Box>
                <Switch
                  checked={verboseLog}
                  onChange={(_, checked) => {
                    setVerboseLog(checked);
                    saveVerboseLog(checked);
                  }}
                  disabled={loading}
                  sx={{ color: verboseLog ? theme.palette.primary.main : theme.palette.text.secondary }}
                />
              </Box>
            </Box>

            <Box sx={{ p: { xs: 1, sm: 2 }, borderBottom: `1px solid ${theme.palette.divider}` }}>
              <Box sx={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 1, mb: 0.5 }}>
                <Box sx={{ minWidth: 0, flex: 1 }}>
                  <Typography variant="body1" sx={{ color: theme.palette.text.primary, fontWeight: 600 }}>
                    Allow unchecked extension sites
                  </Typography>
                </Box>
                <Switch
                  checked={allowUncheckedSites}
                  onChange={(_, checked) => {
                    setAllowUncheckedSites(checked);
                    saveAllowUncheckedSites(checked);
                  }}
                  disabled={loading}
                  sx={{ color: allowUncheckedSites ? theme.palette.primary.main : theme.palette.text.secondary }}
                />
              </Box>
            </Box>
          </>
        )}

        <Box sx={{ p: { xs: 1, sm: 2 }, borderBottom: `1px solid ${theme.palette.divider}` }}>
          <Box sx={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 1, mb: 0.5 }}>
            <Box>
              <Typography variant="body1" sx={{ color: theme.palette.text.primary, fontWeight: 600 }}>
                Hide Latest Comics
              </Typography>
            </Box>
            <Switch
              checked={hideLatest}
              onChange={(_, checked) => {
                setHideLatest(checked);
                saveHideLatest(checked);
              }}
              sx={{ color: hideLatest ? theme.palette.primary.main : theme.palette.text.secondary }}
            />
          </Box>
        </Box>

        <Box sx={{ p: { xs: 1, sm: 2 } }}>
          <Box sx={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 1, mb: 0.5 }}>
            <Box>
              <Typography variant="body1" sx={{ color: theme.palette.text.primary, fontWeight: 600 }}>
                Hide Trendings
              </Typography>
            </Box>
            <Switch
              checked={hideTrendings}
              onChange={(_, checked) => {
                setHideTrendings(checked);
                saveHideTrendings(checked);
              }}
              sx={{ color: hideTrendings ? theme.palette.primary.main : theme.palette.text.secondary }}
            />
          </Box>
        </Box>

        {!isAndroid && (
          <Box sx={{ p: { xs: 1, sm: 2 } }}>
            <Box sx={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 1, mb: 0.5 }}>
              <Box>
                <Typography variant="body1" sx={{ color: theme.palette.text.primary, fontWeight: 600 }}>
                  {t('settings.suwayomi_runtime')}
                </Typography>
              </Box>
              <Box sx={{ display: 'flex', alignItems: 'center', gap: 1 }}>
                <Switch
                  checked={suwayomiEnabled}
                  onChange={(_, checked) => void saveSuwayomiEnabled(checked)}
                  disabled={loading}
                  sx={{ color: suwayomiEnabled ? theme.palette.primary.main : theme.palette.text.secondary }}
                />
              </Box>
            </Box>
          </Box>
        )}

        <Box sx={{ p: { xs: 1, sm: 2 } }}>
          <Box sx={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 1, mb: 0.5 }}>
            <Box>
              <Typography variant="body1" sx={{ color: theme.palette.text.primary, fontWeight: 600 }}>
                {t('settings.raw_image_stream_size')}
              </Typography>
            </Box>
            <Box sx={{ display: 'flex', alignItems: 'center', gap: 1 }}>
              <TextField
                type="number"
                inputProps={{ min: 1, max: 50, step: 1 }}
                value={newRawImageSize || rawImageStreamSize}
                onChange={(e) => setNewRawImageSize(e.target.value)}
                onBlur={() => {
                  const val = Number(newRawImageSize || rawImageStreamSize);
                  if (!isNaN(val) && val >= 1 && val <= 50) {
                    saveRawImageStreamSize(val);
                  }
                }}
                sx={{ width: 80 }}
                size="small"
              />
              <Typography variant="caption" sx={{ color: theme.palette.text.secondary }}>
                MB
              </Typography>
            </Box>
          </Box>
        </Box>

        <Box sx={{ p: { xs: 1, sm: 2 } }}>
          <Box sx={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 1, mb: 0.5 }}>
            <Box>
              <Typography variant="body1" sx={{ color: theme.palette.text.primary, fontWeight: 600 }}>
                WebSocket frame size limit
              </Typography>
            </Box>
            <Box sx={{ display: 'flex', alignItems: 'center' }}>
              <TextField
                type="number"
                inputProps={{ min: 1, max: 256, step: 1 }}
                value={newMaxFrameMb || maxFrameMb}
                onChange={(e) => setNewMaxFrameMb(e.target.value)}
                onBlur={() => {
                  const val = Number(newMaxFrameMb || maxFrameMb);
                  if (!isNaN(val) && val >= 1 && val <= 256) {
                    saveMaxFrameMb(val);
                  }
                }}
                sx={{ width: 80 }}
                size="small"
              />
              <Typography variant="caption" sx={{ color: theme.palette.text.secondary, ml: 1 }}>
                MB
              </Typography>
            </Box>
          </Box>
        </Box>

        {devMode && (
          <>
            <Box sx={{ p: { xs: 1, sm: 2 }, borderBottom: `1px solid ${theme.palette.divider}` }}>
              <Box sx={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 1, mb: 0.5 }}>
                <Box sx={{ minWidth: 0, flex: 1 }}>
                  <Typography variant="body1" sx={{ color: theme.palette.text.primary, fontWeight: 600 }}>
                    {t('settings.export_logs')}
                  </Typography>
                </Box>
                <Button
                  variant="outlined"
                  startIcon={<DownloadIcon />}
                  onClick={shareCrashLogs}
                  sx={{
                    color: theme.palette.text.primary,
                    '&:hover': { bgcolor: theme.palette.action.hover },
                    textTransform: 'none',
                    border: `1px solid ${theme.palette.divider}`,
                    minWidth: 100,
                  }}
                >
                  {t('common.export')}
                </Button>
              </Box>
            </Box>

            <Box sx={{ p: { xs: 1, sm: 2 } }}>
              <Typography variant="body1" sx={{ color: theme.palette.text.primary, fontWeight: 600, mt: 0.5, mb: 0.5 }}>
                Screen size
              </Typography>
            </Box>
          </>
        )}

        <Box sx={{ p: { xs: 1, sm: 2 }, borderTop: `1px solid ${theme.palette.divider}` }}>
          <Box sx={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', mb: 1, gap: 2 }}>
            <Box>
              <Typography variant="body1" sx={{ color: theme.palette.text.primary, fontWeight: 600 }}>
                Delete cached extensions
              </Typography>
            </Box>
            <Button
              variant="outlined"
              startIcon={<DeleteIcon />}
              onClick={() => void cleanCachedExtensions()}
              disabled={cacheCleaning}
              sx={{
                color: theme.palette.text.primary,
                '&:hover': { bgcolor: theme.palette.action.hover },
                textTransform: 'none',
                border: `1px solid ${theme.palette.divider}`,
                minWidth: 100,
              }}
            >
              {cacheCleaning ? 'Cleaning...' : 'Delete'}
            </Button>
          </Box>
        </Box>

        <Box sx={{ p: { xs: 1, sm: 2 } }}>
          <Box sx={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 1, mb: 0.5 }}>
            <Box>
              <Typography variant="body1" sx={{ color: theme.palette.text.primary, fontWeight: 600 }}>
                Developer mode
              </Typography>
            </Box>
            <Switch
              checked={devMode}
              onChange={(_, checked) => {
                void saveDevMode(checked);
              }}
              disabled={loading}
              sx={{ color: devMode ? theme.palette.primary.main : theme.palette.text.secondary }}
            />
          </Box>
        </Box>
      </Paper>
            <Box sx={{ mt: { xs: 2, sm: 3 } }}>
              <NetworkForm />
            </Box>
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
  );
}
