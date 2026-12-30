import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import {
  Box,
  Typography,
  Button,
  Container,
  Toolbar,
  CssBaseline,
  useTheme,
  List,
  ListItem,
  ListItemButton,
  ListItemIcon,
  ListItemText,
} from '@mui/material';
import SourceIcon from '@mui/icons-material/Source';
import PaletteIcon from '@mui/icons-material/Palette';
import FormatSizeIcon from '@mui/icons-material/FormatSize';
import ShieldIcon from '@mui/icons-material/Shield';
import ArrowBackIcon from '@mui/icons-material/ArrowBack';
import DownloadIcon from '@mui/icons-material/Download';
import ChevronRightIcon from '@mui/icons-material/ChevronRight';
import CloudDownloadIcon from '@mui/icons-material/CloudDownload';
import LogoutIcon from '@mui/icons-material/Logout';
import { SourceForm, ThemeForm, AdvanceForm, FontsLanguageForm, DownloadQueueForm, BackupRestoreForm, UnmigratedComics } from '~/components';
import { logoutAccount } from '~/api/account';
import { TagsTab } from '~/components/ui/layout/tabs/TagsTab';

type SettingsCategory =
  | 'sources'
  | 'themes_tags'
  | 'advance'
  | 'fonts_language'
  | 'downloads'
  | 'backup_migration';

interface SettingsCategoryItem {
  key: SettingsCategory;
  label: string;
  icon: JSX.Element;
}

const CATEGORIES: SettingsCategoryItem[] = [
  { key: 'sources', label: 'Sources', icon: <SourceIcon fontSize="small" /> },
  { key: 'themes_tags', label: 'Themes & Tags', icon: <PaletteIcon fontSize="small" /> },
  { key: 'advance', label: 'Advance', icon: <ShieldIcon fontSize="small" /> },
  { key: 'fonts_language', label: 'Fonts & Language', icon: <FormatSizeIcon fontSize="small" /> },
  { key: 'downloads', label: 'Downloads', icon: <DownloadIcon fontSize="small" /> },
  { key: 'backup_migration', label: 'Backup & Migration', icon: <CloudDownloadIcon fontSize="small" /> },
];

