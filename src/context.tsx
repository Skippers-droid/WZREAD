import { createContext, useContext, useState, useEffect, ReactNode, useCallback } from 'react';
import i18n, { SupportedLanguage, LANGUAGES } from './i18n';
import { AppFont, DEFAULT_FONT, FONT_FAMILIES } from './components/theme/overrides';
import { loadThemeFromFile, getCustomThemeDir, clearThemeCache, CUSTOM_THEME_DIR_KEY } from '~/components';

export interface AppSettingsContextType {
  font: AppFont;
  setFont: (font: AppFont) => void;
  language: SupportedLanguage;
  setLanguage: (language: SupportedLanguage) => void;
  activeThemeFolder: string | null;
  setActiveTheme: (folder: string) => Promise<void>;
  customThemeDir: string | null;
  setCustomThemeDir: (dir: string | null) => void;
}

const AppSettingsContext = createContext<AppSettingsContextType | undefined>(undefined);

export function AppSettingsProvider({ children }: { children: ReactNode }) {
  const [font, setFontState] = useState<AppFont>(DEFAULT_FONT);
  const [language, setLanguageState] = useState<SupportedLanguage>('en');
  const [activeThemeFolder, setActiveThemeFolderState] = useState<string | null>(null);
  const [customThemeDir, setCustomThemeDirState] = useState<string | null>(null);

  const setCustomThemeDir = useCallback((dir: string | null) => {
    const normalized = dir && dir.trim() ? dir.trim() : null;
    if (normalized) {
      localStorage.setItem(CUSTOM_THEME_DIR_KEY, normalized);
    } else {
      localStorage.removeItem(CUSTOM_THEME_DIR_KEY);
    }
    clearThemeCache();
    setCustomThemeDirState(normalized);
  }, []);

  const setActiveTheme = useCallback(async (folder: string) => {
    try {
      const theme = await loadThemeFromFile(folder);
      if (theme) {
        setActiveThemeFolderState(folder);
        localStorage.setItem('activeTheme', folder);
        return;
      }
      throw new Error(`Theme not found: ${folder}`);
    } catch (err) {
      console.error(`Failed to activate theme ${folder}:`, err);
      throw err;
    }
  }, []);

  useEffect(() => {
    const savedFont = localStorage.getItem('appFont') as AppFont | null;
    if (savedFont && FONT_FAMILIES[savedFont as AppFont]) {
      setFontState(savedFont as AppFont);
    }
    const savedLang = localStorage.getItem('appLanguage') as SupportedLanguage | null;
    if (savedLang && LANGUAGES.some((lng: { code: SupportedLanguage }) => lng.code === savedLang)) {
      setLanguageState(savedLang);
    }
    const savedTheme = localStorage.getItem('activeTheme');
    if (savedTheme) {
      setActiveThemeFolderState(savedTheme);
    }
    setCustomThemeDirState(getCustomThemeDir());
  }, []);

  useEffect(() => {
    localStorage.setItem('appFont', font);
  }, [font]);

  useEffect(() => {
    localStorage.setItem('appLanguage', language);
  }, [language]);

  const setFont = (value: AppFont) => {
    setFontState(value);
  };

  const setLanguage = (value: SupportedLanguage) => {
    setLanguageState(value);
    // Apply immediately so the whole UI updates without a reload.
    i18n.changeLanguage(value).catch((err) => {
      console.error('Failed to change language:', err);
    });
    document.documentElement.lang = value;
  };

  return (
    <AppSettingsContext.Provider value={{ font, setFont, language, setLanguage, activeThemeFolder, setActiveTheme, customThemeDir, setCustomThemeDir }}>
      {children}
    </AppSettingsContext.Provider>
  );
}

export function useAppSettings() {
  const ctx = useContext(AppSettingsContext);
  if (!ctx) {
    throw new Error('useAppSettings must be used within AppSettingsProvider');
  }
  return ctx;
}
