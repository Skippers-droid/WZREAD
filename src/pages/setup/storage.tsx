import { useState, useEffect } from 'react';
import { Box, Button, Card, CardContent, CircularProgress, Alert, Typography, useTheme } from '@mui/material';
import { useTranslation } from 'react-i18next';
import { invoke } from '@tauri-apps/api/core';
import { invokeEvent } from '~/components';
import { isTauriRuntime } from '~/api/runtime';

interface StorageSetupPageProps {
  onComplete: () => void;
  onBack?: () => void;
}

export function StorageSetupPage({ onComplete, onBack }: StorageSetupPageProps) {
  const { t } = useTranslation();
  const theme = useTheme();
  const [storageDir, setStorageDir] = useState<string | null>(null);
  const [isMobile, setIsMobile] = useState(false);
  const [isDragging, setIsDragging] = useState(false);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const detectPlatform = async () => {
      try {
        const p = await invoke<string>('platform');
        setIsMobile(p === 'android');
      } catch (err) {
        console.error('Failed to detect platform:', err);
      }
    };
    detectPlatform();
  }, []);

  useEffect(() => {
    if (isMobile) {
      const autoInit = async () => {
        try {
          const defaultDir = await invoke<string>('get_default_storage_dir');
          setStorageDir(defaultDir);
          await handleSave();
        } catch (err: any) {
          setError(err.message || 'Failed to initialize storage directory');
          setSaving(false);
        }
      };
      autoInit();
    }
  }, [isMobile]);

  const handleSave = async () => {
    setSaving(true);
    setError(null);
    try {
      await invokeEvent<void>('set_setting', { key: 'storage_dir', value: storageDir });
      await invokeEvent<void>('set_setting', { key: 'app_initialized', value: 'false' });
      onComplete();
    } catch (err: any) {
      setError(err.message || 'Failed to save storage directory');
      setSaving(false);
    }
  };

  const handlePickFolder = async () => {
    if (!isTauriRuntime()) return;
    try {
      const result = await invoke<{ uri: string; path: string } | null>(
        'pick_storage_folder'
      );
      if (result) {
        // Prefer the filesystem path when available; fall back to the content URI on Android.
        setStorageDir(result.path || result.uri);
      }
    } catch (err) {
      console.error('Failed to pick folder:', err);
    }
  };

  const handleDropEvent = (event: React.DragEvent) => {
    event.preventDefault();
    const items = event.dataTransfer.items;
    if (items && items.length > 0) {
      const item = items[0];
      if (item.kind === 'file' || item.kind === 'directory') {
        const entry = item.webkitGetAsEntry();
        if (entry && entry.isDirectory) {
          setStorageDir(entry.fullPath);
        }
      }
    }
  };

  const handleDragOver = (event: React.DragEvent) => {
    event.preventDefault();
    setIsDragging(true);
  };

  const handleDragLeave = () => setIsDragging(false);

  const handleDrop = (event: React.DragEvent) => {
    setIsDragging(false);
    handleDropEvent(event);
  };

  const showPicker = !isMobile;

  return (
    <Box sx={{ display: 'flex', flexDirection: 'column', height: '100vh', p: 0, bgcolor: theme.palette.background.default }}>
      <Card sx={{ mx: 'auto', maxWidth: '600px', mt: 8, height: 'auto', borderRadius: 2, overflow: 'hidden', display: 'flex', flexDirection: 'column', bgcolor: 'background.paper', boxShadow: theme.customShadows?.lg || '0 8px 32px rgba(0,0,0,0.4)' }}>
        <CardContent sx={{ p: 3, flex: 1, overflowY: 'auto' }}>
          <Typography variant="h5" sx={{ color: 'text.primary', mb: 1, fontWeight: 700 }}>
            {t('setup.directory_title')}
          </Typography>
          <Typography variant="body2" sx={{ color: 'text.secondary', mb: 3 }}>
            {t('setup.directory_subtitle')}
          </Typography>
          {error && (
            <Alert severity="error" sx={{ mb: 2 }}>
              {error}
            </Alert>
          )}
          {showPicker ? (
            <>
              <Box
                sx={{
                  p: 3,
                  border: '2px dashed',
                  borderColor: isDragging ? 'primary.main' : 'divider',
                  borderRadius: 2,
                  display: 'flex',
                  flexDirection: 'column',
                  alignItems: 'center',
                  justifyContent: 'center',
                  cursor: 'pointer',
                  minHeight: 140,
                  transition: 'background-color 150ms ease, border-color 150ms ease',
                  bgcolor: isDragging ? 'action.selected' : 'transparent',
                  '&:hover': {
                    bgcolor: isDragging ? 'action.selected' : 'action.hover',
                    borderColor: 'primary.main',
                  },
                }}
                onClick={handlePickFolder}
                onDrop={handleDrop}
                onDragOver={handleDragOver}
                onDragEnter={handleDragOver}
                onDragLeave={handleDragLeave}
              >
                <Typography variant="body1" sx={{ mb: 1, wordBreak: 'break-all', textAlign: 'center' }}>
                  {storageDir || t('setup.drop_directory')}
                </Typography>
                <Typography variant="caption" color="text.secondary" sx={{ textAlign: 'center' }}>
                  {isDragging ? 'Drop to select this folder' : t('setup.drop_directory_desc')}
                </Typography>
              </Box>
              <Typography variant="body2" color="text.secondary" sx={{ mt: 2, mb: 1 }}>
                {t('setup.directory_desc')}
              </Typography>
            </>
          ) : (
            <>
              <Box sx={{ p: 3, display: 'flex', flexDirection: 'column', alignItems: 'center', justifyContent: 'center', minHeight: 140, bgcolor: 'rgba(255,255,255,0.02)', borderRadius: 2, border: '1px dashed', borderColor: 'divider' }}>
                <Typography variant="body1" sx={{ mb: 1, wordBreak: 'break-all', textAlign: 'center', color: 'text.secondary' }}>
                  {storageDir || t('setup.mobile_storage_dir')}
                </Typography>
                <Typography variant="caption" color="text.secondary" sx={{ textAlign: 'center' }}>
                  {t('setup.mobile_storage_dir_desc')}
                </Typography>
              </Box>
            </>
          )}
        </CardContent>
        <Box sx={{ p: 2, display: 'flex', justifyContent: 'space-between', background: theme.palette.background.paper, borderTop: '1px solid', borderColor: 'divider' }}>
          {onBack ? (
            <Button variant="text" onClick={onBack} disabled={saving}>
              {t('common.back')}
            </Button>
          ) : <span />}
          <Button
            variant="outlined"
            onClick={handleSave}
            disabled={saving || !storageDir}
            sx={{
              borderRadius: 2,
              px: 4,
              py: 1,
              '&:disabled': {
                opacity: 0.5,
                cursor: 'not-allowed',
              },
            }}
          >
            {saving ? <CircularProgress size={20} sx={{ mr: 1 }} /> : t('setup.next')}
          </Button>
        </Box>
      </Card>
    </Box>
  );
}
