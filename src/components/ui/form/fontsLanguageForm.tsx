import { useTranslation } from 'react-i18next';
import {
  Paper,
  Typography,
  FormControl,
  InputLabel,
  Select,
  MenuItem,
  useTheme,
} from '@mui/material';
import { useAppSettings } from '~/context';
import { AppFont, FONT_FAMILIES } from '~/components/theme/overrides';
import { LANGUAGES, SupportedLanguage } from '~/i18n';

export function FontsLanguageForm() {
  const { t } = useTranslation();
  const theme = useTheme();
  const { font, setFont, language, setLanguage } = useAppSettings();

  return (
    <Paper
      elevation={0}
      sx={{
        p: 3,
        bgcolor: theme.palette.glass.main,
        backdropFilter: 'blur(18px) saturate(140%)',
        borderRadius: 2,
        border: `1px solid ${theme.palette.divider}`,
      }}
    >
      <Typography variant="h5" sx={{ color: theme.palette.text.primary, fontWeight: 'bold', mb: 1 }}>
        {t('fonts_language.title')}
      </Typography>

      <FormControl fullWidth sx={{ mb: 4 }}>
        <InputLabel sx={{ mb: 1 }}>{t('fonts_language.font_title')}</InputLabel>
        <Select
          value={font}
          label={t('fonts_language.font_title')}
          onChange={(e) => setFont(e.target.value as AppFont)}
          sx={{ width: 'auto' }}
        >
          {Object.entries(FONT_FAMILIES).map(([key, value]) => {
            const fontKey = key as AppFont;
            const fontLabel =
              fontKey === 'cosmic_neue'
                ? t('fonts_language.font_cosmic_neue')
                : fontKey === 'arial'
                  ? t('fonts_language.font_arial')
                  : fontKey === 'open_dyslexic'
                    ? 'Open Dyslexic'
                    : fontKey === 'lexend'
                      ? 'Lexend'
                      : 'Atkinson Hyperlegible';
            return (
              <MenuItem key={key} value={fontKey} sx={{ fontFamily: value }}>
                {fontLabel}
              </MenuItem>
            );
          })}
        </Select>
        <Typography variant="caption" sx={{ color: theme.palette.text.secondary, mt: 1 }}>
          {t('fonts_language.font_desc')}
        </Typography>
      </FormControl>

      <FormControl fullWidth>
        <InputLabel sx={{ mb: 1 }}>{t('fonts_language.language_title')}</InputLabel>
        <Select
          value={language}
          label={t('fonts_language.language_title')}
          onChange={(e) => setLanguage(e.target.value as SupportedLanguage)}
          sx={{ width: 'auto' }}
        >
          {LANGUAGES.map((lng) => (
            <MenuItem key={lng.code} value={lng.code}>
              {lng.label}
            </MenuItem>
          ))}
        </Select>
        <Typography variant="caption" sx={{ color: theme.palette.text.secondary, mt: 1 }}>
          {t('fonts_language.language_desc')}
        </Typography>
      </FormControl>
    </Paper>
  );
}
