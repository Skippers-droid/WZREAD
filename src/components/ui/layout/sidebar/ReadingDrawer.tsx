import { useState, useEffect } from 'react';
import {
  Box,
  Typography,
  IconButton,
  Divider,
  Switch,
  Slider,
  Tooltip,
  Button,
  TextField,
  useTheme,
} from '@mui/material';
import CloseIcon from '@mui/icons-material/Close';

export type ReadingMode = 'long-strip' | 'long-strip-gap' | 'paged-rtl' | 'paged-ltr';

export type NovelFontSize = 'small' | 'normal' | 'large' | 'xlarge';
export type ComicFontSize = 'small' | 'normal' | 'large' | 'xlarge';
export type NovelSpacing = 'compact' | 'normal' | 'relaxed' | 'custom';
export type ComicSpacing = 'compact' | 'normal' | 'relaxed' | 'custom';
export type NovelPreset = 'compact' | 'normal' | 'relaxed' | 'custom';
export type ComicPreset = 'compact' | 'normal' | 'relaxed' | 'custom';

export interface NovelReadingSettings {
  fontSize: NovelFontSize;
  lineHeight: number;
  paragraphSpacing: number;
  preset: NovelPreset;
  readingRuler: boolean;
  translateEnabled?: boolean;
  translateFrom?: string;
}

export interface ComicReadingSettings {
  fontSize: ComicFontSize;
  spacing: ComicSpacing;
  preset: ComicPreset;
  readingRuler: boolean;
}

export type ComicColorFilter = 'none' | 'grayscale' | 'invert' | 'sepia';

export interface ComicDisplaySettings {
  brightness: number;
  colorFilter: ComicColorFilter;
  oneScreenScroll: boolean;
  autoScroll: boolean;
  autoScrollSpeed: number;
  translateEnabled: boolean;
  translateApiUrl: string;
  translateApiKey: string;
  translateModel: string;
  translateFrom: string;
  translateDepth: number;
}

export const DEFAULT_COMIC_DISPLAY_SETTINGS: ComicDisplaySettings = {
  brightness: 100,
  colorFilter: 'none',
  oneScreenScroll: false,
  autoScroll: false,
  autoScrollSpeed: 60,
  translateEnabled: false,
  translateApiUrl: '',
  translateApiKey: '',
  translateModel: '',
  translateFrom: '',
  translateDepth: 2,
};

export const TRANSLATE_SOURCE_LANGUAGES: Array<{ value: string; label: string }> = [
  { value: '', label: 'Auto detect' },
  { value: 'japanese', label: 'Japanese' },
  { value: 'korean', label: 'Korean' },
  { value: 'chinese', label: 'Chinese' },
  { value: 'english', label: 'English' },
  { value: 'spanish', label: 'Spanish' },
  { value: 'french', label: 'French' },
  { value: 'portuguese', label: 'Portuguese' },
  { value: 'indonesian', label: 'Indonesian' },
  { value: 'thai', label: 'Thai' },
  { value: 'vietnamese', label: 'Vietnamese' },
  { value: 'russian', label: 'Russian' },
];

export function buildComicFilter(settings?: ComicDisplaySettings | null): string {
  if (!settings) return 'none';
  const parts: string[] = [];
  if (settings.brightness !== 100) parts.push(`brightness(${settings.brightness}%)`);
  if (settings.colorFilter === 'grayscale') parts.push('grayscale(100%)');
  else if (settings.colorFilter === 'invert') parts.push('invert(100%)');
  else if (settings.colorFilter === 'sepia') parts.push('sepia(80%)');
  return parts.length > 0 ? parts.join(' ') : 'none';
}

export function hexToRgba(hex: string, opacityPercent: number): string {
  const clean = hex.replace('#', '');
  const full = clean.length === 3 ? clean.split('').map((c) => c + c).join('') : clean;
  const num = parseInt(full, 16);
  if (Number.isNaN(num) || full.length !== 6) return 'rgba(0, 0, 0, 0)';
  const r = (num >> 16) & 255;
  const g = (num >> 8) & 255;
  const b = num & 255;
  const a = Math.min(100, Math.max(0, opacityPercent)) / 100;
  return `rgba(${r}, ${g}, ${b}, ${a})`;
}

