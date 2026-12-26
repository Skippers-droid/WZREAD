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
import FolderOpenIcon from '@mui/icons-material/FolderOpen';
import RefreshIcon from '@mui/icons-material/Refresh';
import { invoke } from '@tauri-apps/api/core';
import { listCustomThemesInDirectory, useThemes } from '~/components';
import { useAppSettings } from '~/context';

interface ThemeFormProps {
  onThemeChange?: () => void;
}

export function ThemeForm({ onThemeChange }: ThemeFormProps) {
  const { t } = useTranslation();
  const theme = useTheme();
  const [themeDialogOpen, setThemeDialogOpen] = useState(false);
  const [snackbar, setSnackbar] = useState<{ open: boolean; message: string; severity: 'success' | 'error' }>({
    open: false,
    message: '',
    severity: 'success',
  });

  const { themes, activeThemeFolder, loading, loadThemes } = useThemes();
  const { setActiveTheme, customThemeDir, setCustomThemeDir } = useAppSettings();
  const [pickingFolder, setPickingFolder] = useState(false);

  useEffect(() => {
    loadThemes();
  }, [loadThemes]);

  const handleChooseThemeFolder = async () => {
    try {
      setPickingFolder(true);
      const dir = await invoke<string | null>('pick_theme_folder');
      if (!dir) return;
      const foundThemes = await listCustomThemesInDirectory(dir);
      setCustomThemeDir(dir);
      await loadThemes();
      setSnackbar({
        open: true,
        message:
          foundThemes.length > 0
            ? t('theme.folder_set', { count: foundThemes.length })
            : t('theme.folder_set_empty'),
        severity: foundThemes.length > 0 ? 'success' : 'error',
      });
    } catch (error) {
      setSnackbar({
        open: true,
        message: (error as Error).message || t('theme.folder_set_failed'),
        severity: 'error',
      });
    } finally {
      setPickingFolder(false);
    }
  };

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

  const handleActivateTheme = async (folder: string) => {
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
              startIcon={pickingFolder ? <CircularProgress size={16} /> : <FolderOpenIcon />}
              onClick={handleChooseThemeFolder}
              disabled={pickingFolder}
              sx={{ textTransform: 'none' }}
            >
              {t('theme.choose_folder')}
            </Button>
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
