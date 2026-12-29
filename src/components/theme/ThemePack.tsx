import { createContext, useContext, useCallback, useMemo } from 'react';
import type { ReactNode } from 'react';
import { useNavigate } from 'react-router-dom';
import type { Theme } from '~/components/types/api';
import { themeLevel } from './pack';
import { fetchComics } from '~/components/service/hooks/comics/useComics';
import { getReadingHistory } from '~/components/service/hooks/history/useReadingHistory';

export interface ThemePackValue {
  packTheme: Theme | null;
  safeMode: boolean;
  navigateTo: (path: string) => void;
  readLibrary: () => Promise<{ comics: number; history: number }>;
}

const ThemePackContext = createContext<ThemePackValue>({
  packTheme: null,
  safeMode: false,
  navigateTo: () => {},
  readLibrary: async () => ({ comics: 0, history: 0 }),
});

export function useThemePack(): ThemePackValue {
  return useContext(ThemePackContext);
}

interface ProviderProps {
  packTheme: Theme | null;
  safeMode: boolean;
  children: ReactNode;
}

export function ThemePackProvider({ packTheme, safeMode, children }: ProviderProps) {
  const navigate = useNavigate();

  const navigateTo = useCallback(
    (path: string) => {
      navigate(path);
    },
    [navigate],
  );

  const readLibrary = useCallback(async () => {
    const [comics, history] = await Promise.all([
      fetchComics().catch(() => []),
      getReadingHistory().catch(() => []),
    ]);
    return {
      comics: Array.isArray(comics) ? comics.length : 0,
      history: Array.isArray(history) ? history.length : 0,
    };
  }, []);

  const usableTheme =
    safeMode || !packTheme || themeLevel(packTheme) === 'basic' ? null : packTheme;

  const value = useMemo(
    () => ({ packTheme: usableTheme, safeMode, navigateTo, readLibrary }),
    [usableTheme, safeMode, navigateTo, readLibrary],
  );

  return <ThemePackContext.Provider value={value}>{children}</ThemePackContext.Provider>;
}