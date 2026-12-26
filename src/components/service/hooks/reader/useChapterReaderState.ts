import { useState, useEffect, useCallback } from 'react';
import type { ReadingMode, NovelReadingSettings, ComicDisplaySettings, AppFont } from '~/components';
import { DEFAULT_COMIC_DISPLAY_SETTINGS, FONT_FAMILIES } from '~/components';

interface UseChapterReaderStateParams {
  font: AppFont;
}

export function useChapterReaderState({ font }: UseChapterReaderStateParams) {
  const [readingMode, setReadingModeState] = useState<ReadingMode>(() => {
    const saved = localStorage.getItem('readingMode') as ReadingMode | null;
    const allowed: ReadingMode[] = ['long-strip', 'long-strip-gap', 'paged-rtl', 'paged-ltr'];
    return saved && allowed.includes(saved) ? saved : 'long-strip';
  });

  const [comicDisplaySettings, setComicDisplaySettingsState] =
    useState<ComicDisplaySettings>(() => {
      try {
        const saved = localStorage.getItem('comicDisplaySettings');
        if (saved)
          return {
            ...DEFAULT_COMIC_DISPLAY_SETTINGS,
            ...(JSON.parse(saved) as Partial<ComicDisplaySettings>),
          };
      } catch {}
      return DEFAULT_COMIC_DISPLAY_SETTINGS;
    });

  const [novelSettings, setNovelSettingsState] = useState<NovelReadingSettings>(() => {
    const defaults: NovelReadingSettings = {
      fontSize: 'normal',
      lineHeight: 1.9,
      paragraphSpacing: 1.2,
      preset: 'normal',
      readingRuler: false,
    };
    try {
      const saved = localStorage.getItem('novelReadingSettings');
      if (saved) return { ...defaults, ...(JSON.parse(saved) as Partial<NovelReadingSettings>) };
    } catch {}
    return defaults;
  });

  const [ttsEnabled, setTtsEnabledState] = useState(() =>
    localStorage.getItem('ttsEnabled') === 'true',
  );
  const [ttsAutoScroll, setTtsAutoScrollState] = useState(() =>
    localStorage.getItem('ttsAutoScroll') === 'true',
  );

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

  const handleNovelSettingsChange = useCallback(
    (next: NovelReadingSettings) => {
      setNovelSettingsState(next);
      try {
        localStorage.setItem('novelReadingSettings', JSON.stringify(next));
      } catch {}
    },
    [],
  );

  const handleComicDisplaySettingsChange = useCallback(
    (next: ComicDisplaySettings) => {
      setComicDisplaySettingsState(next);
      try {
        localStorage.setItem('comicDisplaySettings', JSON.stringify(next));
      } catch {}
    },
    [],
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