const NOVEL_PRESETS: Record<NovelPreset, Omit<NovelReadingSettings, 'preset'>> = {
  compact: { fontSize: 'small', lineHeight: 1.6, paragraphSpacing: 0.8, readingRuler: false },
  normal: { fontSize: 'normal', lineHeight: 1.9, paragraphSpacing: 1.2, readingRuler: false },
  relaxed: { fontSize: 'large', lineHeight: 2.1, paragraphSpacing: 1.6, readingRuler: false },
  custom: { fontSize: 'normal', lineHeight: 1.9, paragraphSpacing: 1.2, readingRuler: false },
};

const COMIC_PRESETS: Record<ComicPreset, Omit<ComicReadingSettings, 'preset'>> = {
  compact: { fontSize: 'small', spacing: 'compact', readingRuler: false },
  normal: { fontSize: 'normal', spacing: 'normal', readingRuler: false },
  relaxed: { fontSize: 'large', spacing: 'relaxed', readingRuler: false },
  custom: { fontSize: 'normal', spacing: 'normal', readingRuler: false },
};

export const FONT_SIZE_VALUES: Record<NovelFontSize, string> = {
  small: '0.95rem',
  normal: '1.08rem',
  large: '1.2rem',
  xlarge: '1.35rem',
};

export const COMIC_FONT_SIZE_VALUES: Record<ComicFontSize, string> = {
  small: '0.95rem',
  normal: '1.08rem',
  large: '1.2rem',
  xlarge: '1.35rem',
};

export const COMIC_SPACING_VALUES: Record<ComicSpacing, string> = {
  compact: '0.5rem',
  normal: '1rem',
  relaxed: '1.5rem',
  custom: '1rem',
};

interface ReadingDrawerProps {
  open: boolean;
  onClose: () => void;
  isNovel: boolean;
  readingMode: ReadingMode;
  onReadingModeChange: (mode: ReadingMode) => void;
  novelSettings?: NovelReadingSettings;
  onNovelSettingsChange?: (settings: NovelReadingSettings) => void;
  comicSettings?: ComicReadingSettings;
  onComicSettingsChange?: (settings: ComicReadingSettings) => void;
  comicDisplaySettings?: ComicDisplaySettings;
  onComicDisplaySettingsChange?: (settings: ComicDisplaySettings) => void;
  ttsEnabled?: boolean;
  onTtsToggle?: (enabled: boolean) => void;
  autoScroll?: boolean;
  onAutoScrollToggle?: (enabled: boolean) => void;
  currentChapter?: number;
  totalChapters?: number;
}

const COMIC_MODES: { value: ReadingMode; label: string }[] = [
  { value: 'long-strip', label: 'Long Strip' },
  { value: 'long-strip-gap', label: 'Long Strip with Gaps' },
  { value: 'paged-rtl', label: 'Paged (Right to Left)' },
  { value: 'paged-ltr', label: 'Paged (Left to Right)' },
];

const COLOR_FILTERS: { value: ComicColorFilter; label: string }[] = [
  { value: 'none', label: 'None' },
  { value: 'grayscale', label: 'Grayscale' },
  { value: 'invert', label: 'Invert' },
  { value: 'sepia', label: 'Sepia' },
];

