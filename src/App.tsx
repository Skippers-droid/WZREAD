import { useState, useEffect, useCallback, Suspense, lazy } from 'react';
import { HashRouter, Routes, Route } from 'react-router-dom';
import { ThemeProvider } from '@mui/material/styles';
import CssBaseline from '@mui/material/CssBaseline';
import { Home, Browse } from './pages';
import { Sidebar, createCustomTheme, useThemes, DownloadQueueProvider } from './components';
import { Box, CircularProgress } from '@mui/material';
import i18n from './i18n';
import { I18nextProvider } from 'react-i18next';
import { useAppSettings } from './context';
import { invoke } from '@tauri-apps/api/core';
import { initializeExtensionHost, shutdownExtensionHost } from './extension-host';
import { fetchSetting } from './components/service/hooks/settings/useSettings';

const Details = lazy(() => import('./pages/details').then((mod) => ({ default: mod.Details })));
const Chapter = lazy(() => import('./pages/chapter').then((mod) => ({ default: mod.Chapter })));
const Settings = lazy(() => import('./pages/settings').then((mod) => ({ default: mod.Settings })));
const ExtensionPage = lazy(() => import('./pages/extension').then((mod) => ({ default: mod.ExtensionPage })));
const History = lazy(() => import('./pages/history').then((mod) => ({ default: mod.History })));

function App() {
  const [themeMode, setThemeMode] = useState<'light' | 'dark'>('dark');
  const [customColors, setCustomColors] = useState<any>(null);
  const [themeOverrides, setThemeOverrides] = useState<any>(null);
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

      let customTheme = null;
      if (activeThemeFolder) {
        customTheme = await getTheme(activeThemeFolder);
      }

      setThemeMode(savedMode ?? getSystemThemeMode());
      setCustomColors(customTheme?.colors || null);
      setThemeOverrides(
        customTheme
          ? {
              components: customTheme.components,
              typography: customTheme.typography,
              shadows: customTheme.shadows,
            }
          : null,
      );
      setThemeLoaded(true);
    } catch (err) {
      console.error("Failed to load theme:", err);
      setThemeMode(getSystemThemeMode());
      setCustomColors(null);
      setThemeOverrides(null);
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

  if (!themeLoaded || loading || !isInitialized || appInitialized === null) {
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
          <Box sx={{ display: 'flex', flexDirection: 'column', height: '100vh', overflow: 'hidden' }}>
          <Box sx={{ display: 'flex', flex: 1, minHeight: 0, overflow: 'hidden', background: theme.palette.background.default }}>
            <Sidebar />
            <Box component="main" sx={{ flexGrow: 1, minHeight: 0, overflow: 'auto' }}>
              <Suspense fallback={
                <Box sx={{ display: 'flex', justifyContent: 'center', alignItems: 'center', height: '100vh' }}>
                  <CircularProgress sx={{ color: theme.palette.primary.main }} />
                </Box>
              }>
                <Routes>
                  <Route path="/" element={<Home />} />
                  <Route path="/browse" element={<Browse />} />
                  <Route path="/extension/:extensionId" element={<ExtensionPage />} />
                  <Route path="/details/:extensionId/:id" element={<Details />} />
                  <Route path="/chapter/:extensionId/:id/:chapterNumber" element={<Chapter />} />
                  <Route path="/history" element={<History />} />
                  <Route path="/settings" element={<Settings />} />
                </Routes>
              </Suspense>
            </Box>
          </Box>
          </Box>
        </HashRouter>
        </DownloadQueueProvider>
      </ThemeProvider>
    </I18nextProvider>
  );
}

export default App;
