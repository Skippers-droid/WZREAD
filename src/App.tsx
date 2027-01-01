import { useState, useEffect, useCallback, Suspense, lazy } from 'react';
import { HashRouter, Routes, Route, useParams, useLocation } from 'react-router-dom';
import { ThemeProvider, useTheme } from '@mui/material/styles';
import { getStoredAccount } from './api/account';
import CssBaseline from '@mui/material/CssBaseline';
import { Home, Browse, Library } from './pages';
import { Sidebar, createCustomTheme, useThemes, DownloadQueueProvider } from './components';
import { Box, CircularProgress, Typography } from '@mui/material';
import i18n from './i18n';
import { I18nextProvider } from 'react-i18next';
import { useAppSettings } from './context';
import { invoke } from '@tauri-apps/api/core';
import { useQueryClient } from '@tanstack/react-query';
import { onSocketPush } from './api/socket';
import { initializeExtensionHost, shutdownExtensionHost } from './extension-host';
import { fetchSetting } from './components/service/hooks/settings/useSettings';
import type { Theme } from './components/types/api';
import {
  applyThemePackStyle,
  clearThemePackStyle,
  fetchPackCss,
  isSafeMode,
  sanitizePackCss,
  sanitizeThemeJsonValue,
  themeLevel,
  themePackBase,
} from './components/theme/pack';
import { ThemePackProvider, useThemePack } from './components/theme/ThemePack';
import { ThemeSlot } from './components/ui/theme/ThemeSlot';
import { ExtensionInstallingToast } from './components/ui/notifications/ExtensionInstallingToast';

const Details = lazy(() => import('./pages/details').then((mod) => ({ default: mod.Details })));
const Chapter = lazy(() => import('./pages/chapter').then((mod) => ({ default: mod.Chapter })));
const Settings = lazy(() => import('./pages/settings').then((mod) => ({ default: mod.Settings })));
const ExtensionPage = lazy(() => import('./pages/extension').then((mod) => ({ default: mod.ExtensionPage })));
const History = lazy(() => import('./pages/history').then((mod) => ({ default: mod.History })));
const Statistics = lazy(() => import('./pages/statistics').then((mod) => ({ default: mod.Statistics })));

function ThemeTabPage() {
  const { index } = useParams();
  const { packTheme } = useThemePack();
  const tabFrames = (packTheme?.frames ?? []).filter((frame) => frame.slot === 'tab');
  const frame = tabFrames[Number(index) || 0];
  if (!frame) {
    return (
      <Box data-ui="page.theme-tab" sx={{ p: 3 }}>
        <Typography variant="body1" color="text.secondary">
          Theme tab unavailable.
        </Typography>
      </Box>
    );
  }
  return (
    <Box data-ui="page.theme-tab" sx={{ height: '100%', width: '100%' }}>
      <ThemeSlot name="tab" fullPage entry={frame.entry} />
    </Box>
  );
}

function ShellRoutes() {
  const theme = useTheme();
  const location = useLocation();
  const account = getStoredAccount();
  const showSidebar = Boolean(account) && location.pathname !== '/';
  return (
    <Box data-ui="app.shell" sx={{ display: 'flex', flexDirection: 'column', height: '100vh', '@supports (height: 100dvh)': { height: '100dvh' }, overflow: 'hidden' }}>
      <ThemeSlot name="app.background" />
      <Box data-ui="app.frame" sx={{ display: 'flex', flex: 1, minHeight: 0, overflow: 'hidden', position: 'relative', zIndex: 1, background: theme.palette.background.default }}>
        {showSidebar && <Sidebar />}
        <Box component="main" data-ui="app.main" sx={{ flexGrow: 1, minHeight: 0, overflowY: 'auto', overflowX: 'hidden', WebkitOverflowScrolling: 'touch', touchAction: 'pan-y pinch-zoom', overscrollBehaviorY: 'contain' }}>
          <Suspense fallback={
            <Box sx={{ display: 'flex', justifyContent: 'center', alignItems: 'center', height: '100vh' }}>
              <CircularProgress sx={{ color: theme.palette.primary.main }} />
            </Box>
          }>
            <Routes>
              <Route path="/" element={<Home />} />
              <Route path="/library" element={<Library />} />
              <Route path="/browse" element={<Browse />} />
              <Route path="/extension/:extensionId" element={<ExtensionPage />} />
              <Route path="/details/:extensionId/:id" element={<Details />} />
              <Route path="/chapter/:extensionId/:id/:chapterNumber" element={<Chapter />} />
              <Route path="/history" element={<History />} />
              <Route path="/statistics" element={<Statistics />} />
              <Route path="/settings" element={<Settings />} />
              <Route path="/theme-tab/:index" element={<ThemeTabPage />} />
            </Routes>
          </Suspense>
        </Box>
      </Box>
      <ThemeSlot name="app.overlay" />
    </Box>
  );
}

