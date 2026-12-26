import { useState } from 'react';
import { Box, Button, Card, CardContent, CircularProgress, Alert, List, ListItem, ListItemButton, ListItemIcon, ListItemText, Typography, TextField, useTheme } from '@mui/material';
import { useTranslation } from 'react-i18next';
import { invokeEvent } from '~/components';
import i18n, { LANGUAGES, SupportedLanguage } from '~/i18n';
import CheckCircleIcon from '@mui/icons-material/CheckCircle';

interface LanguageSetupPageProps {
  onComplete: () => void;
  onBack?: () => void;
}

export function LanguageSetupPage({ onComplete, onBack }: LanguageSetupPageProps) {
  const { t } = useTranslation();
  const theme = useTheme();
  const [language, setLanguage] = useState<SupportedLanguage>('en');
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [searchQuery, setSearchQuery] = useState('');

  const filteredLanguages = LANGUAGES.filter((lng) =>
    lng.label.toLowerCase().includes(searchQuery.toLowerCase()) ||
    lng.name.toLowerCase().includes(searchQuery.toLowerCase())
  );

  const handleSave = async () => {
    setSaving(true);
    setError(null);
    try {
      await invokeEvent<void>('set_setting', { key: 'app_language', value: language });
      await invokeEvent<void>('set_setting', { key: 'app_initialized', value: 'false' });
      i18n.changeLanguage(language);
      document.documentElement.lang = language;
      onComplete();
    } catch (err: any) {
      setError(err.message || 'Failed to save language');
      setSaving(false);
    }
  };

  return (
    <Box sx={{ display: 'flex', flexDirection: 'column', height: '100vh', p: 0, bgcolor: theme.palette.background.default }}>
      <Card sx={{ mx: 'auto', maxWidth: '600px', mt: 8, height: 'auto', borderRadius: 2, overflow: 'hidden', display: 'flex', flexDirection: 'column', bgcolor: 'background.paper', boxShadow: theme.customShadows?.lg || '0 8px 32px rgba(0,0,0,0.4)' }}>
        <CardContent sx={{ p: 3, flex: 1, overflowY: 'auto' }}>
          <Typography variant="h5" sx={{ color: 'text.primary', mb: 1, fontWeight: 700 }}>
            {t('setup.language_title')}
          </Typography>
          <Typography variant="body2" sx={{ color: 'text.secondary', mb: 3 }}>
            {t('setup.language_subtitle')}
          </Typography>
          {error && (
            <Alert severity="error" sx={{ mb: 2 }}>
              {error}
            </Alert>
          )}
          <TextField
            fullWidth
            label={t('setup.search_language')}
            value={searchQuery}
            onChange={(e) => setSearchQuery(e.target.value)}
            size="small"
          />
          <List sx={{ maxHeight: '60vh', overflowY: 'auto' }}>
            {filteredLanguages.map((lng) => (
              <ListItem key={lng.code} disablePadding sx={{ mb: 0.5 }}>
                <ListItemButton
                  selected={language === lng.code}
                  onClick={() => setLanguage(lng.code as SupportedLanguage)}
                  sx={{
                    borderRadius: 2,
                    bgcolor: language === lng.code ? 'rgba(255,255,255,0.08)' : 'transparent',
                    '&:hover': {
                      bgcolor: language === lng.code ? 'rgba(255,255,255,0.12)' : 'rgba(255,255,255,0.04)',
                    },
                  }}
                >
                  <ListItemIcon>
                    {language === lng.code ? <CheckCircleIcon /> : <span />}
                  </ListItemIcon>
                  <ListItemText primary={lng.label} secondary={lng.name} />
                </ListItemButton>
              </ListItem>
            ))}
          </List>
        </CardContent>
        <Box sx={{ p: 2, display: 'flex', justifyContent: 'space-between', background: theme.palette.background.paper, borderTop: '1px solid', borderColor: 'divider' }}>
          {onBack ? (
            <Button variant="text" onClick={onBack} disabled={saving}>
              {t('common.back')}
            </Button>
          ) : <span />}
          <Button
            variant="contained"
            onClick={handleSave}
            disabled={saving || !language}
            sx={{
              borderRadius: 2,
              px: 4,
              py: 1,
              backgroundColor: theme.palette.primary.main,
              '&:hover': {
                bgcolor: theme.palette.primary.dark,
              },
              '&:disabled': {
                bgcolor: 'action.disabled',
                color: 'text.disabled',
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