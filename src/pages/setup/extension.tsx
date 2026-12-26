import { useState } from 'react';
import {
  Box,
  Typography,
  Button,
  Card,
  CardContent,
  CircularProgress,
  Alert,
  useTheme,
} from '@mui/material';
import { useTranslation } from 'react-i18next';
import { invokeEvent } from '~/components';

interface ExtensionSetupPageProps {
  onComplete: () => void;
  onBack?: () => void;
}

export function ExtensionSetupPage({ onComplete, onBack }: ExtensionSetupPageProps) {
  const { t } = useTranslation();
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const theme = useTheme();

  const handleFinish = async () => {
    if (saving) return;
    setSaving(true);
    setError(null);
    try {
      await invokeEvent('set_setting', { key: 'app_initialized', value: 'true' });
      setSaving(false);
      onComplete();
    } catch (err: any) {
      setError(err.message || 'Failed to finish setup');
      setSaving(false);
    }
  };

  return (
    <Box sx={{ display: 'flex', flexDirection: 'column', height: '100vh', p: 0, bgcolor: theme.palette.background.default }}>
      <Card sx={{ mx: 'auto', maxWidth: '700px', mt: 8, height: 'auto', borderRadius: 2, overflow: 'hidden', display: 'flex', flexDirection: 'column', bgcolor: 'background.paper', boxShadow: theme.customShadows?.lg || '0 8px 32px rgba(0,0,0,0.4)' }}>
        <CardContent sx={{ p: 4, flex: 1, overflowY: 'auto' }}>
          <Typography variant="h5" sx={{ color: 'text.primary', mb: 1, fontWeight: 700 }}>
            {t('setup.complete_title')}
          </Typography>
          <Typography variant="body2" sx={{ color: 'text.secondary', mb: 3 }}>
            {t('setup.complete_subtitle')}
          </Typography>

          {error && (
            <Alert severity="error" sx={{ mb: 2 }}>
              {error}
            </Alert>
          )}

          <Box sx={{ p: 3, bgcolor: theme.palette.background.paper, borderRadius: 2, border: `1px solid ${theme.palette.divider}` }}>
            <Typography variant="body1" sx={{ color: 'text.primary', mb: 2 }}>
              {t('setup.local_library_info')}
            </Typography>
            <Typography variant="body2" sx={{ color: 'text.secondary', mb: 2 }}>
              {t('setup.local_library_desc')}
            </Typography>
          </Box>
        </CardContent>

        <Box sx={{ p: 2, display: 'flex', justifyContent: 'space-between', alignItems: 'center', background: theme.palette.background.paper, borderTop: '1px solid', borderColor: 'divider' }}>
          <Box sx={{ display: 'flex', gap: 1 }}>
            {onBack ? (
              <Button variant="text" onClick={onBack} disabled={saving}>
                {t('common.back')}
              </Button>
            ) : null}
          </Box>
          <Button
            variant="outlined"
            onClick={handleFinish}
            disabled={saving}
            sx={{ borderRadius: 2, px: 4, py: 1 }}
          >
            {saving ? <CircularProgress size={20} sx={{ mr: 1 }} /> : t('setup.finish')}
          </Button>
        </Box>
      </Card>
    </Box>
  );
}