function App() {
  const queryClient = useQueryClient();
  const [themeMode, setThemeMode] = useState<'light' | 'dark'>('dark');
  const [androidProfileReady, setAndroidProfileReady] = useState(true);

  useEffect(() => {
    return onSocketPush((frame) => {
      if (frame.type === 'socket.reconnected') {
        void queryClient.invalidateQueries();
      }
    });
  }, [queryClient]);

  useEffect(() => {
    let cancelled = false;
    const ensureAndroidProfile = async () => {
      let platform = '';
      try {
        platform = await invoke<string>('platform');
      } catch {
        return;
      }
      if (platform !== 'android') {
        return;
      }
      if (cancelled) return;
      setAndroidProfileReady(false);
      try {
        const result = await invoke<any>('accounts_local');
        const current = getStoredAccount();
        if (result?.session && current?.session !== result.session) {
          localStorage.setItem(
            'wzreadAccount',
            JSON.stringify({
              id: result.id,
              name: result.name,
              avatar: result.avatar,
              session: result.session,
            }),
          );
          window.location.hash = '#/library';
          window.location.reload();
          return;
        }
      } catch {
      }
      if (!cancelled) setAndroidProfileReady(true);
    };
    ensureAndroidProfile();
    return () => {
      cancelled = true;
    };
  }, []);
  const [customColors, setCustomColors] = useState<any>(null);
  const [themeOverrides, setThemeOverrides] = useState<any>(null);
  const [packTheme, setPackTheme] = useState<Theme | null>(null);
  const [safeMode, setSafeMode] = useState(false);
  const { font, language, activeThemeFolder, customThemeDir } = useAppSettings();
  const [themeLoaded, setThemeLoaded] = useState(false);
  const [appInitialized, setAppInitialized] = useState<boolean | null>(null);
  const { loading, isInitialized, getTheme } = useThemes();
  useEffect(() => {
    i18n.changeLanguage(language);
    document.documentElement.lang = language;
  }, [language]);

  useEffect(() => {
    const checkAppState = async () => {
      try {
        const result = await invoke<any>('get_app_state');
        setAppInitialized(!!result?.initialized);
      } catch (err) {
        setAppInitialized(false);
      }
    };
    checkAppState();
  }, []);

  const getSystemThemeMode = (): "light" | "dark" => {
    if (typeof window !== "undefined" && window.matchMedia) {
      return window.matchMedia("(prefers-color-scheme: dark)").matches ? "dark" : "light";
    }
    return "dark";
  };

  useEffect(() => {
    const loadSavedTheme = async () => {
      try {
        const savedTheme = await fetchSetting("app_theme");
        if (savedTheme === "light" || savedTheme === "dark") {
          setThemeMode(savedTheme);
        } else {
          setThemeMode(getSystemThemeMode());
        }
      } catch (err) {
        setThemeMode(getSystemThemeMode());
      }
    };
    loadSavedTheme();
  }, []);

  const loadTheme = useCallback(async () => {
    try {
      let savedMode: "light" | "dark" | null = null;
      try {
        const setting = await fetchSetting("app_theme");
        savedMode = setting === "light" || setting === "dark" ? setting : null;
      } catch {
        savedMode = null;
      }

      let customTheme: Theme | null = null;
      if (activeThemeFolder) {
        customTheme = (await getTheme(activeThemeFolder)) || null;
      }

      const safe = await isSafeMode();
      setSafeMode(safe);

      let components = customTheme?.components;
      let typography = customTheme?.typography;
      let shadows = customTheme?.shadows;
      let packCss: string | null = null;

      if (
        customTheme &&
        customTheme.custom &&
        !safe &&
        themeLevel(customTheme) !== 'basic' &&
        customThemeDir
      ) {
        const packBase = themePackBase(customTheme);
        try {
          await invoke('activate_theme_pack', {
            dir: customThemeDir,
            folder: customTheme.folder,
          });
        } catch (err) {
          console.warn('Failed to activate theme pack:', err);
        }
        if (customTheme.components) {
          components = sanitizeThemeJsonValue(customTheme.components, packBase);
        }
        if (customTheme.typography) {
          typography = sanitizeThemeJsonValue(customTheme.typography, packBase);
        }
        if (customTheme.shadows) {
          shadows = sanitizeThemeJsonValue(customTheme.shadows, packBase);
        }
        const rawCss = await fetchPackCss(customTheme);
        if (rawCss) {
          const { css, rejected } = sanitizePackCss(rawCss, packBase);
          if (rejected > 0) {
            console.warn(`Theme pack CSS: ${rejected} unsafe entries removed`);
          }
          packCss = css;
        }
        setPackTheme(customTheme);
      } else {
        invoke('deactivate_theme_pack').catch(() => {});
        setPackTheme(null);
      }

      applyThemePackStyle(packCss);

      setThemeMode(savedMode ?? getSystemThemeMode());
      setCustomColors(customTheme?.colors || null);
      setThemeOverrides(
        customTheme
          ? {
              components,
              typography,
              shadows,
            }
          : null,
      );
      setThemeLoaded(true);
    } catch (err) {
      console.error("Failed to load theme:", err);
      setThemeMode(getSystemThemeMode());
      setCustomColors(null);
      setThemeOverrides(null);
      setPackTheme(null);
      clearThemePackStyle();
      setThemeLoaded(true);
    }
  }, [activeThemeFolder, customThemeDir, getTheme]);

  useEffect(() => {
    if (isInitialized) {
      loadTheme();
    }
  }, [isInitialized, activeThemeFolder, customThemeDir, loadTheme]);

  useEffect(() => {
    initializeExtensionHost();
    return () => {
      shutdownExtensionHost();
    };
  }, []);

  const theme = createCustomTheme(
    themeMode,
    customColors || undefined,
    font,
    themeOverrides || undefined
  );

  if (!themeLoaded || loading || !isInitialized || appInitialized === null || !androidProfileReady) {
    return (
      <Box sx={{ display: 'flex', height: '100vh', justifyContent: 'center', alignItems: 'center', bgcolor: theme.palette.background.default }}>
        <CircularProgress sx={{ color: theme.palette.primary.main }} />
      </Box>
    );
  }

  return (
    <I18nextProvider i18n={i18n}>
      <ThemeProvider theme={theme}>
        <CssBaseline />
        <DownloadQueueProvider>
        <HashRouter>
          <ThemePackProvider packTheme={packTheme} safeMode={safeMode}>
            <ShellRoutes />
            <ExtensionInstallingToast />
          </ThemePackProvider>
        </HashRouter>
        </DownloadQueueProvider>
      </ThemeProvider>
    </I18nextProvider>
  );
}

export default App;