export function ReadingDrawer({
  open,
  onClose,
  isNovel,
  readingMode,
  onReadingModeChange,
  novelSettings,
  onNovelSettingsChange,
  comicSettings,
  comicDisplaySettings,
  onComicDisplaySettingsChange,
  ttsEnabled,
  onTtsToggle,
  autoScroll,
  onAutoScrollToggle,
  currentChapter,
  totalChapters,
}: ReadingDrawerProps) {
  const theme = useTheme();
  const [customLineHeight, setCustomLineHeight] = useState(novelSettings?.lineHeight ?? NOVEL_PRESETS.normal.lineHeight);
  const [customParaSpacing, setCustomParaSpacing] = useState(novelSettings?.paragraphSpacing ?? NOVEL_PRESETS.normal.paragraphSpacing);
  const [isCustomMode, setIsCustomMode] = useState(novelSettings?.preset === 'custom');
  const [, setComicCustomSpacing] = useState(comicSettings?.spacing ?? 'normal');
  const [comicIsCustomMode] = useState(comicSettings?.preset === 'custom');

  useEffect(() => {
    if (novelSettings && !isCustomMode) {
      const preset = NOVEL_PRESETS[novelSettings.preset];
      setCustomLineHeight(preset.lineHeight);
      setCustomParaSpacing(preset.paragraphSpacing);
    }
    if (comicSettings && !comicIsCustomMode) {
      const preset = COMIC_PRESETS[comicSettings.preset];
      setComicCustomSpacing(preset.spacing);
    }
  }, [novelSettings, comicSettings, isCustomMode, comicIsCustomMode]);

  const handlePresetChange = (preset: NovelPreset) => {
    setIsCustomMode(preset === 'custom');
    const settings = NOVEL_PRESETS[preset];
    onNovelSettingsChange?.({
      ...novelSettings!,
      ...settings,
      preset,
      fontSize: settings.fontSize,
    });
  };

  const handleFontSizeChange = (size: NovelFontSize) => {
    onNovelSettingsChange?.({
      ...novelSettings!,
      fontSize: size,
      preset: 'custom',
    });
    setIsCustomMode(true);
  };

  const handleLineHeightChange = (value: number) => {
    setCustomLineHeight(value);
    onNovelSettingsChange?.({
      ...novelSettings!,
      lineHeight: value,
      preset: 'custom',
    });
    setIsCustomMode(true);
  };

  const handleParaSpacingChange = (value: number) => {
    setCustomParaSpacing(value);
    onNovelSettingsChange?.({
      ...novelSettings!,
      paragraphSpacing: value,
      preset: 'custom',
    });
    setIsCustomMode(true);
  };

  if (!open) return null;

  return (
    <>
      <Box
        onClick={onClose}
        sx={{
          position: 'fixed',
          top: 0,
          left: 0,
          right: 0,
          bottom: 0,
          zIndex: 1200,
          bgcolor: 'rgba(0,0,0,0.5)',
          backdropFilter: 'blur(4px)',
        }}
      />
      <Box
        sx={{
          position: 'fixed',
          top: 0,
          right: 0,
          bottom: 0,
          width: { xs: '100%', sm: 400, md: 380 },
          zIndex: 1300,
          bgcolor: theme.palette.glass.main,
          backdropFilter: 'blur(24px) saturate(160%)',
          WebkitBackdropFilter: 'blur(24px) saturate(160%)',
          borderLeft: `1px solid ${theme.palette.divider}`,
          boxShadow: theme.customShadows?.xl || '0 20px 60px rgba(0,0,0,0.4)',
          display: 'flex',
          flexDirection: 'column',
          animation: 'slideIn 0.3s cubic-bezier(0.16, 1, 0.3, 1)',
          overflow: 'hidden',
        }}
      >
        <style>{`
          @keyframes slideIn {
            from { transform: translateX(100%); opacity: 0; }
            to { transform: translateX(0); opacity: 1; }
          }
        `}</style>
        <Box sx={{ 
          p: 2, 
          borderBottom: `1px solid ${theme.palette.divider}`,
          display: 'flex',
          alignItems: 'center',
          justifyContent: 'space-between',
          position: 'sticky',
          top: 0,
          background: 'transparent',
          zIndex: 1,
        }}>
          <Typography variant="h6" sx={{ fontWeight: 600 }}>
            {isNovel ? 'Novel Settings' : 'Comic Settings'}
          </Typography>
          <IconButton onClick={onClose} size="small">
            <CloseIcon />
          </IconButton>
        </Box>
        
        <Box sx={{ flex: 1, overflow: 'auto', p: 2 }}>
          {isNovel ? (
            <Box sx={{ display: 'flex', flexDirection: 'column', gap: 3 }}>
              <Box>
                <Typography variant="subtitle1" sx={{ fontWeight: 600, mb: 1.5 }}>
                  Font Size
                </Typography>
                <Box sx={{ display: 'flex', gap: 1, flexWrap: 'wrap' }}>
                  {(['small', 'normal', 'large', 'xlarge'] as NovelFontSize[]).map((size) => (
                    <Tooltip key={size} title={size.charAt(0).toUpperCase() + size.slice(1)}>
                      <Button
                        variant={novelSettings?.fontSize === size ? 'contained' : 'outlined'}
                        size="small"
                        onClick={() => handleFontSizeChange(size)}
                        sx={{ 
                          minWidth: 70,
                          textTransform: 'capitalize',
                        }}
                      >
                        {size.charAt(0).toUpperCase() + size.slice(1)}
                      </Button>
                    </Tooltip>
                  ))}
                </Box>
              </Box>

              <Divider />

              <Box>
                <Typography variant="subtitle1" sx={{ fontWeight: 600, mb: 1.5 }}>
                  Presets
                </Typography>
                <Box sx={{ display: 'flex', gap: 1, flexWrap: 'wrap' }}>
                  {(['compact', 'normal', 'relaxed', 'custom'] as NovelPreset[]).map((preset) => (
                    <Tooltip key={preset} title={preset.charAt(0).toUpperCase() + preset.slice(1)}>
                      <Button
                        variant={novelSettings?.preset === preset ? 'contained' : 'outlined'}
                        size="small"
                        onClick={() => handlePresetChange(preset)}
                        sx={{ textTransform: 'capitalize' }}
                      >
                        {preset.charAt(0).toUpperCase() + preset.slice(1)}
                      </Button>
                    </Tooltip>
                  ))}
                </Box>
              </Box>

              {isCustomMode && (
                <Box>
                  <Divider />
                  <Box>
                    <Typography variant="subtitle1" sx={{ fontWeight: 600, mb: 1.5 }}>
                      Line Height: {customLineHeight.toFixed(1)}
                    </Typography>
                    <Slider
                      value={customLineHeight}
                      onChange={(_, v) => handleLineHeightChange(v as number)}
                      min={1.2}
                      max={3.0}
                      step={0.1}
                      marks={[
                        { value: 1.2, label: '1.2' },
                        { value: 1.6, label: '1.6' },
                        { value: 1.9, label: '1.9' },
                        { value: 2.2, label: '2.2' },
                        { value: 2.5, label: '2.5' },
                        { value: 3.0, label: '3.0' },
                      ]}
                      sx={{ width: '100%', mt: 1, color: theme.palette.text.secondary }}
                    />
                  </Box>
                  <Box sx={{ mt: 2 }}>
                    <Typography variant="subtitle1" sx={{ fontWeight: 600, mb: 1.5 }}>
                      Paragraph Spacing: {customParaSpacing.toFixed(1)}
                    </Typography>
                    <Slider
                      value={customParaSpacing}
                      onChange={(_, v) => handleParaSpacingChange(v as number)}
                      min={0.4}
                      max={3.0}
                      step={0.1}
                      marks={[
                        { value: 0.4, label: '0.4' },
                        { value: 0.8, label: '0.8' },
                        { value: 1.2, label: '1.2' },
                        { value: 1.6, label: '1.6' },
                        { value: 2.0, label: '2.0' },
                        { value: 3.0, label: '3.0' },
                      ]}
                      sx={{ width: '100%', mt: 1, color: theme.palette.text.secondary }}
                    />
                  </Box>
                </Box>
              )}

              <Divider />

              <Box>
                <Typography variant="subtitle1" sx={{ fontWeight: 600, mb: 1 }}>
                  Text-to-Speech
                </Typography>
                <Typography variant="body2" sx={{ color: theme.palette.text.secondary, mb: 1.5 }}>
                  Playback controls appear in the chapter sidebar when enabled.
                </Typography>
                <Typography variant="body2" sx={{ color: theme.palette.text.secondary, mb: 1.5 }}>
                  Default uses your browser’s built-in voices. Choose API in Settings → Sources to read novels aloud through a custom TTS endpoint.
                </Typography>
                <Box sx={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between' }}>
                  <Box>
                    <Typography variant="body1" sx={{ fontWeight: 600 }}>
                      Enable Text-to-Speech
                    </Typography>
                    <Typography variant="caption" sx={{ color: theme.palette.text.secondary }}>
                      Uses the TTS service configured in Settings → Sources
                    </Typography>
                  </Box>
                  <Switch
                    checked={ttsEnabled ?? false}
                    onChange={(e) => onTtsToggle?.(e.target.checked)}
                  />
                </Box>
                {ttsEnabled && (
                  <>
                    <Box sx={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', mt: 2 }}>
                      <Box>
                        <Typography variant="body1" sx={{ fontWeight: 600 }}>
                          Auto-scroll while narrating
                        </Typography>
                        <Typography variant="caption" sx={{ color: theme.palette.text.secondary }}>
                          Follow the current paragraph as it is read
                        </Typography>
                      </Box>
                      <Switch
                        checked={autoScroll ?? false}
                        onChange={(e) => onAutoScrollToggle?.(e.target.checked)}
                      />
                    </Box>
                    <Box sx={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', mt: 2 }}>
                      <Box>
                        <Typography variant="body1" sx={{ fontWeight: 600 }}>
                          Reading ruler
                        </Typography>
                        <Typography variant="caption" sx={{ color: theme.palette.text.secondary }}>
                          Dim everything except the current paragraph being read
                        </Typography>
                      </Box>
                      <Switch
                        checked={novelSettings?.readingRuler ?? false}
                        onChange={(e) => onNovelSettingsChange?.({ ...novelSettings!, readingRuler: e.target.checked })}
                      />
                    </Box>
                    <Divider sx={{ mt: 2, mb: 1.5 }} />
                    <Typography variant="subtitle1" sx={{ fontWeight: 600, mb: 1 }}>
                      Auto Translate
                    </Typography>
                    <Box sx={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', mb: 1 }}>
                      <Typography variant="caption" sx={{ color: theme.palette.text.secondary }}>
                        Translate each paragraph automatically using the translation API
                      </Typography>
                      <Switch
                        checked={novelSettings?.translateEnabled ?? false}
                        onChange={(e) => onNovelSettingsChange?.({ ...novelSettings!, translateEnabled: e.target.checked })}
                      />
                    </Box>
                    {(novelSettings?.translateEnabled ?? false) && (
                      <TextField
                        select
                        label="Translate from"
                        size="small"
                        fullWidth
                        SelectProps={{ native: true }}
                        value={novelSettings?.translateFrom ?? ''}
                        onChange={(e) => onNovelSettingsChange?.({ ...novelSettings!, translateFrom: e.target.value })}
                      >
                        {TRANSLATE_SOURCE_LANGUAGES.map((lang) => (
                          <option key={lang.value} value={lang.value}>
                            {lang.label}
                          </option>
                        ))}
                      </TextField>
                    )}
                  </>
                )}
              </Box>

              {(currentChapter !== undefined && totalChapters !== undefined) && (
                <Box sx={{ mt: 2 }}>
                  <Divider />
                  <Typography variant="subtitle1" sx={{ fontWeight: 600, mb: 1 }}>
                    Chapter {currentChapter} of {totalChapters}
                  </Typography>
                </Box>
              )}
            </Box>
          ) : (
            <Box sx={{ display: 'flex', flexDirection: 'column', gap: 3 }}>
              <Box>
                <Box sx={{ display: 'flex', flexDirection: 'column', gap: 1 }}>
                  {COMIC_MODES.map((mode) => (
                    <Button
                      key={mode.value}
                      variant={readingMode === mode.value ? 'contained' : 'outlined'}
                      onClick={() => onReadingModeChange(mode.value)}
                      sx={{
                        justifyContent: 'flex-start',
                        textTransform: 'none',
                        borderRadius: 1,
                        px: 2,
                        py: 1.5,
                      }}
                    >
                      {mode.label}
                    </Button>
                  ))}
                </Box>
              </Box>

              <Divider />

              <Box>
                <Typography variant="subtitle1" sx={{ fontWeight: 600, mb: 1.5 }}>
                  Display
                </Typography>
                <Typography variant="body2" sx={{ color: theme.palette.text.secondary, mb: 1 }}>
                  Brightness: {comicDisplaySettings?.brightness ?? DEFAULT_COMIC_DISPLAY_SETTINGS.brightness}%
                </Typography>
                <Slider
                  value={comicDisplaySettings?.brightness ?? DEFAULT_COMIC_DISPLAY_SETTINGS.brightness}
                  onChange={(_, v) =>
                    onComicDisplaySettingsChange?.({
                      ...(comicDisplaySettings ?? DEFAULT_COMIC_DISPLAY_SETTINGS),
                      brightness: v as number,
                    })
                  }
                  min={30}
                  max={180}
                  step={5}
                  sx={{ width: '100%', color: theme.palette.text.secondary }}
                />

                <Typography variant="body2" sx={{ color: theme.palette.text.secondary, mt: 2, mb: 1 }}>
                  Color Filter
                </Typography>
                <Box sx={{ display: 'flex', gap: 1, flexWrap: 'wrap' }}>
                  {COLOR_FILTERS.map((filter) => (
                    <Button
                      key={filter.value}
                      size="small"
                      variant="text"
                      onClick={() =>
                        onComicDisplaySettingsChange?.({
                          ...(comicDisplaySettings ?? DEFAULT_COMIC_DISPLAY_SETTINGS),
                          colorFilter: filter.value,
                        })
                      }
                      sx={{
                        textTransform: 'capitalize',
                        color: (comicDisplaySettings?.colorFilter ?? 'none') === filter.value
                          ? theme.palette.text.primary
                          : theme.palette.text.secondary,
                        bgcolor: (comicDisplaySettings?.colorFilter ?? 'none') === filter.value
                          ? theme.palette.action.selected
                          : 'transparent',
                        '&:hover': { bgcolor: theme.palette.action.hover },
                      }}
                    >
                      {filter.label}
                    </Button>
                  ))}
                </Box>

                <Divider sx={{ mt: 3, mb: 2 }} />
                <Typography variant="subtitle1" sx={{ fontWeight: 600, mb: 1 }}>
                  Auto Translate
                </Typography>
                <Box sx={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', mb: 1 }}>
                  <Typography variant="caption" sx={{ color: theme.palette.text.secondary }}>
                    Detect and translate comic text in real time while scrolling
                  </Typography>
                  <Switch
                    checked={comicDisplaySettings?.translateEnabled ?? false}
                    onChange={(e) =>
                      onComicDisplaySettingsChange?.({
                        ...(comicDisplaySettings ?? DEFAULT_COMIC_DISPLAY_SETTINGS),
                        translateEnabled: e.target.checked,
                      })
                    }
                  />
                </Box>
                {(comicDisplaySettings?.translateEnabled ?? false) && (
                  <Box sx={{ display: 'flex', flexDirection: 'column', gap: 1.5 }}>
                    <TextField
                      label="API URL"
                      size="small"
                      fullWidth
                      placeholder="https://api.openai.com/v1"
                      value={comicDisplaySettings?.translateApiUrl ?? ''}
                      onChange={(e) =>
                        onComicDisplaySettingsChange?.({
                          ...(comicDisplaySettings ?? DEFAULT_COMIC_DISPLAY_SETTINGS),
                          translateApiUrl: e.target.value,
                        })
                      }
                    />
                    <TextField
                      label="API Key"
                      size="small"
                      fullWidth
                      type="password"
                      value={comicDisplaySettings?.translateApiKey ?? ''}
                      onChange={(e) =>
                        onComicDisplaySettingsChange?.({
                          ...(comicDisplaySettings ?? DEFAULT_COMIC_DISPLAY_SETTINGS),
                          translateApiKey: e.target.value,
                        })
                      }
                    />
                    <TextField
                      label="Model"
                      size="small"
                      fullWidth
                      placeholder="gpt-4o-mini"
                      value={comicDisplaySettings?.translateModel ?? ''}
                      onChange={(e) =>
                        onComicDisplaySettingsChange?.({
                          ...(comicDisplaySettings ?? DEFAULT_COMIC_DISPLAY_SETTINGS),
                          translateModel: e.target.value,
                        })
                      }
                    />
                    <TextField
                      select
                      label="Translate from"
                      size="small"
                      fullWidth
                      SelectProps={{ native: true }}
                      value={comicDisplaySettings?.translateFrom ?? ''}
                      onChange={(e) =>
                        onComicDisplaySettingsChange?.({
                          ...(comicDisplaySettings ?? DEFAULT_COMIC_DISPLAY_SETTINGS),
                          translateFrom: e.target.value,
                        })
                      }
                    >
                      {TRANSLATE_SOURCE_LANGUAGES.map((lang) => (
                        <option key={lang.value} value={lang.value}>
                          {lang.label}
                        </option>
                      ))}
                    </TextField>
                    <Typography variant="body2" sx={{ color: theme.palette.text.secondary, mt: 0.5 }}>
                      Depth of text translate: {comicDisplaySettings?.translateDepth ?? DEFAULT_COMIC_DISPLAY_SETTINGS.translateDepth}
                    </Typography>
                    <Slider
                      value={comicDisplaySettings?.translateDepth ?? DEFAULT_COMIC_DISPLAY_SETTINGS.translateDepth}
                      onChange={(_, v) =>
                        onComicDisplaySettingsChange?.({
                          ...(comicDisplaySettings ?? DEFAULT_COMIC_DISPLAY_SETTINGS),
                          translateDepth: v as number,
                        })
                      }
                      min={0}
                      max={10}
                      step={1}
                      marks
                      sx={{ width: '100%', color: theme.palette.text.secondary }}
                    />
                  </Box>
                )}

                <Box sx={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', mt: 2 }}>
                  <Box>
                    <Typography variant="body1" sx={{ fontWeight: 600 }}>
                      Scroll on touch
                    </Typography>
                    <Typography variant="caption" sx={{ color: theme.palette.text.secondary }}>
                      Click or tap the page to scroll down one screen
                    </Typography>
                  </Box>
                  <Switch
                    checked={comicDisplaySettings?.oneScreenScroll ?? false}
                    onChange={(e) =>
                      onComicDisplaySettingsChange?.({
                        ...(comicDisplaySettings ?? DEFAULT_COMIC_DISPLAY_SETTINGS),
                        oneScreenScroll: e.target.checked,
                      })
                    }
                  />
                </Box>

                <Box sx={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', mt: 2 }}>
                  <Box>
                    <Typography variant="body1" sx={{ fontWeight: 600 }}>
                      Auto scroll
                    </Typography>
                    <Typography variant="caption" sx={{ color: theme.palette.text.secondary }}>
                      Scroll the page automatically
                    </Typography>
                  </Box>
                  <Switch
                    checked={comicDisplaySettings?.autoScroll ?? false}
                    onChange={(e) =>
                      onComicDisplaySettingsChange?.({
                        ...(comicDisplaySettings ?? DEFAULT_COMIC_DISPLAY_SETTINGS),
                        autoScroll: e.target.checked,
                      })
                    }
                  />
                </Box>

                {(comicDisplaySettings?.autoScroll ?? false) && (
                  <Box sx={{ mt: 2 }}>
                    <Typography variant="body2" sx={{ color: theme.palette.text.secondary, mb: 1 }}>
                      Auto scroll speed: {comicDisplaySettings?.autoScrollSpeed ?? DEFAULT_COMIC_DISPLAY_SETTINGS.autoScrollSpeed}
                    </Typography>
                    <Slider
                      value={comicDisplaySettings?.autoScrollSpeed ?? DEFAULT_COMIC_DISPLAY_SETTINGS.autoScrollSpeed}
                      onChange={(_, v) =>
                        onComicDisplaySettingsChange?.({
                          ...(comicDisplaySettings ?? DEFAULT_COMIC_DISPLAY_SETTINGS),
                          autoScrollSpeed: v as number,
                        })
                      }
                      min={10}
                      max={300}
                      step={10}
                      sx={{ width: '100%', color: theme.palette.text.secondary }}
                    />
                  </Box>
                )}
              </Box>
            </Box>
          )}
        </Box>
      </Box>
    </>
  );
}