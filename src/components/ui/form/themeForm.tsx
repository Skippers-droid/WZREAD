import { useState, useEffect } from 'react';
import { useTranslation } from 'react-i18next';
import {
  Box,
  Paper,
  Typography,
  Button,
  Grid,
  Card,
  CardActionArea,
  Dialog,
  DialogTitle,
  DialogContent,
  DialogActions,
  Snackbar,
  Alert,
  CircularProgress,
  useTheme,
} from '@mui/material';
import CheckCircleIcon from '@mui/icons-material/CheckCircle';
import RefreshIcon from '@mui/icons-material/Refresh';
import { useThemes } from '~/components';
import type { Theme } from '~/components/types/api';
import {
  PERMISSION_LABELS,
  grantPack,
  hasPackGrant,
  isSafeMode,
  themeLevel,
} from '~/components/theme/pack';
import { useAppSettings } from '~/context';

interface ThemeFormProps {
  onThemeChange?: () => void;
}

export function ThemeForm({ onThemeChange }: ThemeFormProps) {
  const { t } = useTranslation();
  const theme = useTheme();
  const [themeDialogOpen, setThemeDialogOpen] = useState(false);
    const [pendingHighTheme, setPendingHighTheme] = useState<Theme | null>(null);
    const [safeMode, setSafeMode] = useState(false);
    const [snackbar, setSnackbar] = useState<{ open: boolean; message: string; severity: 'success' | 'error' }>({
      open: false,
      message: '',
      severity: 'success',
    });

    const { themes, activeThemeFolder, loading, loadThemes } = useThemes();
    const { setActiveTheme, customThemeDir, setCustomThemeDir } = useAppSettings();

    useEffect(() => {
      loadThemes();
      isSafeMode().then(setSafeMode).catch(() => {});
    }, [loadThemes]);

  const handleClearThemeFolder = async () => {
    setCustomThemeDir(null);
    await loadThemes();
    setSnackbar({
      open: true,
      message: t('theme.folder_cleared'),
      severity: 'success',
    });
  };

  const handleRefreshThemes = async () => {
    await loadThemes();
    setSnackbar({
      open: true,
      message: t('theme.refreshed'),
      severity: 'success',
    });
  };

  const activateThemeNow = async (folder: string) => {
      try {
        await setActiveTheme(folder);
        setSnackbar({
          open: true,
          message: t('theme.activated'),
          severity: 'success',
        });
        setThemeDialogOpen(false);
        await loadThemes();
        if (onThemeChange) onThemeChange();
      } catch (error) {
        setSnackbar({
          open: true,
          message: (error as Error).message || t('theme.activate_failed'),
          severity: 'error',
        });
      }
    };

    const handleActivateTheme = async (folder: string) => {
      const target = themes.find((t) => t.folder === folder);
      if (target && target.custom && themeLevel(target) === 'high' && !hasPackGrant(target)) {
        setPendingHighTheme(target);
        return;
      }
      await activateThemeNow(folder);
    };

    const confirmHighTheme = async () => {
      if (!pendingHighTheme) return;
      grantPack(pendingHighTheme);
      const folder = pendingHighTheme.folder;
      setPendingHighTheme(null);
      await activateThemeNow(folder);
    };

  const closeSnackbar = () => {
    setSnackbar({ ...snackbar, open: false });
  };

  const activeTheme = themes.find(t => t.folder === activeThemeFolder);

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
          <Box>
            <Typography variant="h5" sx={{ color: theme.palette.text.primary, fontWeight: 'bold' }}>
              {t('theme.title')}
            </Typography>
            <Typography variant="body2" sx={{ color: theme.palette.text.secondary }}>
              {activeThemeFolder ? t('theme.active', { name: activeTheme?.name || activeThemeFolder }) : t('theme.default')}
            </Typography>
          </Box>
          <Button
                      variant="outlined"
                      onClick={() => setThemeDialogOpen(true)}
                    >
                      {t('theme.change')}
                    </Button>
                  </Box>

                  {safeMode && (
                    <Alert severity="warning" sx={{ mb: 2 }}>
                      Safe mode is active: theme packs are disabled. Restart without --safe-mode to enable them.
                    </Alert>
                  )}

        <Box
          sx={{
            mt: 2,
            pt: 2,
            borderTop: `1px solid ${theme.palette.divider}`,
          }}
        >
          <Typography variant="subtitle2" sx={{ color: theme.palette.text.primary, fontWeight: 'bold', mb: 0.5 }}>
            {t('theme.custom_folder')}
          </Typography>
          <Typography
            variant="body2"
            sx={{
              color: theme.palette.text.secondary,
              wordBreak: 'break-all',
              mb: 0.5,
            }}
          >
            {customThemeDir || t('theme.no_custom_folder')}
          </Typography>
          <Typography variant="caption" sx={{ color: theme.palette.text.disabled, display: 'block', mb: 1.5 }}>
            {t('theme.custom_folder_desc')}
          </Typography>
          <Box sx={{ display: 'flex', gap: 1, flexWrap: 'wrap' }}>
            <Button
              variant="outlined"
              size="small"
              startIcon={<RefreshIcon />}
              onClick={handleRefreshThemes}
              disabled={loading}
              sx={{ textTransform: 'none' }}
            >
              {t('theme.refresh')}
            </Button>
            {customThemeDir && (
              <Button
                variant="text"
                size="small"
                color="error"
                onClick={handleClearThemeFolder}
                sx={{ textTransform: 'none' }}
              >
                {t('theme.clear')}
              </Button>
            )}
          </Box>
        </Box>
      </Paper>

      <Dialog
        open={themeDialogOpen}
        onClose={() => setThemeDialogOpen(false)}
        maxWidth="md"
        fullWidth
        PaperProps={{
          sx: {
            bgcolor: theme.palette.glass.main,
            backdropFilter: 'blur(20px)',
            borderRadius: 2,
            border: `1px solid ${theme.palette.divider}`,
            maxHeight: '80vh',
          }
        }}
      >
        <DialogTitle sx={{ color: theme.palette.text.primary, fontWeight: 'bold' }}>
          {t('theme.select')}
        </DialogTitle>
        <DialogContent>
          {loading ? (
            <Box sx={{ display: 'flex', justifyContent: 'center', py: 4 }}>
              <CircularProgress sx={{ color: theme.palette.primary.main }} />
            </Box>
          ) : (
            <Grid container spacing={2} sx={{ mt: 1 }}>
              {themes.map((themeItem) => (
                <Grid item xs={12} sm={6} md={4} key={themeItem.folder}>
                  <Card
                    sx={{
                      bgcolor: theme.palette.glass.main, backdropFilter: 'blur(18px) saturate(140%)',
                      borderRadius: 2,
                      border: `1px solid ${theme.palette.divider}`,
                      transition: 'all 0.2s ease',
                      '&:hover': {
                        transform: 'translateY(-4px)',
                        boxShadow: theme.customShadows?.lg || '0 8px 24px rgba(0,0,0,0.3)',
                        borderColor: theme.palette.divider,
                      },
                      position: 'relative',
                    }}
                  >
                    <CardActionArea
                      onClick={() => handleActivateTheme(themeItem.folder)}
                      sx={{ p: 2 }}
                    >
                      {activeThemeFolder === themeItem.folder && (
                        <CheckCircleIcon
                          sx={{
                            position: 'absolute',
                            top: 8,
                            right: 8,
                            color: theme.palette.primary.main,
                            fontSize: 20,
                          }}
                        />
                      )}
                      <Box sx={{ display: 'flex', alignItems: 'center', gap: 1, mb: 1, flexWrap: 'wrap' }}>
                        <Typography variant="body1" sx={{ color: theme.palette.text.primary, fontWeight: 'medium' }}>
                          {themeItem.name}
                        </Typography>
                        {themeItem.custom && (
                                                  <Box
                                                    component="span"
                                                    sx={{
                                                      fontSize: '0.65rem',
                                                      px: 0.75,
                                                      py: 0.25,
                                                      borderRadius: 1,
                                                      color: theme.palette.primary.main,
                                                      bgcolor: `${theme.palette.primary.main}22`,
                                                    }}
                                                  >
                                                    {t('theme.custom_badge')}
                                                  </Box>
                                                )}
                                                {themeItem.custom && themeLevel(themeItem) !== 'basic' && (
                                                  <Box
                                                    component="span"
                                                    sx={{
                                                      fontSize: '0.65rem',
                                                      px: 0.75,
                                                      py: 0.25,
                                                      borderRadius: 1,
                                                      color: theme.palette.text.secondary,
                                                      bgcolor: `${theme.palette.text.secondary}22`,
                                                      textTransform: 'uppercase',
                                                    }}
                                                  >
                                                    {themeLevel(themeItem)}
                                                  </Box>
                                                )}
                      </Box>
                      {themeItem.description && (
                        <Typography
                          variant="caption"
                          sx={{ color: theme.palette.text.disabled, display: 'block', mt: 1 }}
                        >
                          {themeItem.description}
                        </Typography>
                      )}
                    </CardActionArea>
                  </Card>
                </Grid>
              ))}
            </Grid>
          )}
        </DialogContent>
        <DialogActions sx={{ p: 2, justifyContent: 'space-between' }}>
          <Button
            startIcon={<RefreshIcon />}
            onClick={handleRefreshThemes}
            disabled={loading}
            sx={{
              color: theme.palette.text.secondary,
              '&:hover': { color: theme.palette.text.primary },
              textTransform: 'none',
            }}
          >
            {t('theme.refresh')}
          </Button>
          <Button
            onClick={() => setThemeDialogOpen(false)}
            sx={{
              color: theme.palette.text.secondary,
              '&:hover': { color: theme.palette.text.primary },
              textTransform: 'none',
            }}
          >
            {t('common.close')}
          </Button>
        </DialogActions>
      </Dialog>

            <Dialog
              open={!!pendingHighTheme}
              onClose={() => setPendingHighTheme(null)}
              maxWidth="sm"
              fullWidth
            >
              <DialogTitle>Enable high-level theme "{pendingHighTheme?.name}"?</DialogTitle>
              <DialogContent>
                <Typography variant="body2" sx={{ color: theme.palette.text.secondary, mb: 1.5 }}>
                  This theme runs scripts in a sandboxed frame and can request:
                </Typography>
                {(pendingHighTheme?.permissions?.length ?? 0) === 0 ? (
                  <Typography variant="body2" sx={{ color: theme.palette.text.secondary }}>
                    No permissions. It can only draw inside its own slots.
                  </Typography>
                ) : (
                  <Box component="ul" sx={{ m: 0, pl: 2.5 }}>
                    {(pendingHighTheme?.permissions ?? []).map((perm) => (
                      <Box component="li" key={perm} sx={{ color: theme.palette.text.primary, mb: 0.5 }}>
                        <Typography variant="body2">{PERMISSION_LABELS[perm] || perm}</Typography>
                      </Box>
                    ))}
                  </Box>
                )}
              </DialogContent>
              <DialogActions>
                <Button onClick={() => setPendingHighTheme(null)}>Cancel</Button>
                <Button variant="contained" onClick={() => void confirmHighTheme()}>
                  Enable theme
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
  );
}
