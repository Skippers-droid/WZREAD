import { useParams, useNavigate } from 'react-router-dom';
import { Box, Button, CssBaseline, CircularProgress, useTheme } from '@mui/material';
import { useState, useEffect, useCallback, useMemo, type MouseEvent } from 'react';
import {
  useChapterLoading,
  useChapterReaderState,
  useChapterNavigation,
  useChapterAnime,
  useReadingProgress,
  ChapterControls,
  buildComicFilter,
  DEFAULT_COMIC_DISPLAY_SETTINGS,
  cloudflareCloseChallenge,
  cloudflareStoreCookies,
  cloudflareGetCookies,
  useNovelTTS,
} from '~/components';
import { fetchAllSettings, fetchSetting } from '~/components/service/hooks/settings/useSettings';
import { readerScroller } from '~/components/service/hooks/reader/scroller';
import { useAppSettings } from '../context';
import {
  ChapterContent,
  ChapterCloudflareChallenge,
  ChapterErrorDisplay,
  ChapterNavigationBar,
} from '~/components/ui/reader';

export function Chapter() {
  const theme = useTheme();
  const { font } = useAppSettings();
  const navigate = useNavigate();
  const { extensionId, id: routeId, chapterNumber } = useParams<{
    extensionId: string;
    id: string;
    chapterNumber: string;
  }>();
  const id = routeId && routeId.startsWith('lib:/') && !routeId.startsWith('lib://')
    ? `lib://${routeId.slice(5)}`
    : routeId;

  const {
    readingMode,
    setReadingMode,
    comicDisplaySettings,
    setComicDisplaySettings,
    novelSettings,
    setNovelSettings,
    ttsEnabled,
    setTtsEnabled,
    ttsAutoScroll,
    setTtsAutoScroll,
  } = useChapterReaderState({ font });

  const {
    chapterBundle,
    comicData,
    comicId,
    isNovelBook,
    isAnimeBook,
    images,
    totalImages,
    imagesLoading,
    isLoadingMore,
    imagesError,
    mediaType,
    videoSource,
    setVideoSource,
    streams,
    dataErrorReason,
    cloudflareChallengeUrl,
    episodeList,
    novelChapter,
    novelParagraphs,
    novelIsLocked,
    novelLoading,
    novelError,
    contentCount,
  } = useChapterLoading({ extensionId: extensionId || '', id: id || '', chapterNumber: chapterNumber || '' });

  const comicLoading = !chapterBundle;

  const [ttsOptions, setTtsOptions] = useState<{
    provider: 'browser' | 'api';
    mode: 'whole' | 'one-by-one';
    apiUrl: string;
    model: string;
    apiKey: string;
  }>({ provider: 'browser', mode: 'one-by-one', apiUrl: '', model: '', apiKey: '' });

  useEffect(() => {
    let active = true;
    (async () => {
      try {
        const all: any = await fetchAllSettings();
        if (!active || !all) return;
        const key = await fetchSetting('tts_api_key').catch(() => null);
        if (!active) return;
        setTtsOptions({
          provider: all.tts_provider === 'api' ? 'api' : 'browser',
          mode: all.tts_mode === 'whole' ? 'whole' : 'one-by-one',
          apiUrl: String(all.tts_api_url ?? ''),
          model: String(all.tts_model ?? ''),
          apiKey: typeof key === 'string' ? key : '',
        });
      } catch {}
    })();
    return () => {
      active = false;
    };
  }, []);

  const ttsParagraphs = useMemo(
    () => novelParagraphs.map((p) => p.text).filter((t) => t.trim().length > 0),
    [novelParagraphs],
  );
  const novelTts = useNovelTTS(ttsParagraphs, isNovelBook, {
    provider: ttsOptions.provider,
    mode: ttsOptions.mode,
    apiUrl: ttsOptions.apiUrl || undefined,
    model: ttsOptions.model || undefined,
    apiKey: ttsOptions.apiKey || undefined,
    speed: novelSettings.ttsSpeed,
    tone: novelSettings.ttsTone,
  });


  // --- Reading progress ---
  const {
    currentPage,
    currentOffset,
    updateCurrentPage,
    isLoading: progressLoading,
    isInitialized,
  } = useReadingProgress({
    comicId,
    chapterNumber: chapterNumber || '',
    extensionId: extensionId || '',
    id: id || '',
    title: comicData?.title || undefined,
    cover: comicData?.cover || undefined,
  });

  // --- Navigation / scroll ---
  const isPagedMode = readingMode.startsWith('paged-') && !isNovelBook;
  const [autoScrollPlaying, setAutoScrollPlaying] = useState(false);
  const [autoNextCountdown, setAutoNextCountdown] = useState<number | null>(null);
  const [translateActive, setTranslateActive] = useState(false);

  const effectiveNovelSettings = useMemo(
    () => ({ ...novelSettings, translateEnabled: novelSettings.translateEnabled && translateActive }),
    [novelSettings, translateActive],
  );
  const effectiveComicSettings = useMemo(
    () => ({ ...comicDisplaySettings, translateEnabled: comicDisplaySettings.translateEnabled && translateActive }),
    [comicDisplaySettings, translateActive],
  );

  useEffect(() => {
    if (!comicDisplaySettings.autoScroll || isPagedMode) {
      setAutoScrollPlaying(false);
    }
  }, [comicDisplaySettings.autoScroll, isPagedMode]);

  useEffect(() => {
    if (!autoScrollPlaying || isPagedMode) return;
    let frame = 0;
    let last = performance.now();
    const speed = comicDisplaySettings.autoScrollSpeed ?? DEFAULT_COMIC_DISPLAY_SETTINGS.autoScrollSpeed;
    const step = (now: number) => {
      const dt = Math.min(now - last, 100);
      last = now;
      readerScroller().scrollBy(0, (speed * dt) / 1000);
      frame = requestAnimationFrame(step);
    };
    frame = requestAnimationFrame(step);
    return () => cancelAnimationFrame(frame);
  }, [autoScrollPlaying, isPagedMode, comicDisplaySettings.autoScrollSpeed]);

  const handleContentClick = useCallback(
    (e: MouseEvent<HTMLDivElement>) => {
      if (isPagedMode || isNovelBook) return;
      const target = e.target as HTMLElement;
      if (target.closest('button,a,input,video,select,textarea')) return;
      const scroller = readerScroller();
      if (comicDisplaySettings.autoScroll) {
        setAutoScrollPlaying((playing) => !playing);
      } else if (comicDisplaySettings.oneScreenScroll) {
        const rect = scroller.getBoundingClientRect();
        const viewportHeight = rect.height > 0 ? rect.height : window.innerHeight;
        const middle = rect.height > 0 ? rect.top + rect.height / 2 : window.innerHeight / 2;
        const pressedTop = e.clientY < middle;
        const delta = viewportHeight * 0.9;
        scroller.scrollBy({ top: pressedTop ? -delta : delta, behavior: 'smooth' });
      }
    },
    [isPagedMode, isNovelBook, comicDisplaySettings.autoScroll, comicDisplaySettings.oneScreenScroll],
  );

  const {
    handlePrevPage,
    handleNextPage,
    scrollToTop,
    scrollToBottom,
  } = useChapterNavigation({
    contentCount,
    currentPage,
    currentOffset,
    updateCurrentPage,
    isPagedMode,
    isInitialized,
    extensionId: extensionId || '',
    id: id || '',
    chapterNumber: chapterNumber || '',
  });

  // --- TTS ---

  useChapterAnime({
    isAnimeBook,
    autoPlay: true,
    autoNext: true,
    extensionId: extensionId || '',
    id: id || '',
    chapterNumber: chapterNumber || '',
    videoSource,
    onNextChapter: () => {
      const nextChapter = parseInt(chapterNumber || '0') + 1;
      navigate(`/chapter/${encodeURIComponent(extensionId || '')}/${encodeURIComponent(id || '')}/${nextChapter}`);
    },
  });

  const [challengeVisible, setChallengeVisible] = useState(false);
  const [challengeUrl, setChallengeUrl] = useState<string | null>(null);
  const [challengeDomain, setChallengeDomain] = useState<string | null>(null);
  const [isSolvingChallenge, setIsSolvingChallenge] = useState(false);

  useEffect(() => {
    if (cloudflareChallengeUrl && !challengeVisible) {
      try {
        const url = new URL(cloudflareChallengeUrl);
        setChallengeDomain(url.hostname);
        setChallengeUrl(cloudflareChallengeUrl);
        setChallengeVisible(true);
      } catch {}
    }
  }, [cloudflareChallengeUrl, challengeVisible]);

  const handleChallengeSolved = useCallback(async () => {
    if (!extensionId || !challengeDomain || !challengeUrl) return;
    setIsSolvingChallenge(true);
    try {
      const cookieStrings = await cloudflareGetCookies(extensionId, challengeDomain);
      if (cookieStrings.length > 0) {
        await cloudflareStoreCookies(extensionId, challengeDomain, cookieStrings);
      }
      await cloudflareCloseChallenge();
      setChallengeVisible(false);
      setChallengeUrl(null);
      setChallengeDomain(null);
      setIsSolvingChallenge(false);
      window.location.reload();
    } catch (err) {
      console.error('Failed to store challenge cookies:', err);
      setIsSolvingChallenge(false);
    }
  }, [extensionId, challengeDomain, challengeUrl]);

  const handleNextChapter = useCallback(() => {
    const nextChapter = parseInt(chapterNumber || '0') + 1;
    navigate(`/chapter/${encodeURIComponent(extensionId || '')}/${encodeURIComponent(id || '')}/${nextChapter}`);
  }, [extensionId, id, chapterNumber, navigate]);

  const handlePrevChapter = useCallback(() => {
    const prevChapter = parseInt(chapterNumber || '0') - 1;
    const minChapter = isNovelBook ? 0 : 1;
    if (prevChapter >= minChapter) {
      navigate(`/chapter/${encodeURIComponent(extensionId || '')}/${encodeURIComponent(id || '')}/${prevChapter}`);
    }
  }, [extensionId, id, chapterNumber, navigate, isNovelBook]);

  const currentChapterNum = parseInt(chapterNumber || '0');
  const minChapterNum = isNovelBook ? 0 : 1;

  useEffect(() => {
    setAutoNextCountdown(null);
    if (!comicDisplaySettings.autoNextChapter || isPagedMode || isAnimeBook) return;
    const scroller = readerScroller();
    const onScroll = () => {
      const remaining = scroller.scrollHeight - (scroller.scrollTop + scroller.clientHeight);
      if (scroller.scrollHeight > scroller.clientHeight && remaining <= 8) {
        setAutoNextCountdown((prev) => (prev === null ? 3 : prev));
      } else {
        setAutoNextCountdown(null);
      }
    };
    scroller.addEventListener('scroll', onScroll, { passive: true });
    onScroll();
    return () => scroller.removeEventListener('scroll', onScroll);
  }, [comicDisplaySettings.autoNextChapter, isPagedMode, isAnimeBook, chapterNumber]);

  useEffect(() => {
    if (autoNextCountdown === null) return;
    if (autoNextCountdown <= 0) {
      setAutoNextCountdown(null);
      handleNextChapter();
      return;
    }
    const timer = window.setTimeout(() => {
      setAutoNextCountdown((prev) => (prev === null ? null : prev - 1));
    }, 1000);
    return () => window.clearTimeout(timer);
  }, [autoNextCountdown, handleNextChapter]);

  const isLoading =
    (isNovelBook ? novelLoading : imagesLoading) || comicLoading || progressLoading;

  const chapterError = isNovelBook ? novelError : imagesError;

  if (isLoading) {
    return (
      <Box
        sx={{
          display: 'flex',
          height: '100vh',
          justifyContent: 'center',
          alignItems: 'center',
          bgcolor: theme.palette.background.default,
        }}
      >
        <CircularProgress sx={{ color: theme.palette.primary.main }} />
      </Box>
    );
  }

  if (challengeVisible && challengeUrl) {
    return (
      <ChapterCloudflareChallenge
        challengeUrl={challengeUrl}
        isSolvingChallenge={isSolvingChallenge}
        onChallengeSolved={handleChallengeSolved}
      />
    );
  }

  if (chapterError || (isNovelBook && novelIsLocked) || (isNovelBook && novelParagraphs.length === 0) || (isAnimeBook && !videoSource && streams.length === 0) || (!isNovelBook && images.length === 0 && !isAnimeBook)) {
    return (
      <ChapterErrorDisplay
        isLoading={false}
        challengeVisible={false}
        challengeUrl={null}
        chapterError={chapterError}
        dataErrorReason={dataErrorReason ?? ''}
        imagesError={imagesError}
        isNovelBook={isNovelBook}
        novelChapter={novelChapter}
        novelIsLocked={novelIsLocked}
        novelParagraphs={novelParagraphs}
        novelError={novelError}
        isAnimeBook={isAnimeBook}
        videoSource={videoSource}
        streams={streams}
        images={images}
        extensionId={extensionId || ''}
        id={id || ''}
        chapterNumber={chapterNumber || ''}
      />
    );
  }

  return (
      <Box
        data-ui="page.reader"
        sx={{
          display: 'flex',
          flexDirection: 'column',
          width: '100%',
          minHeight: '100vh',
          bgcolor: 'transparent',
        }}
      >
        <CssBaseline />

      {!isAnimeBook && (
        <ChapterControls
          currentPage={currentPage}
          totalImages={isNovelBook ? novelParagraphs.length : totalImages}
          isPagedMode={isPagedMode}
          onPrevPage={handlePrevPage}
          onNextPage={handleNextPage}
          onScrollToTop={scrollToTop}
          onScrollToBottom={scrollToBottom}
          readingMode={readingMode}
          onReadingModeChange={setReadingMode}
          mediaType={mediaType}
          videoSource={videoSource}
          onVideoPlay={() => {
            const video = document.getElementById('anime-video-player') as HTMLVideoElement | null;
            if (video && typeof video.play === 'function') {
              if (video.paused) { void video.play(); } else { video.pause(); }
            }
          }}
          onVideoPause={() => {
            const video = document.getElementById('anime-video-player') as HTMLVideoElement | null;
            if (video && typeof video.pause === 'function') video.pause();
          }}
          onVideoFullscreen={() => {
            const video = document.getElementById('anime-video-player') as HTMLVideoElement | null;
            if (video) {
              if (document.fullscreenElement) { void document.exitFullscreen(); }
              else { void video.requestFullscreen?.(); }
            }
          }}
          onVideoQualityChange={() => {}}
          isNovel={isNovelBook}
          isAnime={isAnimeBook}
          novelSettings={novelSettings}
          onNovelSettingsChange={setNovelSettings}
          comicDisplaySettings={comicDisplaySettings}
          onComicDisplaySettingsChange={setComicDisplaySettings}
          translateActive={translateActive}
          onTranslateToggle={() => setTranslateActive((v) => !v)}
          ttsEnabled={ttsEnabled}
          onTtsToggle={setTtsEnabled}
          autoScroll={ttsAutoScroll}
          onAutoScrollToggle={setTtsAutoScroll}
          autoScrollPlaying={autoScrollPlaying}
          onAutoScrollPlayToggle={setAutoScrollPlaying}
          ttsSpeaking={novelTts.state.speaking && !novelTts.state.paused}
          ttsPaused={novelTts.state.paused}
          onTtsSpeak={() => void novelTts.startReading(novelTts.state.currentParagraph)}
          onTtsStop={novelTts.stopReading}
          onTtsPause={novelTts.pauseReading}
          onTtsResume={novelTts.resumeReading}
        />
      )}

      <Box
        onClick={handleContentClick}
        sx={{
          width: '100%',
          px: { xs: 1, sm: 2, md: 3 },
          py: 2,
        }}
      >
        <Box
          sx={{
            position: 'relative',
            display: 'flex',
            flexDirection: 'column',
            gap: readingMode === 'long-strip-gap' ? 4 : 0,
            maxWidth: isNovelBook ? '720px' : isPagedMode ? '600px' : '900px',
            mx: 'auto',
            width: '100%',
            pb: 4,
            filter: isNovelBook || isAnimeBook ? undefined : buildComicFilter(comicDisplaySettings),
          }}
        >
          <ChapterContent
            isNovelBook={isNovelBook}
            isAnimeBook={isAnimeBook}
            isPagedMode={isPagedMode}
            readingMode={readingMode}
            novelChapter={novelChapter}
            novelParagraphs={novelParagraphs}
            novelSettings={effectiveNovelSettings}
            font={font}
            images={images}
            currentPage={currentPage}
            videoSource={videoSource}
            setVideoSource={setVideoSource}
            autoPlay={true}
            setAutoPlay={() => {}}
            autoNext={true}
            setAutoNext={() => {}}
            streams={streams}
            comicData={comicData}
            chapterNumber={chapterNumber || ''}
            handleNextChapter={handleNextChapter}
            handlePrevChapter={handlePrevChapter}
            currentChapterNum={currentChapterNum}
            minChapterNum={minChapterNum}
            episodeList={episodeList}
            navigate={navigate}
            extensionId={extensionId || ''}
            id={id || ''}
            onPrevPage={handlePrevPage}
            onNextPage={handleNextPage}
            comicTranslate={effectiveComicSettings}
          />
        </Box>
      </Box>

      {isLoadingMore && (
        <Box sx={{ display: 'flex', justifyContent: 'center', py: 4 }}>
          <CircularProgress sx={{ color: theme.palette.primary.main }} />
        </Box>
      )}

      {!isAnimeBook && !comicDisplaySettings.autoNextChapter && (
        <ChapterNavigationBar
          isAnimeBook={isAnimeBook}
          currentChapterNum={currentChapterNum}
          minChapterNum={minChapterNum}
          handlePrevChapter={handlePrevChapter}
          handleNextChapter={handleNextChapter}
        />
      )}

      {autoNextCountdown !== null && (
        <Box
          sx={{
            position: 'fixed',
            bottom: 24,
            left: '50%',
            transform: 'translateX(-50%)',
            zIndex: 1300,
            display: 'flex',
            alignItems: 'center',
            gap: 1,
            px: 2,
            py: 1,
            borderRadius: 2,
            bgcolor: 'rgba(0,0,0,0.8)',
            backdropFilter: 'blur(10px)',
            border: '1px solid rgba(255,255,255,0.1)',
          }}
        >
          <span style={{ color: '#fff', fontSize: 14 }}>
            {isAnimeBook ? 'Next episode' : 'Next chapter'} in {autoNextCountdown}s
          </span>
          <Button size="small" onClick={() => setAutoNextCountdown(null)} sx={{ color: '#fff', minWidth: 0 }}>
            Cancel
          </Button>
        </Box>
      )}
    </Box>
  );
}
