import { useState, useEffect, useCallback, useRef } from 'react';
import type { ReadingMode, NovelReadingSettings, ComicDisplaySettings, AppFont } from '~/components';
import { DEFAULT_COMIC_DISPLAY_SETTINGS, FONT_FAMILIES } from '~/components';
import { fetchAllSettings, fetchSetting, setSetting } from '~/components/service/hooks/settings/useSettings';

interface UseChapterReaderStateParams {
  font: AppFont;
}

const COMIC_SETTING_KEY = 'comic_reading_setting';
const NOVEL_SETTING_KEY = 'novel_reading_setting';
const COMIC_API_KEY = 'comic_translate_api_key';
const SAVE_DEBOUNCE_MS = 600;

const DEFAULT_NOVEL_SETTINGS: NovelReadingSettings = {
  fontSize: 'normal',
  lineHeight: 1.9,
  paragraphSpacing: 1.2,
  preset: 'normal',
  readingRuler: false,
  translateEnabled: false,
  translateFrom: '',
  translateApiUrl: '',
  translateApiKey: '',
  translateModel: '',
  translateDepth: 3,
  translateTo: 'English',
};

export function useChapterReaderState({ font }: UseChapterReaderStateParams) {
  const [readingMode, setReadingModeState] = useState<ReadingMode>(() => {
    const saved = localStorage.getItem('readingMode') as ReadingMode | null;
    const allowed: ReadingMode[] = ['long-strip', 'long-strip-gap', 'paged-rtl', 'paged-ltr'];
    return saved && allowed.includes(saved) ? saved : 'long-strip';
  });

  const [comicDisplaySettings, setComicDisplaySettingsState] =
    useState<ComicDisplaySettings>(DEFAULT_COMIC_DISPLAY_SETTINGS);

  const [novelSettings, setNovelSettingsState] = useState<NovelReadingSettings>(DEFAULT_NOVEL_SETTINGS);

  const [ttsEnabled, setTtsEnabledState] = useState(() =>
    localStorage.getItem('ttsEnabled') === 'true',
  );
  const [ttsAutoScroll, setTtsAutoScrollState] = useState(() =>
    localStorage.getItem('ttsAutoScroll') === 'true',
  );

  const timers = useRef<{ comic?: number; novel?: number }>({});

  useEffect(() => {
    try {
      localStorage.setItem('ttsEnabled', String(ttsEnabled));
    } catch {}
  }, [ttsEnabled]);

  useEffect(() => {
    try {
      localStorage.setItem('ttsAutoScroll', String(ttsAutoScroll));
    } catch {}
  }, [ttsAutoScroll]);

  useEffect(() => {
    let active = true;
    (async () => {
      try {
        const all = await fetchAllSettings();
        if (!active || !all) return;
        const comic = (all as any).comic_reading_setting;
        let sharedApiUrl: string | null = null;
        if (comic && typeof comic === 'object') {
          sharedApiUrl = String((comic as Partial<ComicDisplaySettings>).translateApiUrl ?? '');
          setComicDisplaySettingsState((prev) => ({
            ...DEFAULT_COMIC_DISPLAY_SETTINGS,
            ...prev,
            ...(comic as Partial<ComicDisplaySettings>),
            translateApiKey: '',
          }));
        }
        const novel = (all as any).novel_reading_setting;
        if (novel && typeof novel === 'object') {
          setNovelSettingsState((prev) => ({
            ...DEFAULT_NOVEL_SETTINGS,
            ...prev,
            ...(novel as Partial<NovelReadingSettings>),
            translateApiKey: '',
          }));
        }
        const comicKey = await fetchSetting(COMIC_API_KEY).catch(() => null);
        if (!active) return;
        const sharedApiKey = typeof comicKey === 'string' && comicKey ? comicKey : '';
        if (sharedApiKey) {
          setComicDisplaySettingsState((prev) => ({ ...prev, translateApiKey: sharedApiKey }));
        }
        setNovelSettingsState((prev) => ({
          ...prev,
          translateApiUrl: sharedApiUrl !== null ? sharedApiUrl : prev.translateApiUrl,
          translateApiKey: sharedApiKey ? sharedApiKey : prev.translateApiKey,
        }));
      } catch {}
    })();
    return () => {
      active = false;
    };
  }, []);

  useEffect(() => {
    return () => {
      if (timers.current.comic) window.clearTimeout(timers.current.comic);
      if (timers.current.novel) window.clearTimeout(timers.current.novel);
    };
  }, []);

  const persistComic = useCallback((next: ComicDisplaySettings) => {
    if (timers.current.comic) window.clearTimeout(timers.current.comic);
    timers.current.comic = window.setTimeout(() => {
      timers.current.comic = undefined;
      const { translateApiKey, ...rest } = next;
      void setSetting(COMIC_SETTING_KEY, { ...rest, translateApiKey: '' });
      void setSetting(COMIC_API_KEY, translateApiKey ?? '');
    }, SAVE_DEBOUNCE_MS);
  }, []);

  const persistNovel = useCallback((next: NovelReadingSettings) => {
    if (timers.current.novel) window.clearTimeout(timers.current.novel);
    timers.current.novel = window.setTimeout(() => {
      timers.current.novel = undefined;
      const { translateApiKey, ...rest } = next;
      void setSetting(NOVEL_SETTING_KEY, { ...rest, translateApiKey: '' });
    }, SAVE_DEBOUNCE_MS);
  }, []);

  const handleNovelSettingsChange = useCallback(
    (next: NovelReadingSettings) => {
      if (
        comicDisplaySettings.translateApiUrl !== next.translateApiUrl ||
        comicDisplaySettings.translateApiKey !== next.translateApiKey
      ) {
        const updatedComic = {
          ...comicDisplaySettings,
          translateApiUrl: next.translateApiUrl ?? '',
          translateApiKey: next.translateApiKey ?? '',
        };
        setComicDisplaySettingsState(updatedComic);
        persistComic(updatedComic);
      }
      setNovelSettingsState(next);
      persistNovel(next);
    },
    [comicDisplaySettings, persistComic, persistNovel],
  );

  const handleComicDisplaySettingsChange = useCallback(
    (next: ComicDisplaySettings) => {
      setComicDisplaySettingsState(next);
      persistComic(next);
      if (
        novelSettings.translateApiUrl !== next.translateApiUrl ||
        novelSettings.translateApiKey !== next.translateApiKey
      ) {
        const updatedNovel = {
          ...novelSettings,
          translateApiUrl: next.translateApiUrl,
          translateApiKey: next.translateApiKey,
        };
        setNovelSettingsState(updatedNovel);
        persistNovel(updatedNovel);
      }
    },
    [novelSettings, persistComic, persistNovel],
  );

  return {
    readingMode,
    setReadingMode: setReadingModeState,
    comicDisplaySettings,
    setComicDisplaySettings: handleComicDisplaySettingsChange,
    novelSettings,
    setNovelSettings: handleNovelSettingsChange,
    ttsEnabled,
    setTtsEnabled: setTtsEnabledState,
    ttsAutoScroll,
    setTtsAutoScroll: setTtsAutoScrollState,
    fontFamily: FONT_FAMILIES[font],
  };
}