export function Settings() {
  const { t } = useTranslation();
  const theme = useTheme();
  const [activeCategory, setActiveCategory] = useState<SettingsCategory>('sources');
  const [mobileCategory, setMobileCategory] = useState<SettingsCategory | null>(null);

  const categoryContent = (
    <>
      {activeCategory === 'sources' && (
        <SourceForm />
      )}

      {activeCategory === 'themes_tags' && (
        <>
          <Typography variant="subtitle2" sx={{ color: theme.palette.text.secondary, textTransform: 'uppercase', letterSpacing: 1, mb: 1 }}>
            Themes
          </Typography>
          <ThemeForm />
          <Typography variant="subtitle2" sx={{ color: theme.palette.text.secondary, textTransform: 'uppercase', letterSpacing: 1, mb: 1, mt: 3 }}>
            Tags
          </Typography>
          <TagsTab />
        </>
      )}

      {activeCategory === 'advance' && (
        <AdvanceForm />
      )}

      {activeCategory === 'fonts_language' && (
        <FontsLanguageForm />
      )}

      {activeCategory === 'downloads' && (
        <DownloadQueueForm />
      )}

      {activeCategory === 'backup_migration' && (
        <>
          <BackupRestoreForm />
          <UnmigratedComics />
        </>
      )}
    </>
  );

  return (
      <Box data-ui="page.settings" sx={{ display: 'flex', minHeight: '100vh' }}>
        <CssBaseline />
      <Box sx={{ flexGrow: 1, p: { xs: 1, sm: 3 }, minWidth: 0 }}>
        <Toolbar />

        <Container maxWidth="xl" sx={{ display: { xs: 'block', lg: 'flex' }, gap: { xs: 0, sm: 3 }, height: { xs: 'auto', lg: '100%' }, px: { xs: 0.5, sm: 2 }, overflow: 'visible' }}>
          <Box sx={{ display: { xs: mobileCategory === null ? 'block' : 'none', lg: 'none' }, flex: 1, minWidth: 0 }}>
            <Typography variant="h6" sx={{ color: theme.palette.text.primary, fontWeight: 'bold', mb: 2 }}>
              {t('settings.title')}
            </Typography>
            <List disablePadding>
              {CATEGORIES.map((cat, index) => {
                const isActive = activeCategory === cat.key;
                return (
                  <ListItemButton
                    key={cat.key}
                    onClick={() => {
                      setActiveCategory(cat.key);
                      setMobileCategory(cat.key);
                    }}
                    sx={{
                      py: 2,
                      px: 2,
                      borderBottom: index < CATEGORIES.length - 1 ? `1px solid ${theme.palette.divider}` : 'none',
                      '&:hover': { bgcolor: theme.palette.action.hover },
                    }}
                  >
                    <ListItemIcon sx={{ minWidth: 0, mr: 1.5, color: theme.palette.text.secondary }}>
                      {cat.icon}
                    </ListItemIcon>
                    <ListItemText
                      primary={t(`settings.${cat.key}` as const)}
                      primaryTypographyProps={{
                        sx: {
                          fontWeight: isActive ? 600 : 400,
                          color: theme.palette.text.primary,
                        },
                      }}
                    />
                    <ChevronRightIcon sx={{ color: theme.palette.text.disabled }} />
                  </ListItemButton>
                );
              })}
              <ListItemButton
                onClick={() => void logoutAccount()}
                sx={{
                  py: 2,
                  px: 2,
                  '&:hover': { bgcolor: theme.palette.action.hover },
                }}
              >
                <ListItemIcon sx={{ minWidth: 0, mr: 1.5, color: theme.palette.text.secondary }}>
                  <LogoutIcon fontSize="small" />
                </ListItemIcon>
                <ListItemText
                  primary="Log out"
                  primaryTypographyProps={{
                    sx: {
                      fontWeight: 400,
                      color: theme.palette.text.primary,
                    },
                  }}
                />
              </ListItemButton>
            </List>
          </Box>

                        <Box sx={{
                          width: 220,
            flexShrink: 0,
            display: { xs: 'none', lg: 'flex' },
            flexDirection: 'column',
            gap: 1,
            p: 2,
            bgcolor: theme.palette.glass.main, backdropFilter: 'blur(18px) saturate(140%)',
            borderRadius: 2,
            border: `1px solid ${theme.palette.divider}`,
            maxHeight: 'calc(100vh - 160px)',
            overflowY: 'auto',
          }}>
            <Typography variant="h6" sx={{ color: theme.palette.text.primary, fontWeight: 'bold', mb: 2 }}>
              {t('settings.title')}
            </Typography>
            <List dense disablePadding>
              {CATEGORIES.map((cat) => {
                const isActive = activeCategory === cat.key;
                return (
                  <ListItem
                    key={cat.key}
                    sx={{
                      bgcolor: isActive ? theme.palette.action.selected : 'transparent',
                      borderRadius: 1,
                      mb: 0.5,
                      '&:hover': {
                        bgcolor: isActive ? theme.palette.action.selected : theme.palette.action.hover,
                      },
                    }}
                  >
                    <ListItemButton
                      onClick={() => setActiveCategory(cat.key)}
                      sx={{
                        py: 1.5,
                        '&:hover': { bgcolor: 'transparent' },
                        '& .MuiListItemText-primary': {
                          fontWeight: isActive ? 600 : 400,
                          color: theme.palette.text.primary,
                        },
                      }}
                    >
                      <ListItemIcon sx={{ minWidth: 0, mr: 1, color: theme.palette.text.secondary }}>
                        {cat.icon}
                      </ListItemIcon>
                      <ListItemText primary={t(`settings.${cat.key}` as const)} />
                    </ListItemButton>
                  </ListItem>
                );
              })}
              <ListItem
                sx={{
                  borderRadius: 1,
                  mb: 0.5,
                  '&:hover': { bgcolor: theme.palette.action.hover },
                }}
              >
                <ListItemButton
                  onClick={() => void logoutAccount()}
                  sx={{
                    py: 1.5,
                    '&:hover': { bgcolor: 'transparent' },
                    '& .MuiListItemText-primary': {
                      fontWeight: 400,
                      color: theme.palette.text.primary,
                    },
                  }}
                >
                  <ListItemIcon sx={{ minWidth: 0, mr: 1, color: theme.palette.text.secondary }}>
                    <LogoutIcon fontSize="small" />
                  </ListItemIcon>
                  <ListItemText primary="Log out" />
                </ListItemButton>
              </ListItem>
            </List>
          </Box>

                        <Box sx={{ flex: 1, p: { xs: 1, sm: 2 }, minWidth: 0, display: { xs: mobileCategory === null ? 'none' : 'block', lg: 'block' } }}>
            <Box sx={{ display: { xs: 'flex', lg: 'none' }, alignItems: 'center', justifyContent: 'space-between', gap: 1, mb: 1 }}>
              <Button
                startIcon={<ArrowBackIcon />}
                onClick={() => setMobileCategory(null)}
                sx={{ textTransform: 'none', color: theme.palette.text.primary, px: 1 }}
              >
                {t('common.back')}
              </Button>
              <Typography
                variant="subtitle1"
                noWrap
                sx={{ color: theme.palette.text.secondary, fontWeight: 600, textAlign: 'right', minWidth: 0 }}
              >
                {t(`settings.${activeCategory}` as const)}
              </Typography>
            </Box>
            {categoryContent}
          </Box>
        </Container>
      </Box>
    </Box>
  );
}