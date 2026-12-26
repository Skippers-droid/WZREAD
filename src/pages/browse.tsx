import { useEffect, useState, lazy, Suspense } from 'react';
import {
  Box,
  CssBaseline,
  Paper,
  Container,
  IconButton,
  Tabs,
  Tab,
  Typography,
  useTheme,
  Dialog,
  DialogTitle,
  DialogContent,
  DialogActions,
  Button,
  CircularProgress,
} from '@mui/material';
import SearchIcon from '@mui/icons-material/Search';
import SourceIcon from '@mui/icons-material/Source';
import ExtensionIcon from '@mui/icons-material/Extension';
import UpdateIcon from '@mui/icons-material/Update';
import HistoryIcon from '@mui/icons-material/History';
import { invoke } from '@tauri-apps/api/core';
import { SearchModal, ExtensionsTab, SourcesTab, fetchComicsWithTags } from '~/components';
import { Updates } from './updates';
const History = lazy(() => import('./history').then(m => ({ default: m.History })));

const WELCOME_DISMISSED_KEY = 'welcome_browse_shown';

export function Browse() {
  const theme = useTheme();
  const [searchOpen, setSearchOpen] = useState(false);
  const [tabValue, setTabValue] = useState(0);
  const [showWelcome, setShowWelcome] = useState(false);
  const [storageDir, setStorageDir] = useState('');

  useEffect(() => {
    let active = true;
    const load = async () => {
      const dismissed = window.localStorage.getItem(WELCOME_DISMISSED_KEY) === '1';
      if (dismissed) return;
      try {
        const data = await fetchComicsWithTags();
        if (!active) return;
        const tags = (data?.tags ?? []).filter((t: string) => t !== 'Latest' && t !== 'Trending');
        if (tags.length > 0) return;
        const dir = await invoke<string>('get_storage_dir');
        if (active) {
          setStorageDir(dir || '');
          setShowWelcome(true);
        }
      } catch (err) {
        console.error('Failed to check library:', err);
      }
    };
    void load();
    return () => {
      active = false;
    };
  }, []);

  const dismissWelcome = async () => {
    window.localStorage.setItem(WELCOME_DISMISSED_KEY, '1');
    setShowWelcome(false);
    try {
      await invoke('finish_onboarding');
    } catch (err) {
      console.error('Failed to finalize onboarding:', err);
    }
  };

  const handleTabChange = (_event: React.SyntheticEvent, newValue: number) => {
    setTabValue(newValue);
  };

  return (
    <Box sx={{ flexGrow: 1, overflow: 'hidden', bgcolor: 'transparent' }}>
      <CssBaseline />

      <Box component="main" sx={{ flexGrow: 1, overflow: 'hidden', bgcolor: 'transparent' }}>
        <Container maxWidth={false} sx={{ height: '100%', overflow: 'hidden', bgcolor: 'transparent' }}>
          <Paper
            elevation={0}
            square
            sx={{
              height: '100%',
              display: 'flex',
              flexDirection: 'column',
              overflow: 'hidden',
              borderRadius: 0,
              bgcolor: 'transparent',
              backgroundImage: 'none',
              boxShadow: 'none',
            }}
          >
            <Box
              sx={{
                display: 'flex',
                alignItems: 'center',
                justifyContent: 'center',
                gap: 1,
                px: { xs: 1.5, sm: 3 },
                py: 3,
                bgcolor: 'transparent',
              }}
            >
              <Typography variant="h6" sx={{ fontWeight: 'bold', textAlign: 'center' }}>
                Browse
              </Typography>
              <IconButton
                onClick={() => setSearchOpen(true)}
                size="small"
                sx={{ bgcolor: 'transparent' }}
              >
                <SearchIcon fontSize="small" />
              </IconButton>
            </Box>

            <Box
              sx={{
                display: 'flex',
                justifyContent: 'center',
                px: 0,
                borderBottom: 1,
                borderColor: theme.palette.divider,
                bgcolor: 'transparent',
              }}
            >
              <Tabs
                value={tabValue}
                onChange={handleTabChange}
                variant="scrollable"
                scrollButtons="auto"
                sx={{
                  bgcolor: 'transparent',
                  '& .MuiTab-root': {
                    color: theme.palette.text.secondary,
                    '&.Mui-selected': {
                      color: theme.palette.text.primary,
                    },
                    minWidth: { xs: 80, sm: 120 },
                    padding: { xs: '0 8px', sm: '0 16px' },
                  },
                  '& .MuiTabs-indicator': {
                    backgroundColor: theme.palette.text.primary,
                  },
                }}
              >
                <Tab icon={<SourceIcon fontSize="small" />} label="Sources" />
                <Tab icon={<ExtensionIcon fontSize="small" />} label="Extensions" />
                <Tab icon={<UpdateIcon fontSize="small" />} label="Updates" />
                <Tab icon={<HistoryIcon fontSize="small" />} label="History" />
              </Tabs>
            </Box>

            <Box
              sx={{
                flex: 1,
                overflow: 'auto',
                p: { xs: 1, sm: 3 },
                bgcolor: 'transparent',
              }}
            >
              {tabValue === 0 ? (
                <SourcesTab />
              ) : tabValue === 1 ? (
                <ExtensionsTab />
              ) : tabValue === 2 ? (
                <Updates />
              ) : (
<Suspense fallback={<Box sx={{ display: 'flex', justifyContent: 'center', alignItems: 'center', minHeight: 200 }}><CircularProgress sx={{ color: theme.palette.primary.main }} /></Box>}><History /></Suspense>
              )}
            </Box>
          </Paper>
        </Container>
      </Box>

      <SearchModal open={searchOpen} onClose={() => setSearchOpen(false)} />

      <Dialog
        open={showWelcome}
        onClose={dismissWelcome}
        maxWidth="sm"
        fullWidth
      >
        <DialogTitle sx={{ fontWeight: 'bold' }}>
          Welcome to WZRead
        </DialogTitle>
        <DialogContent>
          <Typography variant="body1" sx={{ mb: 2 }}>
            Your library is ready at <b>{storageDir || 'storage folder'}</b>. You can add supported extensions in Settings, or place EPUB files in library/comics, library/novels, or library/anime subfolders and they will appear in your tags automatically.
          </Typography>
        </DialogContent>
        <DialogActions sx={{ justifyContent: 'flex-end' }}>
          <Button onClick={dismissWelcome} color="inherit">
            Got it
          </Button>
        </DialogActions>
      </Dialog>
    </Box>
  );
}