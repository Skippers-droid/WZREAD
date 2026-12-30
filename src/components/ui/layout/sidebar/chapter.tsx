import { useEffect, useState } from 'react';
import { Box, IconButton, Tooltip } from '@mui/material';
import ArrowUpwardIcon from '@mui/icons-material/ArrowUpward';
import ArrowDownwardIcon from '@mui/icons-material/ArrowDownward';
import ExpandLessIcon from '@mui/icons-material/ExpandLess';
import ExpandMoreIcon from '@mui/icons-material/ExpandMore';
import MenuIcon from '@mui/icons-material/Menu';
import FullscreenIcon from '@mui/icons-material/Fullscreen';
import FullscreenExitIcon from '@mui/icons-material/FullscreenExit';
import PauseIcon from '@mui/icons-material/Pause';
import StopIcon from '@mui/icons-material/Stop';
import TranslateIcon from '@mui/icons-material/Translate';
import VolumeUpIcon from '@mui/icons-material/VolumeUp';
import {
  ReadingDrawer,
  type ReadingMode,
  type NovelReadingSettings,
  type ComicDisplaySettings,
} from '~/components';

type MediaType = 'image' | 'video';

interface ChapterControlsProps {
  currentPage: number;
  totalImages: number;
  isPagedMode: boolean;
  onPrevPage: () => void;
  onNextPage: () => void;
  onScrollToTop: () => void;
  onScrollToBottom: () => void;
  readingMode: ReadingMode;
  onReadingModeChange: (mode: ReadingMode) => void;
  isNovel: boolean;
  isAnime?: boolean;
  mediaType?: MediaType;
  videoSource?: string | null;
  onVideoPlay?: () => void;
  onVideoPause?: () => void;
  onVideoFullscreen?: () => void;
  onVideoQualityChange?: () => void;
  novelSettings: NovelReadingSettings;
  onNovelSettingsChange: (settings: NovelReadingSettings) => void;
  comicDisplaySettings?: ComicDisplaySettings;
  onComicDisplaySettingsChange?: (settings: ComicDisplaySettings) => void;
  ttsEnabled: boolean;
  onTtsToggle: (enabled: boolean) => void;
  autoScroll: boolean;
  onAutoScrollToggle: (enabled: boolean) => void;
  autoScrollPlaying: boolean;
  onAutoScrollPlayToggle: (playing: boolean) => void;
  translateActive?: boolean;
  onTranslateToggle?: () => void;
  ttsSpeaking: boolean;
  ttsPaused: boolean;
  onTtsSpeak: () => void;
  onTtsStop: () => void;
  onTtsPause: () => void;
  onTtsResume: () => void;
}

const btnSx = {
  bgcolor: 'rgba(0,0,0,0.7)',
  backdropFilter: 'blur(10px)',
  border: '1px solid rgba(255,255,255,0.1)',
  width: 40,
  height: 40,
} as const;

export function ChapterControls(props: ChapterControlsProps) {
  const {
    currentPage,
    totalImages,
    isPagedMode,
    onPrevPage,
    onNextPage,
    onScrollToTop,
    onScrollToBottom,
    readingMode,
    onReadingModeChange,
    isNovel,
    ttsEnabled,
    onTtsToggle,
    autoScroll,
    onAutoScrollToggle,
    translateActive,
    onTranslateToggle,
    ttsSpeaking,
    ttsPaused,
    onTtsSpeak,
    onTtsStop,
    onTtsPause,
    onTtsResume,
    novelSettings,
    onNovelSettingsChange,
    comicDisplaySettings,
    onComicDisplaySettingsChange,
  } = props;

  const [drawerOpen, setDrawerOpen] = useState(false);
  const [isFullscreen, setIsFullscreen] = useState(false);

  useEffect(() => {
    const handler = () => setIsFullscreen(Boolean(document.fullscreenElement));
    document.addEventListener('fullscreenchange', handler);
    handler();
    return () => document.removeEventListener('fullscreenchange', handler);
  }, []);

  const toggleFullscreen = async () => {
    try {
      if (document.fullscreenElement) {
        await document.exitFullscreen();
      } else {
        await document.documentElement.requestFullscreen();
      }
    } catch {}
  };

  const handleTtsToggleClick = () => {
    if (ttsSpeaking && !ttsPaused) {
      onTtsPause();
    } else if (ttsPaused) {
      onTtsResume();
    } else {
      onTtsSpeak();
    }
  };

  return (
    <>
      <Box
        sx={{
          position: 'fixed',
          right: 16,
          top: '50%',
          transform: 'translateY(-50%)',
          zIndex: 1000,
          display: 'flex',
          flexDirection: 'column',
          gap: 1,
        }}
      >
        {isPagedMode && (
          <>
            <Tooltip title="Previous page" placement="left">
              <span>
                <IconButton onClick={onPrevPage} disabled={currentPage === 0} sx={btnSx}>
                  <ExpandLessIcon fontSize="small" />
                </IconButton>
              </span>
            </Tooltip>
            <Tooltip title="Next page" placement="left">
              <span>
                <IconButton onClick={onNextPage} disabled={currentPage >= totalImages - 1} sx={btnSx}>
                  <ExpandMoreIcon fontSize="small" />
                </IconButton>
              </span>
            </Tooltip>
          </>
        )}

        <Tooltip title="Scroll to top" placement="left">
          <IconButton onClick={onScrollToTop} sx={btnSx}>
            <ArrowUpwardIcon fontSize="small" />
          </IconButton>
        </Tooltip>

        <Tooltip title="Scroll to bottom" placement="left">
          <IconButton onClick={onScrollToBottom} sx={btnSx}>
            <ArrowDownwardIcon fontSize="small" />
          </IconButton>
        </Tooltip>

        {isNovel && (() => {
          const active = Boolean(translateActive);
          const handleTranslateToggle = () => {
            onTranslateToggle?.();
          };
          return (
            <Tooltip title={active ? 'Stop auto translate' : 'Start auto translate'} placement="left">
              <IconButton
                onClick={handleTranslateToggle}
                sx={{
                  ...btnSx,
                  ...(active
                    ? { border: '1px solid #4caf50', color: '#4caf50' }
                    : {}),
                }}
              >
                <TranslateIcon fontSize="small" />
              </IconButton>
            </Tooltip>
          );
        })()}

        {isNovel && ttsEnabled && (
          <>
            <Tooltip
              title={ttsSpeaking && !ttsPaused ? 'Pause reading' : ttsPaused ? 'Resume reading' : 'Read aloud'}
              placement="left"
            >
              <IconButton onClick={handleTtsToggleClick} sx={btnSx}>
                {ttsSpeaking && !ttsPaused ? <PauseIcon fontSize="small" /> : <VolumeUpIcon fontSize="small" />}
              </IconButton>
            </Tooltip>
            {(ttsSpeaking || ttsPaused) && (
              <Tooltip title="Stop reading" placement="left">
                <IconButton onClick={onTtsStop} sx={btnSx}>
                  <StopIcon fontSize="small" />
                </IconButton>
              </Tooltip>
            )}
          </>
        )}

        <Tooltip title={isFullscreen ? 'Exit full screen' : 'Full screen'} placement="left">
          <IconButton onClick={() => void toggleFullscreen()} sx={btnSx}>
            {isFullscreen ? <FullscreenExitIcon fontSize="small" /> : <FullscreenIcon fontSize="small" />}
          </IconButton>
        </Tooltip>

        <Tooltip title="Reading settings" placement="left">
          <IconButton onClick={() => setDrawerOpen(true)} sx={btnSx}>
            <MenuIcon fontSize="small" />
          </IconButton>
        </Tooltip>
      </Box>

      <ReadingDrawer
        open={drawerOpen}
        onClose={() => setDrawerOpen(false)}
        isNovel={isNovel}
        readingMode={readingMode}
        onReadingModeChange={onReadingModeChange}
        novelSettings={novelSettings}
        onNovelSettingsChange={onNovelSettingsChange}
        comicDisplaySettings={comicDisplaySettings}
        onComicDisplaySettingsChange={onComicDisplaySettingsChange}
        ttsEnabled={ttsEnabled}
        onTtsToggle={onTtsToggle}
        autoScroll={autoScroll}
        onAutoScrollToggle={onAutoScrollToggle}
      />
    </>
  );
}
